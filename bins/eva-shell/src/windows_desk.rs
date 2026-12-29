//! What only the Windows app has around the model: the clicks on the pill and
//! on the tray icon, the quick reactions, and the latest dictations in the
//! menu. The event loop hands it what happened; it keeps no state the model
//! should have.

use crate::island::{Event, Overlay};
use crate::model::{Command, ShellModel, TrayView};
use crate::panel_ui;
use crate::tray::{id, Extras};
use eva_ipc::WorkerToShell;
use eva_macos::Tone;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use uuid::Uuid;

/// How long after a dictation is understood it is surely in the history.
const SAVED_AFTER: Duration = Duration::from_secs(4);

pub struct WindowsDesk {
    dictation_key: String,
    latest: Vec<String>,
    loaded: (Sender<Vec<String>>, Receiver<Vec<String>>),
    load_at: Option<Instant>,
    idle: Option<(bool, String)>,
}

impl WindowsDesk {
    pub fn new(dictation_key: String) -> WindowsDesk {
        WindowsDesk { dictation_key, latest: Vec::new(), loaded: channel(), load_at: None, idle: None }
    }

    /// A line of the menu that is only here.
    pub fn menu(&mut self, item: &str, overlay: &Overlay, model: &mut ShellModel, now: Instant) {
        match item {
            id::REACTIONS => overlay.reactions(),
            id::MICROPHONE => {
                if let Err(e) = eva_macos::app::open("ms-settings:privacy-microphone") {
                    tracing::warn!("no se pudo abrir Configuración: {e}");
                }
            }
            _ => {
                let chosen = id::COPY.iter().position(|copy| *copy == item);
                if let Some(text) = chosen.and_then(|i| self.latest.get(i)) {
                    copy(text, model, now);
                }
            }
        }
    }

    /// Something the user did on the island.
    pub fn island_event(&mut self, event: Event, model: &mut ShellModel, now: Instant) -> Vec<Command> {
        match event {
            Event::Toggle => return model.toggle(now, Uuid::new_v4()),
            Event::Cancel => return model.abandon_recording(),
            Event::Panel(page) => panel_ui::open(if page == "historial" { "dictado" } else { "" }),
            Event::Copy(text) => copy(&text, model, now),
            Event::Notice(text) => model.say(now, &text, Tone::Ok),
            Event::Insert(text) => {
                std::thread::spawn(move || {
                    if let Err(e) = eva_macos::paste_text(&text, eva_macos::DEFAULT_RESTORE_DELAY) {
                        tracing::warn!("no se pudo escribir la reacción: {e}");
                    }
                });
            }
        }
        Vec::new()
    }

    /// The history changes when the worker starts and after each dictation.
    pub fn worker_event(&mut self, event: &WorkerToShell, now: Instant) {
        match event {
            WorkerToShell::Ready => self.load_at = Some(now),
            WorkerToShell::Transcript { .. } => self.load_at = Some(now + SAVED_AFTER),
            _ => {}
        }
    }

    /// Once per turn of the loop.
    pub fn tick(&mut self, view: &TrayView, overlay: &Overlay, extras: &mut Option<Extras>, now: Instant) {
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                panel_ui::open("");
            }
        }
        if self.load_at.is_some_and(|at| now >= at) {
            self.load_at = None;
            let tx = self.loaded.0.clone();
            std::thread::spawn(move || {
                let _ = tx.send(panel_ui::latest_dictations(id::COPY.len()));
            });
        }
        if let (Some(latest), Some(extras)) = (self.loaded.1.try_iter().last(), extras.as_mut()) {
            extras.dictations.clone_from(&latest);
            self.latest = latest;
        }
        let ready = !["Iniciando…", "Reiniciando…"].contains(&view.status.as_str());
        let status = if ready { format!("Mantén {} para hablar", self.dictation_key) } else { view.status.clone() };
        let idle = Some((ready, status));
        if idle != self.idle {
            if let Some((ready, status)) = &idle {
                overlay.idle(*ready, status);
            }
            self.idle = idle;
        }
    }
}

fn copy(text: &str, model: &mut ShellModel, now: Instant) {
    match eva_macos::copy_text(text) {
        Ok(()) => model.say(now, "Copiado · Ctrl + V para pegar", Tone::Ok),
        Err(e) => {
            tracing::warn!("no se pudo copiar: {e}");
            model.say(now, "No se pudo copiar: el portapapeles está ocupado", Tone::Error);
        }
    }
}
