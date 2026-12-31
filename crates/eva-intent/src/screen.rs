//! Asking EVA to look at the screen or to use it: "¿qué hay en la pantalla?",
//! "muéstrame dónde cambio el tema", "ensaya…", "usa la pantalla y…". Only
//! these openings reach it: everything else means what it always did.

use crate::intent::{normalize_phrase, Intent};
use serde::{Deserialize, Serialize};

/// What is asked of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenUse {
    /// Say what is there, or answer about it.
    Look,
    /// Mark where to press; the person does it.
    Guide,
    /// Say what the first step would be, without doing it.
    Rehearse,
    /// Do it, in sight, one step at a time.
    Act,
}

/// Openings, as `normalize_phrase` writes them. The longest that fits wins.
const OPENINGS: &[(ScreenUse, &[&str])] = &[
    (
        ScreenUse::Guide,
        &["guiame para", "guiame", "muestrame donde", "muestrame como", "ensename donde", "ensename como"],
    ),
    (ScreenUse::Rehearse, &["ensaya como", "ensaya"]),
    (
        ScreenUse::Act,
        &[
            "usa la pantalla y",
            "usa la pantalla para",
            "controla la pantalla y",
            "controla la pantalla para",
            "toma el control y",
            "toma el control para",
            "en esta ventana",
            "en la pantalla",
        ],
    ),
];

/// Whole requests that are about seeing.
const LOOKS: &[&str] = &[
    "mira la pantalla",
    "mira mi pantalla",
    "mira esta ventana",
    "lee la pantalla",
    "lee mi pantalla",
    "describe la pantalla",
    "describeme la pantalla",
];

/// Where a question says it is about the screen.
const PLACES: &[&str] = &["en la pantalla", "en mi pantalla", "en pantalla", "en esta ventana", "esta pantalla"];

/// The words of `text` after its first `count`, with their accents and case.
fn after(text: &str, count: usize) -> String {
    let rest: Vec<&str> =
        text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).skip(count).collect();
    rest.join(" ")
}

/// `text` as a request about the screen, if it is one.
pub(crate) fn parse(text: &str) -> Option<Intent> {
    let phrase = normalize_phrase(text);
    let intent = |how, request: String| Some(Intent::Screen { how, request });
    if LOOKS.iter().any(|l| phrase == *l || phrase.starts_with(&format!("{l} "))) {
        return intent(ScreenUse::Look, text.trim().to_string());
    }
    // A question that names the screen is about it, however it starts.
    if PLACES.iter().any(|p| phrase.contains(p)) && crate::talk::looks_like_question(text) {
        return intent(ScreenUse::Look, text.trim().to_string());
    }
    let (how, opening) = OPENINGS
        .iter()
        .flat_map(|(how, openings)| openings.iter().map(move |o| (*how, *o)))
        .filter(|(_, o)| phrase.starts_with(&format!("{o} ")))
        .max_by_key(|(_, o)| o.len())?;
    let request = after(text, opening.split(' ').count());
    (!request.is_empty()).then_some(Intent::Screen { how, request })
}

/// Whether `text`, heard while EVA is using the screen, tells her to stop.
/// Generous on purpose: stopping for nothing costs a repeat, and not stopping
/// can cost much more. Only short phrases, so talk in the room is not one.
pub fn says_stop(text: &str) -> bool {
    const STOPS: &[&str] =
        &["para", "parate", "alto", "detente", "detenla", "cancela", "basta", "stop", "espera", "no"];
    let phrase = normalize_phrase(text);
    let words: Vec<&str> = phrase.split(' ').filter(|w| !w.is_empty()).collect();
    words.len() <= 4 && words.iter().any(|w| STOPS.contains(w))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(ScreenUse, String)> {
        match parse(text)? {
            Intent::Screen { how, request } => Some((how, request)),
            _ => None,
        }
    }

    #[test]
    fn looking_guiding_rehearsing_and_acting_are_told_apart() {
        assert_eq!(read("¿Qué hay en la pantalla?").unwrap().0, ScreenUse::Look);
        assert_eq!(read("mira la pantalla y dime el total").unwrap().0, ScreenUse::Look);
        assert_eq!(read("Muéstrame dónde cambio el tema").unwrap(), (ScreenUse::Guide, "cambio el tema".into()));
        assert_eq!(read("Ensaya, sumar 7 más 5").unwrap(), (ScreenUse::Rehearse, "sumar 7 más 5".into()));
        assert_eq!(
            read("usa la pantalla y escribe Buenos días en la nota").unwrap(),
            (ScreenUse::Act, "escribe Buenos días en la nota".into())
        );
        assert_eq!(read("en esta ventana pulsa Siguiente").unwrap(), (ScreenUse::Act, "pulsa Siguiente".into()));
    }

    #[test]
    fn everything_else_means_what_it_always_did() {
        for text in [
            "abre Spotify",
            "haz clic en Suscribirse",
            "busca pantallas baratas",
            "¿qué es un worktree?",
            "arregla el test de login",
            "usa Claude y arregla el login",
            "pausa la música",
            "guíame",
            "ensaya",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_short_stop_is_a_stop_and_a_long_sentence_is_not() {
        for text in ["Para.", "¡Alto!", "Eva, detente", "no no", "Cancela eso"] {
            assert!(says_stop(text), "{text}");
        }
        for text in ["", "gracias", "este regalo es para mi hermana de Puebla", "sigue"] {
            assert!(!says_stop(text), "{text}");
        }
    }
}
