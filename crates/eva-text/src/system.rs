//! What the local model's instructions need to know about where they run.

use std::borrow::Cow;

/// Whether `base_url` is a server of this very machine (`http://127.0.0.1…`),
/// the only kind the local model may live in.
pub fn is_local_url(base_url: &str) -> bool {
    let Some(rest) = base_url.strip_prefix("http://") else { return false };
    let host = rest.split(['/', ':']).next().unwrap_or("");
    matches!(host, "127.0.0.1" | "localhost")
}

/// `instructions`, written for a Mac, for the system this was built for.
pub(crate) fn for_this_system(instructions: &str) -> Cow<'_, str> {
    if !cfg!(windows) {
        return Cow::Borrowed(instructions);
    }
    Cow::Owned(
        instructions
            .replace("una Mac", "una PC con Windows")
            .replace("para Mac", "para Windows")
            .replace("su Mac", "su PC")
            .replace(
                "abre Notas» → {\"pasos\": [\"pausar:\", \"Notes\"]}",
                "abre Excel» → {\"pasos\": [\"pausar:\", \"Excel\"]}",
            )
            .replace("o nombre de una playlist de Música>", ">"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_machine_is_local() {
        for url in ["http://127.0.0.1:11434/v1", "http://localhost/v1"] {
            assert!(is_local_url(url), "{url}");
        }
        for url in ["http://127.0.0.1.evil.com/v1", "https://api.openai.com/v1", "localhost", ""] {
            assert!(!is_local_url(url), "{url}");
        }
    }
}
