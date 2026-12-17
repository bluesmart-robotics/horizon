//! Sending the player's clicks, wheel and keys to the window a screen shows.
//!
//! On Windows the input goes as window messages (`PostMessageW`) to the window, or the child
//! window of it, under the point: the game keeps the focus and the player's own mouse stays put.
//! Elsewhere every call does nothing.

use crate::capture::Area;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

impl Button {
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Middle];

    /// A screen hook's GLFW button number (0 left, 1 right, 2 middle).
    pub fn from_glfw(button: i32) -> Option<Self> {
        match button {
            0 => Some(Self::Left),
            1 => Some(Self::Right),
            2 => Some(Self::Middle),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The Windows virtual key (`VK_*`) of a key the window should get as a key press, by vanilla's
/// name for it (`key.keyboard.enter`). Keys that type a character (letters, digits, space,
/// punctuation) have none: their character goes as typed text instead, which keeps the
/// keyboard layout right and doesn't type it twice.
pub fn virtual_key(name: &str) -> Option<u16> {
    let key = name.strip_prefix("key.keyboard.")?;
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    Some(match key {
        "enter" | "keypad.enter" => 0x0D,
        "backspace" => 0x08,
        "tab" => 0x09,
        "delete" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "page.up" => 0x21,
        "page.down" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "left.shift" | "right.shift" => 0x10,
        "left.control" | "right.control" => 0x11,
        "caps.lock" => 0x14,
        "menu" | "application" => 0x5D,
        _ => return None,
    })
}

/// The control character a Ctrl + letter shortcut types (Ctrl+A is 1, Ctrl+C 3, Ctrl+V 22...),
/// which is how text boxes take copy, paste, cut, undo and select-all from typed text.
pub fn control_char(name: &str) -> Option<char> {
    let key = name.strip_prefix("key.keyboard.")?;
    let mut chars = key.chars();
    let letter = chars.next().filter(char::is_ascii_lowercase)?;
    if chars.next().is_some() {
        return None;
    }
    char::from_u32(letter as u32 - 'a' as u32 + 1)
}

/// The `lParam` of a mouse message: two signed 16 bit coordinates, x low.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn point_param(x: i32, y: i32) -> isize {
    (((y as u16 as u32) << 16) | (x as u16 as u32)) as i32 as isize
}

/// The `wParam` of a wheel message: the turn (120 a notch, positive away from the user) high,
/// the held buttons low.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn wheel_param(notches: f64, held: u16) -> usize {
    let delta = (notches * 120.0).round().clamp(-32768.0, 32767.0) as i16;
    (((delta as u16 as u32) << 16) | u32::from(held)) as usize
}

