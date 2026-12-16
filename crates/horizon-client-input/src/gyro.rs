//! Gyro aim: turning the controller turns the view (docs/controllers.md "Gyro aim"). The pure
//! half: when it applies and how far the view goes for what the pad turned. The pad's own
//! reading is `horizon_dualsense::motion`.
use crate::gamepad::PadSettings;

/// When the pad's turning turns the view (`gyroAim:`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gyro {
    #[default]
    Off,
    /// Only while an item is in use: a drawn bow, a raised spyglass, a held shield.
    Using,
    Always,
}

impl Gyro {
    pub const ALL: [Gyro; 3] = [Gyro::Off, Gyro::Using, Gyro::Always];

    pub fn name(self) -> &'static str {
        match self {
            Gyro::Off => "off",
            Gyro::Using => "using",
            Gyro::Always => "always",
        }
    }

    pub fn parse(name: &str) -> Self {
        match name.trim() {
            "using" => Gyro::Using,
            "always" => Gyro::Always,
            _ => Gyro::Off,
        }
    }

    /// Whether the pad's turning counts now, `using` an item or not.
    pub fn applies(self, using: bool) -> bool {
        match self {
            Gyro::Off => false,
            Gyro::Using => using,
            Gyro::Always => true,
        }
    }
}

/// View degrees per degree of the pad at the top of the sensitivity setting; the setting is
/// 0..1 as the stick's, and its default, a quarter, turns the view as far as the pad.
pub const SENSITIVITY_SPAN: f32 = 4.0;
pub const DEFAULT_SENSITIVITY: f32 = 0.25;

/// Under this many degrees per second the turn is scaled down towards nothing, so a hand's
/// tremor doesn't shake the crosshair while a slow, deliberate turn still moves it.
pub const TIGHTEN_BELOW: f32 = 2.0;

/// The view turn for what the pad turned over `seconds`: `turned` is degrees of pitch (the
/// pad pointing up) and yaw (the pad turning left), as `horizon_dualsense`'s tracker gives
/// them; the result is `(yaw, pitch)` as `gamepad::look_delta`'s, yaw positive to the right
/// and pitch positive looking down. A spyglass slows it as it does the stick.
pub fn look_delta(
    turned: [f32; 3],
    settings: &PadSettings,
    seconds: f32,
    scoping: bool,
) -> (f32, f32) {
    let [pitch, yaw, _roll] = turned;
    if !(pitch.is_finite() && yaw.is_finite()) || (pitch == 0.0 && yaw == 0.0) {
        return (0.0, 0.0);
    }
    let rate = if seconds > 0.0 {
        (pitch * pitch + yaw * yaw).sqrt() / seconds
    } else {
        TIGHTEN_BELOW
    };
    let tighten = (rate / TIGHTEN_BELOW).min(1.0);
    let scale =
        settings.gyro_sensitivity * SENSITIVITY_SPAN * tighten * if scoping { 0.25 } else { 1.0 };
    let flip = |inverted: bool| if inverted { 1.0 } else { -1.0 };
    (
        yaw * scale * flip(settings.gyro_invert_x),
        pitch * scale * flip(settings.gyro_invert_y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> PadSettings {
        PadSettings::default()
    }

    #[test]
    fn the_view_follows_the_pad_one_to_one_by_default() {
        // The pad turned 3 degrees to the right (yaw is positive to the left) and pointed 2
        // degrees up in a 60 Hz frame: the view turns 3 to the right and 2 up, and pitch is
        // positive looking down.
        let (yaw, pitch) = look_delta([2.0, -3.0, 9.0], &settings(), 1.0 / 60.0, false);
        assert!((yaw - 3.0).abs() < 1e-6 && (pitch + 2.0).abs() < 1e-6);
    }

    #[test]
    fn sensitivity_inversion_and_the_spyglass_scale_it() {
        let mut s = settings();
        s.gyro_sensitivity = 0.5;
        s.gyro_invert_x = true;
        let (yaw, pitch) = look_delta([1.0, 1.0, 0.0], &s, 0.01, false);
        assert!((yaw - 2.0).abs() < 1e-6 && (pitch + 2.0).abs() < 1e-6);
        s.gyro_invert_y = true;
        let (yaw, pitch) = look_delta([1.0, 1.0, 0.0], &s, 0.01, true);
        assert!((yaw - 0.5).abs() < 1e-6 && (pitch - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_tremor_is_damped_and_a_slow_turn_is_not_lost() {
        // Half a degree per second, a quarter of the threshold: a quarter of it goes through.
        let (yaw, _) = look_delta([0.0, -0.005, 0.0], &settings(), 0.01, false);
        assert!((yaw - 0.00125).abs() < 1e-7);
        // At the threshold and above, all of it.
        let (yaw, _) = look_delta([0.0, -0.02, 0.0], &settings(), 0.01, false);
        assert!((yaw - 0.02).abs() < 1e-7);
        // No turn, or a reading that isn't a number, turns nothing.
        assert_eq!(look_delta([0.0; 3], &settings(), 0.01, false), (0.0, 0.0));
        assert_eq!(
            look_delta([f32::NAN, 1.0, 0.0], &settings(), 0.01, false),
            (0.0, 0.0)
        );
    }

    #[test]
    fn the_mode_says_when() {
        assert!(!Gyro::Off.applies(true));
        assert!(Gyro::Using.applies(true) && !Gyro::Using.applies(false));
        assert!(Gyro::Always.applies(false));
        for mode in Gyro::ALL {
            assert_eq!(Gyro::parse(mode.name()), mode);
        }
        // Off unless the file says otherwise.
        assert_eq!(Gyro::parse("sometimes"), Gyro::Off);
        assert_eq!(settings().gyro, Gyro::Off);
    }
}
