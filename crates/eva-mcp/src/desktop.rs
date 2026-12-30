//! The [`Desktop`] boundary: every primitive action on the real machine,
//! behind one trait, per `docs/ENGINEERING.md` #5. The gateway-aware
//! [`crate::service::LocalService`] is tested against
//! [`mock::MockDesktop`]; [`SystemDesktop`] is what production actually runs.

use crate::error::DesktopError;
use eva_macos::RunningAppInfo;

/// How long a page needs to move the keyboard focus to its search box, and to
/// take the pasted words, before the next key.
const SEARCH_BOX_SETTLE: std::time::Duration =
    if cfg!(test) { std::time::Duration::ZERO } else { std::time::Duration::from_millis(180) };

/// Everything an MCP tool call can ask the desktop to do.
pub trait Desktop: Send + Sync {
    /// Opens (or focuses) an application by name.
    fn open_app(&self, name: &str) -> Result<(), DesktopError>;
    /// Closes a running application by name.
    fn close_app(&self, name: &str) -> Result<(), DesktopError>;
    /// Opens a URL in the default handler.
    fn open_url(&self, url: &str) -> Result<(), DesktopError>;
    /// Pastes `text` at the current cursor position.
    fn insert_text(&self, text: &str) -> Result<(), DesktopError>;
    /// Pastes `text` and then checks that it *landed* — that the field it was
    /// aimed at now holds it. A paste the app swallowed (nothing focused that
    /// takes text) reports `NotLanded`; where the app's text cannot be read,
    /// `Unknown`. The default cannot check, so it says `Unknown`.
    fn insert_text_checked(&self, text: &str) -> Result<eva_macos::Landing, DesktopError> {
        self.insert_text(text).map(|()| eva_macos::Landing::Unknown)
    }
    /// Presses a key or shortcut ("/", "cmd+l", "return") in the app in front.
    fn press_combo(&self, combo: &str) -> Result<(), DesktopError>;
    /// Presses whatever in the window in front answers to `label`, found
    /// through Accessibility (a button, a link, a tab…) — no picture of the
    /// screen involved. The default cannot: it needs the real desktop.
    fn click_ui(&self, label: &str) -> Result<(), DesktopError> {
        let _ = label;
        Err(DesktopError::from(eva_macos::MacosError::UiNotAllowed))
    }
    /// Searches *in the page or app in front*: focuses its search box with
    /// `focus` (the site's own shortcut), pastes `query` over whatever it held
    /// and presses return. Nothing is opened elsewhere.
    fn search_in_front(&self, focus: &str, query: &str) -> Result<(), DesktopError> {
        self.press_combo(focus)?;
        std::thread::sleep(SEARCH_BOX_SETTLE);
        self.press_combo("cmd+a")?;
        self.insert_text(query)?;
        std::thread::sleep(SEARCH_BOX_SETTLE);
        self.press_combo("return")
    }
    /// Starts an agent CLI's own sign-in (`command`, as the provider names
    /// it) in a Terminal window the user can see and complete. Not an MCP
    /// tool and not something an agent can ask for: only EVA itself, after a
    /// yes on screen, to bring a signed-out agent back. The default cannot.
    fn open_sign_in(&self, title: &str, command: &[&str]) -> Result<(), DesktopError> {
        let _ = (title, command);
        Err(DesktopError::from(eva_macos::MacosError::LaunchFailed(title.to_string())))
    }
    /// The frontmost application, if one can be determined.
    fn active_window(&self) -> Option<RunningAppInfo>;
    /// Shows a system notification.
    fn notify(&self, title: &str, body: &str) -> Result<(), DesktopError>;
    /// Speaks `text` aloud.
    fn speak(&self, text: &str) -> Result<(), DesktopError>;
    /// Speaks `text` aloud and returns only once it has been said — what
    /// listening right after a reply needs, so the microphone does not hear
    /// EVA herself. The default does not wait.
    fn speak_and_wait(&self, text: &str) -> Result<(), DesktopError> {
        self.speak(text)
    }
    /// The text selected in the frontmost app, or `None` if nothing is.
    fn selected_text(&self) -> Result<Option<String>, DesktopError>;
    /// Puts `text` on the clipboard without pasting it — what to do with a
    /// dictation that cannot be pasted (a password field is focused).
    fn copy_text(&self, text: &str) -> Result<(), DesktopError>;
    /// Controls the music player (Spotify or Apple Music).
    fn media(&self, command: &eva_macos::MediaCommand) -> Result<(), DesktopError>;
    /// Says whether the Mac should be quiet (the dictation key is down).
    /// Instant: only records the wish, in the order things happen.
    fn want_media_quiet(&self, _quiet: bool) {}
    /// Brings the Mac's real sound in line with the last
    /// [`Desktop::want_media_quiet`]: pauses the music and silences the
    /// output, or puts it all back. Takes a few hundred ms, so it runs on a
    /// blocking thread; safe to call late, twice or out of order.
    fn settle_media_quiet(&self) {}
    /// Whether macOS is currently blocking synthesized keystrokes
    /// system-wide (a password field has focus, or a terminal has Secure
    /// Keyboard Entry on), which would silently swallow a paste.
    fn secure_input_active(&self) -> bool {
        false
    }
    /// Whether there is somewhere to paste: `false` only when it is certain
    /// there is not (focus on a list, a button, the bare desktop), so the
    /// text goes to the clipboard instead of into nothing.
    fn has_text_target(&self) -> bool {
        true
    }
}

