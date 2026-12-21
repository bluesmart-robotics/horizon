//! What the game's threads share: the hooks (client thread) say which window to show and
//! where, the capture thread publishes its picture, and the draw helper (render thread) reads
//! both. Plain data only, so the helper, which is compiled inside the game's render crate,
//! needs none of this crate's dependencies.
use crate::panel::Panel;
use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// One picture of the window: `width * height * 4` bytes, blue, green, red and an unused
/// byte for each pixel, rows from the top.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Counts up with every picture, so the helper uploads each one once.
    pub serial: u64,
}

/// What the capture thread is asked for: `generation` changes with every `show`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub generation: u64,
    /// Part of the window's title, in lower case.
    pub title: String,
}

#[derive(Default)]
struct State {
    panel: Option<Panel>,
    target: Option<Target>,
    frame: Option<Arc<Frame>>,
    generation: u64,
    serial: u64,
    /// What the capture thread last had to say (no such window, minimised), for `status`.
    note: Option<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The draw helper's GPU objects. Their types are the game's own wgpu's, which this crate
/// can't name: the helper keeps them here as a box and takes them back by downcasting.
static GPU: Mutex<Option<Box<dyn Any + Send>>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    f(guard.get_or_insert_with(State::default))
}

/// Show the window whose title holds `title` on `panel`, in place of the one shown.
pub fn show(title: &str, panel: Panel) {
    state(|s| {
        s.generation += 1;
        s.panel = Some(panel);
        s.target = Some(Target {
            generation: s.generation,
            title: title.to_lowercase(),
        });
        s.frame = None;
        s.note = None;
    });
}

/// Take the panel away.
pub fn hide() {
    state(|s| {
        s.generation += 1;
        s.panel = None;
        s.target = None;
        s.frame = None;
        s.note = None;
    });
}

/// Whether a panel is shown: the frame then keeps its depth for it.
pub fn active() -> bool {
    state(|s| s.panel.is_some())
}

pub fn target() -> Option<Target> {
    state(|s| s.target.clone())
}

/// A picture for the target of `generation`; one for a target since replaced is dropped.
pub fn publish(generation: u64, width: u32, height: u32, bgra: Vec<u8>) {
    if width == 0 || height == 0 || bgra.len() != width as usize * height as usize * 4 {
        return;
    }
    state(|s| {
        if s.target
            .as_ref()
            .is_some_and(|t| t.generation == generation)
        {
            s.serial += 1;
            s.frame = Some(Arc::new(Frame {
                width,
                height,
                bgra,
                serial: s.serial,
            }));
            s.note = None;
        }
    });
}

/// Why there is no picture, for the target of `generation`.
pub fn note(generation: u64, why: String) {
    state(|s| {
        if s.target
            .as_ref()
            .is_some_and(|t| t.generation == generation)
        {
            s.note = Some(why);
        }
    });
}

pub fn last_note() -> Option<String> {
    state(|s| s.note.clone())
}

/// What the helper draws this frame: the panel's corners in the world (top left, bottom left,
/// bottom right, top right) and the newest picture. Nothing until the first picture came.
pub fn drawn() -> Option<([[f64; 3]; 4], Arc<Frame>)> {
    state(|s| {
        let frame = s.frame.clone()?;
        let aspect = f64::from(frame.width) / f64::from(frame.height);
        Some((s.panel?.corners(aspect), frame))
    })
}

/// The helper's GPU objects, kept between frames.
pub fn gpu() -> MutexGuard<'static, Option<Box<dyn Any + Send>>> {
    GPU.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The state is one per process: one test walks through it.
    #[test]
    fn a_picture_reaches_the_helper_only_for_the_window_shown() {
        let panel = Panel::facing([0.0; 3], 0.0, 3.0, 4.0);
        hide();
        assert!(!active() && drawn().is_none() && target().is_none());

        show("Notepad", panel);
        let first = target().unwrap();
        assert_eq!(first.title, "notepad");
        // Shown, but nothing to draw before the first picture.
        assert!(active() && drawn().is_none());
        // A picture whose bytes don't match its size is refused.
        publish(first.generation, 2, 1, vec![0; 7]);
        assert!(drawn().is_none());
        publish(first.generation, 2, 1, vec![9; 8]);
        let (corners, frame) = drawn().unwrap();
        assert_eq!((frame.width, frame.height, frame.bgra.len()), (2, 1, 8));
        // Twice as wide as high: 4 blocks by 2.
        assert_eq!(corners[0][1] - corners[1][1], 2.0);

        // Another window: the old one's picture goes, and a late one from it is dropped.
        show("Paint", panel);
        assert!(drawn().is_none());
        publish(first.generation, 2, 1, vec![9; 8]);
        assert!(drawn().is_none());
        note(first.generation, "late".into());
        assert_eq!(last_note(), None);
        let second = target().unwrap();
        note(second.generation, "no window".into());
        assert_eq!(last_note().as_deref(), Some("no window"));
        publish(second.generation, 1, 1, vec![1; 4]);
        let newer = drawn().unwrap().1;
        assert!(newer.serial > frame.serial);
        assert_eq!(last_note(), None);

        hide();
        assert!(!active() && drawn().is_none());
    }
}