/// The `MK_*` bits of the buttons `held` holds.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn held_bits(held: [bool; 3]) -> u16 {
    let bits = [0x0001, 0x0002, 0x0010];
    held.iter().zip(bits).filter(|(down, _)| **down).map(|(_, bit)| bit).sum()
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, POINT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ChildWindowFromPointEx, IsWindow, PostMessageW, WindowFromPoint,
    };

    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_MBUTTONDOWN: u32 = 0x0207;
    const WM_MBUTTONUP: u32 = 0x0208;
    const WM_MOUSEWHEEL: u32 = 0x020A;
    const WM_MOUSEHWHEEL: u32 = 0x020E;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const WM_CHAR: u32 = 0x0102;
    /// `CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT`.
    const CWP_SKIP: u32 = 0x0001 | 0x0002 | 0x0004;
    const MAPVK_VK_TO_VSC: u32 = 0;

    fn hwnd(handle: u32) -> HWND {
        // Window handles are 32 bit values, sign-extended on 64 bit Windows.
        handle as i32 as isize as HWND
    }

    /// The window under desktop pixel `at` (the deepest child of the source window, or of the
    /// desktop for a monitor) and `at` in its client coordinates.
    fn target(area: &Area, at: [i32; 2]) -> Option<(HWND, POINT)> {
        let screen = POINT { x: at[0], y: at[1] };
        // SAFETY: plain Win32 calls on window handles; a stale handle fails, it isn't undefined.
        unsafe {
            let mut window = match area.window {
                Some(handle) => {
                    let top = hwnd(handle);
                    if IsWindow(top) == 0 {
                        return None;
                    }
                    top
                }
                None => WindowFromPoint(screen),
            };
            if window.is_null() {
                return None;
            }
            for _ in 0..32 {
                let mut local = screen;
                ScreenToClient(window, &mut local);
                let child = ChildWindowFromPointEx(window, local, CWP_SKIP);
                if child.is_null() || child == window {
                    break;
                }
                window = child;
            }
            let mut local = screen;
            ScreenToClient(window, &mut local);
            Some((window, local))
        }
    }

    fn post(window: HWND, message: u32, w: usize, l: isize) {
        // SAFETY: posting to a window that may be gone only fails.
        unsafe {
            PostMessageW(window, message, w, l);
        }
    }

    /// Moves the pointer over `uv` (with `held` buttons down); returns the window that got it.
    pub fn mouse_move(area: &Area, uv: [f64; 2], held: [bool; 3]) -> Option<u32> {
        let (window, at) = target(area, area.point(uv))?;
        post(window, WM_MOUSEMOVE, usize::from(held_bits(held)), point_param(at.x, at.y));
        Some(window as isize as u32)
    }

    pub fn mouse_button(
        area: &Area,
        uv: [f64; 2],
        button: Button,
        down: bool,
        held: [bool; 3],
    ) -> Option<u32> {
        let (window, at) = target(area, area.point(uv))?;
        let message = match (button, down) {
            (Button::Left, true) => WM_LBUTTONDOWN,
            (Button::Left, false) => WM_LBUTTONUP,
            (Button::Right, true) => WM_RBUTTONDOWN,
            (Button::Right, false) => WM_RBUTTONUP,
            (Button::Middle, true) => WM_MBUTTONDOWN,
            (Button::Middle, false) => WM_MBUTTONUP,
        };
        let lparam = point_param(at.x, at.y);
        post(window, WM_MOUSEMOVE, usize::from(held_bits(held)), lparam);
        post(window, message, usize::from(held_bits(held)), lparam);
        Some(window as isize as u32)
    }

    pub fn wheel(area: &Area, uv: [f64; 2], notches: [f64; 2], held: [bool; 3]) {
        let point = area.point(uv);
        let Some((window, _)) = target(area, point) else { return };
        // Wheel messages carry desktop coordinates.
        let lparam = point_param(point[0], point[1]);
        let held = held_bits(held);
        if notches[1] != 0.0 {
            post(window, WM_MOUSEWHEEL, wheel_param(notches[1], held), lparam);
        }
        if notches[0] != 0.0 {
            post(window, WM_MOUSEHWHEEL, wheel_param(notches[0], held), lparam);
        }
    }

    pub fn key(window: u32, vk: u16, down: bool) {
        let window = hwnd(window);
        // SAFETY: a pure table lookup.
        let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } & 0xFF;
        let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5D);
        let mut lparam = 1 | (scan << 16) | (u32::from(extended) << 24);
        if !down {
            lparam |= (1 << 30) | (1 << 31);
        }
        let message = if down { WM_KEYDOWN } else { WM_KEYUP };
        post(window, message, usize::from(vk), lparam as i32 as isize);
    }

    pub fn typed(window: u32, c: char) {
        let window = hwnd(window);
        let mut units = [0u16; 2];
        for unit in c.encode_utf16(&mut units) {
            post(window, WM_CHAR, usize::from(*unit), 1);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn mouse_move(_: &Area, _: [f64; 2], _: [bool; 3]) -> Option<u32> {
        None
    }

    pub fn mouse_button(_: &Area, _: [f64; 2], _: Button, _: bool, _: [bool; 3]) -> Option<u32> {
        None
    }

    pub fn wheel(_: &Area, _: [f64; 2], _: [f64; 2], _: [bool; 3]) {}

    pub fn key(_: u32, _: u16, _: bool) {}

    pub fn typed(_: u32, _: char) {}
}

pub use platform::{key, mouse_button, mouse_move, typed, wheel};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_type_go_as_text_and_the_others_as_key_presses() {
        assert_eq!(virtual_key("key.keyboard.enter"), Some(0x0D));
        assert_eq!(virtual_key("key.keyboard.backspace"), Some(0x08));
        assert_eq!(virtual_key("key.keyboard.page.down"), Some(0x22));
        assert_eq!(virtual_key("key.keyboard.f1"), Some(0x70));
        assert_eq!(virtual_key("key.keyboard.f12"), Some(0x7B));
        assert_eq!(virtual_key("key.keyboard.f25"), None);
        assert_eq!(virtual_key("key.keyboard.a"), None);
        assert_eq!(virtual_key("key.keyboard.space"), None);
        assert_eq!(virtual_key("key.mouse.left"), None);
        // f alone is the letter F, which types.
        assert_eq!(virtual_key("key.keyboard.f"), None);
    }

    #[test]
    fn ctrl_letters_become_their_control_characters() {
        assert_eq!(control_char("key.keyboard.a"), Some('\u{1}'));
        assert_eq!(control_char("key.keyboard.c"), Some('\u{3}'));
        assert_eq!(control_char("key.keyboard.v"), Some('\u{16}'));
        assert_eq!(control_char("key.keyboard.z"), Some('\u{1a}'));
        assert_eq!(control_char("key.keyboard.enter"), None);
        assert_eq!(control_char("key.keyboard.1"), None);
    }

    #[test]
    fn message_parameters_pack_like_win32() {
        // MAKELPARAM(10, 20) and negative coordinates of a monitor left of the main one.
        assert_eq!(point_param(10, 20), 0x0014_000A);
        assert_eq!(point_param(-1, 5) as u32 & 0xFFFF, 0xFFFF);
        assert_eq!((point_param(-1, 5) as u32) >> 16, 5);
        // One notch away from the user: WHEEL_DELTA 120 in the high word; one toward: -120.
        assert_eq!(wheel_param(1.0, 0), 120 << 16);
        assert_eq!(wheel_param(-1.0, 0x0001) as u32, 0xFF88_0001);
        assert_eq!(held_bits([true, false, true]), 0x0011);
    }
}
