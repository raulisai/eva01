//! The mouse and the keyboard. The pointer is moved where it can be seen, and
//! every event carries EVA's mark so [`super::hooks`] knows it is hers.

use super::foreground;
use crate::pilot::{Hands, Trouble};
use crate::scene::Element;
use crate::stop::{Stop, OWN_INPUT};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetSystemMetrics, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// How long the pointer takes to get there: it is meant to be followed.
const GLIDE: Duration = Duration::from_millis(280);
/// How long a program is given to show its window.
const OPENING: Duration = Duration::from_secs(12);

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> Result<(), Trouble> {
    let event = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: OWN_INPUT },
        },
    };
    // SAFETY: one fully initialised event and its real size.
    let sent = unsafe { SendInput(&[event], std::mem::size_of::<INPUT>() as i32) };
    if sent == 1 {
        Ok(())
    } else {
        Err(Trouble("Windows no dejó mover el mouse".into()))
    }
}

/// Puts the pointer on a pixel of the desktop.
fn move_to(x: i32, y: i32) -> Result<(), Trouble> {
    // SAFETY: plain queries.
    let (left, top, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
        )
    };
    // The desktop measured from 0 to 65535, rounded so it lands on the pixel.
    let units = |at: i32, size: i32| ((i64::from(at) * 65_536 + 32_768) / i64::from(size)) as i32;
    mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, units(x - left, w), units(y - top, h), 0)
}

fn still_free(stop: &Stop) -> Result<(), Trouble> {
    match stop.reason() {
        Some(reason) => Err(Trouble(reason.message().into())),
        None => Ok(()),
    }
}

fn in_front(window: isize) -> Result<(), Trouble> {
    if foreground().is_some_and(|w| w.0 as isize == window) {
        Ok(())
    } else {
        Err(Trouble("la ventana ya no está al frente".into()))
    }
}

/// Whether what is under the point belongs to `window` (or to a menu of the
/// same program), and not to something lying on top of it.
fn belongs(window: isize, (x, y): (i32, i32)) -> bool {
    // SAFETY: plain queries over handles.
    unsafe {
        let root = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
        let thread = |w: HWND| GetWindowThreadProcessId(w, None);
        root.0 as isize == window || (!root.is_invalid() && thread(root) == thread(HWND(window as *mut _)))
    }
}

/// Glides the pointer to a point, where the person can see it go.
fn glide((x, y): (i32, i32), stop: &Stop) -> Result<(), Trouble> {
    let mut from = POINT::default();
    // SAFETY: a live out-parameter.
    unsafe { GetCursorPos(&mut from) }.map_err(|e| Trouble(e.message()))?;
    let started = Instant::now();
    loop {
        still_free(stop)?;
        let t = (started.elapsed().as_secs_f32() / GLIDE.as_secs_f32()).min(1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        let at = |a: i32, b: i32| a + ((b - a) as f32 * eased).round() as i32;
        move_to(at(from.x, x), at(from.y, y))?;
        if t >= 1.0 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

/// The real mouse and keyboard.
pub struct WindowsHands;

impl Hands for WindowsHands {
    fn click(&self, window: isize, target: &Element, times: u8, stop: &Stop) -> Result<(), Trouble> {
        let at = target.rect.center();
        in_front(window)?;
        glide(at, stop)?;
        std::thread::sleep(Duration::from_millis(80));
        in_front(window)?;
        if !belongs(window, at) {
            return Err(Trouble("hay otra ventana encima".into()));
        }
        still_free(stop)?;
        for _ in 0..times {
            mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0)?;
            mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0)?;
            std::thread::sleep(Duration::from_millis(60));
        }
        Ok(())
    }

    fn type_text(&self, window: isize, field: &Element, text: &str, stop: &Stop) -> Result<(), Trouble> {
        if !field.focused {
            self.click(window, field, 1, stop)?;
            std::thread::sleep(Duration::from_millis(150));
        }
        in_front(window)?;
        if eva_macos::is_secure_input_enabled() {
            return Err(Trouble("el cursor está en un campo de contraseña".into()));
        }
        still_free(stop)?;
        if !field.value.is_empty() {
            eva_macos::press_combo("ctrl+a").map_err(|e| Trouble(e.to_string()))?;
        }
        still_free(stop)?;
        eva_macos::paste_text(text, eva_macos::DEFAULT_RESTORE_DELAY).map_err(|e| Trouble(e.to_string()))
    }

    fn key(&self, window: isize, key: &str, stop: &Stop) -> Result<(), Trouble> {
        in_front(window)?;
        still_free(stop)?;
        let combo = match key {
            "enter" => "return",
            "arriba" => "up",
            "abajo" => "down",
            "izquierda" => "left",
            "derecha" => "right",
            "suprimir" => "delete",
            other => other,
        };
        eva_macos::press_combo(combo).map_err(|e| Trouble(e.to_string()))
    }

    fn scroll(&self, window: isize, down: bool, stop: &Stop) -> Result<(), Trouble> {
        in_front(window)?;
        let middle = super::bounds(HWND(window as *mut _)).ok_or_else(|| Trouble("no hay ventana".into()))?.center();
        glide(middle, stop)?;
        for _ in 0..5 {
            still_free(stop)?;
            mouse(MOUSEEVENTF_WHEEL, 0, 0, if down { -120 } else { 120 })?;
            std::thread::sleep(Duration::from_millis(40));
        }
        Ok(())
    }

    fn open(&self, app: &str, stop: &Stop) -> Result<(), Trouble> {
        still_free(stop)?;
        let before = foreground();
        eva_macos::open_app(app).map_err(|e| Trouble(e.to_string()))?;
        let started = Instant::now();
        while started.elapsed() < OPENING {
            still_free(stop)?;
            if foreground().is_some() && foreground() != before {
                // The window is up; its contents take a moment more.
                std::thread::sleep(Duration::from_millis(900));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Err(Trouble("no apareció ninguna ventana nueva al frente".into()))
    }
}
