#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![deny(missing_docs)]

//! EVA looking at the screen and using it, entirely on this machine.
//!
//! Three parts, each behind a trait so the loop that joins them is tested
//! without a desktop or a model: [`pilot::Eyes`] reads the window in front
//! (its controls through UI Automation, its text through the OCR that comes
//! with Windows), [`brain::Brain`] is a model on this computer that picks the
//! next step, and [`pilot::Hands`] moves the mouse and types.
//!
//! What the model proposes is never trusted: [`safety`] rules on every step,
//! outside the model, and [`stop`] ends everything the moment the person
//! touches the mouse or the keyboard.

pub mod brain;
pub mod model;
pub mod pilot;
pub mod safety;
pub mod scene;
pub mod stop;
#[cfg(windows)]
pub mod win;
