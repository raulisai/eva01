//! What an app needs from the desktop it runs on: opening things as a double
//! click would, and not running twice.

use crate::error::MacosError;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MessageBoxW, PostMessageW, IDNO, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST,
    MB_YESNO, WM_COMMAND,
};

/// Opens a file, a folder or a page of Windows Settings (`ms-settings:…`).
/// For places EVA names itself: a link from anywhere else goes through
/// [`crate::open_url`], which refuses the ones that run things.
///
/// # Errors
/// [`MacosError::LaunchFailed`] if Windows could not open it.
pub fn open(target: &str) -> Result<(), MacosError> {
    crate::workspace::open_registered(target)
}

/// Asks a yes/no question in a window of its own, for a program with no
/// island to ask on. "No" is the button chosen by default and the answer when
/// `patience` runs out. Blocks until then.
pub fn ask(title: &str, detail: &str, patience: Duration) -> bool {
    // A title nobody else has, to find this very window when time is up.
    let caption = HSTRING::from(format!("EVA01 · permiso {}", std::process::id()));
    let (answered, waiting) = std::sync::mpsc::channel::<()>();
    let late = {
        let caption = caption.clone();
        std::thread::spawn(move || {
            if waiting.recv_timeout(patience) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                return;
            }
            // SAFETY: a lookup and a posted message; a window that is already
            // gone makes them fail. "No" is what the message presses.
            unsafe {
                if let Ok(window) = FindWindowW(w!("#32770"), &caption) {
                    let _ = PostMessageW(Some(window), WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0));
                }
            }
        })
    };
    let text = HSTRING::from(format!("{title}\n\n{detail}").replace('\0', " "));
    let style = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    // SAFETY: live strings and no owner window.
    let answer = unsafe { MessageBoxW(None, &text, &caption, style) };
    drop(answered);
    let _ = late.join();
    answer == IDYES
}

/// Claims `name` for as long as this process lives, waiting up to `patience`
/// for another holder to let go. `false` if somebody else kept it.
pub fn claim_single_instance(name: &str, patience: Duration) -> bool {
    let deadline = Instant::now() + patience;
    loop {
        // SAFETY: the name is a live string; the last error is read right
        // after the call. The handle is closed here or kept until exit.
        unsafe {
            let Ok(mutex) = CreateMutexW(None, true, &HSTRING::from(format!("Local\\{name}"))) else { return true };
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true;
            }
            let _ = CloseHandle(mutex);
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "opens a window for a second"]
    fn a_question_nobody_answers_is_a_no() {
        let started = Instant::now();
        assert!(!ask("Prueba de EVA01", "Se cierra sola", Duration::from_secs(1)));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_name_is_claimed_once() {
        let name = format!("EVA01.test.{}", std::process::id());
        assert!(claim_single_instance(&name, Duration::ZERO));
        assert!(!claim_single_instance(&name, Duration::ZERO));
    }
}
