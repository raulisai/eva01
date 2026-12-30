//! Which app is in front, opening and closing apps by name, and links.
//!
//! "The apps of this PC" are the ones of the Start menu, read from the
//! shell's own `AppsFolder`: it lists desktop programs and Store apps alike,
//! by the name the user sees ("Calculadora"), and can start any of them.

use crate::error::MacosError;
use std::path::{Path, PathBuf};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, MAX_PATH, WPARAM};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, CREATE_NEW_CONSOLE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem,
    ShellExecuteW, ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, GW_OWNER,
    SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE,
};

/// The program that draws the frame of Store apps; what is in front is inside.
const STORE_FRAME: &str = "ApplicationFrameHost.exe";

/// A running application, as far as `eva-intent`'s frontmost-app detection needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningAppInfo {
    /// The app's display name (e.g. `"Visual Studio Code"`), if it has one.
    pub localized_name: Option<String>,
    /// What identifies the app: its program's file name (`"Code.exe"`).
    pub bundle_identifier: Option<String>,
    /// The app's process id.
    pub pid: i32,
    /// The window's title, which names the project being worked on
    /// (`eva_config::ProjectIndex`).
    pub window_title: Option<String>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn pid_of(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: a live out-parameter; a window that is gone leaves it at zero.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

fn title_of(window: HWND) -> Option<String> {
    let mut title = [0u16; 512];
    // SAFETY: a live buffer with its own length.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    (length > 0).then(|| String::from_utf16_lossy(&title[..length as usize]))
}

fn class_of(window: HWND) -> String {
    let mut class = [0u16; 256];
    // SAFETY: as in `title_of`.
    let length = unsafe { GetClassNameW(window, &mut class) };
    String::from_utf16_lossy(&class[..length.max(0) as usize])
}

/// The program file of process `pid`.
fn program_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: a handle closed once and a live buffer whose length is given.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        read.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&path[..length as usize])))
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The name a program gives itself ("Google Chrome"), else its file's.
fn display_name(program: &Path) -> String {
    described(program)
        .filter(|name| !name.trim().is_empty())
        .or_else(|| program.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

/// The "file description" in a program's version information.
fn described(program: &Path) -> Option<String> {
    let path = HSTRING::from(program.as_os_str());
    // SAFETY: the buffer has the size Windows asked for, and what
    // `VerQueryValueW` returns points inside it, with the length it gives.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut info = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, info.as_mut_ptr().cast()).ok()?;
        let query = |what: &str| -> Option<(*const u16, usize)> {
            let mut value = std::ptr::null_mut();
            let mut length = 0u32;
            VerQueryValueW(info.as_ptr().cast(), &HSTRING::from(what), &mut value, &mut length)
                .as_bool()
                .then_some((value.cast_const().cast::<u16>(), length as usize))
                .filter(|(value, length)| !value.is_null() && *length > 0)
        };
        // Pairs of (language, code page), each value in bytes here.
        let (languages, bytes) = query("\\VarFileInfo\\Translation")?;
        let languages = std::slice::from_raw_parts(languages, bytes / 2);
        languages.as_chunks::<2>().0.iter().find_map(|pair| {
            let (text, length) = query(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", pair[0], pair[1]))?;
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            Some(text.trim_end_matches('\0').trim().to_string()).filter(|t| !t.is_empty())
        })
    }
}

/// The process a window really belongs to: for a Store app, the one inside
/// the frame Windows draws around it.
fn owner_of(window: HWND) -> u32 {
    let frame = pid_of(window);
    if !program_of(frame).is_some_and(|p| file_name(&p).eq_ignore_ascii_case(STORE_FRAME)) {
        return frame;
    }
    struct Search {
        frame: u32,
        inside: Option<u32>,
    }
    unsafe extern "system" fn visit(child: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Search` below, alive for the whole call.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let pid = pid_of(child);
        if pid != search.frame && pid != 0 {
            search.inside = Some(pid);
        }
        BOOL::from(search.inside.is_none())
    }
    let mut search = Search { frame, inside: None };
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumChildWindows(Some(window), Some(visit), LPARAM(std::ptr::from_mut(&mut search) as isize));
    }
    search.inside.unwrap_or(frame)
}

/// The process of the window in front.
pub(crate) fn foreground_pid() -> Option<u32> {
    // SAFETY: a plain query; there may be no window in front.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then(|| owner_of(window)).filter(|pid| *pid != 0)
}

/// A part of Windows itself, where a paste of text goes nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shell {
    /// The desktop, the taskbar, or no window at all.
    Desktop,
    /// A folder's window: its files take no text, its address bar does.
    Files,
}

fn shell_of(class: &str) -> Option<Shell> {
    match class {
        "" | "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => Some(Shell::Desktop),
        "CabinetWClass" | "ExploreWClass" => Some(Shell::Files),
        _ => None,
    }
}

/// Which part of Windows itself is in front, if one is.
pub(crate) fn shell_in_front() -> Option<Shell> {
    // SAFETY: as in `foreground_pid`.
    shell_of(&class_of(unsafe { GetForegroundWindow() }))
}

/// Whether what is in front is a terminal: there Ctrl+C stops programs.
pub(crate) fn terminal_in_front() -> bool {
    // SAFETY: as in `foreground_pid`.
    let window = unsafe { GetForegroundWindow() };
    let class = class_of(window);
    if matches!(
        class.as_str(),
        "ConsoleWindowClass" | "CASCADIA_HOSTING_WINDOW_CLASS" | "mintty" | "PuTTY" | "VirtualConsoleClass"
    ) {
        return true;
    }
    const TERMINALS: [&str; 6] =
        ["alacritty.exe", "wezterm-gui.exe", "kitty.exe", "warp.exe", "ghostty.exe", "hyper.exe"];
    foreground_pid()
        .and_then(program_of)
        .is_some_and(|program| TERMINALS.iter().any(|t| file_name(&program).eq_ignore_ascii_case(t)))
}

/// Returns the application in front, or `None` if there is none (the lock
/// screen, a switch between windows).
pub fn frontmost_app() -> Option<RunningAppInfo> {
    // SAFETY: as in `foreground_pid`.
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let pid = owner_of(window);
    let program = program_of(pid);
    let title = title_of(window);
    let in_store_frame = pid_of(window) != pid;
    Some(RunningAppInfo {
        // A Store app's program is often called by an internal name; its
        // window carries the real one.
        localized_name: if in_store_frame { title.clone() } else { program.as_deref().map(display_name) },
        bundle_identifier: program.as_deref().map(file_name),
        pid: pid as i32,
        window_title: title,
    })
}

/// An entry of the Start menu.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StartApp {
    name: String,
    /// What the shell calls it: an application id, or a path of sorts.
    id: String,
}

/// Whether a Start-menu entry is an app and not something that came with one:
/// an uninstaller, a manual, a link to a web page.
fn is_app(app: &StartApp) -> bool {
    let name = app.name.to_lowercase();
    let id = app.id.to_lowercase();
    let extra = ["uninstall", "desinstalar", "readme", "léame", "release notes"].iter().any(|w| name.contains(w));
    let document = [".url", ".chm", ".txt", ".html", ".htm", ".pdf", ".rtf"].iter().any(|e| id.ends_with(e));
    !name.is_empty() && !extra && !document && !id.contains("://")
}

fn start_apps() -> Vec<StartApp> {
    crate::windows::com();
    let mut apps = Vec::new();
    // SAFETY: plain COM calls; every string the shell hands over is copied
    // and then freed with the allocator it says to use.
    unsafe {
        let text = |item: &IShellItem, kind| -> Option<String> {
            let raw = item.GetDisplayName(kind).ok()?;
            let text = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0.cast_const().cast()));
            text
        };
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else {
            return apps;
        };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return apps };
        loop {
            let mut next = [None];
            let mut fetched = 0;
            if items.Next(&mut next, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let [Some(item)] = next else { break };
            if let (Some(name), Some(id)) = (text(&item, SIGDN_NORMALDISPLAY), text(&item, SIGDN_PARENTRELATIVEPARSING))
            {
                let app = StartApp { name, id };
                if is_app(&app) {
                    apps.push(app);
                }
            }
        }
    }
    apps
}

fn start_app(name: &str) -> Option<StartApp> {
    let wanted = name.to_lowercase();
    start_apps().into_iter().find(|app| app.name.to_lowercase() == wanted)
}

/// The apps of the Start menu by name, sorted and without repeats.
pub fn installed_apps() -> Vec<String> {
    let mut names: Vec<String> = start_apps().into_iter().map(|app| app.name).collect();
    names.sort();
    names.dedup();
    names
}

/// What the shell calls the app named `name`, for showing its icon:
/// `shell:AppsFolder\<id>`.
pub fn app_bundle_path(name: &str) -> Option<PathBuf> {
    start_app(name).map(|app| PathBuf::from(format!("shell:AppsFolder\\{}", app.id)))
}

/// The windows a user would call "the app's": visible, with a title, and not
/// a dialog of another one.
fn windows_of_apps() -> Vec<HWND> {
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the vector below, alive for the whole call.
        let found = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        // SAFETY: plain queries on a window that may even be gone.
        let main = unsafe { IsWindowVisible(window).as_bool() && GetWindow(window, GW_OWNER).is_err() };
        if main && title_of(window).is_some() && !matches!(class_of(window).as_str(), "Progman" | "Shell_TrayWnd") {
            found.push(window);
        }
        BOOL::from(true)
    }
    let mut found = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(std::ptr::from_mut(&mut found) as isize));
    }
    found
}

/// Whether a window — of `program`, titled `title` — is the app called `name`,
/// which the Start menu knows by `id`.
fn is_window_of(name: &str, id: Option<&str>, program: &Path, described: &str, title: &str) -> bool {
    let name = name.to_lowercase();
    let stem = program.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    if stem.is_empty() {
        return false;
    }
    if described.to_lowercase() == name || stem == name {
        return true;
    }
    // Desktop programs are listed by the path of their file.
    if id.is_some_and(|id| id.to_lowercase().ends_with(&format!("\\{stem}.exe"))) {
        return true;
    }
    // Store apps have internal names, but title their window with the real
    // one: "Calculadora", "Notas: Bloc de notas". Only for them: a browser
    // showing a page about Spotify is not Spotify.
    let packaged = program.to_string_lossy().to_lowercase().contains("\\windowsapps\\")
        || program.to_string_lossy().to_lowercase().contains("\\systemapps\\");
    let title = title.to_lowercase();
    packaged && (title == name || title.ends_with(&format!(" {name}")))
}

/// The windows of the app called `name`.
fn windows_named(name: &str) -> Vec<HWND> {
    let id = start_app(name).map(|app| app.id);
    windows_of_apps()
        .into_iter()
        .filter(|window| {
            program_of(owner_of(*window)).is_some_and(|program| {
                let title = title_of(*window).unwrap_or_default();
                is_window_of(name, id.as_deref(), &program, &display_name(&program), &title)
            })
        })
        .collect()
}

/// Brings `window` to the front. Windows only lets a program do that right
/// after the user touched it; a key no one uses counts as that.
fn bring_to_front(window: HWND) -> bool {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } },
    };
    // SAFETY: plain calls; a window that is gone just makes them fail.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        SendInput(&[key(Default::default()), key(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
        SetForegroundWindow(window).as_bool()
    }
}

/// Hands `target` to the shell, as a double click would.
fn shell_open(target: &str) -> bool {
    crate::windows::com();
    // SAFETY: live NUL-terminated strings; above 32 means it worked.
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            &HSTRING::from(target),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    result.0 as usize > 32
}

/// Opens a link of an app's own (`spotify:…`) with whatever handles it.
pub(crate) fn open_registered(link: &str) -> Result<(), MacosError> {
    if shell_open(link) {
        Ok(())
    } else {
        Err(MacosError::LaunchFailed(link.to_string()))
    }
}

/// Opens the application named `app_name` — or brings it to front if it is
/// already running.
///
/// # Errors
/// [`MacosError::LaunchFailed`] if there is no such app or it did not start.
pub fn open_app(app_name: &str) -> Result<(), MacosError> {
    if let Some(window) = windows_named(app_name).first() {
        if bring_to_front(*window) {
            return Ok(());
        }
    }
    let failed = || MacosError::LaunchFailed(app_name.to_string());
    let app = start_app(app_name).ok_or_else(failed)?;
    if shell_open(&format!("shell:AppsFolder\\{}", app.id)) {
        Ok(())
    } else {
        Err(failed())
    }
}

/// Asks the running application called `app_name` to close, as its ✕ would:
/// it can still ask about unsaved work.
///
/// # Errors
/// [`MacosError::AppNotRunning`] if it has no window open.
pub fn close_app(app_name: &str) -> Result<(), MacosError> {
    let windows = windows_named(app_name);
    if windows.is_empty() {
        return Err(MacosError::AppNotRunning(app_name.to_string()));
    }
    for window in windows {
        // SAFETY: a plain message; a window that is gone just refuses it.
        unsafe {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    Ok(())
}

/// Whether an application called `app_name` has a window open.
pub fn is_app_running(app_name: &str) -> bool {
    !windows_named(app_name).is_empty()
}

/// Runs `command` in a new console window the user can see — how an agent
/// CLI's own sign-in is started: it opens the browser and may ask for a code
/// there, which only the person at the keyboard can answer.
///
/// # Errors
/// [`MacosError::LaunchFailed`] if the script could not be written or opened.
pub fn open_in_terminal(title: &str, command: &[&str]) -> Result<(), MacosError> {
    use std::os::windows::process::CommandExt;

    let failed = |e: std::io::Error| MacosError::LaunchFailed(format!("{title}: {e}"));
    let Some((name, args)) = command.split_first() else {
        return Err(MacosError::LaunchFailed(title.to_string()));
    };
    let program = eva_process::program(name);
    let line: Vec<String> = std::iter::once(program.path.to_string_lossy().into_owned())
        .chain(program.args.iter().map(|arg| arg.to_string_lossy().into_owned()))
        .chain(args.iter().map(ToString::to_string))
        .map(|word| batch_word(&word))
        .collect();
    // `call`: if the program is itself a batch file, come back after it.
    let script = format!(
        "@echo off\r\nchcp 65001 >nul\r\ntitle EVA01\r\necho {}\r\necho.\r\ncall {}\r\necho.\r\necho Listo. Ya puedes cerrar esta ventana.\r\n",
        batch_echo(title),
        line.join(" ")
    );
    let path = std::env::temp_dir().join(format!("eva01-{}.cmd", std::process::id()));
    std::fs::write(&path, script).map_err(failed)?;
    std::process::Command::new("cmd.exe")
        .arg("/k")
        .arg(&path)
        .creation_flags(CREATE_NEW_CONSOLE.0)
        .spawn()
        .map(|_window| ())
        .map_err(failed)
}

/// `text` as one word of a batch file. A quote cannot be escaped there, and
/// no program name or argument used here has one, so it is dropped.
fn batch_word(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "").replace(['\r', '\n'], " ").replace('%', "%%"))
}

/// `text` as something `echo` prints instead of obeying.
fn batch_echo(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '%' => "%%".to_string(),
            '^' | '&' | '|' | '<' | '>' => format!("^{c}"),
            c => c.to_string(),
        })
        .collect()
}

/// The name of the app that opens `url` by default — the default browser for
/// `https://`, the mail app for `mailto:`.
pub fn default_app_for(url: &str) -> Option<String> {
    let scheme = wide(url.split_once(':')?.0);
    let mut name = [0u16; MAX_PATH as usize];
    let mut length = name.len() as u32;
    // SAFETY: a NUL-terminated scheme and a live buffer whose length is given.
    let found = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_FRIENDLYAPPNAME,
            PCWSTR(scheme.as_ptr()),
            PCWSTR::null(),
            Some(PWSTR(name.as_mut_ptr())),
            &mut length,
        )
    };
    found.ok().ok()?;
    let units = (length as usize).saturating_sub(1);
    Some(String::from_utf16_lossy(&name[..units])).filter(|name| !name.is_empty())
}

/// `url` as it is handed to the shell. Unlike macOS, Windows runs whatever it
/// is given: a path or a `file:` link to a program would start it, so only
/// links pass.
fn checked_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) || url.starts_with(['\\', '/']) {
        return None;
    }
    let Some((scheme, _)) = url.split_once(':') else { return Some(format!("https://{url}")) };
    let valid = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let runs_things = ["file", "shell", "javascript", "vbscript", "data", "search-ms", "ms-msdt"];
    (valid && !runs_things.contains(&scheme.to_lowercase().as_str())).then(|| url.to_string())
}