/// The real, production [`Desktop`]: `eva-macos` for app/window/paste
/// control and notifications, and the system's own speech (`say` on macOS), with the voice of the config (`feedback.voice`) — by default
/// `"auto"`, the most natural Spanish voice installed
/// (`eva_macos::voices::resolve`), so downloading a Premium voice is all it
/// takes to sound like a person instead of the compact Mónica or Paulina.
pub struct SystemDesktop {
    voice: String,
    /// Quiets the Mac while dictating; remembers a crash through a state file.
    quiet: eva_macos::duck::MediaDucker,
}

impl SystemDesktop {
    /// A desktop that speaks with `voice` (any name `say -v '?'` lists).
    pub fn with_voice(voice: impl Into<String>) -> SystemDesktop {
        let state_file = eva_config::support_dir().join("media-duck.state");
        SystemDesktop {
            voice: eva_macos::voices::resolve(&voice.into()),
            quiet: eva_macos::duck::MediaDucker::for_this_mac(state_file),
        }
    }
}

/// macOS's own speech command.
#[cfg(target_os = "macos")]
fn say(voice: &str, text: &str) -> std::process::Command {
    let mut command = std::process::Command::new("say");
    command.arg("-v").arg(voice).arg("--").arg(text);
    command
}

impl Default for SystemDesktop {
    fn default() -> Self {
        SystemDesktop::with_voice("auto")
    }
}

impl Desktop for SystemDesktop {
    fn open_app(&self, name: &str) -> Result<(), DesktopError> {
        eva_macos::open_app(name).map_err(DesktopError::from)
    }

    fn close_app(&self, name: &str) -> Result<(), DesktopError> {
        eva_macos::close_app(name).map_err(DesktopError::from)
    }

    fn open_url(&self, url: &str) -> Result<(), DesktopError> {
        eva_macos::open_url(url).map_err(DesktopError::from)
    }

    fn insert_text(&self, text: &str) -> Result<(), DesktopError> {
        eva_macos::paste_text(text, eva_macos::DEFAULT_RESTORE_DELAY).map_err(DesktopError::from)
    }

    fn insert_text_checked(&self, text: &str) -> Result<eva_macos::Landing, DesktopError> {
        let pid = eva_macos::frontmost_app().map(|app| app.pid);
        let before = eva_macos::focused_text(pid);
        self.insert_text(text)?;
        // A paste shows up in the field within a moment; a swallowed one never does.
        let verdict = eva_macos::watch_paste(pid, before.as_ref(), std::time::Duration::from_millis(600));
        tracing::info!(
            ?verdict,
            role = ?before.as_ref().and_then(|b| b.role.as_deref()),
            readable = before.is_some(),
            has_text = before.as_ref().is_some_and(|b| b.value.is_some()),
            "pegado comprobado"
        );
        Ok(verdict)
    }

    fn active_window(&self) -> Option<RunningAppInfo> {
        eva_macos::frontmost_app()
    }

    fn notify(&self, title: &str, body: &str) -> Result<(), DesktopError> {
        eva_macos::notification::show(title, body).map_err(DesktopError::from)
    }

    fn speak(&self, text: &str) -> Result<(), DesktopError> {
        // Fire-and-forget: speaking should not block the MCP tool call for
        // the duration of the speech.
        #[cfg(target_os = "macos")]
        return say(&self.voice, text).spawn().map(|_child| ()).map_err(DesktopError::from);
        #[cfg(windows)]
        {
            let (text, voice) = (text.to_string(), self.voice.clone());
            std::thread::spawn(move || {
                if let Err(e) = eva_macos::speech::speak_and_wait(&text, &voice) {
                    tracing::warn!("{e}");
                }
            });
            Ok(())
        }
    }

    fn speak_and_wait(&self, text: &str) -> Result<(), DesktopError> {
        #[cfg(target_os = "macos")]
        return say(&self.voice, text).status().map(|_status| ()).map_err(DesktopError::from);
        #[cfg(windows)]
        return eva_macos::speech::speak_and_wait(text, &self.voice).map_err(DesktopError::from);
    }

    fn selected_text(&self) -> Result<Option<String>, DesktopError> {
        eva_macos::read_selection().map_err(DesktopError::from)
    }

