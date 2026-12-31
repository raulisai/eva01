//! Reading the picture with the OCR that comes with Windows: on this
//! computer, in the languages the person has installed.

use super::capture::Capture;
use super::line;
use crate::scene::{Element, Rect};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// The lines of text in `capture`, where they are on the screen.
pub(super) fn read(capture: &Capture) -> windows::core::Result<Vec<Element>> {
    super::com();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let (w, h) = capture.size();
    if w.max(h) as u32 > OcrEngine::MaxImageDimension()? {
        // Too big at double size: read it as it is.
        return match Capture::area(capture.rect, 1) {
            Some(plain) if capture.scale > 1 => read(&plain),
            _ => Ok(Vec::new()),
        };
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&capture.pixels)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
    let mut lines = Vec::new();
    for found in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, 0f32, 0f32);
        for word in found.Words()? {
            let r = word.BoundingRect()?;
            (left, top) = (left.min(r.X), top.min(r.Y));
            (right, bottom) = (right.max(r.X + r.Width), bottom.max(r.Y + r.Height));
        }
        let scale = capture.scale as f32;
        let rect = Rect {
            x: capture.rect.x + (left / scale) as i32,
            y: capture.rect.y + (top / scale) as i32,
            w: ((right - left) / scale) as i32,
            h: ((bottom - top) / scale) as i32,
        };
        lines.push(line(found.Text()?.to_string(), rect));
    }
    Ok(lines)
}
