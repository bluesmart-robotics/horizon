//! The DualSense's motion sensors, read from the input reports the output thread already drains
//! (docs/controllers.md "Gyro aim"). Gilrs has no sensor events, so this is the one thing the
//! crate reads from the pad for the game.
//!
//! The layout is the Linux kernel's `dualsense_input_report` (`hid-playstation.c`) and SDL's
//! `PS5StatePacketCommon_t`: after the report ID (USB 0x01) or the ID and a tag byte (Bluetooth
//! 0x31), the gyro's three signed 16-bit rates are at 15, the accelerometer's at 21 and the
//! sensors' clock at 27, in thirds of a microsecond. The axes are SDL's: X to the pad's right, Y
//! up through its face, Z towards the player, each rate by the right-hand rule, so a positive
//! pitch (X) points the pad up and a positive yaw (Y) turns it left.
use std::sync::{Arc, Mutex, PoisonError};

const GYRO: usize = 15;
const ACCEL: usize = 21;
const CLOCK: usize = 27;
/// The clock's ticks in a second.
const CLOCK_HZ: f32 = 3_000_000.0;
/// Reports further apart than this aren't joined: the pad slept, or the thread didn't read.
const GAP: f32 = 0.1;

/// One reading of the sensors, as the pad sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Pitch, yaw, roll: counts of the gyro's rate.
    pub gyro: [i16; 3],
    pub accel: [i16; 3],
    pub clock: u32,
}

/// The sensors of a full input report: USB's 0x01 (64 bytes) or Bluetooth's 0x31 (78). The
/// simple Bluetooth report 0x01, 10 bytes long, has none.
pub fn sample(report: &[u8]) -> Option<Sample> {
    let state = match report {
        [0x01, state @ ..] if report.len() >= 64 => state,
        [0x31, _, state @ ..] if report.len() >= 78 => state,
        _ => return None,
    };
    let three =
        |at: usize| [0, 2, 4].map(|i| i16::from_le_bytes([state[at + i], state[at + i + 1]]));
    Some(Sample {
        gyro: three(GYRO),
        accel: three(ACCEL),
        clock: u32::from_le_bytes(state[CLOCK..CLOCK + 4].try_into().ok()?),
    })
}

/// The feature report with the factory's calibration, and its length with the ID.
pub const CALIBRATION_REPORT: u8 = 0x05;
pub const CALIBRATION_LEN: usize = 41;

/// Degrees per second in one count of each gyro axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    pub scale: [f32; 3],
}

impl Calibration {
    /// Without the pad's own: 2048 degrees per second over the 16-bit range
    /// (`hid-playstation.c`'s `DS_GYRO_RANGE` over `S16_MAX`).
    pub const NOMINAL: Calibration = Calibration {
        scale: [2048.0 / 32767.0; 3],
    };

    /// From feature report 0x05, as the kernel's `dualsense_get_calibration_data` reads it:
    /// three biases, then each axis turned at a known speed both ways (plus, minus), then that
    /// speed both ways. An axis whose pair doesn't give a scale near the nominal one keeps the
    /// nominal one (the kernel's fallback for clone pads with an empty report).
    pub fn parse(report: &[u8]) -> Calibration {
        if report.len() < CALIBRATION_LEN || report[0] != CALIBRATION_REPORT {
            return Calibration::NOMINAL;
        }
        let at = |i: usize| f32::from(i16::from_le_bytes([report[i], report[i + 1]]));
        let speed_2x = at(19) + at(21);
        let mut scale = Calibration::NOMINAL.scale;
        for (axis, scale) in scale.iter_mut().enumerate() {
            let (bias, plus, minus) = (at(1 + 2 * axis), at(7 + 4 * axis), at(9 + 4 * axis));
            let counts = (plus - bias).abs() + (minus - bias).abs();
            let own = speed_2x / counts;
            if counts > 0.0 && (*scale * 0.5..=*scale * 2.0).contains(&own) {
                *scale = own;
            }
        }
        Calibration { scale }
    }

    /// Degrees per second.
    pub fn rates(&self, gyro: [i16; 3]) -> [f32; 3] {
        [0, 1, 2].map(|i| f32::from(gyro[i]) * self.scale[i])
    }
}

/// How long the pad has to lie still before its rates are taken as the gyro's offset.
const STILL_SECONDS: f32 = 1.0;
/// Still: every axis within this band, degrees per second, for that long. A resting pad's
/// noise is a few counts (a count is 0.06); a hand, however steady, shakes more.
const STILL_BAND: f32 = 0.6;
/// An offset further out than this isn't one: the pad is turning evenly (a swivel chair).
const OFFSET_MAX: f32 = 5.0;

/// A stretch of readings that may be the pad at rest.
#[derive(Clone, Copy, Debug, Default)]
struct Still {
    seconds: f32,
    count: f32,
    sum: [f32; 3],
    low: [f32; 3],
    high: [f32; 3],
}

