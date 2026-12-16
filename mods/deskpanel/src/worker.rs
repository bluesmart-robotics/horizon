//! The capture thread: while a window is asked for, it takes its picture about 20 times a
//! second and publishes it; with none it sleeps.
use crate::shared;
use std::sync::Once;
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(50);
const IDLE: Duration = Duration::from_millis(250);

/// Start the thread, once.
pub fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("deskpanel-capture".into())
            .spawn(run);
        if let Err(error) = spawned {
            eprintln!("deskpanel: no capture thread: {error}");
        }
    });
}

#[cfg(windows)]
fn run() {
    use crate::capture;
    // The window found for a target, kept until the target changes or the window goes.
    let mut found: Option<(u64, isize)> = None;
    loop {
        let started = Instant::now();
        let Some(target) = shared::target() else {
            found = None;
            std::thread::sleep(IDLE);
            continue;
        };
        let handle = match found {
            Some((generation, handle)) if generation == target.generation => Some(handle),
            _ => capture::find(&target.title).map(|window| window.handle),
        };
        let Some(handle) = handle else {
            found = None;
            shared::note(target.generation, "no window with that title".into());
            std::thread::sleep(IDLE);
            continue;
        };
        found = Some((target.generation, handle));
        match capture::picture(handle) {
            Ok((width, height, pixels)) => {
                shared::publish(target.generation, width, height, pixels)
            }
            Err(refusal) => {
                if refusal == capture::Refusal::Gone {
                    found = None;
                }
                shared::note(target.generation, refusal.text());
                std::thread::sleep(IDLE);
            }
        }
        std::thread::sleep(PERIOD.saturating_sub(started.elapsed()));
    }
}

/// Elsewhere there is nothing to capture: the thread says so once per window asked for.
#[cfg(not(windows))]
fn run() {
    let mut told = 0;
    loop {
        let started = Instant::now();
        if let Some(target) = shared::target()
            && target.generation != told
        {
            told = target.generation;
            shared::note(target.generation, "window capture needs Windows".into());
        }
        std::thread::sleep(IDLE.max(PERIOD).saturating_sub(started.elapsed()));
    }
}
