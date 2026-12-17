//! Where the screens hang, and how they are saved.

use crate::capture::Source;

/// Screens a player can hang at once: one render pipeline each.
pub const SLOTS: usize = 4;

/// One screen hanging in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// The dimension it hangs in (`minecraft:overworld`).
    pub dimension: String,
    /// The middle of the picture, in blocks.
    pub center: [f64; 3],
    /// Unit vector to the picture's right, as seen from the front.
    pub right: [f64; 3],
    /// Unit vector to the picture's top.
    pub up: [f64; 3],
    /// Width in blocks; the height follows the source's shape.
    pub width: f64,
    pub source: Source,
}

impl Screen {
    /// A screen on the face `face` of the block at `block`, `width` blocks wide, facing out of
    /// the block. `yaw` (degrees, vanilla's: 0 looks south) turns a screen laid on a floor or a
    /// ceiling so that it reads upright for the player who placed it.
    pub fn on_face(
        dimension: &str,
        block: [i32; 3],
        face: [i32; 3],
        yaw: f32,
        width: f64,
        source: Source,
    ) -> Self {
        let normal = face.map(f64::from);
        let center = [0, 1, 2].map(|i| f64::from(block[i]) + 0.5 + normal[i] * 0.51);
        // The horizontal direction the player looks, snapped to the nearest of the four.
        let yaw = f64::from(yaw).to_radians();
        let (fx, fz) = (-yaw.sin(), yaw.cos());
        let forward = if fx.abs() > fz.abs() {
            [fx.signum(), 0.0, 0.0]
        } else {
            [0.0, 0.0, fz.signum()]
        };
        let up = match face[1] {
            0 => [0.0, 1.0, 0.0],
            1 => forward,
            _ => forward.map(|v| -v),
        };
        let right = cross(up, normal);
        Self {
            dimension: dimension.to_owned(),
            center,
            right,
            up,
            width,
            source,
        }
    }

