//! macOS (and any Unix): signals, `ps`, and `PATH` as it is.

use crate::{Program, Stop};
use std::process::Command;

pub(crate) fn program(name: &str) -> Program {
    Program::plain(name)
}

pub(crate) fn hide_window(_command: &mut Command) {}

pub(crate) fn is_alive(pid: u32) -> bool {
    // SAFETY: signal 0 delivers nothing; it only reports whether the process
    // exists (`EPERM` means it does, owned by someone else).
    unsafe {
        libc::kill(pid as libc::pid_t, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

pub(crate) fn start_time(pid: u32) -> Option<String> {
    let output = Command::new("ps").args(["-o", "lstart=", "-p", &pid.to_string()]).output().ok()?;
    let started = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !started.is_empty()).then_some(started)
}

pub(crate) fn stop_tree(pid: u32, how: Stop) {
    let signal = match how {
        Stop::Ask => libc::SIGTERM,
        Stop::Now => libc::SIGKILL,
    };
    // SAFETY: plain signals; failure (it already exited) is harmless. The
    // whole process group goes first (`-pid`): agents are launched as their
    // own group leader, and what they spawn would otherwise outlive them. A
    // negative pid only names a group this child actually leads — a pid
    // cannot be reused while its group exists — so it can never signal
    // anything unrelated; for a child that leads no group it is a harmless
    // `ESRCH`, and the plain signal right after still lands.
    unsafe {
        libc::kill(-(pid as libc::pid_t), signal);
        libc::kill(pid as libc::pid_t, signal);
    }
}
