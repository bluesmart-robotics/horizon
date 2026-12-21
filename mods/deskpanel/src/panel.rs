//! Where the panel stands in the world. Pure geometry, so it is tested without a game.

/// A flat panel standing upright: its centre, the unit vector along its width as seen from the
/// front (the side the player stood on when it was placed), and its width in blocks. Its height
/// follows the picture's shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub centre: [f64; 3],
    pub right: [f64; 3],
    pub width: f64,
}

impl Panel {
    /// A panel `distance` blocks in front of a camera at `camera` looking along `yaw_degrees`
    /// (Minecraft's: 0 looks south, towards +Z, and 90 west, towards -X), centred at the
    /// camera's height and facing it. The camera's pitch doesn't tilt it.
    pub fn facing(camera: [f64; 3], yaw_degrees: f32, distance: f64, width: f64) -> Panel {
        let yaw = f64::from(yaw_degrees).to_radians();
        let forward = [-yaw.sin(), 0.0, yaw.cos()];
        Panel {
            centre: [
                camera[0] + forward[0] * distance,
                camera[1],
                camera[2] + forward[2] * distance,
            ],
            // The viewer's right: west when looking south.
            right: [-yaw.cos(), 0.0, -yaw.sin()],
            width,
        }
    }

    /// The corners for a picture `aspect` times as wide as it is high: top left, bottom left,
    /// bottom right, top right, as seen from the front.
    pub fn corners(&self, aspect: f64) -> [[f64; 3]; 4] {
        let half_width = self.width / 2.0;
        let half_height = if aspect > 0.0 {
            half_width / aspect
        } else {
            half_width
        };
        let at = |side: f64, up: f64| {
            [
                self.centre[0] + self.right[0] * half_width * side,
                self.centre[1] + half_height * up,
                self.centre[2] + self.right[2] * half_width * side,
            ]
        };
        [at(-1.0, 1.0), at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn a_panel_stands_in_front_of_a_player_looking_south() {
        // Looking south (+Z) from (10, 64, 10): the panel is 3 blocks south, and its left edge,
        // as the player sees it, is to the east (+X).
        let panel = Panel::facing([10.0, 64.0, 10.0], 0.0, 3.0, 4.0);
        assert!(close(panel.centre, [10.0, 64.0, 13.0]));
        // 16:9, 4 blocks wide: 2.25 high.
        let [top_left, bottom_left, bottom_right, top_right] = panel.corners(16.0 / 9.0);
        assert!(close(top_left, [12.0, 65.125, 13.0]));
        assert!(close(bottom_left, [12.0, 62.875, 13.0]));
        assert!(close(bottom_right, [8.0, 62.875, 13.0]));
        assert!(close(top_right, [8.0, 65.125, 13.0]));
    }

    #[test]
    fn it_follows_the_yaw_and_ignores_a_bad_aspect() {
        // Looking west (-X): the panel is to the west, its left edge to the south (+Z).
        let panel = Panel::facing([0.0, 70.0, 0.0], 90.0, 2.0, 2.0);
        assert!(close(panel.centre, [-2.0, 70.0, 0.0]));
        let corners = panel.corners(1.0);
        assert!(close(corners[0], [-2.0, 71.0, 1.0]));
        assert!(close(corners[2], [-2.0, 69.0, -1.0]));
        // No picture yet: a square.
        assert!(close(panel.corners(0.0)[0], [-2.0, 71.0, 1.0]));
    }
}