    fn media(&self, command: &eva_macos::MediaCommand) -> Result<(), DesktopError> {
        eva_macos::media::run(command).map_err(DesktopError::from)
    }

    fn copy_text(&self, text: &str) -> Result<(), DesktopError> {
        use eva_macos::paste::Pasteboard;
        eva_macos::paste::SystemPasteboard.write_string(text).map_err(DesktopError::from)
    }

    fn secure_input_active(&self) -> bool {
        eva_macos::is_secure_input_enabled()
    }

    fn press_combo(&self, combo: &str) -> Result<(), DesktopError> {
        eva_macos::press_combo(combo).map_err(DesktopError::from)
    }

    fn open_sign_in(&self, title: &str, command: &[&str]) -> Result<(), DesktopError> {
        eva_macos::open_in_terminal(title, command).map_err(DesktopError::from)
    }

    fn click_ui(&self, label: &str) -> Result<(), DesktopError> {
        let pid = eva_macos::frontmost_app()
            .map(|app| app.pid)
            .ok_or(eva_macos::MacosError::UiActionFailed(label.to_string()))?;
        let target = eva_macos::ui::find(pid, &[label], eva_macos::ui::Want::Pressable)?
            .ok_or_else(|| eva_macos::MacosError::UiActionFailed(label.to_string()))?;
        eva_macos::ui::press(&target).map_err(DesktopError::from)
    }

    fn has_text_target(&self) -> bool {
        let app = eva_macos::frontmost_app();
        let target = eva_macos::text_target_focused(app.as_ref().map(|app| app.pid));
        if target == Some(false) {
            let program = app.and_then(|app| app.bundle_identifier);
            tracing::info!(?program, "no hay dónde pegar");
        }
        target != Some(false)
    }

    fn want_media_quiet(&self, quiet: bool) {
        self.quiet.want_quiet(quiet);
    }

    fn settle_media_quiet(&self) {
        self.quiet.settle();
    }
}

/// An in-memory [`Desktop`] for tests, per `docs/ENGINEERING.md` #5.
pub mod mock {
    use super::{Desktop, DesktopError, RunningAppInfo};
    use std::sync::Mutex;

