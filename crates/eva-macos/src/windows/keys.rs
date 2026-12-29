//! Pressing a key or a shortcut on the user's behalf ("/", "cmd+l", "return"),
//! as a person would: what focuses the search box of the page in front so a
//! search can be typed *there*.
//!
//! Shortcuts are written the same way on both systems, so the sites EVA knows
//! and the user's own commands work on either: `cmd` is the key that plays
//! its part here, Ctrl. A lone printable character (`/`) is sent as that
//! *character*, not as a key position, so it is the same on a Spanish
//! keyboard, where "/" is not where an American one has it.

use crate::error::MacosError;
use crate::windows::input;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU,
    VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};

/// The keys with a name of their own.
const NAMED: &[(&str, VIRTUAL_KEY)] = &[
    ("return", VK_RETURN),
    ("enter", VK_RETURN),
    ("tab", VK_TAB),
    ("space", VK_SPACE),
    ("escape", VK_ESCAPE),
    ("esc", VK_ESCAPE),
    ("backspace", VK_BACK),
    ("delete", VK_DELETE),
    ("home", VK_HOME),
    ("end", VK_END),
    ("pageup", VK_PRIOR),
    ("pagedown", VK_NEXT),
    ("up", VK_UP),
    ("down", VK_DOWN),
    ("left", VK_LEFT),
    ("right", VK_RIGHT),
];

/// One shortcut, understood.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Combo {
    /// A printable character on its own, sent as that character.
    Character(char),
    /// A key with modifiers held.
    Key { key: VIRTUAL_KEY, modifiers: Vec<VIRTUAL_KEY> },
}

fn key_named(name: &str) -> Option<VIRTUAL_KEY> {
    if let Some((_, key)) = NAMED.iter().find(|(known, _)| *known == name) {
        return Some(*key);
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        // Letters and digits: their virtual key is their ASCII code.
        (Some(only), None) if only.is_ascii_alphanumeric() => Some(VIRTUAL_KEY(only.to_ascii_uppercase() as u16)),
        (Some('f'), Some(_)) => {
            let number: u16 = name[1..].parse().ok()?;
            (1..=12).contains(&number).then(|| VIRTUAL_KEY(VK_F1.0 + number - 1))
        }
        _ => None,
    }
}

/// `text` as a [`Combo`]: "cmd+l", "shift+tab", "return", "/".
fn parse(text: &str) -> Result<Combo, MacosError> {
    let lowered = text.trim().to_lowercase();
    let mut chars = lowered.chars();
    if let (Some(only), None) = (chars.next(), chars.next()) {
        if !only.is_alphanumeric() && !only.is_whitespace() {
            return Ok(Combo::Character(only));
        }
    }
    let parts: Vec<&str> = lowered.split('+').map(str::trim).collect();
    let (key, held) = parts.split_last().ok_or(MacosError::SynthesizeKeystrokeFailed)?;
    let key = key_named(key).ok_or(MacosError::SynthesizeKeystrokeFailed)?;
    let mut modifiers = Vec::new();
    for modifier in held {
        let modifier = match *modifier {
            "cmd" | "command" | "⌘" | "ctrl" | "control" | "⌃" => VK_CONTROL,
            "shift" | "⇧" | "mayús" => VK_SHIFT,
            "alt" | "option" | "opt" | "⌥" => VK_MENU,
            "win" | "super" => VK_LWIN,
            _ => return Err(MacosError::SynthesizeKeystrokeFailed),
        };
        if !modifiers.contains(&modifier) {
            modifiers.push(modifier);
        }
    }
    Ok(Combo::Key { key, modifiers })
}

/// Presses `combo` — down, then up — to whatever app has the keyboard.
///
/// # Errors
/// [`MacosError::SynthesizeKeystrokeFailed`] if the shortcut is not one
/// this understands or Windows refuses the event.
pub fn press_combo(combo: &str) -> Result<(), MacosError> {
    match parse(combo)? {
        Combo::Character(character) => input::type_character(character),
        Combo::Key { key, modifiers } => input::press(&modifiers, key),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn a_lone_symbol_is_a_character_and_not_a_key_position() {
        assert_eq!(parse("/").unwrap(), Combo::Character('/'));
        assert_eq!(parse(" / ").unwrap(), Combo::Character('/'));
    }

    #[test]
    fn the_shortcuts_written_for_a_mac_are_the_ones_of_windows() {
        assert_eq!(parse("cmd+l").unwrap(), Combo::Key { key: VIRTUAL_KEY(0x4C), modifiers: vec![VK_CONTROL] });
        assert_eq!(parse("ctrl+cmd+a").unwrap(), Combo::Key { key: VIRTUAL_KEY(0x41), modifiers: vec![VK_CONTROL] });
        assert_eq!(parse("Shift + Tab").unwrap(), Combo::Key { key: VK_TAB, modifiers: vec![VK_SHIFT] });
        assert_eq!(parse("return").unwrap(), Combo::Key { key: VK_RETURN, modifiers: vec![] });
        assert_eq!(parse("alt+f4").unwrap(), Combo::Key { key: VIRTUAL_KEY(0x73), modifiers: vec![VK_MENU] });
    }

    #[test]
    fn what_it_does_not_understand_is_an_error_not_a_guess() {
        for bad in ["", "cmd+", "hyper+l", "cmd+ñ", "f13", "cmd++"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
