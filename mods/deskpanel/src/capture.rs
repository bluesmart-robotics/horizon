//! Taking a window's picture on Windows. The prototype asks the window to paint itself into a
//! bitmap (`PrintWindow` with `PW_RENDERFULLCONTENT`, which also works for windows drawn by
//! the GPU and for windows that are covered) and reads the bitmap's pixels: one copy through
//! memory per picture, a few tens of pictures a second. Windows Graphics Capture with a
//! texture shared with the game's GPU device is the next step; this file is the part it
//! replaces.
//!
//! Written from Microsoft's documentation of these functions; only compiled for Windows.
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindow,
    IsWindowVisible,
};

/// `PW_CLIENTONLY | PW_RENDERFULLCONTENT`: the client area, composed as it is on screen.
const PRINT_FLAGS: u32 = 0x1 | 0x2;
/// A window larger than this a side isn't captured: a GPU texture's side has a limit.
const MAX_SIDE: i32 = 4096;

/// A top-level window: its handle (as a number, so it can cross threads) and its title.
pub struct Window {
    pub handle: isize,
    pub title: String,
}

/// The visible top-level windows with a title, front to back.
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` is the `Vec` `windows` passes below, alive for the whole enumeration,
        // which calls this on the calling thread.
        let list = unsafe { &mut *(list as *mut Vec<Window>) };
        // SAFETY: `window` is a handle the system just gave; these calls only read it.
        unsafe {
            if IsWindowVisible(window) == 0 {
                return 1;
            }
            let length = GetWindowTextLengthW(window);
            if length <= 0 {
                return 1;
            }
            let mut text = vec![0u16; length as usize + 1];
            let written = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
            if written > 0 {
                list.push(Window {
                    handle: window as isize,
                    title: String::from_utf16_lossy(&text[..written as usize]),
                });
            }
        }
        1
    }
    let mut list: Vec<Window> = Vec::new();
    // SAFETY: the callback matches `WNDENUMPROC`, and `list` outlives the call.
    unsafe { EnumWindows(Some(each), &mut list as *mut Vec<Window> as LPARAM) };
    list
}

/// The frontmost window whose title holds `part` (lower case), whatever the case.
pub fn find(part: &str) -> Option<Window> {
    windows()
        .into_iter()
        .find(|window| window.title.to_lowercase().contains(part))
}

/// Why a window gave no picture.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Gone,
    Minimised,
    Size,
    Failed(&'static str),
}

impl Refusal {
    pub fn text(&self) -> String {
        match self {
            Refusal::Gone => "the window is closed".into(),
            Refusal::Minimised => "the window is minimised".into(),
            Refusal::Size => "the window is empty or larger than 4096 pixels".into(),
            Refusal::Failed(step) => format!("Windows refused {step}"),
        }
    }
}

/// The window's client area now: its width, height and pixels (blue, green, red and an unused
/// byte each, rows from the top).
pub fn picture(handle: isize) -> Result<(u32, u32, Vec<u8>), Refusal> {
    let window = handle as HWND;
    // SAFETY: every call takes the window handle or objects made here; each object made is
    // freed on every path below, and the pixel buffer is as large as the bitmap asked for.
    unsafe {
        if IsWindow(window) == 0 {
            return Err(Refusal::Gone);
        }
        if IsIconic(window) != 0 {
            return Err(Refusal::Minimised);
        }
        let mut area = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(window, &mut area) == 0 {
            return Err(Refusal::Failed("GetClientRect"));
        }
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        if width <= 0 || height <= 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(Refusal::Size);
        }
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return Err(Refusal::Failed("GetDC"));
        }
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let mut result = Err(Refusal::Failed("CreateCompatibleBitmap"));
        if !memory.is_null() && !bitmap.is_null() {
            let before = SelectObject(memory, bitmap);
            let printed = PrintWindow(window, memory, PRINT_FLAGS);
            // The bitmap must not be selected into a device context while its bits are read.
            SelectObject(memory, before);
            result = if printed == 0 {
                Err(Refusal::Failed("PrintWindow"))
            } else {
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = width;
                // Negative: rows from the top.
                info.bmiHeader.biHeight = -height;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                info.bmiHeader.biCompression = BI_RGB;
                let mut pixels = vec![0u8; width as usize * height as usize * 4];
                let rows = GetDIBits(
                    memory,
                    bitmap,
                    0,
                    height as u32,
                    pixels.as_mut_ptr() as *mut c_void,
                    &mut info,
                    DIB_RGB_COLORS,
                );
                if rows == height {
                    Ok((width as u32, height as u32, pixels))
                } else {
                    Err(Refusal::Failed("GetDIBits"))
                }
            };
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !memory.is_null() {
            DeleteDC(memory);
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        result
    }
}