    /// One recorded call to a [`MockDesktop`] method.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Call {
        /// [`Desktop::open_app`] was called with this name.
        OpenApp(String),
        /// [`Desktop::close_app`] was called with this name.
        CloseApp(String),
        /// [`Desktop::open_url`] was called with this URL.
        OpenUrl(String),
        /// [`Desktop::insert_text`] was called with this text.
        InsertText(String),
        /// [`Desktop::press_combo`] was called with this shortcut.
        PressCombo(String),
        /// [`Desktop::click_ui`] was called with this label.
        ClickUi(String),
        /// [`Desktop::open_sign_in`] was called with this command line.
        OpenSignIn(String),
        /// [`Desktop::notify`] was called with this title and body.
        Notify(String, String),
        /// [`Desktop::speak`] was called with this text.
        Speak(String),
        /// [`Desktop::selected_text`] was called.
        SelectedText,
        /// [`Desktop::copy_text`] was called with this text.
        CopyText(String),
        /// [`Desktop::media`] was called with this description.
        Media(String),
        /// [`Desktop::want_media_quiet`] was called with this wish.
        WantMediaQuiet(bool),
        /// [`Desktop::settle_media_quiet`] was called.
        SettleMediaQuiet,
    }

    /// Records every call made to it and, optionally, fails every call with
    /// a fixed error — useful for exercising the tool layer's error handling.
    #[derive(Default)]
    pub struct MockDesktop {
        calls: Mutex<Vec<Call>>,
        active_window: Mutex<Option<RunningAppInfo>>,
        /// What [`Desktop::open_app`] with this name makes [`Desktop::active_window`] report next.
        activates: Mutex<Option<(String, RunningAppInfo)>>,
        selection: Option<String>,
        secure_input: bool,
        no_text_target: bool,
        landing: eva_macos::Landing,
        should_fail: bool,
    }

    impl MockDesktop {
        /// A mock that succeeds on every call and reports no active window.
        pub fn new() -> Self {
            MockDesktop::default()
        }

        /// A mock that reports `info` from [`Desktop::active_window`].
        #[must_use]
        pub fn with_active_window(self, info: RunningAppInfo) -> Self {
            #[allow(clippy::unwrap_used)] // a poisoned test-only mutex means an earlier test already panicked
            {
                *self.active_window.lock().unwrap() = Some(info);
            }
            self
        }

        /// A mock whose active window only becomes `info` once `open_app(app_name)`
        /// is called — for testing that a follow-up reactivates the right app
        /// instead of trusting whatever else has focus by then.
        #[must_use]
        pub fn with_active_window_after_open_app(self, app_name: &str, info: RunningAppInfo) -> Self {
            #[allow(clippy::unwrap_used)] // as above
            {
                *self.activates.lock().unwrap() = Some((app_name.to_string(), info));
            }
            self
        }

        /// A mock whose focus is on something with nowhere to paste (a list,
        /// the bare desktop).
        #[must_use]
        pub fn with_no_text_target(mut self) -> Self {
            self.no_text_target = true;
            self
        }

        /// A mock where a paste does not land (the app swallows it).
        #[must_use]
        pub fn with_paste_landing(mut self, landing: eva_macos::Landing) -> Self {
            self.landing = landing;
            self
        }

        /// A mock that reports secure input as active, like a focused
        /// password field.
        #[must_use]
        pub fn with_secure_input(mut self) -> Self {
            self.secure_input = true;
            self
        }

        /// A mock whose [`Desktop::selected_text`] returns `text`.
        #[must_use]
        pub fn with_selection(mut self, text: &str) -> Self {
            self.selection = Some(text.to_string());
            self
        }

        /// A mock where every action fails.
        #[must_use]
        pub fn failing() -> Self {
            MockDesktop { should_fail: true, ..Default::default() }
        }

        /// The calls made to this mock, in order.
        pub fn calls(&self) -> Vec<Call> {
            #[allow(clippy::unwrap_used)] // a poisoned test-only mutex means an earlier test already panicked
            self.calls.lock().unwrap().clone()
        }

        fn record(&self, call: Call) -> Result<(), DesktopError> {
            #[allow(clippy::unwrap_used)] // a poisoned test-only mutex means an earlier test already panicked
            self.calls.lock().unwrap().push(call);
            if self.should_fail {
                Err(DesktopError::Macos(eva_macos::MacosError::NotificationFailed(
                    "mock configured to fail".to_string(),
                )))
            } else {
                Ok(())
            }
        }
    }

    impl Desktop for MockDesktop {
        fn open_app(&self, name: &str) -> Result<(), DesktopError> {
            self.record(Call::OpenApp(name.to_string()))?;
            #[allow(clippy::unwrap_used)] // a poisoned test-only mutex means an earlier test already panicked
            if let Some((wanted, info)) = self.activates.lock().unwrap().clone() {
                if wanted == name {
                    *self.active_window.lock().unwrap() = Some(info);
                }
            }
            Ok(())
        }

        fn close_app(&self, name: &str) -> Result<(), DesktopError> {
            self.record(Call::CloseApp(name.to_string()))
        }

        fn open_url(&self, url: &str) -> Result<(), DesktopError> {
            self.record(Call::OpenUrl(url.to_string()))
        }

        fn insert_text(&self, text: &str) -> Result<(), DesktopError> {
            self.record(Call::InsertText(text.to_string()))
        }

        fn press_combo(&self, combo: &str) -> Result<(), DesktopError> {
            self.record(Call::PressCombo(combo.to_string()))
        }

        fn click_ui(&self, label: &str) -> Result<(), DesktopError> {
            self.record(Call::ClickUi(label.to_string()))
        }

        fn open_sign_in(&self, _title: &str, command: &[&str]) -> Result<(), DesktopError> {
            self.record(Call::OpenSignIn(command.join(" ")))
        }

        fn insert_text_checked(&self, text: &str) -> Result<eva_macos::Landing, DesktopError> {
            self.record(Call::InsertText(text.to_string()))?;
            Ok(self.landing)
        }

        fn active_window(&self) -> Option<RunningAppInfo> {
            #[allow(clippy::unwrap_used)] // a poisoned test-only mutex means an earlier test already panicked
            self.active_window.lock().unwrap().clone()
        }

        fn notify(&self, title: &str, body: &str) -> Result<(), DesktopError> {
            self.record(Call::Notify(title.to_string(), body.to_string()))
        }

        fn speak(&self, text: &str) -> Result<(), DesktopError> {
            self.record(Call::Speak(text.to_string()))
        }

        fn media(&self, command: &eva_macos::MediaCommand) -> Result<(), DesktopError> {
            self.record(Call::Media(command.describe()))
        }

        fn want_media_quiet(&self, quiet: bool) {
            let _ = self.record(Call::WantMediaQuiet(quiet));
        }

        fn settle_media_quiet(&self) {
            let _ = self.record(Call::SettleMediaQuiet);
        }

        fn selected_text(&self) -> Result<Option<String>, DesktopError> {
            self.record(Call::SelectedText)?;
            Ok(self.selection.clone())
        }

        fn copy_text(&self, text: &str) -> Result<(), DesktopError> {
            self.record(Call::CopyText(text.to_string()))
        }

        fn secure_input_active(&self) -> bool {
            self.secure_input
        }

        fn has_text_target(&self) -> bool {
            !self.no_text_target
        }
    }
}
