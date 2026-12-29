//! The Windows clipboard behind [`crate::paste`]'s traits: one item in as
//! many formats as the app that copied it offered.

use super::input;
use crate::error::MacosError;
use crate::paste::{ClipboardSnapshot, KeystrokeSynthesizer, Pasteboard, PLAIN_TEXT_TYPE, SNAPSHOT_BUDGET_BYTES};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_C, VK_CONTROL, VK_V};

const CF_TEXT: u32 = 1;
const CF_OEMTEXT: u32 = 7;
const CF_UNICODETEXT: u32 = 13;
const CF_LOCALE: u32 = 16;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const CF_HDROP: u32 = 15;
/// Where the formats programs register by name start.
const REGISTERED: u32 = 0xC000;

/// Told to Windows when putting an old clipboard back: it was already in the
/// Win+V history, and would otherwise appear there again after every dictation.
const NOT_FOR_HISTORY: &str = "ExcludeClipboardContentFromMonitorProcessing";

/// Windows keeps other programs out while the clipboard is open, but not the
/// other threads of this one.
static IN_USE: Mutex<()> = Mutex::new(());

/// The clipboard, open; closed when it goes.
struct Open {
    _turn: MutexGuard<'static, ()>,
}

impl Open {
    /// Another program holds it for a moment now and then; that is waited out.
    fn new() -> Option<Open> {
        let turn = IN_USE.lock().unwrap_or_else(PoisonError::into_inner);
        for _ in 0..25 {
            // SAFETY: paired with the `CloseClipboard` of `Drop`.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Open { _turn: turn });
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        tracing::warn!("otro programa tiene ocupado el portapapeles");
        None
    }

    /// The bytes held in `format`. Only for formats kept in global memory.
    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open, so the handle stays valid while the
        // locked memory is copied; `GlobalSize` bounds the copy.
        unsafe {
            let handle = GetClipboardData(format).ok()?;
            let memory = HGLOBAL(handle.0);
            let size = GlobalSize(memory);
            let source = GlobalLock(memory).cast::<u8>();
            if source.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(source, size).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    fn put(&self, format: u32, bytes: &[u8]) -> Result<(), MacosError> {
        // SAFETY: the memory is allocated with the size written into it;
        // `SetClipboardData` takes it over, and only if it refuses is it freed.
        unsafe {
            let memory =
                GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).map_err(|_| MacosError::PasteboardWriteFailed)?;
            let target = GlobalLock(memory).cast::<u8>();
            if target.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err(MacosError::PasteboardWriteFailed);
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
                let _ = GlobalFree(Some(memory));
                return Err(MacosError::PasteboardWriteFailed);
            }
        }
        Ok(())
    }

    fn text(&self) -> Option<String> {
        let units: Vec<u16> =
            self.bytes(CF_UNICODETEXT)?.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
        let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
        Some(String::from_utf16_lossy(&units[..end]))
    }

    fn put_text(&self, text: &str) -> Result<(), MacosError> {
        let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.put(CF_UNICODETEXT, &bytes)
    }

    fn empty(&self) -> Result<(), MacosError> {
        // SAFETY: the clipboard is open.
        unsafe { EmptyClipboard() }.map_err(|_| MacosError::PasteboardWriteFailed)
    }

