//! The island on Windows: a small program of its own (`eva-island.exe`,
//! `bins/eva-windows`) draws it, and this keeps it running and tells it what
//! to show. The same calls as `eva_macos::Overlay`, so the event loop does
//! not care which one it has; JSON lines in both directions underneath.

use eva_macos::{Activity, Icon, OverlayContent, Tone};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

/// How long to wait before starting a renderer that ended again.
const RETRY: Duration = Duration::from_secs(3);

/// Something the user did on the island, other than answering a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A click on the pill: start or finish a dictation.
    Toggle,
    /// Drop the dictation in progress.
    Cancel,
    /// Open the panel at this page.
    Panel(String),
    /// Write this where the cursor is (a quick reaction).
    Insert(String),
    /// Copy this (a quick reaction asked for from the menu).
    Copy(String),
    /// Something to tell the user.
    Notice(String),
}

enum Order {
    Content(Option<OverlayContent>),
    Idle {
        ready: bool,
        status: String,
    },
    Reactions,
    /// The renderer started in this turn is gone.
    Ended(u64),
}

/// The live island.
pub struct Overlay {
    orders: Sender<Order>,
    said: Receiver<Value>,
    choices: RefCell<VecDeque<usize>>,
    events: RefCell<VecDeque<Event>>,
}

impl Overlay {
    /// Starts the program that draws it.
    pub fn new() -> Overlay {
        let (orders, inbox) = channel();
        let (says, said) = channel();
        let own = orders.clone();
        std::thread::spawn(move || keep_running(&inbox, &own, &says));
        Overlay { orders, said, choices: RefCell::default(), events: RefCell::default() }
    }

    /// Shows `content`.
    pub fn show(&self, content: &OverlayContent) {
        let _ = self.orders.send(Order::Content(Some(content.clone())));
    }

    /// Back to the little wave.
    pub fn hide(&self) {
        let _ = self.orders.send(Order::Content(None));
    }

    /// The renderer moves by itself: nothing to do per frame.
    pub fn animate(&self, _seconds: f64) {}

    /// What the wave says while nothing happens, and whether it can dictate.
    pub fn idle(&self, ready: bool, status: &str) {
        let _ = self.orders.send(Order::Idle { ready, status: status.to_string() });
    }

    /// Opens the quick reactions (or closes them).
    pub fn reactions(&self) {
        let _ = self.orders.send(Order::Reactions);
    }

    /// The button clicked since the last call, if any.
    pub fn take_choice(&self) -> Option<usize> {
        self.listen();
        self.choices.borrow_mut().pop_front()
    }

    /// The next other thing the user did, if any.
    pub fn take_event(&self) -> Option<Event> {
        self.listen();
        self.events.borrow_mut().pop_front()
    }

    fn listen(&self) {
        for line in self.said.try_iter() {
            if let Some(index) = line["choice"].as_u64().and_then(|i| usize::try_from(i).ok()) {
                self.choices.borrow_mut().push_back(index);
            } else if let Some(event) = event(&line) {
                self.events.borrow_mut().push_back(event);
            }
        }
    }
}

fn event(line: &Value) -> Option<Event> {
    let text = |key: &str| line[key].as_str().map(str::to_string);
    if line["toggle"] == true {
        return Some(Event::Toggle);
    }
    if line["cancel"] == true {
        return Some(Event::Cancel);
    }
    text("panel")
        .map(Event::Panel)
        .or_else(|| text("insert").map(Event::Insert))
        .or_else(|| text("copy").map(Event::Copy))
        .or_else(|| text("notice").map(Event::Notice))
}

/// Owns the renderer: starts it, passes orders on, and starts it again — with
/// what it was showing — if it ends. Returns when the shell goes away.
fn keep_running(inbox: &Receiver<Order>, own: &Sender<Order>, says: &Sender<Value>) {
    let mut content = None;
    let mut idle = idle_line(false, "Iniciando…");
    let mut turn = 0;
    let mut pipe = start(turn, own, says);
    if let Some(pipe) = &mut pipe {
        tell(pipe, &idle);
    }
    while let Ok(order) = inbox.recv() {
        let line = match order {
            Order::Content(next) => {
                content = next;
                content_line(content.as_ref())
            }
            Order::Idle { ready, status } => {
                idle = idle_line(ready, &status);
                idle.clone()
            }
            Order::Reactions => json!({ "type": "reactions" }),
            Order::Ended(which) if which == turn => {
                pipe = None;
                std::thread::sleep(RETRY);
                turn += 1;
                pipe = start(turn, own, says).or(pipe);
                if let Some(pipe) = &mut pipe {
                    tell(pipe, &idle);
                }
                content_line(content.as_ref())
            }
            Order::Ended(_) => continue,
        };
        if let Some(pipe) = &mut pipe {
            tell(pipe, &line);
        }
    }
}