impl Still {
    /// The mean rate once the pad has been still for long enough, starting over then and
    /// whenever a reading leaves the band.
    fn add(&mut self, rates: [f32; 3], seconds: f32) -> Option<[f32; 3]> {
        if self.count == 0.0 {
            self.low = rates;
            self.high = rates;
        }
        for i in 0..3 {
            self.low[i] = self.low[i].min(rates[i]);
            self.high[i] = self.high[i].max(rates[i]);
            self.sum[i] += rates[i];
        }
        self.count += 1.0;
        self.seconds += seconds;
        if (0..3).any(|i| self.high[i] - self.low[i] > STILL_BAND) {
            *self = Still::default();
            return None;
        }
        if self.seconds < STILL_SECONDS {
            return None;
        }
        let mean = self.sum.map(|sum| sum / self.count);
        *self = Still::default();
        mean.iter().all(|m| m.abs() <= OFFSET_MAX).then_some(mean)
    }
}

/// Adds the gyro's rates up into how far the pad turned.
#[derive(Clone, Debug)]
pub struct Tracker {
    calibration: Calibration,
    last_clock: Option<u32>,
    /// The gyro's rates at rest, measured whenever the pad lies still.
    offset: [f32; 3],
    still: Still,
    turned: [f32; 3],
}

impl Default for Tracker {
    fn default() -> Self {
        Tracker::new(Calibration::NOMINAL)
    }
}

impl Tracker {
    pub fn new(calibration: Calibration) -> Self {
        Tracker {
            calibration,
            last_clock: None,
            offset: [0.0; 3],
            still: Still::default(),
            turned: [0.0; 3],
        }
    }

    /// A pad was opened: its calibration, and nothing carried over from the last one.
    pub fn opened(&mut self, calibration: Calibration) {
        *self = Tracker::new(calibration);
    }

    /// Reading stopped or the pad went: the next reading starts a new stretch, and what was
    /// turned and not yet taken is dropped. The offset stays, as it is the pad's.
    pub fn pause(&mut self) {
        self.last_clock = None;
        self.still = Still::default();
        self.turned = [0.0; 3];
    }

    /// The next reading: its rates over the time since the one before.
    pub fn feed(&mut self, sample: Sample) {
        let last = self.last_clock.replace(sample.clock);
        let Some(last) = last else {
            return;
        };
        let seconds = sample.clock.wrapping_sub(last) as f32 / CLOCK_HZ;
        if seconds <= 0.0 || seconds > GAP {
            self.still = Still::default();
            return;
        }
        let rates = self.calibration.rates(sample.gyro);
        if let Some(offset) = self.still.add(rates, seconds) {
            self.offset = offset;
        }
        for i in 0..3 {
            self.turned[i] += (rates[i] - self.offset[i]) * seconds;
        }
    }

    /// Degrees the pad turned since the last call: pitch (up), yaw (left), roll.
    pub fn take(&mut self) -> [f32; 3] {
        std::mem::take(&mut self.turned)
    }
}

/// The tracker the output thread feeds and the game takes from.
#[derive(Clone, Debug, Default)]
pub struct Shared(Arc<Mutex<Tracker>>);

