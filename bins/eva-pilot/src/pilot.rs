//! The loop: look, decide, rule, show, act — and look again.

use crate::brain::{Brain, Step};
use crate::model::ModelError;
use crate::safety::{rule, Ruling};
use crate::scene::{plain, Element, Rect, Scene};
use crate::stop::Stop;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The most steps of one request. A small model that needs more is lost.
pub const MAX_STEPS: usize = 15;

/// How far to go with what is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Says the first step it would take and touches nothing.
    Rehearse,
    /// Marks on screen where the person should click, and touches nothing.
    Guide,
    /// Does it.
    Act,
}

/// Something that could not be done on the desktop, in words for the person.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct Trouble(pub String);

/// Looks at the screen.
pub trait Eyes {
    /// The window in front.
    ///
    /// # Errors
    /// [`Trouble`] if there is none or it cannot be read.
    fn look(&self) -> Result<Scene, Trouble>;
}

/// Touches the desktop. Each checks `stop` right up to the moment it acts.
pub trait Hands {
    /// Clicks in the middle of `target`, `times` times, if `window` is still
    /// what is there.
    ///
    /// # Errors
    /// [`Trouble`] if it did not happen.
    fn click(&self, window: isize, target: &Element, times: u8, stop: &Stop) -> Result<(), Trouble>;
    /// Replaces what `field` holds with `text`.
    ///
    /// # Errors
    /// As above.
    fn type_text(&self, window: isize, field: &Element, text: &str, stop: &Stop) -> Result<(), Trouble>;
    /// Presses a key of [`crate::brain::KEYS`].
    ///
    /// # Errors
    /// As above.
    fn key(&self, window: isize, key: &str, stop: &Stop) -> Result<(), Trouble>;
    /// Scrolls the window.
    ///
    /// # Errors
    /// As above.
    fn scroll(&self, window: isize, down: bool, stop: &Stop) -> Result<(), Trouble>;
    /// Opens a program and waits for its window.
    ///
    /// # Errors
    /// As above.
    fn open(&self, app: &str, stop: &Stop) -> Result<(), Trouble>;
}

/// Tells the person what is going on.
pub trait Face {
    /// Shows a step, marking `at` on the screen, before it happens.
    fn show(&self, message: &str, at: Option<Rect>);
    /// Asks yes or no on screen. Never answerable by voice.
    fn confirm(&self, question: &str, why: &str) -> bool;
}

/// How it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    /// Whether the model says the request is done. It is the model's word:
    /// the message says so too.
    pub done: bool,
    /// What to tell the person.
    pub message: String,
    /// The steps taken, or the ones it would take.
    pub steps: Vec<String>,
}

/// How long a window is given to react to a step.
const SETTLE: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_millis(450) };
/// How long a step is on screen before it happens: enough to read it and stop it.
const NOTICE: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_millis(900) };