    fn formats(&self) -> Vec<u32> {
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            // SAFETY: the clipboard is open; zero starts and ends the list.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                return formats;
            }
            formats.push(format);
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by this value and closed once.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Whether `format` is worth keeping: held in global memory, and not one
/// Windows derives by itself from another that is kept.
fn kept(format: u32) -> bool {
    matches!(format, CF_UNICODETEXT | CF_DIB | CF_DIBV5 | CF_HDROP) || format >= REGISTERED
}

/// The name `format` is kept under: registered ones by theirs, because their
/// number is only good until Windows restarts.
fn kind_of(format: u32) -> Option<String> {
    match format {
        CF_UNICODETEXT => Some(PLAIN_TEXT_TYPE.to_string()),
        format if format < REGISTERED => Some(format!("#{format}")),
        format => {
            let mut name = [0u16; 256];
            // SAFETY: a live buffer with its own length.
            let length = unsafe { GetClipboardFormatNameW(format, &mut name) };
            (length > 0).then(|| String::from_utf16_lossy(&name[..length as usize]))
        }
    }
}

fn format_of(kind: &str) -> Option<u32> {
    if let Some(number) = kind.strip_prefix('#') {
        return number.parse().ok();
    }
    // SAFETY: registering a name that already exists returns its number.
    let format = unsafe { RegisterClipboardFormatW(&HSTRING::from(kind)) };
    (format != 0).then_some(format)
}

/// The real clipboard.
pub struct SystemPasteboard;

impl Pasteboard for SystemPasteboard {
    fn snapshot(&self) -> ClipboardSnapshot {
        let Some(clipboard) = Open::new() else { return ClipboardSnapshot::default() };
        let mut total = 0usize;
        let mut representations = Vec::new();
        for format in clipboard.formats() {
            debug_assert!(!matches!(format, CF_TEXT | CF_OEMTEXT | CF_LOCALE) || !kept(format));
            if !kept(format) {
                continue;
            }
            let Some(kind) = kind_of(format) else { continue };
            if kind == PLAIN_TEXT_TYPE {
                if let Some(text) = clipboard.text() {
                    representations.push((kind, text.into_bytes()));
                }
                continue;
            }
            // OLE's own bookkeeping points into the program that copied; put
            // back by anyone else it would only mislead.
            if matches!(kind.as_str(), "DataObject" | "Ole Private Data") {
                continue;
            }
            let Some(bytes) = clipboard.bytes(format) else { continue };
            total += bytes.len();
            if total > SNAPSHOT_BUDGET_BYTES {
                tracing::warn!(total, "el portapapeles es demasiado grande para guardarlo entero; se guarda su texto");
                return clipboard.text().map(|text| ClipboardSnapshot::text(&text)).unwrap_or_default();
            }
            representations.push((kind, bytes));
        }
        ClipboardSnapshot::new(vec![representations])
    }

    fn restore(&self, snapshot: &ClipboardSnapshot) -> Result<(), MacosError> {
        let clipboard = Open::new().ok_or(MacosError::PasteboardWriteFailed)?;
        clipboard.empty()?;
        for (kind, bytes) in snapshot.items().iter().flatten() {
            if kind == PLAIN_TEXT_TYPE {
                clipboard.put_text(&String::from_utf8_lossy(bytes))?;
            } else if let Some(format) = format_of(kind) {
                clipboard.put(format, bytes)?;
            }
        }
        if let Some(format) = format_of(NOT_FOR_HISTORY).filter(|_| !snapshot.is_empty()) {
            let _ = clipboard.put(format, &[0]);
        }
        Ok(())
    }

    fn read_string(&self) -> Option<String> {
        Open::new()?.text()
    }

    fn write_string(&self, text: &str) -> Result<(), MacosError> {
        let clipboard = Open::new().ok_or(MacosError::PasteboardWriteFailed)?;
        clipboard.empty()?;
        clipboard.put_text(text)
    }

    fn change_count(&self) -> isize {
        // SAFETY: a plain query.
        unsafe { GetClipboardSequenceNumber() as isize }
    }

    fn clear(&self) {
        if let Some(clipboard) = Open::new() {
            let _ = clipboard.empty();
        }
    }
}

/// The real keyboard: Ctrl+V and Ctrl+C.
pub struct SystemKeystrokeSynthesizer;

impl KeystrokeSynthesizer for SystemKeystrokeSynthesizer {
    fn synthesize_cmd_v(&self) -> Result<(), MacosError> {
        input::press(&[VK_CONTROL], VK_V)
    }

    fn synthesize_cmd_c(&self) -> Result<(), MacosError> {
        input::press(&[VK_CONTROL], VK_C)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the real clipboard (and puts back what was there) — run by hand"]
    fn the_real_clipboard_keeps_text_and_rich_formats() {
        let before = SystemPasteboard.snapshot();
        let rich = ClipboardSnapshot::new(vec![vec![
            (PLAIN_TEXT_TYPE.to_string(), "hola, mañana 🎙".as_bytes().to_vec()),
            ("HTML Format".to_string(), b"<b>hola</b>".to_vec()),
        ]]);
        SystemPasteboard.restore(&rich).unwrap();
        let read = SystemPasteboard.snapshot();
        let count = SystemPasteboard.change_count();
        let text = SystemPasteboard.read_string();
        let unchanged = SystemPasteboard.change_count() == count;
        SystemPasteboard.restore(&before).unwrap();

        assert_eq!(text.as_deref(), Some("hola, mañana 🎙"));
        assert!(unchanged, "reading is not a change");
        let html = read.items()[0].iter().find(|(kind, _)| kind == "HTML Format").unwrap();
        assert!(html.1.starts_with(b"<b>hola</b>"));
    }
}