impl Shared {
    pub fn with<R>(&self, f: impl FnOnce(&mut Tracker) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A USB report whose state block holds `gyro` and `clock`.
    fn usb(gyro: [i16; 3], clock: u32) -> [u8; 64] {
        let mut report = [0; 64];
        report[0] = 0x01;
        for (i, rate) in gyro.iter().enumerate() {
            report[1 + 15 + 2 * i..][..2].copy_from_slice(&rate.to_le_bytes());
        }
        report[1 + 27..][..4].copy_from_slice(&clock.to_le_bytes());
        report
    }

    #[test]
    fn the_sensors_sit_where_the_kernel_reads_them() {
        // hid-playstation.c's dualsense_input_report: six axes, a sequence number, four
        // button bytes and four reserved ones come first, so gyro[3] starts at 15, accel[3]
        // at 21 and sensor_timestamp at 27. USB data starts after the ID, Bluetooth's after
        // the ID and a tag.
        let mut report = [0u8; 78];
        report[0] = 0x31;
        report[2 + 15..2 + 21].copy_from_slice(&[0x34, 0x12, 0xfe, 0xff, 0x00, 0x80]);
        report[2 + 21..2 + 27].copy_from_slice(&[1, 0, 2, 0, 3, 0]);
        report[2 + 27..2 + 31].copy_from_slice(&[0x78, 0x56, 0x34, 0x12]);
        let read = sample(&report).unwrap();
        assert_eq!(read.gyro, [0x1234, -2, i16::MIN]);
        assert_eq!(read.accel, [1, 2, 3]);
        assert_eq!(read.clock, 0x1234_5678);
        assert_eq!(sample(&usb([7, 8, 9], 5)).unwrap().gyro, [7, 8, 9]);
        // Bluetooth's simple report shares USB's ID and has no sensors; nor has a cut one.
        assert_eq!(sample(&[0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(sample(&report[..77]), None);
        assert_eq!(sample(&[]), None);
    }

    #[test]
    fn calibration_follows_the_pads_report() {
        // A pad that read 8860 counts either way at 540 degrees per second on pitch and yaw
        // (1080 / 17720 a count), with a bias of 10 that shifts both readings, and whose roll
        // pair is empty, as on a clone: that axis keeps the nominal scale.
        let mut report = [0u8; 41];
        report[0] = 0x05;
        let mut put = |at: usize, v: i16| report[at..at + 2].copy_from_slice(&v.to_le_bytes());
        put(1, 10);
        put(7, 8870);
        put(9, -8850);
        put(11, 8860);
        put(13, -8860);
        put(19, 540);
        put(21, 540);
        let calibration = Calibration::parse(&report);
        let per_count = 1080.0 / 17720.0;
        assert!((calibration.scale[0] - per_count).abs() < 1e-6);
        assert!((calibration.scale[1] - per_count).abs() < 1e-6);
        assert_eq!(calibration.scale[2], 2048.0 / 32767.0);
        // Another report, or a short one, is no calibration.
        report[0] = 0x20;
        assert_eq!(Calibration::parse(&report), Calibration::NOMINAL);
        assert_eq!(Calibration::parse(&[0x05; 12]), Calibration::NOMINAL);
    }

    /// A tracker where a count is a degree per second.
    fn tracker() -> Tracker {
        Tracker::new(Calibration { scale: [1.0; 3] })
    }

    #[test]
    fn rates_add_up_over_the_pads_clock() {
        // 90 degrees per second of yaw for 4 ms steps, a quarter of a second in all: 22.5
        // degrees, whatever the thread's own timing was.
        let mut t = tracker();
        for step in 0..=62u32 {
            t.feed(sample(&usb([0, 90, 0], step * 12_000)).unwrap());
        }
        let turned = t.take();
        assert!((turned[1] - 90.0 * 62.0 * 0.004).abs() < 1e-3, "{turned:?}");
        assert_eq!([turned[0], turned[2]], [0.0, 0.0]);
        // Taken once.
        assert_eq!(t.take(), [0.0; 3]);
    }

    #[test]
    fn the_clock_wraps_and_a_gap_is_not_joined() {
        let mut t = tracker();
        t.feed(sample(&usb([100, 0, 0], u32::MAX - 5_999)).unwrap());
        // 12000 ticks later, past the wrap: 4 ms at 100 degrees per second.
        t.feed(sample(&usb([100, 0, 0], 6_000)).unwrap());
        assert!((t.take()[0] - 0.4).abs() < 1e-4);
        // Two seconds without a report (the pad slept): nothing turns over the gap.
        t.feed(sample(&usb([100, 0, 0], 6_000 + 6_000_000)).unwrap());
        assert_eq!(t.take(), [0.0; 3]);
        t.feed(sample(&usb([100, 0, 0], 6_000 + 6_012_000)).unwrap());
        assert!((t.take()[0] - 0.4).abs() < 1e-4);
    }

    #[test]
    fn a_pad_lying_still_gives_its_offset() {
        // A gyro that reads 2 degrees per second at rest drifts for the first second, then
        // stands still; a turn after that counts from the offset.
        let mut t = tracker();
        let mut clock = 0;
        let mut feed = |t: &mut Tracker, rate: i16, steps: u32| {
            for _ in 0..steps {
                clock += 12_000;
                t.feed(sample(&usb([0, rate, 0], clock)).unwrap());
            }
        };
        feed(&mut t, 2, 300);
        t.take();
        feed(&mut t, 2, 100);
        assert_eq!(t.take(), [0.0; 3]);
        feed(&mut t, 52, 25);
        assert!((t.take()[1] - 50.0 * 25.0 * 0.004).abs() < 1e-3);
    }

    #[test]
    fn a_hand_is_never_taken_for_rest() {
        // Rates that wander by more than the band, around 3 degrees per second, for 4
        // seconds: no offset is taken, so all of it turns the view.
        let mut t = tracker();
        let mut expected = 0.0;
        for step in 0..1000u32 {
            let rate = if step % 2 == 0 { 2 } else { 4 };
            t.feed(sample(&usb([rate, 0, 0], step * 12_000)).unwrap());
            if step > 0 {
                expected += f32::from(rate) * 0.004;
            }
        }
        assert!((t.take()[0] - expected).abs() < 1e-2);
    }

    #[test]
    fn a_pause_drops_what_was_not_taken() {
        let mut t = tracker();
        t.feed(sample(&usb([0, 50, 0], 0)).unwrap());
        t.feed(sample(&usb([0, 50, 0], 12_000)).unwrap());
        t.pause();
        assert_eq!(t.take(), [0.0; 3]);
        // The first reading after it only starts the clock.
        t.feed(sample(&usb([0, 50, 0], 9_000_000)).unwrap());
        assert_eq!(t.take(), [0.0; 3]);
    }
}
