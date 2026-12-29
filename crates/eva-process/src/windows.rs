//! Windows: process handles, the toolhelp snapshot for descendants, and the
//! places agent CLIs are installed.

use crate::{Program, Stop};
use ::windows::core::{HSTRING, PWSTR};
use ::windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_TIMEOUT};
use ::windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use ::windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ,
};
use ::windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_ACCESS_RIGHTS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A process handle, closed when it goes.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
    // SAFETY: a plain query by pid; failure (gone, not allowed) is `None`.
    unsafe { OpenProcess(access, false, pid) }.ok().map(Handle)
}

pub(crate) fn hide_window(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW.0);
}

pub(crate) fn is_alive(pid: u32) -> bool {
    let Some(process) = open(pid, PROCESS_SYNCHRONIZE) else { return false };
    // SAFETY: a zero wait on a handle this function owns. An ended process
    // whose handle someone still holds is signalled, so it is not "alive".
    unsafe { WaitForSingleObject(process.0, 0) == WAIT_TIMEOUT }
}

/// The creation time of a process, ended or not, in 100 ns units.
fn created(pid: u32) -> Option<u64> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: four live, writable FILETIMEs and an open handle.
    unsafe { GetProcessTimes(process.0, created, exited, kernel, user) }.ok()?;
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

pub(crate) fn start_time(pid: u32) -> Option<String> {
    is_alive(pid).then(|| created(pid)).flatten().map(|time| time.to_string())
}

/// Every running process, as (pid, parent pid).
fn processes() -> Vec<(u32, u32)> {
    // SAFETY: the snapshot handle is owned by `Handle`; `entry` is a live
    // struct whose size field is set as the API asks.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let snapshot = Handle(snapshot);
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = Vec::new();
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            found.push((entry.th32ProcessID, entry.th32ParentProcessID));
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
        found
    }
}

/// `pid` and its descendants, parents first. Windows keeps a parent pid even
/// after the parent is gone and its pid reused, so a "child" older than its
/// parent is somebody else's.
fn tree(pid: u32) -> Vec<u32> {
    let all = processes();
    let mut tree = vec![pid];
    let mut next = 0;
    while next < tree.len() {
        let parent = tree[next];
        next += 1;
        let Some(parent_created) = created(parent) else { continue };
        for (child, _) in all.iter().filter(|(child, of)| *of == parent && *child != 0) {
            if !tree.contains(child) && created(*child).is_some_and(|time| time >= parent_created) {
                tree.push(*child);
            }
        }
    }
    tree
}

pub(crate) fn stop_tree(pid: u32, _how: Stop) {
    if pid == 0 {
        return;
    }
    for member in tree(pid) {
        if let Some(process) = open(member, PROCESS_TERMINATE) {
            // SAFETY: a handle this loop owns; one that already ended just fails.
            unsafe {
                let _ = TerminateProcess(process.0, 1);
            }
        }
    }
}

pub(crate) fn program(name: &str) -> Program {
    let upper = name.to_uppercase();
    if let Some(chosen) = std::env::var_os(format!("EVA_{upper}")).map(PathBuf::from).filter(|p| p.is_file()) {
        return through_shim(chosen);
    }
    // "codex.path" next to EVA's own programs: a path the user picked by hand.
    let chosen = std::env::current_exe().ok().and_then(|exe| {
        let text = std::fs::read_to_string(exe.with_file_name(format!("{name}.path"))).ok()?;
        Some(PathBuf::from(text.trim())).filter(|p| p.is_file())
    });
    if let Some(chosen) = chosen {
        return through_shim(chosen);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_in(name, std::env::split_paths(&path).chain(known_dirs(name)))
        .map_or_else(|| Program::plain(name), through_shim)
}

/// The first `name` in `dirs` Windows can start, `.exe` before scripts.
fn find_in(name: &str, dirs: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    // Relative entries are skipped: they would mean "whatever folder EVA is in".
    dirs.filter(|dir| dir.is_absolute())
        .flat_map(|dir| ["exe", "cmd", "bat"].map(|extension| dir.join(format!("{name}.{extension}"))))
        .find(|candidate| candidate.is_file())
}

/// Where installers leave agent CLIs even when `PATH` does not know yet.
fn known_dirs(name: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(format!(".{name}")).join("bin"));
    }
    if let Some(roaming) = dirs::config_dir() {
        dirs.push(roaming.join("npm"));
    }
    if let Some(local) = dirs::data_local_dir() {
        dirs.push(local.join("Programs").join(name));
        dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    // The Codex desktop app carries its command inside the package, in a
    // folder whose name changes with every update.
    if name == "codex" {
        dirs.extend(package_folders("OpenAI.Codex_").into_iter().map(|folder| folder.join("app").join("resources")));
    }
    dirs
}

