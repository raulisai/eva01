//! What the person sees while EVA looks and acts: a frame around what she is
//! about to touch, the step in words, and how to stop her. A window over the
//! desktop that lets every click through and stays out of screen captures —
//! hers included, so she never reads her own words.

use crate::pilot::Face;
use crate::scene::Rect;
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, FF_DONTCARE, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, MessageBoxW,
    PostThreadMessageW, RegisterClassW, SetLayeredWindowAttributes, SetWindowDisplayAffinity, ShowWindow, IDYES,
    LWA_COLORKEY, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MSG, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_PAINT, WM_QUIT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Painted where the desktop shows through.
const NOTHING: COLORREF = COLORREF(0x00FF_00FF);
const PANEL: COLORREF = COLORREF(0x0020_1C1A);
const INK: COLORREF = COLORREF(0x00F5_F2F0);
const ACCENT: COLORREF = COLORREF(0x00FF_A64D);

struct Shown {
    message: String,
    footer: &'static str,
    at: Option<Rect>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = const { RefCell::new(Shown { message: String::new(), footer: "", at: None }) };
}

/// The marks on the screen, until dropped.
pub struct Marks {
    thread: u32,
    say: Sender<(String, Option<Rect>)>,
}

impl Marks {
    /// Puts them up, with `footer` under every step ("Esc para detener").
    pub fn start(footer: &'static str) -> Option<Marks> {
        let (say, said) = channel();
        let (ready, started) = channel();
        std::thread::spawn(move || run(footer, &said, &ready));
        started.recv().ok().map(|thread| Marks { thread, say })
    }

    fn wake(&self, message: u32) {
        // SAFETY: a plain message to the thread of the marks.
        unsafe {
            let _ = PostThreadMessageW(self.thread, message, WPARAM(0), LPARAM(0));
        }
    }

    /// Shows a step. See [`Face::show`].
    pub fn put(&self, message: &str, at: Option<Rect>) {
        let _ = self.say.send((message.to_string(), at));
        self.wake(WM_APP);
    }
}

impl Drop for Marks {
    fn drop(&mut self) {
        self.wake(WM_QUIT);
    }
}

impl Face for Marks {
    fn show(&self, message: &str, at: Option<Rect>) {
        self.put(message, at);
    }

    fn confirm(&self, question: &str, why: &str) -> bool {
        let text = HSTRING::from(format!("{question}\n\nTe lo pregunto porque {why}.\n\n¿Lo hago?"));
        // «No» is the default button: a stray Enter must not approve anything.
        let style = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
        // SAFETY: live strings; blocks until answered.
        unsafe { MessageBoxW(None, &text, w!("EVA01 pide permiso"), style) == IDYES }
    }
}

fn run(footer: &'static str, said: &Receiver<(String, Option<Rect>)>, ready: &Sender<u32>) {
    SHOWN.with(|s| s.borrow_mut().footer = footer);
    // SAFETY: the window is made, painted and destroyed on this thread, and
    // its class procedure lives as long as the program.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            lpszClassName: w!("EvaMarks"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let Ok(window) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("EvaMarks"),
            w!("EVA01"),
            WS_POPUP,
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
            None,
            None,
            Some(module.into()),
            None,
        ) else {
            return;
        };
        let _ = SetLayeredWindowAttributes(window, NOTHING, 0, LWA_COLORKEY);
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        let _ = ready.send(GetCurrentThreadId());
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.hwnd.is_invalid() && message.message == WM_APP {
                while let Ok((text, at)) = said.try_recv() {
                    SHOWN.with(|s| {
                        let mut s = s.borrow_mut();
                        s.message = text;
                        s.at = at;
                    });
                }
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(Some(window), None, true);
            } else {
                DispatchMessageW(&message);
            }
        }
        let _ = DestroyWindow(window);
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_PAINT {
        SHOWN.with(|s| paint(window, &s.borrow()));
        return LRESULT(0);
    }
    // SAFETY: everything else gets the usual treatment.
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn paint(window: HWND, shown: &Shown) {
    // SAFETY: every object made here is put back and deleted here, between
    // BeginPaint and EndPaint of this window.
    unsafe {
        let mut job = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut job);
        let nothing = CreateSolidBrush(NOTHING);
        FillRect(dc, &job.rcPaint, nothing);
        let (left, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));

        if let Some(at) = shown.at {
            let pen = CreatePen(PS_SOLID, 4, ACCENT);
            let (old_pen, old_brush) = (SelectObject(dc, pen.into()), SelectObject(dc, nothing.into()));
            let (x, y) = (at.x - left, at.y - top);
            let _ = RoundRect(dc, x - 6, y - 6, x + at.w + 6, y + at.h + 6, 12, 12);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            let _ = DeleteObject(pen.into());
        }

        if !shown.message.is_empty() {
            let font = CreateFontW(
                -19,
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                u32::from(FF_DONTCARE.0),
                w!("Segoe UI"),
            );
            let old_font = SelectObject(dc, font.into());
            let mut text: Vec<u16> = format!("{}\n{}", shown.message, shown.footer).encode_utf16().collect();
            let width = 620.min(GetSystemMetrics(SM_CXSCREEN) - 80);
            let mut area = RECT { left: 0, top: 0, right: width, bottom: 0 };
            DrawTextW(dc, &mut text, &mut area, DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
            let x = (GetSystemMetrics(SM_CXSCREEN) - area.right) / 2 - left;
            // Out of the way of what is being pointed at.
            let y = if shown.at.is_some_and(|r| r.y < 150) { 190 } else { 24 } - top;
            let panel = CreateSolidBrush(PANEL);
            let old_brush = SelectObject(dc, panel.into());
            let _ = RoundRect(dc, x - 20, y - 12, x + area.right + 20, y + area.bottom + 12, 22, 22);
            SelectObject(dc, old_brush);
            let _ = DeleteObject(panel.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, INK);
            let mut area = RECT { left: x, top: y, right: x + area.right, bottom: y + area.bottom };
            DrawTextW(dc, &mut text, &mut area, DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(dc, old_font);
            let _ = DeleteObject(font.into());
        }
        let _ = DeleteObject(nothing.into());
        let _ = EndPaint(window, &job);
    }
}