/// Opens `url` in the user's default handler for its scheme.
///
/// # Errors
/// [`MacosError::InvalidUrl`] if `url` is not a link, or
/// [`MacosError::LaunchFailed`] if nothing opened it.
pub fn open_url(url: &str) -> Result<(), MacosError> {
    let link = checked_url(url).ok_or_else(|| MacosError::InvalidUrl(url.to_string()))?;
    open_registered(&link)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn only_windows_own_places_rule_a_paste_out() {
        assert_eq!(shell_of("Progman"), Some(Shell::Desktop));
        assert_eq!(shell_of("Shell_TrayWnd"), Some(Shell::Desktop));
        assert_eq!(shell_of("CabinetWClass"), Some(Shell::Files));
        for app in ["Chrome_WidgetWin_1", "Notepad", "XLMAIN", "Qt51518QWindowIcon", "ApplicationFrameWindow"] {
            assert_eq!(shell_of(app), None, "{app} may have a field");
        }
    }

    #[test]
    fn the_start_menu_has_apps_without_repeats_or_uninstallers() {
        let names = installed_apps();
        assert!(names.len() > 5, "{names:?}");
        assert!(!names.iter().any(|n| n.to_lowercase().contains("desinstalar")), "{names:?}");
        let mut unique = names.clone();
        unique.dedup();
        assert_eq!(names, unique);
        assert!(app_bundle_path(&names[0]).is_some());
        assert_eq!(app_bundle_path("Esta Aplicacion No Existe 12345"), None);
    }

    #[test]
    fn what_comes_with_an_app_is_not_an_app() {
        let app = |name: &str, id: &str| is_app(&StartApp { name: name.into(), id: id.into() });
        assert!(app("Calculadora", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!app("Desinstalar Algo", "{6D80}\\Algo\\unins000.exe"));
        assert!(!app("Manual", "{6D80}\\Algo\\manual.pdf"));
        assert!(!app("Sitio web", "https://example.com/"));
    }

    #[test]
    fn a_window_is_told_apart_by_its_program_and_not_by_what_it_shows() {
        let chrome = Path::new("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe");
        let is = |name: &str, title: &str| is_window_of(name, None, chrome, "Google Chrome", title);
        assert!(is("google chrome", "Inicio"));
        assert!(is("chrome", "Inicio"));
        assert!(!is("Spotify", "Spotify"), "a page about Spotify is not Spotify");

        let calculator = Path::new("C:\\Program Files\\WindowsApps\\Microsoft.WindowsCalculator_11\\CalculatorApp.exe");
        assert!(is_window_of("Calculadora", None, calculator, "CalculatorApp", "Calculadora"));
        let editor = Path::new("C:\\Program Files\\Notepad++\\notepad++.exe");
        assert!(is_window_of("Notepad++", Some("{6D80}\\Notepad++\\notepad++.exe"), editor, "Editor", "x.txt"));
    }

    #[test]
    fn an_app_that_does_not_exist_is_a_typed_error_both_ways() {
        let name = "Esta Aplicacion No Existe De Verdad 12345";
        assert!(matches!(open_app(name), Err(MacosError::LaunchFailed(_))));
        assert!(matches!(close_app(name), Err(MacosError::AppNotRunning(_))));
        assert!(!is_app_running(name));
        let _ = frontmost_app();
    }

    #[test]
    fn only_links_are_opened_never_programs() {
        assert_eq!(checked_url("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(checked_url("https://example.com/a").as_deref(), Some("https://example.com/a"));
        assert_eq!(checked_url("mailto:a@example.com").as_deref(), Some("mailto:a@example.com"));
        for bad in
            ["una frase", "C:\\Windows\\System32\\calc.exe", "file:///C:/x.exe", "\\\\servidor\\x", "shell:startup", ""]
        {
            assert_eq!(checked_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_title_cannot_become_a_command_of_the_sign_in_window() {
        assert_eq!(batch_echo("a & del %TEMP% > x"), "a ^& del %%TEMP%% ^> x");
        assert_eq!(batch_word("C:\\Program Files\\100%\\codex.exe"), "\"C:\\Program Files\\100%%\\codex.exe\"");
    }

    #[test]
    fn a_link_has_a_default_app() {
        assert!(default_app_for("https://example.com").is_some());
    }
}