/// The folders of the Store packages whose full name starts with `prefix`,
/// newest name first.
fn package_folders(prefix: &str) -> Vec<PathBuf> {
    const REPOSITORY: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";
    let mut folders = Vec::new();
    let mut key = HKEY::default();
    // SAFETY: every buffer passed is live and its length is the one given;
    // the key opened here is closed at the end.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(REPOSITORY), None, KEY_READ, &mut key).is_err() {
            return folders;
        }
        for index in 0.. {
            let mut name = [0u16; 256];
            let mut length = name.len() as u32;
            if RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None).is_err() {
                break;
            }
            let name = String::from_utf16_lossy(&name[..length as usize]);
            if !name.starts_with(prefix) {
                continue;
            }
            let mut folder = [0u16; 1024];
            let mut bytes = std::mem::size_of_val(&folder) as u32;
            let read = RegGetValueW(
                key,
                &HSTRING::from(name.as_str()),
                &HSTRING::from("PackageRootFolder"),
                RRF_RT_REG_SZ,
                None,
                Some(folder.as_mut_ptr().cast()),
                Some(&mut bytes),
            );
            if read.is_ok() {
                let units = (bytes as usize / 2).saturating_sub(1);
                folders.push(PathBuf::from(String::from_utf16_lossy(&folder[..units])));
            }
        }
        let _ = RegCloseKey(key);
    }
    folders.sort();
    folders.reverse();
    folders
}

/// What an npm shim (`codex.cmd`) runs, so EVA can run it directly: a batch
/// file cannot receive arguments with line breaks, and prompts have them.
fn through_shim(path: PathBuf) -> Program {
    let is_script = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !is_script {
        return Program::plain(path);
    }
    let (Ok(text), Some(dir)) = (std::fs::read_to_string(&path), path.parent()) else { return Program::plain(path) };
    let Some(target) = shim_target(&text, dir).filter(|t| t.is_file()) else { return Program::plain(path) };
    if target.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Program::plain(target);
    }
    let beside = dir.join("node.exe");
    let node = if beside.is_file() { beside } else { program("node").path };
    Program { path: node, args: vec![target.into_os_string()] }
}

/// The file inside `node_modules` a shim's text names, relative to `dir`.
fn shim_target(text: &str, dir: &Path) -> Option<PathBuf> {
    text.split('"').filter(|quoted| quoted.contains("node_modules")).find_map(|quoted| {
        let relative = ["%dp0%\\", "%~dp0\\", "%~dp0"].iter().find_map(|start| quoted.strip_prefix(start))?;
        let target = dir.join(relative);
        let known = target
            .extension()
            .is_some_and(|e| ["js", "mjs", "cjs", "exe"].iter().any(|known| e.eq_ignore_ascii_case(known)));
        known.then_some(target)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn stopping_a_process_stops_what_it_started_too() {
        // cmd starts ping and waits for it.
        let mut shell = Command::new("cmd");
        shell.args(["/c", "ping -n 60 127.0.0.1 >nul"]);
        hide_window(&mut shell);
        let mut shell = shell.spawn().unwrap();
        let child = (0..100)
            .find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                // conhost may come along; the one that matters is any child.
                tree(shell.id()).into_iter().skip(1).last()
            })
            .expect("cmd starts its child");

        stop_tree(shell.id(), Stop::Now);
        shell.wait().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!is_alive(child));
    }

    #[test]
    fn an_npm_shim_is_seen_through_to_node_or_to_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("node_modules\\@openai\\codex\\bin\\codex.js");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        std::fs::write(dir.path().join("node.exe"), "").unwrap();
        let shim = dir.path().join("codex.cmd");
        std::fs::write(
            &shim,
            "@ECHO off\r\n\"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n",
        )
        .unwrap();

        let found = through_shim(find_in("codex", [dir.path().to_path_buf()].into_iter()).unwrap());
        assert_eq!(found, Program { path: dir.path().join("node.exe"), args: vec![script.into_os_string()] });

        let exe = dir.path().join("node_modules\\claude\\claude.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        std::fs::write(&shim, "\"%dp0%\\node_modules\\claude\\claude.exe\"   %*\r\n").unwrap();
        assert_eq!(through_shim(shim), Program::plain(exe));
    }

    #[test]
    fn a_relative_entry_of_path_is_never_searched() {
        assert_eq!(find_in("cmd", [PathBuf::from("."), PathBuf::new()].into_iter()), None);
    }
}
