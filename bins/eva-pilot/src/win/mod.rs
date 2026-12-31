//! The Windows side: reading the window in front, and touching it.

mod capture;
mod controls;
mod hands;
mod hooks;
mod marks;
mod ocr;

pub use capture::{png, Capture};
pub use hands::WindowsHands;
pub use hooks::Watch;
pub use marks::Marks;

use crate::pilot::{Eyes, Trouble};
use crate::scene::{Element, Kind, Rect, Scene};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

/// Below this many usable named controls, the app is one that draws itself
/// and the picture is read too.
const FEW_CONTROLS: usize = 8;

/// To be called once, before anything else: real pixels on every monitor.
pub fn prepare() {
    // SAFETY: plain process-wide setup, before any window exists. It fails
    // harmlessly if it was already set.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn com() {
    // SAFETY: initialises COM for this thread; repeated calls are fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn foreground() -> Option<HWND> {
    // SAFETY: a plain query.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then_some(window)
}

/// The visible part of a window, without its invisible resize border.
fn bounds(window: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: a live out-parameter of the size given.
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .or_else(|_| GetWindowRect(window, &mut r))
        .ok()?;
    }
    let rect = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
    (rect.w > 0 && rect.h > 0).then_some(rect)
}

/// When the picture is read as well as the controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Only when the app tells little about itself: the picture takes longer.
    WhenNeeded,
    /// Always: for describing the screen.
    Always,
}

/// Looks at the window in front.
pub struct WindowsEyes(pub Reading);

impl Eyes for WindowsEyes {
    fn look(&self) -> Result<Scene, Trouble> {
        com();
        let window = foreground().ok_or_else(|| Trouble("no hay ninguna ventana al frente".into()))?;
        let app = eva_macos::frontmost_app();
        let scene = Scene {
            program: app.as_ref().and_then(|a| a.bundle_identifier.clone()).unwrap_or_default(),
            title: app.and_then(|a| a.window_title).unwrap_or_default(),
            window: window.0 as isize,
            elements: Vec::new(),
        };
        let controls = controls::read(window).unwrap_or_default();
        let usable = controls.iter().filter(|e| !matches!(e.kind, Kind::Text) && !e.name.trim().is_empty()).count();
        let picture = if self.0 == Reading::Always || usable < FEW_CONTROLS {
            Capture::of(window).and_then(|c| ocr::read(&c).ok()).unwrap_or_default()
        } else {
            Vec::new()
        };
        if controls.is_empty() && picture.is_empty() {
            return Err(Trouble("no puedo leer esta ventana (quizá está abierta como administrador)".into()));
        }
        Ok(scene.assemble(controls, picture))
    }
}

/// A line read from the picture.
fn line(text: String, rect: Rect) -> Element {
    Element {
        kind: Kind::Text,
        name: text,
        value: String::new(),
        rect,
        enabled: true,
        focused: false,
        password: false,
        from_picture: true,
    }
}
