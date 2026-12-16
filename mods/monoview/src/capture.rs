//! Capturing a window or a monitor on a thread of its own, one per screen.
//!
//! The thread grabs the source at the chosen rate, scales the picture down to fit the
//! pipeline's buffer and leaves the newest frame for the render hook to upload.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The largest picture a screen shows; bigger sources are scaled down to fit, keeping their shape.
pub const MAX_WIDTH: u32 = 1280;
pub const MAX_HEIGHT: u32 = 800;
/// The pipeline buffer: a 16 byte header, then the pixels.
pub const BUFFER_BYTES: u32 = 16 + MAX_WIDTH * MAX_HEIGHT * 4;

/// Frames per second every screen captures at (`/monoview fps`).
pub static FPS: AtomicU32 = AtomicU32::new(15);

/// What a screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The visible window whose title contains this text, case ignored (the biggest one if several do).
    Window(String),
    /// A whole monitor, counted from 1.
    Monitor(usize),
}

impl Source {
    /// `monitor 2` is the second monitor; anything else is a piece of a window title.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let mut words = text.split_whitespace();
        if words.next().is_some_and(|w| w.eq_ignore_ascii_case("monitor")) {
            if let Some(n) = words.next().and_then(|n| n.parse::<usize>().ok()) {
                if n >= 1 && words.next().is_none() {
                    return Some(Self::Monitor(n));
                }
            }
        }
        Some(Self::Window(text.to_owned()))
    }

    /// The text `parse` reads back.
    pub fn text(&self) -> String {
        match self {
            Self::Window(title) => title.clone(),
            Self::Monitor(n) => format!("monitor {n}"),
        }
    }
}

/// One captured picture, ready to upload: `width * height` RGBA8 pixels from the top left.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The newest frame of a screen's source, and the thread that makes it.
pub struct Feed {
    source: Source,
    latest: Arc<Mutex<Option<Arc<Frame>>>>,
    generation: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Feed {
    pub fn start(source: Source) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let generation = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (source, latest, generation, stop) =
                (source.clone(), latest.clone(), generation.clone(), stop.clone());
            std::thread::Builder::new()
                .name(format!("monoview {}", source.text()))
                .spawn(move || run(&source, &latest, &generation, &stop))
                .ok()
        };
        Self {
            source,
            latest,
            generation,
            stop,
            thread,
        }
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    /// The newest frame and its number (0 before the first, or while the source is missing).
    pub fn latest(&self) -> (u64, Option<Arc<Frame>>) {
        let frame = self.latest.lock().unwrap().clone();
        (self.generation.load(Ordering::Acquire), frame)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // The thread notices within one frame period; don't wait for it on the game thread.
        drop(self.thread.take());
    }
}

fn run(
    source: &Source,
    latest: &Mutex<Option<Arc<Frame>>>,
    generation: &AtomicU64,
    stop: &AtomicBool,
) {
    let mut missing = false;
    while !stop.load(Ordering::Acquire) {
        let started = Instant::now();
        let frame = grab(source).map(Arc::new);
        // A source that went away shows "no signal" (generation bumped once with no frame).
        if frame.is_some() || !missing {
            missing = frame.is_none();
            *latest.lock().unwrap() = frame;
            generation.fetch_add(1, Ordering::AcqRel);
        }
        let fps = FPS.load(Ordering::Relaxed).clamp(1, 60);
        let period = Duration::from_secs_f64(1.0 / f64::from(fps));
        // When the source is missing, look for it again once a second only.
        let wait = if missing { Duration::from_secs(1) } else { period };
        if let Some(rest) = wait.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

#[cfg_attr(not(feature = "capture"), allow(dead_code))]
/// The size a `width` x `height` picture is shown at: itself, or scaled down to fit
/// `MAX_WIDTH` x `MAX_HEIGHT` with its shape kept.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    if width <= MAX_WIDTH && height <= MAX_HEIGHT {
        return (width, height);
    }
    let scale = f64::min(
        f64::from(MAX_WIDTH) / f64::from(width),
        f64::from(MAX_HEIGHT) / f64::from(height),
    );
    let w = ((f64::from(width) * scale).round() as u32).clamp(1, MAX_WIDTH);
    let h = ((f64::from(height) * scale).round() as u32).clamp(1, MAX_HEIGHT);
    (w, h)
}

