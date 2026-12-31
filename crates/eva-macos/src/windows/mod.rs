//! The Windows side of this crate: Win32, UI Automation and WinRT behind the
//! same functions macOS has. `keys`, `notification`, `secure_input` and
//! `workspace` live here too, but are modules of the crate itself (`lib.rs`
//! picks the file by system).

pub mod app;
pub(crate) mod clipboard;
pub(crate) mod hold_key;
pub(crate) mod input;
pub(crate) mod media;
pub(crate) mod neural;
pub mod protected;
pub mod speech;
pub(crate) mod uia;

/// Readies COM / WinRT on this thread. A thread the app already set up in its
/// own way (the one with the windows) keeps it: every call here works from
/// either kind.
pub(crate) fn com() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    thread_local! {
        // SAFETY: once per thread, before any COM use on it; never undone,
        // because what this crate keeps per thread lives as long as it does.
        static READY: () = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        };
    }
    READY.with(|()| {});
}
