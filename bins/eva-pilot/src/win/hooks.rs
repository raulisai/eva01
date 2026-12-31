//! Noticing the person. While EVA drives, a low-level hook on the mouse and
//! one on the keyboard tell her own input from everything else; anything else
//! stops her. Esc is kept from the app, so stopping does not also close a dialog.

use crate::stop::{Reason, Stop, OWN_INPUT};
use std::cell::RefCell;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_MOUSEMOVE, WM_QUIT,
    WM_SYSKEYDOWN,
};

/// How far the mouse moves before it is a hand and not a bumped table.
const NUDGE: i32 = 12;

thread_local! {
    static WATCHING: RefCell<Option<Watching>> = const { RefCell::new(None) };
}

struct Watching {
    stop: Stop,
    rest: Option<POINT>,
}

/// Watches the person's hands until dropped.
pub struct Watch {
    thread: u32,
}

impl Watch {
    /// Starts watching; `None` if Windows refuses, and then EVA must not act:
    /// there would be no way to stop her by hand.
    pub fn start(stop: Stop) -> Option<Watch> {
        let (ready, started) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Where the pointer is now: even the first movement is measured.
            let mut now = POINT::default();
            // SAFETY: a live out-parameter.
            let rest = unsafe { GetCursorPos(&mut now) }.is_ok().then_some(now);
            WATCHING.with(|w| *w.borrow_mut() = Some(Watching { stop, rest }));
            // SAFETY: both callbacks live as long as the program, and the loop
            // below keeps this thread answering them until they are removed.
            unsafe {
                let Ok(keys) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) else { return };
                let Ok(mouse) = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) else {
                    let _ = UnhookWindowsHookEx(keys);
                    return;
                };
                let _ = ready.send(GetCurrentThreadId());
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(mouse);
                let _ = UnhookWindowsHookEx(keys);
            }
        });
        started.recv().ok().map(|thread| Watch { thread })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: a plain message to the watcher's own thread.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 && matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: with a code ≥ 0 Windows passes a live KBDLLHOOKSTRUCT.
        let key = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        if key.dwExtraInfo != OWN_INPUT {
            let escape = key.vkCode == u32::from(VK_ESCAPE.0);
            let kept = WATCHING.with(|w| {
                let w = w.borrow();
                let Some(watching) = w.as_ref() else { return false };
                if escape {
                    watching.stop.raise(Reason::Escape);
                } else {
                    watching.stop.touched();
                }
                escape
            });
            if kept {
                return LRESULT(1);
            }
        }
    }
    // SAFETY: passes the event on, as every hook must.
    unsafe { CallNextHookEx(None, code, message, data) }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: with a code ≥ 0 Windows passes a live MSLLHOOKSTRUCT.
        let event = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        WATCHING.with(|w| {
            let mut w = w.borrow_mut();
            let Some(watching) = w.as_mut() else { return };
            if event.dwExtraInfo == OWN_INPUT {
                watching.rest = Some(event.pt);
                return;
            }
            let rest = *watching.rest.get_or_insert(event.pt);
            let moved = (event.pt.x - rest.x).abs() > NUDGE || (event.pt.y - rest.y).abs() > NUDGE;
            if message.0 as u32 != WM_MOUSEMOVE || moved {
                watching.stop.touched();
            }
        });
    }
    // SAFETY: as above.
    unsafe { CallNextHookEx(None, code, message, data) }
}
