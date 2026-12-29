//! What the overlay shows, apart from how each system draws it: macOS with a
//! panel of its own ([`crate::overlay`]), Windows through the app's window
//! process.

/// The "sent" arrow: it shows for `ms` (the wait before the paste) plus this
/// tail, rising and fading; a short hold first, so it reads before it moves.
pub const SEND_TAIL_SECS: f64 = 0.20;

/// How the panel looks: a tint that says at a glance whether things are
/// fine, done, broken, or waiting for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Working on something: neutral dark.
    Neutral,
    /// It worked: green.
    Ok,
    /// It did not: red.
    Error,
    /// A question for the user: blue.
    Ask,
    /// A command (open, search, an agent…): violet, so it never looks like plain dictation.
    Command,
}

impl Tone {
    /// The tint laid over the frosted glass, as (red, green, blue, alpha).
    /// Light on purpose: the blur underneath does most of the work, and the
    /// island should look like glass, not like a dark slab.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))] // Windows draws its own glass
    pub(crate) fn background(self) -> (f64, f64, f64, f64) {
        match self {
            Tone::Neutral => (0.05, 0.05, 0.07, 0.30),
            Tone::Ok => (0.05, 0.40, 0.20, 0.55),
            Tone::Error => (0.55, 0.10, 0.10, 0.60),
            Tone::Ask => (0.10, 0.25, 0.60, 0.55),
            Tone::Command => (0.28, 0.20, 0.62, 0.50),
        }
    }

    /// The colour of the animation and icon: white, or a soft violet for a command.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn accent(self) -> (f64, f64, f64) {
        match self {
            Tone::Command => (0.78, 0.74, 1.0),
            _ => (1.0, 1.0, 1.0),
        }
    }
}

/// What EVA is doing while it works: drawn as a small animation next to the
/// text (or on its own), so the state reads without reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Nothing animated: a plain message (done, error, a question).
    None,
    /// Recording: the moving voice bars (with the name "Eva" beside them once
    /// the wake word is heard, alone while it is only dictation).
    Listening,
    /// Working on the words: three dots that rise in turn.
    Thinking,
    /// Running an action: a ring of dots turning (or the action's icon, if it has one).
    Executing,
    /// The arrow that sends the words off: it shows for this many milliseconds
    /// (the wait before the text lands) and then, for a moment more, rises and
    /// fades away.
    Sending(u32),
}

/// The picture that says what is being done, in place of the animation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Icon {
    /// No picture.
    None,
    /// An SF Symbol by name (`"globe"`, `"magnifyingglass"`).
    Symbol(&'static str),
    /// An installed app's own icon, by the name of its bundle ("Spotify").
    App(String),
}

/// A button on the island: what it does, and the key that does it too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What it says: "Sí", "No".
    pub label: String,
    /// The shortcut, shown beside it: "⌘⏎".
    pub shortcut: String,
    /// The answer most people will give: drawn as the solid one.
    pub primary: bool,
}

/// What the overlay shows: one or more lines of text, their tone, the
/// activity animation and the icon that go with them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayContent {
    /// The text; `\n` starts a new line.
    pub text: String,
    /// The tint.
    pub tone: Tone,
    /// The animation beside the text ([`Activity::None`] for a message).
    pub activity: Activity,
    /// The picture beside the text, instead of the animation.
    pub icon: Icon,
    /// Buttons under the text, clickable and each with its shortcut (a
    /// question's yes and no). Empty for everything else.
    pub choices: Vec<Choice>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn every_tone_has_its_own_tint_and_is_translucent_but_not_clear() {
        let tones = [Tone::Neutral, Tone::Ok, Tone::Error, Tone::Ask, Tone::Command];
        let tints: Vec<_> = tones.iter().map(|t| t.background()).collect();
        for (i, a) in tints.iter().enumerate() {
            assert!((0.2..=0.7).contains(&a.3), "glass shows what is behind it, tinted enough to tell the tone: {a:?}");
            for b in &tints[i + 1..] {
                assert_ne!(a, b, "two tones look the same");
            }
        }
    }
}
