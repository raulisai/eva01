//! Stopping. One flag, raised by whatever comes first — Esc, a hand on the
//! mouse or keyboard, the voice, the parent process going away — and looked
//! at before every single action. Once raised it stays raised.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

/// Marks the input EVA makes, so it is not mistaken for the person's. The
/// same value `eva-macos` puts on its keystrokes.
pub const OWN_INPUT: usize = 0x4556_4131;

/// Why everything stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Esc.
    Escape,
    /// The person used the mouse or the keyboard.
    TookOver,
    /// Asked from outside: the voice, the tray, or EVA closing.
    Asked,
}

impl Reason {
    /// In words for the person.
    pub fn message(self) -> &'static str {
        match self {
            Reason::Escape => "Me detuve: pulsaste Esc.",
            Reason::TookOver => "Me detuve: tomaste el control del mouse o del teclado.",
            Reason::Asked => "Me detuve, como pediste.",
        }
    }
}

/// The shared flag. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct Stop {
    raised: Arc<AtomicU8>,
    asking: Arc<AtomicU8>,
}

impl Stop {
    /// Stops everything. The first reason is the one that is told.
    pub fn raise(&self, reason: Reason) {
        let code = match reason {
            Reason::Escape => 1,
            Reason::TookOver => 2,
            Reason::Asked => 3,
        };
        let _ = self.raised.compare_exchange(0, code, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Why it stopped, if it did.
    pub fn reason(&self) -> Option<Reason> {
        match self.raised.load(Ordering::SeqCst) {
            1 => Some(Reason::Escape),
            2 => Some(Reason::TookOver),
            3 => Some(Reason::Asked),
            _ => None,
        }
    }

    /// While a question is on screen the mouse and keyboard answer it, so
    /// using them is not taking over.
    pub fn while_asking<T>(&self, ask: impl FnOnce() -> T) -> T {
        self.asking.fetch_add(1, Ordering::SeqCst);
        let answer = ask();
        self.asking.fetch_sub(1, Ordering::SeqCst);
        answer
    }

    /// The person moved the mouse or pressed something.
    pub fn touched(&self) {
        if self.asking.load(Ordering::SeqCst) == 0 {
            self.raise(Reason::TookOver);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn the_first_reason_stays() {
        let stop = Stop::default();
        assert_eq!(stop.reason(), None);
        stop.clone().raise(Reason::Escape);
        stop.touched();
        assert_eq!(stop.reason(), Some(Reason::Escape));
    }

    #[test]
    fn answering_a_question_is_not_taking_over() {
        let stop = Stop::default();
        stop.while_asking(|| stop.touched());
        assert_eq!(stop.reason(), None);
        stop.touched();
        assert_eq!(stop.reason(), Some(Reason::TookOver));
    }
}