/// Sleeps `time`, waking early if stopped.
fn pause(time: Duration, stop: &Stop) {
    let until = Instant::now() + time;
    while Instant::now() < until && stop.reason().is_none() {
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Whether `text`, just typed in `field`, can be seen: in it, or anywhere if
/// the field does not say what it holds.
fn shows(scene: &Scene, field: &Element, text: &str) -> bool {
    let wanted = plain(text);
    let holds = |e: &Element| plain(&e.value).contains(&wanted) || plain(&e.name).contains(&wanted);
    match scene.find_again(field).filter(|f| !f.value.is_empty()) {
        // Only so much of a long value may have been read.
        Some(field) => holds(field) || wanted.starts_with(&plain(&field.value)),
        None => scene.elements.iter().any(holds),
    }
}

/// Everything a request needs.
pub struct Pilot<'a, B> {
    /// Looks.
    pub eyes: &'a dyn Eyes,
    /// Touches.
    pub hands: &'a dyn Hands,
    /// Decides.
    pub brain: Arc<B>,
    /// Tells.
    pub face: &'a dyn Face,
    /// Stops.
    pub stop: Stop,
}

impl<B: Brain + Send + Sync + 'static> Pilot<'_, B> {
    /// Asks the brain without letting it hold up a stop: a model can think for
    /// many seconds, and Esc must not wait for it. An answer that arrives
    /// after the stop is dropped with its thread.
    fn decide(&self, goal: &str, scene: &Scene, done: &[String]) -> Option<Result<Step, ModelError>> {
        let (answer, answered) = std::sync::mpsc::channel();
        let (brain, goal, scene, done) = (Arc::clone(&self.brain), goal.to_string(), scene.clone(), done.to_vec());
        std::thread::spawn(move || {
            let _ = answer.send(brain.next(&goal, &scene, &done));
        });
        while self.stop.reason().is_none() {
            match answered.recv_timeout(Duration::from_millis(15)) {
                Ok(step) => return Some(step),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
        None
    }

    /// Does `goal`, as far as `mode` says.
    pub fn run(&self, goal: &str, mode: Mode) -> Ending {
        let mut steps: Vec<String> = Vec::new();
        let mut told: Vec<String> = Vec::new();
        let mut last: Option<(Step, Scene)> = None;
        // What went wrong with the last step. The model's word that all is
        // done is not taken over what is known here.
        let mut trouble: Option<String> = None;
        let end = |done: bool, message: String, steps: Vec<String>| Ending { done, message, steps };

        for _ in 0..MAX_STEPS {
            if let Some(reason) = self.stop.reason() {
                return end(false, reason.message().into(), steps);
            }
            let scene = match self.eyes.look() {
                Ok(scene) => scene,
                Err(trouble) => return end(false, trouble.to_string(), steps),
            };
            if let Some((Step::Type(field, text), _)) = last.as_ref().filter(|_| trouble.is_none()) {
                if !shows(&scene, field, text) {
                    trouble = Some(format!("no veo «{}» en «{}»", crate::scene::short(text, 40), field.name));
                    told.push("Comprobación: el texto NO aparece en el campo".into());
                }
            }
            let decided = self.decide(goal, &scene, &told);
            if let Some(reason) = self.stop.reason() {
                return end(false, reason.message().into(), steps);
            }
            let step = match decided {
                Some(Ok(step)) => step,
                Some(Err(error)) => return end(false, error.to_string(), steps),
                None => return end(false, "falló el modelo local".into(), steps),
            };
            match &step {
                Step::Done(_) if trouble.is_some() => {
                    let why = trouble.unwrap_or_default();
                    return end(false, format!("No puedo asegurar que quedó hecho: {why}."), steps);
                }
                Step::Done(said) => {
                    let said = if said.is_empty() { "listo".to_string() } else { said.clone() };
                    return end(true, said, steps);
                }
                Step::GiveUp(why) => return end(false, format!("No pude: {why}"), steps),
                _ => {}
            }
            if last.as_ref().is_some_and(|(s, before)| *s == step && before.elements == scene.elements) {
                return end(false, "Me detuve: repetía el mismo paso y la pantalla no cambiaba.".into(), steps);
            }

            let words = step.describe();
            let at = step.target().map(|t| t.rect);
            let ruling = rule(&step, &scene, goal);
            if mode != Mode::Act {
                let note = match ruling {
                    Ruling::Allow => String::new(),
                    Ruling::Ask(why) => format!(" (te preguntaría antes: {why})"),
                    Ruling::Refuse(why) => format!(" (no lo haría: {why})"),
                };
                if mode == Mode::Guide {
                    self.face.show(&words, at);
                }
                steps.push(format!("{words}{note}"));
                // What comes after depends on what this step does to the
                // window, and nothing was done: only the first step is real.
                return end(true, format!("{words}{note}"), steps);
            }
            match ruling {
                Ruling::Refuse(why) => {
                    return end(false, format!("No hago «{words}»: {why}."), steps);
                }
                Ruling::Ask(why) => {
                    self.face.show(&words, at);
                    if !self.stop.while_asking(|| self.face.confirm(&words, why)) {
                        let reason = self.stop.reason().map(|r| r.message().to_string());
                        let message = reason.unwrap_or_else(|| format!("No hice «{words}»: no lo confirmaste."));
                        return end(false, message, steps);
                    }
                }
                Ruling::Allow => {
                    self.face.show(&words, at);
                    pause(NOTICE, &self.stop);
                }
            }
            if let Some(reason) = self.stop.reason() {
                return end(false, reason.message().into(), steps);
            }
            match self.act(&step, &scene) {
                Ok(()) => {
                    steps.push(words.clone());
                    told.push(format!("{words}: hecho"));
                    trouble = None;
                }
                Err(failure) => {
                    if let Some(reason) = self.stop.reason() {
                        return end(false, reason.message().into(), steps);
                    }
                    self.face.show(&format!("No se pudo: {failure}"), at);
                    told.push(format!("{words}: NO se pudo ({failure})"));
                    trouble = Some(failure.to_string());
                }
            }
            last = Some((step, scene));
            pause(SETTLE, &self.stop);
        }
        end(false, format!("Me detuve: no terminé en {MAX_STEPS} pasos."), steps)
    }

    /// Carries out a step on a fresh look at the window: between deciding and
    /// acting the person may have answered a question and the window moved.
    fn act(&self, step: &Step, decided_on: &Scene) -> Result<(), Trouble> {
        let window = decided_on.window;
        let current = |target: &Element| -> Result<Element, Trouble> {
            let now = self.eyes.look()?;
            if now.window != window {
                return Err(Trouble("la ventana cambió".into()));
            }
            let found = now.find_again(target).ok_or_else(|| Trouble("ya no está ahí".into()))?;
            // What was ruled on must still hold for what is there now.
            if found.password != target.password || !found.enabled {
                return Err(Trouble("cambió mientras decidía".into()));
            }
            Ok(found.clone())
        };
        match step {
            Step::Click(target) => self.hands.click(window, &current(target)?, 1, &self.stop),
            Step::DoubleClick(target) => self.hands.click(window, &current(target)?, 2, &self.stop),
            Step::Type(field, text) => self.hands.type_text(window, &current(field)?, text, &self.stop),
            Step::Key(key) => self.hands.key(window, key, &self.stop),
            Step::Scroll(down) => self.hands.scroll(window, *down, &self.stop),
            Step::Open(app) => self.hands.open(app, &self.stop),
            Step::Wait => {
                pause(Duration::from_millis(1_200), &self.stop);
                Ok(())
            }
            Step::Done(_) | Step::GiveUp(_) => Ok(()),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::scene::fake::{element, scene};
    use crate::scene::Kind;
    use crate::stop::Reason;
    use std::sync::Mutex;

    /// A desktop that shows `scenes` in turn (the last one stays) and notes
    /// what is done to it.
    #[derive(Default)]
    struct Desk {
        scenes: Mutex<Vec<Scene>>,
        did: Mutex<Vec<String>>,
        asked: Mutex<Vec<String>>,
        yes: bool,
        stop_on_ask: Option<Stop>,
    }

    impl Desk {
        fn note(&self, what: String) -> Result<(), Trouble> {
            self.did.lock().unwrap().push(what);
            Ok(())
        }
        fn did(&self) -> Vec<String> {
            self.did.lock().unwrap().clone()
        }
    }
    impl Eyes for Desk {
        fn look(&self) -> Result<Scene, Trouble> {
            let mut scenes = self.scenes.lock().unwrap();
            if scenes.len() > 1 {
                return Ok(scenes.remove(0));
            }
            scenes.first().cloned().ok_or(Trouble("no hay ventana".into()))
        }
    }
    impl Hands for Desk {
        fn click(&self, _: isize, t: &Element, times: u8, _: &Stop) -> Result<(), Trouble> {
            self.note(format!("clic{times} {} {}", t.name, t.rect.x))
        }
        fn type_text(&self, _: isize, f: &Element, text: &str, _: &Stop) -> Result<(), Trouble> {
            self.note(format!("escribe {} {text}", f.name))
        }
        fn key(&self, _: isize, key: &str, _: &Stop) -> Result<(), Trouble> {
            self.note(format!("tecla {key}"))
        }
        fn scroll(&self, _: isize, down: bool, _: &Stop) -> Result<(), Trouble> {
            self.note(format!("rueda {down}"))
        }
        fn open(&self, app: &str, _: &Stop) -> Result<(), Trouble> {
            self.note(format!("abre {app}"))
        }
    }
    impl Face for Desk {
        fn show(&self, _: &str, _: Option<Rect>) {}
        fn confirm(&self, question: &str, _: &str) -> bool {
            self.asked.lock().unwrap().push(question.into());
            if let Some(stop) = &self.stop_on_ask {
                stop.raise(Reason::Escape);
            }
            self.yes
        }
    }

    /// Answers from a script; then says it is done.
    struct Script(Mutex<Vec<Step>>);
    impl Brain for Script {
        fn next(&self, _: &str, _: &Scene, _: &[String]) -> Result<Step, ModelError> {
            let mut steps = self.0.lock().unwrap();
            Ok(if steps.is_empty() { Step::Done("listo".into()) } else { steps.remove(0) })
        }
    }

    fn button(name: &str) -> Element {
        element(Kind::Button, name, 0, 0)
    }

    fn run(desk: &Desk, steps: Vec<Step>, goal: &str, mode: Mode, stop: Stop) -> Ending {
        Pilot { eyes: desk, hands: desk, brain: Arc::new(Script(Mutex::new(steps))), face: desk, stop }.run(goal, mode)
    }

    fn desk(elements: Vec<Element>, yes: bool) -> Desk {
        Desk { scenes: Mutex::new(vec![scene(elements)]), yes, ..Desk::default() }
    }

    #[test]
    fn it_acts_step_by_step_until_done() {
        let desk = desk(vec![button("Siete")], false);
        let end = run(&desk, vec![Step::Click(button("Siete"))], "pulsa siete", Mode::Act, Stop::default());
        assert!(end.done);
        assert_eq!(desk.did(), ["clic1 Siete 0"]);
        assert!(desk.asked.lock().unwrap().is_empty(), "nothing sensitive, nothing asked");
    }

    #[test]
    fn rehearsing_and_guiding_touch_nothing() {
        for mode in [Mode::Rehearse, Mode::Guide] {
            let desk = desk(vec![button("Enviar")], true);
            let end = run(&desk, vec![Step::Click(button("Enviar"))], "envía", mode, Stop::default());
            assert!(desk.did().is_empty() && desk.asked.lock().unwrap().is_empty());
            assert!(end.message.contains("Enviar") && end.message.contains("te preguntaría"), "{}", end.message);
        }
    }

    #[test]
    fn a_sensitive_step_needs_a_yes() {
        let no = desk(vec![button("Enviar")], false);
        let end = run(&no, vec![Step::Click(button("Enviar"))], "envía", Mode::Act, Stop::default());
        assert!(!end.done && no.did().is_empty());
        let yes = desk(vec![button("Enviar")], true);
        run(&yes, vec![Step::Click(button("Enviar"))], "envía", Mode::Act, Stop::default());
        assert_eq!(yes.did(), ["clic1 Enviar 0"]);
    }

    #[test]
    fn stopping_wins_over_everything_even_over_a_yes() {
        let stop = Stop::default();
        stop.raise(Reason::TookOver);
        let one = desk(vec![button("Siete")], true);
        let end = run(&one, vec![Step::Click(button("Siete"))], "x", Mode::Act, stop);
        assert!(one.did().is_empty() && end.message.contains("tomaste el control"));

        let stop = Stop::default();
        let mut other = desk(vec![button("Enviar")], true);
        other.stop_on_ask = Some(stop.clone());
        let end = run(&other, vec![Step::Click(button("Enviar"))], "x", Mode::Act, stop);
        assert!(other.did().is_empty() && end.message.contains("Esc"));
    }

    #[test]
    fn a_stop_does_not_wait_for_a_model_that_is_thinking() {
        struct Slow;
        impl Brain for Slow {
            fn next(&self, _: &str, _: &Scene, _: &[String]) -> Result<Step, ModelError> {
                std::thread::sleep(Duration::from_secs(5));
                Ok(Step::Click(button("Siete")))
            }
        }
        let (desk, stop) = (desk(vec![button("Siete")], true), Stop::default());
        let raiser = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            raiser.raise(Reason::Escape);
        });
        let started = Instant::now();
        let end = Pilot { eyes: &desk, hands: &desk, brain: Arc::new(Slow), face: &desk, stop }.run("x", Mode::Act);
        assert!(started.elapsed() < Duration::from_secs(2) && !end.done && desk.did().is_empty());
    }

    #[test]
    fn a_window_that_changed_meanwhile_is_not_clicked() {
        let mut other = scene(vec![button("Siete")]);
        other.window = 99;
        let desk = Desk { scenes: Mutex::new(vec![scene(vec![button("Siete")]), other]), ..Desk::default() };
        run(&desk, vec![Step::Click(button("Siete"))], "x", Mode::Act, Stop::default());
        assert!(desk.did().is_empty());
    }

    #[test]
    fn something_that_moved_is_clicked_where_it_is_now() {
        let mut moved = button("Siete");
        moved.rect.x = 400;
        let desk =
            Desk { scenes: Mutex::new(vec![scene(vec![button("Siete")]), scene(vec![moved])]), ..Desk::default() };
        run(&desk, vec![Step::Click(button("Siete"))], "x", Mode::Act, Stop::default());
        assert_eq!(desk.did(), ["clic1 Siete 400"]);
    }

    #[test]
    fn going_round_in_circles_ends() {
        let desk = desk(vec![button("Siete")], false);
        let end = run(&desk, vec![Step::Click(button("Siete")); 9], "x", Mode::Act, Stop::default());
        assert!(!end.done && desk.did().len() == 1, "{end:?}");
        let mut turns = Vec::new();
        for _ in 0..20 {
            turns.extend([Step::Scroll(true), Step::Scroll(false)]);
        }
        let end = run(&desk, turns, "x", Mode::Act, Stop::default());
        assert!(!end.done && end.steps.len() == MAX_STEPS, "{end:?}");
    }

    #[test]
    fn what_was_typed_must_be_seen_before_it_counts_as_done() {
        let empty = element(Kind::Field, "Nota", 0, 0);
        let mut full = empty.clone();
        full.value = "Hola, mundo".into();
        let write = || vec![Step::Type(empty.clone(), "hola mundo".into())];
        let lost = desk(vec![empty.clone()], false);
        let end = run(&lost, write(), "escribe hola mundo", Mode::Act, Stop::default());
        assert!(!end.done && end.message.contains("no veo «hola mundo»"), "{end:?}");
        let written = Desk {
            scenes: Mutex::new(vec![scene(vec![empty.clone()]), scene(vec![empty.clone()]), scene(vec![full])]),
            ..Desk::default()
        };
        assert!(run(&written, write(), "escribe hola mundo", Mode::Act, Stop::default()).done);
    }

    #[test]
    fn a_step_that_failed_is_not_reported_as_done() {
        let gone = Desk { scenes: Mutex::new(vec![scene(vec![button("Siete")]), scene(vec![])]), ..Desk::default() };
        let end = run(&gone, vec![Step::Click(button("Siete"))], "x", Mode::Act, Stop::default());
        assert!(!end.done && end.message.contains("ya no está ahí"), "{end:?}");
    }
}
