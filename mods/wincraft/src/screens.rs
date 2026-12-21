//! The picture of a screen in the world: where it is, and where a sight line meets it.

/// Screens shown at once: one render pipeline each.
pub const SLOTS: usize = 4;

/// One picture in the world, `width` blocks wide; its height follows the source's shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// The middle of the picture, in blocks.
    pub center: [f64; 3],
    /// Unit vector to the picture's right, as seen from the front.
    pub right: [f64; 3],
    /// Unit vector to the picture's top.
    pub up: [f64; 3],
    pub width: f64,
}

impl Screen {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    /// A screen 4 wide on the south face of the block at (10, 64, 3).
    fn south_screen() -> Screen {
        Screen {
            center: [10.5, 64.5, 4.01],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            width: 4.0,
        }
    }

    #[test]
    fn corners_go_round_from_the_top_left() {
        let [tl, bl, br, tr] = south_screen().corners(0.5);
        assert!(close(tl, [8.5, 65.5, 4.01]));
        assert!(close(bl, [8.5, 63.5, 4.01]));
        assert!(close(br, [12.5, 63.5, 4.01]));
        assert!(close(tr, [12.5, 65.5, 4.01]));
    }

    #[test]
    fn a_sight_line_finds_the_picture_point_it_meets() {
        // Its front plane is z = 4.01, spanning x 8.5..12.5 and y 63.5..65.5.
        let screen = south_screen();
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
}
