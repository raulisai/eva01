//! Holding one key alone to dictate. A PC keyboard keeps its `fn` key to
//! itself — Windows never hears of it — so the key that plays its part here
//! is the right Ctrl: every keyboard with one leaves it free, and AltGr (which
//! presses the *left* Ctrl) is not confused with it.
//!
//! A low-level keyboard hook reports it, on a thread of its own because
//! Windows calls the hook through that thread's message loop and drops hooks
//! that answer late. As with `fn`, another key pressed while it is down means
//! it was part of a shortcut ([`FnKeyEvent::Combined`]).

use super::input::OWN_KEYS;
use crate::fnkey::{FnKeyEvent, FnTracker};
use std::cell::RefCell;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

type Listener = Box<dyn Fn(FnKeyEvent)>;

thread_local! {
    static WATCHER: RefCell<Option<(FnTracker, Listener)>> = const { RefCell::new(None) };
}

/// A running monitor. It stops when this is dropped.
pub struct FnKeyMonitor {
    thread: u32,
}

impl FnKeyMonitor {
    /// Starts watching. `on_event` runs on the monitor's own thread and must
    /// be quick — send the event down a channel. `None` if Windows refused.
    pub fn start(on_event: impl Fn(FnKeyEvent) + Send + 'static) -> Option<FnKeyMonitor> {
        let (ready, started) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            WATCHER.with(|w| *w.borrow_mut() = Some((FnTracker::default(), Box::new(on_event))));
            // SAFETY: `hook` is a valid callback for as long as the program
            // runs, and the message loop below keeps this thread able to
            // answer it until the hook is removed.
            unsafe {
                let Ok(handle) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else {
                    let _ = ready.send(None);
                    return;
                };
                let _ = ready.send(Some(GetCurrentThreadId()));
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(handle);
            }
        });
        started.recv().ok().flatten().map(|thread| FnKeyMonitor { thread })
    }
}

impl Drop for FnKeyMonitor {
    fn drop(&mut self) {
        // SAFETY: a plain message to the monitor's own thread.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn hook(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for a keyboard hook with a code ≥ 0 Windows passes a live KBDLLHOOKSTRUCT.
        let key = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        if key.dwExtraInfo != OWN_KEYS {
            let down = matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            WATCHER.with(|watcher| {
                if let Some((tracker, listener)) = watcher.borrow().as_ref() {
                    let event = if key.vkCode == u32::from(VK_RCONTROL.0) {
                        tracker.observe(down)
                    } else if down {
                        tracker.key_pressed()
                    } else {
                        None
                    };
                    if let Some(event) = event {
                        listener(event);
                    }
                }
            });
        }
    }
    // SAFETY: passes the event on untouched, as every hook must.
    unsafe { CallNextHookEx(None, code, message, data) }
}
