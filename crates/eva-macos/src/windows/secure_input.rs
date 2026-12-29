//! Whether a paste can reach the window in front.
//!
//! - [`is_secure_input_enabled`]: a password field has the focus, or the
//!   window belongs to a program running as administrator, which silently
//!   ignores every keystroke a normal program sends it. `eva-worker` checks
//!   it first and says so instead of pasting into nothing.
//! - [`is_accessibility_trusted`]: always. Windows asks for no permission to
//!   read windows or press keys.

use crate::windows::uia;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Whether keystrokes sent now would be refused or go into a password field.
pub fn is_secure_input_enabled() -> bool {
    uia::password_focused() || crate::workspace::foreground_pid().is_some_and(out_of_reach)
}

/// Always `true`: there is no such permission on Windows.
pub fn is_accessibility_trusted() -> bool {
    true
}

/// Whether `process` runs as administrator; an error when it cannot be told.
fn elevated(process: HANDLE) -> windows::core::Result<bool> {
    // SAFETY: a live process handle, a live struct of the size given, and the
    // token closed once.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0;
        let read = GetTokenInformation(
            token,
            TokenElevation,
            Some(std::ptr::from_mut(&mut elevation).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        read.map(|()| elevation.TokenIsElevated != 0)
    }
}

/// Whether the program `pid` runs with more rights than EVA.
fn out_of_reach(pid: u32) -> bool {
    // SAFETY: the pseudo-handle of this process, and a handle closed once.
    unsafe {
        if elevated(GetCurrentProcess()).unwrap_or(false) {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let result = elevated(process);
        let _ = CloseHandle(process);
        // Not being allowed to look at its rights is itself the answer.
        result.unwrap_or_else(|e| e.code() == ERROR_ACCESS_DENIED.to_hresult())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn this_very_process_is_within_its_own_reach() {
        assert!(!out_of_reach(std::process::id()));
        let _ = is_secure_input_enabled(); // whatever has the focus: it must only not fail
    }
}
