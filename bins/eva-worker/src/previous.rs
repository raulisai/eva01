//! What the first Windows version kept in files of its own — the history of
//! dictations and the personal dictionary — brought into the database once.
//! The files stay where they were.

use chrono::{DateTime, Utc};
use eva_store::Store;
use std::path::Path;

/// The setting that says it was already done.
const DONE: &str = "previous_windows_imported";

/// Brings the earlier version's data in, the first time only.
pub fn import(store: &Store, support: &Path, keep_history: bool) {
    if !matches!(store.get_setting::<bool>(DONE), Ok(None)) {
        return;
    }
    let words = std::fs::read_to_string(support.join("dictionary.txt")).unwrap_or_default();
    for word in words.lines().map(|w| w.trim().trim_start_matches('\u{feff}')).filter(|w| !w.is_empty()) {
        if let Err(e) = store.add_custom_word(word) {
            tracing::warn!("no se pudo traer una palabra del diccionario anterior: {e}");
        }
    }
    let sealed = std::fs::read(support.join("dictations.dat")).unwrap_or_default();
    if keep_history && !sealed.is_empty() {
        let entries = eva_macos::protected::open(&sealed).map(|json| entries(&json)).unwrap_or_default();
        for entry in &entries {
            if let Err(e) = store.import_transcript(entry.when, &entry.raw, &entry.text, entry.flagged) {
                tracing::warn!("no se pudo traer un dictado anterior: {e}");
            }
        }
        tracing::info!(count = entries.len(), "dictados de la versión anterior traídos al historial");
    }
    if let Err(e) = store.set_setting(DONE, &true) {
        tracing::warn!("no se pudo anotar que el historial anterior ya se trajo: {e}");
    }
}

#[derive(Debug, PartialEq)]
struct Entry {
    when: DateTime<Utc>,
    raw: String,
    text: String,
    flagged: bool,
}

/// The dictations in the old file: a JSON list whose dates are .NET's
/// `/Date(milliseconds)/`.
fn entries(json: &[u8]) -> Vec<Entry> {
    let list: Vec<serde_json::Value> = serde_json::from_slice(json).unwrap_or_default();
    list.iter()
        .filter_map(|item| {
            let millis = item["When"].as_str()?.strip_prefix("/Date(")?.split([')', '+']).next()?.parse().ok()?;
            let text = item["Text"].as_str()?.to_string();
            Some(Entry {
                when: DateTime::from_timestamp_millis(millis)?,
                raw: item["Raw"].as_str().map_or_else(|| text.clone(), str::to_string),
                text,
                flagged: item["Flag"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn the_old_list_is_read_with_its_dates_and_flags() {
        let json = br#"[{"Text":"Hola.","Raw":"hola","When":"\/Date(1767000000000)\/","Flag":true,"Duration":900},{"Text":"x"}]"#;
        let read = entries(json);
        assert_eq!(read.len(), 1, "one without a date is left out");
        assert_eq!((read[0].raw.as_str(), read[0].text.as_str(), read[0].flagged), ("hola", "Hola.", true));
        assert_eq!(read[0].when.timestamp(), 1_767_000_000);
        assert!(entries(b"basura").is_empty());
    }

    #[test]
    fn the_dictionary_comes_in_once_and_words_removed_later_stay_removed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("dictionary.txt"), "\u{feff}Supabase\r\n\r\n Ghostty \r\n").unwrap();
        let store = Store::open_in_memory().unwrap();
        import(&store, dir.path(), true);
        assert_eq!(store.list_custom_words().unwrap().len(), 2);
        store.remove_custom_word("Ghostty").unwrap();
        import(&store, dir.path(), true);
        assert_eq!(store.list_custom_words().unwrap(), ["Supabase"]);
    }
}
