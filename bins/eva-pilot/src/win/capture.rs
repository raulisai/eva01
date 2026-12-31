//! A picture of the window in front. It stays in memory: nothing here writes
//! it to disk or sends it anywhere.

use super::bounds;
use crate::scene::Rect;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE,
    SRCCOPY,
};

/// The pixels of a window, four bytes each: blue, green, red, unused.
pub struct Capture {
    /// Where on the screen it was taken.
    pub rect: Rect,
    /// How many picture pixels per screen pixel.
    pub scale: i32,
    /// The pixels, row by row from the top.
    pub pixels: Vec<u8>,
}

impl Capture {
    /// The size of the picture.
    pub fn size(&self) -> (i32, i32) {
        (self.rect.w * self.scale, self.rect.h * self.scale)
    }

    /// Takes the picture of `window` as it is seen, at twice its size: small
    /// interface text reads much better that way.
    pub(super) fn of(window: HWND) -> Option<Capture> {
        Capture::area(bounds(window)?, 2)
    }

    /// Takes the picture of an area of the screen, `scale` times its size.
    pub fn area(rect: Rect, scale: i32) -> Option<Capture> {
        let (w, h) = (rect.w * scale, rect.h * scale);
        let mut pixels = vec![0u8; usize::try_from(w).ok()? * usize::try_from(h).ok()? * 4];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: every handle made here is released here, and `pixels` is as
        // big as the bitmap described by `info`.
        let rows = unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let before = SelectObject(memory, bitmap.into());
            let copied = if scale == 1 {
                BitBlt(memory, 0, 0, w, h, Some(screen), rect.x, rect.y, SRCCOPY).is_ok()
            } else {
                SetStretchBltMode(memory, HALFTONE);
                StretchBlt(memory, 0, 0, w, h, Some(screen), rect.x, rect.y, rect.w, rect.h, SRCCOPY).as_bool()
            };
            SelectObject(memory, before);
            let rows = if copied {
                GetDIBits(memory, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS)
            } else {
                0
            };
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            rows
        };
        (rows == h).then_some(Capture { rect, scale, pixels })
    }
}

/// `capture` as a PNG, for a model that sees.
pub fn png(capture: &Capture) -> Option<Vec<u8>> {
    let (w, h) = capture.size();
    let rgb: Vec<u8> = capture.pixels.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header().ok()?.write_image_data(&rgb).ok()?;
    Some(out)
}
