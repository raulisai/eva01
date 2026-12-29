//! Turning the config's key names into something to register, and into the
//! names the overlay shows ("⌘⏎ sí · ⌘⎋ no", "Ctrl + Enter" on Windows).

use global_hotkey::hotkey::HotKey;
use std::str::FromStr;

/// The dictation key: the `fn` / 🌐 key held down, or a key combination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationKey {
    /// Hold the `fn` / 🌐 key (`eva_macos::FnKeyMonitor`).
    Fn,
    /// Hold a combination (`global-hotkey`).
    Combo(HotKey),
}

/// Parses `hotkey.dictation` from the config.
///
/// # Errors
/// A message naming the setting and what was wrong with it.
pub fn parse_dictation(spec: &str) -> Result<DictationKey, String> {
    if is_fn(spec) {
        return Ok(DictationKey::Fn);
    }
    parse_combo(spec).map(DictationKey::Combo).map_err(|e| format!("hotkey.dictation: {e}"))
}

/// Whether `spec` names the key held on its own (`fn`, or the right Ctrl).
pub fn is_fn(spec: &str) -> bool {
    eva_config::is_hold_key(spec)
}

/// Parses a key combination such as `cmd+shift+space` or `cmd+return`.
/// `global-hotkey` spells Return as `enter`; people write both. On Windows
/// `cmd` is Ctrl, which is where its shortcuts live; `win` is the Windows key.
///
/// # Errors
/// A message saying which key was not understood.
pub fn parse_combo(spec: &str) -> Result<HotKey, String> {
    let normalized: Vec<String> = spec
        .split('+')
        .map(|part| match part.trim().to_lowercase().as_str() {
            "return" => "enter".to_string(),
            "win" => "super".to_string(),
            "cmd" | "command" if cfg!(windows) => "ctrl".to_string(),
            other => other.to_string(),
        })
        .collect();
    HotKey::from_str(&normalized.join("+")).map_err(|e| format!("no entiendo la combinación «{spec}» ({e})"))
}

/// How `spec` is shown to the user of this system.
pub fn label(spec: &str) -> String {
    if cfg!(windows) {
        words(spec)
    } else {
        symbols(spec)
    }
}

/// The names on a Windows keyboard: `ctrl+return` → `Ctrl + Enter`.
fn words(spec: &str) -> String {
    if is_fn(spec) {
        return "Ctrl derecho".to_string();
    }
    let named: Vec<String> = spec
        .split('+')
        .map(|part| match part.trim().to_lowercase().as_str() {
            "cmd" | "command" | "ctrl" | "control" => "Ctrl".to_string(),
            "super" | "meta" | "win" => "Windows".to_string(),
            "shift" => "Mayús".to_string(),
            "alt" | "option" | "opt" => "Alt".to_string(),
            "return" | "enter" => "Enter".to_string(),
            "escape" | "esc" => "Esc".to_string(),
            "space" => "Espacio".to_string(),
            "tab" => "Tab".to_string(),
            other => capitalized(other),
        })
        .collect();
    named.join(" + ")
}

fn capitalized(key: &str) -> String {
    let mut chars = key.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str())
}

/// The symbols of a Mac: `cmd+shift+space` → `⌘⇧Space`, `cmd+return` →
/// `⌘⏎`. What is not a modifier or a special key is shown as typed.
fn symbols(spec: &str) -> String {
    if is_fn(spec) {
        return "fn".to_string();
    }
    spec.split('+')
        .map(|part| match part.trim().to_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" => "⌘".to_string(),
            "shift" => "⇧".to_string(),
            "alt" | "option" | "opt" => "⌥".to_string(),
            "ctrl" | "control" => "⌃".to_string(),
            "return" | "enter" => "⏎".to_string(),
            "escape" | "esc" => "⎋".to_string(),
            "space" => "Space".to_string(),
            "tab" => "⇥".to_string(),
            other => capitalized(other),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn fn_and_globe_are_the_function_key() {
        for spec in ["fn", "FN", " globe ", "🌐"] {
            assert_eq!(parse_dictation(spec), Ok(DictationKey::Fn), "{spec}");
        }
    }

    #[test]
    fn combinations_parse_in_the_ways_people_write_them() {
        for spec in
            ["cmd+shift+space", "Cmd+Shift+Space", "super+shift+space", "alt+space", "option+space", "ctrl+alt+d"]
        {
            assert!(matches!(parse_dictation(spec), Ok(DictationKey::Combo(_))), "{spec}");
        }
    }

    #[test]
    fn return_is_accepted_even_though_the_library_calls_it_enter() {
        assert!(parse_combo("cmd+return").is_ok());
        assert_eq!(parse_combo("cmd+return").unwrap(), parse_combo("cmd+enter").unwrap());
    }

    #[test]
    fn nonsense_is_an_error_that_names_the_setting() {
        let error = parse_dictation("cmd+bananas").expect_err("must not parse");
        assert!(error.starts_with("hotkey.dictation:"), "{error}");
        assert!(error.contains("cmd+bananas"));
    }

    #[test]
    fn labels_use_the_symbols_macos_users_know() {
        assert_eq!(symbols("cmd+shift+space"), "⌘⇧Space");
        assert_eq!(symbols("cmd+return"), "⌘⏎");
        assert_eq!(symbols("cmd+escape"), "⌘⎋");
        assert_eq!(symbols("ctrl+alt+d"), "⌃⌥D");
        assert_eq!(symbols("fn"), "fn");
    }

    #[test]
    fn labels_on_windows_use_the_names_on_its_keys() {
        assert_eq!(words("alt+space"), "Alt + Espacio");
        assert_eq!(words("ctrl+return"), "Ctrl + Enter");
        assert_eq!(words("escape"), "Esc");
        assert_eq!(words("ctrl+alt+shift+m"), "Ctrl + Alt + Mayús + M");
        assert_eq!(words("rctrl"), "Ctrl derecho");
        assert_eq!(words("fn"), "Ctrl derecho");
    }

    #[cfg(windows)]
    #[test]
    fn a_shortcut_written_for_a_mac_is_the_ctrl_one_here() {
        assert_eq!(parse_combo("cmd+return"), parse_combo("ctrl+return"));
        assert_ne!(parse_combo("win+return"), parse_combo("ctrl+return"));
    }
}
