//! Keystrokes, through `SendInput`.
//!
//! A dictation ends when its shortcut is let go, one key at a time: the text
//! can be ready while Alt is still going up, and Ctrl+V with Alt down is
//! another shortcut altogether. So before typing anything this waits for the
//! modifiers to be up, and lifts whichever is still held.

use crate::error::MacosError;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_DELETE, VK_DOWN, VK_END, VK_HOME, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_UP,
};

/// Marks the keys EVA presses, so its own keyboard hook ignores them.
pub(crate) const OWN_KEYS: usize = 0x4556_4131;

/// How long to wait for the user's fingers to leave the modifiers.
const MODIFIERS_UP: Duration = Duration::from_millis(400);

/// A key no layout or program uses: pressed while Alt or Win is down, it
/// keeps their release from opening the menu bar or the Start menu.
const UNASSIGNED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

fn event(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OWN_KEYS } },
    }
}

fn key(key: VIRTUAL_KEY, down: bool) -> INPUT {
    const EXTENDED: [VIRTUAL_KEY; 13] = [
        VK_RCONTROL,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
        VK_UP,
        VK_DOWN,
        VK_LEFT,
        VK_RIGHT,
        VK_HOME,
        VK_END,
        VK_PRIOR,
        VK_NEXT,
        VK_DELETE,
    ];
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if EXTENDED.contains(&key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    event(key, 0, flags)
}

fn send(events: &[INPUT]) -> Result<(), MacosError> {
    // SAFETY: a live slice of fully initialised events and their real size.
    let sent = unsafe { SendInput(events, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == events.len() {
        Ok(())
    } else {
        Err(MacosError::SynthesizeKeystrokeFailed)
    }
}

fn held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a plain query of the keyboard's state.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Waits for the modifiers to be up and lifts the ones that are not.
fn clear_modifiers() -> Result<(), MacosError> {
    const MODIFIERS: [VIRTUAL_KEY; 8] =
        [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
    let started = Instant::now();
    loop {
        let down: Vec<VIRTUAL_KEY> = MODIFIERS.into_iter().filter(|m| held(*m)).collect();
        if down.is_empty() {
            return Ok(());
        }
        if started.elapsed() >= MODIFIERS_UP {
            let mut events = vec![key(UNASSIGNED, true), key(UNASSIGNED, false)];
            events.extend(down.into_iter().map(|m| key(m, false)));
            return send(&events);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Presses `main` with `modifiers` held, then lets everything go.
pub(crate) fn press(modifiers: &[VIRTUAL_KEY], main: VIRTUAL_KEY) -> Result<(), MacosError> {
    clear_modifiers()?;
    let mut events: Vec<INPUT> = modifiers.iter().map(|m| key(*m, true)).collect();
    events.extend([key(main, true), key(main, false)]);
    events.extend(modifiers.iter().rev().map(|m| key(*m, false)));
    send(&events)
}

/// Types one character as itself, whatever the keyboard layout.
pub(crate) fn type_character(character: char) -> Result<(), MacosError> {
    clear_modifiers()?;
    let mut buffer = [0u16; 2];
    let events: Vec<INPUT> = character
        .encode_utf16(&mut buffer)
        .iter()
        .flat_map(|unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(|flags| event(VIRTUAL_KEY(0), *unit, flags))
        })
        .collect();
    send(&events)
}