    /// The picture's corners for a `height / width` of `aspect`: top left, bottom left, bottom
    /// right, top right as seen from the front (the order `PipelineQuad::spanning` maps its uv to).
    pub fn corners(&self, aspect: f64) -> [[f64; 3]; 4] {
        let (hw, hh) = (self.width / 2.0, self.width * aspect / 2.0);
        let at = |sr: f64, su: f64| {
            [0, 1, 2].map(|i| self.center[i] + self.right[i] * sr * hw + self.up[i] * su * hh)
        };
        [at(-1.0, 1.0), at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0)]
    }

    /// Where a sight line from `eye` along `dir` (unit length) meets the front of the picture,
    /// for a `height / width` of `aspect`: its distance and the picture point `uv` ((0, 0) top
    /// left). `None` from behind, edge-on, past `reach`, or off the picture.
    pub fn hit(&self, eye: [f64; 3], dir: [f64; 3], aspect: f64, reach: f64) -> Option<(f64, [f64; 2])> {
        let normal = cross(self.right, self.up);
        let facing = dot(dir, normal);
        if facing >= -1e-6 {
            return None;
        }
        let to_center = [0, 1, 2].map(|i| self.center[i] - eye[i]);
        let distance = dot(to_center, normal) / facing;
        if !(0.0..=reach).contains(&distance) {
            return None;
        }
        let offset = [0, 1, 2].map(|i| eye[i] + dir[i] * distance - self.center[i]);
        let height = self.width * aspect;
        let uv = [
            dot(offset, self.right) / self.width + 0.5,
            0.5 - dot(offset, self.up) / height,
        ];
        uv.iter()
            .all(|t| (0.0..=1.0).contains(t))
            .then_some((distance, uv))
    }

    /// One line of the save file: `dimension;cx;cy;cz;rx;ry;rz;ux;uy;uz;width;source`.
    pub fn line(&self) -> String {
        let numbers: Vec<String> = self
            .center
            .iter()
            .chain(&self.right)
            .chain(&self.up)
            .chain(std::iter::once(&self.width))
            .map(|v| v.to_string())
            .collect();
        format!(
            "{};{};{}",
            self.dimension,
            numbers.join(";"),
            self.source.text()
        )
    }

    pub fn parse_line(line: &str) -> Option<Self> {
        let mut parts = line.splitn(12, ';');
        let dimension = parts.next()?.to_owned();
        let mut numbers = [0.0_f64; 10];
        for slot in &mut numbers {
            *slot = parts.next()?.parse().ok()?;
        }
        let source = Source::parse(parts.next()?)?;
        let width = numbers[9];
        if !(width.is_finite() && width > 0.0) || numbers.iter().any(|v| !v.is_finite()) {
            return None;
        }
        Some(Self {
            dimension,
            center: [numbers[0], numbers[1], numbers[2]],
            right: [numbers[3], numbers[4], numbers[5]],
            up: [numbers[6], numbers[7], numbers[8]],
            width,
            source,
        })
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The unit sight line of a camera turned `yaw` and `pitch` degrees (vanilla's angles: yaw 0
/// looks south, +z; pitch -90 looks straight up).
pub fn sight(yaw: f32, pitch: f32) -> [f64; 3] {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The save file: one line per slot, `-` for an empty one.
pub fn save(screens: &[Option<Screen>; SLOTS]) -> String {
    let mut text = String::from("# WinCraft screens, one per slot\n");
    for screen in screens {
        match screen {
            Some(screen) => text.push_str(&screen.line()),
            None => text.push('-'),
        }
        text.push('\n');
    }
    text
}

pub fn load(text: &str) -> [Option<Screen>; SLOTS] {
    let mut screens: [Option<Screen>; SLOTS] = Default::default();
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    for (slot, line) in screens.iter_mut().zip(lines) {
        *slot = Screen::parse_line(line.trim());
    }
    screens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn a_wall_screen_reads_left_to_right_for_the_player_in_front() {
        // The south face of a block (+z): the player stands south of it looking north, where
        // east (+x) is to their right.
        let screen = Screen::on_face(
            "minecraft:overworld",
            [10, 64, 3],
            [0, 0, 1],
            180.0,
            4.0,
            Source::Monitor(1),
        );
        assert!(close(screen.right, [1.0, 0.0, 0.0]));
        assert!(close(screen.up, [0.0, 1.0, 0.0]));
        assert!(close(screen.center, [10.5, 64.5, 4.01]));
        let [tl, bl, br, tr] = screen.corners(0.5);
        assert!(close(tl, [8.5, 65.5, 4.01]));
        assert!(close(bl, [8.5, 63.5, 4.01]));
        assert!(close(br, [12.5, 63.5, 4.01]));
        assert!(close(tr, [12.5, 65.5, 4.01]));
    }

    #[test]
    fn a_floor_screen_has_its_top_away_from_the_player() {
        // Looking north (yaw 180) at a floor: the top points north (-z), the right east.
        let screen = Screen::on_face("d", [0, 0, 0], [0, 1, 0], 180.0, 2.0, Source::Monitor(1));
        assert!(close(screen.up, [0.0, 0.0, -1.0]));
        assert!(close(screen.right, [1.0, 0.0, 0.0]));
        // Looking up at a ceiling while facing north, east is still to the right.
        let ceiling =
            Screen::on_face("d", [0, 9, 0], [0, -1, 0], 180.0, 2.0, Source::Monitor(1));
        assert!(close(ceiling.right, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn every_wall_faces_out_with_its_right_hand_rule() {
        for face in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
            let s = Screen::on_face("d", [0, 0, 0], face, 0.0, 1.0, Source::Monitor(1));
            // right x up points out of the block, toward the viewer.
            assert!(close(cross(s.right, s.up), face.map(f64::from)));
        }
    }

    #[test]
    fn a_sight_line_finds_the_picture_point_it_meets() {
        // A screen 4 wide, 2 high on the south face of the block at (10, 64, 3): its front plane
        // is z = 4.01, spanning x 8.5..12.5 and y 63.5..65.5.
        let screen = Screen::on_face("d", [10, 64, 3], [0, 0, 1], 180.0, 4.0, Source::Monitor(1));
        let north = sight(180.0, 0.0);
        assert!(close(north, [0.0, 0.0, -1.0]));
        // Straight at the middle from 5 blocks away.
        let (distance, uv) = screen.hit([10.5, 64.5, 9.01], north, 0.5, 32.0).unwrap();
        assert!((distance - 5.0).abs() < 1e-9);
        assert!((uv[0] - 0.5).abs() < 1e-9 && (uv[1] - 0.5).abs() < 1e-9);
        // The top left corner region: one block left of the middle and half a block up.
        let (_, uv) = screen.hit([9.5, 65.0, 9.01], north, 0.5, 32.0).unwrap();
        assert!((uv[0] - 0.25).abs() < 1e-9 && (uv[1] - 0.25).abs() < 1e-9);
        // Off the picture, behind it, too far, or looking away: no hit.
        assert!(screen.hit([14.0, 64.5, 9.01], north, 0.5, 32.0).is_none());
        assert!(screen.hit([10.5, 64.5, 2.0], [0.0, 0.0, 1.0], 0.5, 32.0).is_none());
        assert!(screen.hit([10.5, 64.5, 9.01], north, 0.5, 4.0).is_none());
        assert!(screen.hit([10.5, 64.5, 9.01], sight(0.0, 0.0), 0.5, 32.0).is_none());
        // Looking up (pitch -90) points +y.
        assert!(close(sight(0.0, -90.0), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn screens_survive_the_save_file() {
        let mut screens: [Option<Screen>; SLOTS] = Default::default();
        screens[1] = Some(Screen::on_face(
            "minecraft:the_nether",
            [-3, 70, 12],
            [-1, 0, 0],
            90.0,
            3.5,
            Source::Window("Figure 1; MATLAB".into()),
        ));
        screens[3] = Some(Screen::on_face(
            "minecraft:overworld",
            [0, 64, 0],
            [0, 0, -1],
            0.0,
            6.0,
            Source::Monitor(2),
        ));
        assert_eq!(load(&save(&screens)), screens);
        assert_eq!(load("garbage\n-\n"), <[Option<Screen>; SLOTS]>::default());
    }
}