/// The titles of the visible windows, biggest first (`/monoview windows`).
#[cfg(feature = "capture")]
pub fn window_titles() -> Vec<String> {
    let Ok(windows) = xcap::Window::all() else {
        return Vec::new();
    };
    let mut found: Vec<(u64, String)> = windows
        .iter()
        .filter(|w| !w.is_minimized().unwrap_or(true))
        .filter_map(|w| {
            let title = w.title().ok()?;
            let area = u64::from(w.width().ok()?) * u64::from(w.height().ok()?);
            (!title.trim().is_empty() && area > 0).then_some((area, title))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, title)| title).collect()
}

#[cfg(not(feature = "capture"))]
pub fn window_titles() -> Vec<String> {
    Vec::new()
}

/// How many monitors there are.
#[cfg(feature = "capture")]
pub fn monitor_count() -> usize {
    xcap::Monitor::all().map(|m| m.len()).unwrap_or(0)
}

#[cfg(not(feature = "capture"))]
pub fn monitor_count() -> usize {
    0
}

#[cfg(feature = "capture")]
fn grab(source: &Source) -> Option<Frame> {
    use xcap::image::{RgbaImage, imageops};
    let image: RgbaImage = match source {
        Source::Monitor(n) => xcap::Monitor::all()
            .ok()?
            .get(n - 1)?
            .capture_image()
            .ok()?,
        Source::Window(needle) => {
            let needle = needle.to_lowercase();
            let windows = xcap::Window::all().ok()?;
            let window = windows
                .iter()
                .filter(|w| !w.is_minimized().unwrap_or(true))
                .filter(|w| {
                    w.title()
                        .is_ok_and(|title| title.to_lowercase().contains(&needle))
                })
                .max_by_key(|w| {
                    u64::from(w.width().unwrap_or(0)) * u64::from(w.height().unwrap_or(0))
                })?;
            window.capture_image().ok()?
        }
    };
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = fit(width, height);
    let image = if (w, h) == (width, height) {
        image
    } else {
        imageops::resize(&image, w, h, imageops::FilterType::Triangle)
    };
    Some(Frame {
        width: w,
        height: h,
        rgba: image.into_raw(),
    })
}

#[cfg(not(feature = "capture"))]
fn grab(_: &Source) -> Option<Frame> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_read_back_as_written() {
        assert_eq!(Source::parse("monitor 2"), Some(Source::Monitor(2)));
        assert_eq!(Source::parse("MONITOR 1"), Some(Source::Monitor(1)));
        assert_eq!(
            Source::parse("monitor 0"),
            Some(Source::Window("monitor 0".into()))
        );
        assert_eq!(
            Source::parse(" Figure 1 "),
            Some(Source::Window("Figure 1".into()))
        );
        assert_eq!(Source::parse("   "), None);
        for source in [Source::Monitor(3), Source::Window("MATLAB R2026a".into())] {
            assert_eq!(Source::parse(&source.text()), Some(source));
        }
    }

    #[test]
    fn big_pictures_shrink_to_fit_with_their_shape() {
        assert_eq!(fit(800, 600), (800, 600));
        assert_eq!(fit(2560, 1600), (1280, 800));
        assert_eq!(fit(3840, 1080), (1280, 360));
        assert_eq!(fit(1000, 4000), (200, 800));
    }

    #[test]
    fn the_buffer_holds_the_biggest_picture_and_obeys_the_pipeline_rules() {
        assert_eq!(BUFFER_BYTES % 16, 0);
        assert!(BUFFER_BYTES <= 16 << 20);
        // Four screens stay under a mod's 64 MiB of buffers.
        assert!(u64::from(BUFFER_BYTES) * 4 <= 64 << 20);
    }
}