fn tell(pipe: &mut ChildStdin, line: &Value) {
    // A renderer that is gone is noticed by its output ending.
    let _ = pipe.write_all(format!("{line}\n").as_bytes()).and_then(|()| pipe.flush());
}

fn start(turn: u64, own: &Sender<Order>, says: &Sender<Value>) -> Option<ChildStdin> {
    let mut path = std::env::current_exe().ok()?;
    path.set_file_name("eva-island.exe");
    let spawned = Command::new(&path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => {
            tracing::error!("no se pudo iniciar {}: {e}; EVA01 sigue sin la píldora", path.display());
            return None;
        }
    };
    let (own, says) = (own.clone(), says.clone());
    let output = child.stdout.take()?;
    let pipe = child.stdin.take();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(line) = serde_json::from_str(&line) {
                let _ = says.send(line);
            }
        }
        let _ = child.wait();
        tracing::warn!("la píldora se cerró; se abre de nuevo");
        let _ = own.send(Order::Ended(turn));
    });
    pipe
}

fn idle_line(ready: bool, status: &str) -> Value {
    json!({ "type": "idle", "ready": ready, "status": status })
}

fn content_line(content: Option<&OverlayContent>) -> Value {
    let Some(content) = content else { return json!({ "type": "hide" }) };
    let (activity, ms) = match content.activity {
        Activity::None => ("none", 0),
        Activity::Listening => ("listening", 0),
        Activity::Thinking => ("thinking", 0),
        Activity::Executing => ("executing", 0),
        Activity::Sending(ms) => ("sending", ms),
    };
    let tone = match content.tone {
        Tone::Neutral => "neutral",
        Tone::Ok => "ok",
        Tone::Error => "error",
        Tone::Ask => "ask",
        Tone::Command => "command",
    };
    let (icon, app) = match &content.icon {
        Icon::None => (None, None),
        Icon::Symbol(name) => (Some(*name), None),
        Icon::App(name) => (None, eva_macos::app_bundle_path(name).map(|path| path.to_string_lossy().into_owned())),
    };
    let choices: Vec<Value> = content
        .choices
        .iter()
        .map(|c| json!({ "label": c.label, "shortcut": c.shortcut, "primary": c.primary }))
        .collect();
    json!({
        "type": "content", "text": content.text, "tone": tone, "activity": activity, "ms": ms,
        "icon": icon, "app": app, "choices": choices,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn what_the_renderer_says_is_understood() {
        assert_eq!(event(&json!({ "toggle": true })), Some(Event::Toggle));
        assert_eq!(event(&json!({ "cancel": true })), Some(Event::Cancel));
        assert_eq!(event(&json!({ "panel": "historial" })), Some(Event::Panel("historial".into())));
        assert_eq!(event(&json!({ "insert": "♥" })), Some(Event::Insert("♥".into())));
        assert_eq!(event(&json!({ "copy": "♥" })), Some(Event::Copy("♥".into())));
        assert_eq!(event(&json!({ "otra": 1 })), None);
    }

    #[test]
    fn every_part_of_the_content_reaches_the_renderer() {
        let content = OverlayContent {
            text: "¿Borro?\ntodo".into(),
            tone: Tone::Ask,
            activity: Activity::Sending(150),
            icon: Icon::Symbol("globe"),
            choices: vec![eva_macos::Choice { label: "Sí".into(), shortcut: "Ctrl + Enter".into(), primary: true }],
        };
        let line = content_line(Some(&content));
        assert_eq!(line["text"], "¿Borro?\ntodo");
        assert_eq!((&line["tone"], &line["activity"], &line["ms"]), (&json!("ask"), &json!("sending"), &json!(150)));
        assert_eq!(line["choices"][0]["shortcut"], "Ctrl + Enter");
        assert!(!line.to_string().contains('\n'), "one line per order");
        assert_eq!(content_line(None)["type"], "hide");
    }
}
