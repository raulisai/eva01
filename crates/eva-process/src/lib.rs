#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![deny(missing_docs)]

//! What EVA needs to know and do about other processes, said once for macOS
//! and Windows: whether one is alive, when it started (a pid alone can have
//! been reused), stopping one together with everything it started, starting
//! one without a console window flashing on screen, and finding the program a
//! bare name ("codex") means.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as system;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as system;

/// How firmly to stop a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Ask it to end (`SIGTERM`). Windows has no such request for a program
    /// without a window, so there it is the same as [`Stop::Now`].
    Ask,
    /// End it outright.
    Now,
}

/// A program and the arguments that must come before any other: a bare name
/// can turn out to be a script that another program runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// What to execute.
    pub path: PathBuf,
    /// The arguments it needs first.
    pub args: Vec<OsString>,
}

impl Program {
    /// A program that needs nothing before its arguments.
    pub fn plain(path: impl Into<PathBuf>) -> Program {
        Program { path: path.into(), args: Vec::new() }
    }

    /// A command that runs it, with no console window of its own.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.path);
        command.args(&self.args);
        hide_window(&mut command);
        command
    }
}

/// Finds the program `name` means. On macOS that is `PATH`'s business; on
/// Windows it also looks where installers leave agent CLIs without touching
/// `PATH`, and sees through npm's `.cmd` shims, which cannot take a prompt of
/// several lines. A name found nowhere comes back as it is, so running it
/// fails with the system's own "not found".
pub fn program(name: &str) -> Program {
    system::program(name)
}

/// Keeps `command` from opening a console window (Windows); nothing elsewhere.
pub fn hide_window(command: &mut Command) -> &mut Command {
    system::hide_window(command);
    command
}

/// Whether process `pid` is running.
pub fn is_alive(pid: u32) -> bool {
    system::is_alive(pid)
}

/// When process `pid` started, in the system's own words: only good for
/// comparing with another answer of this same function. `None` if there is
/// no such process.
pub fn start_time(pid: u32) -> Option<String> {
    system::start_time(pid)
}

/// Stops process `pid` and what it started: its process group on macOS, its
/// descendants on Windows. One that already ended is not an error.
pub fn stop_tree(pid: u32, how: Stop) {
    system::stop_tree(pid, how);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    fn sleeper() -> std::process::Child {
        if cfg!(windows) {
            hide_window(Command::new("ping").args(["-n", "60", "127.0.0.1"]))
                .stdout(std::process::Stdio::null())
                .spawn()
        } else {
            Command::new("sleep").arg("60").spawn()
        }
        .expect("starts")
    }

    #[test]
    fn a_process_is_alive_until_it_is_stopped_and_keeps_its_start_time() {
        let mut child = sleeper();
        let pid = child.id();
        assert!(is_alive(pid));
        let started = start_time(pid).expect("it is running");
        assert_eq!(start_time(pid).as_ref(), Some(&started));

        stop_tree(pid, Stop::Now);
        child.wait().expect("waits");
        assert!(!is_alive(pid));
        assert_ne!(start_time(pid), Some(started));
    }

    #[test]
    fn a_pid_nobody_has_is_not_alive_and_stopping_it_does_nothing() {
        assert!(!is_alive(3_999_999));
        assert_eq!(start_time(3_999_999), None);
        stop_tree(3_999_999, Stop::Ask);
    }

    #[test]
    fn a_name_found_nowhere_comes_back_as_it_is() {
        assert_eq!(program("esto-no-existe-12345"), Program::plain("esto-no-existe-12345"));
    }
}
