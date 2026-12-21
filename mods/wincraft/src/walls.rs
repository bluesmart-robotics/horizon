//! Screen blocks and the walls they make.
//!
//! Each `wincraft:ecran` block faces out of its front (`facing`) and, on a floor or a ceiling,
//! knows where the top of the picture is (`top`). Blocks side by side that face the same way in
//! the same plane make one screen: the largest rectangle they fill. Blocks left over make
//! screens of their own, rectangle by rectangle. The picture keeps its shape inside the
//! rectangle, centred, the blocks' own face showing around it.

use crate::capture::Source;
use crate::screens::Screen;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A block position.
pub type Pos = [i32; 3];

/// A block in a dimension: where a screen block is, or where a choice of window is kept.
pub type Place = (String, Pos);

/// The unit vector a direction name points along (`north` is -z, `up` is +y).
pub fn direction(name: &str) -> Option<[i32; 3]> {
    Some(match name {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "east" => [1, 0, 0],
        "west" => [-1, 0, 0],
        "up" => [0, 1, 0],
        "down" => [0, -1, 0],
        _ => return None,
    })
}

/// The name of a unit direction vector, as the block's properties spell it.
pub fn direction_name(v: [i32; 3]) -> Option<&'static str> {
    Some(match v {
        [0, 0, -1] => "north",
        [0, 0, 1] => "south",
        [1, 0, 0] => "east",
        [-1, 0, 0] => "west",
        [0, 1, 0] => "up",
        [0, -1, 0] => "down",
        _ => return None,
    })
}

/// How steeply (degrees) the player must look down or up for a block put on a floor or a
/// ceiling to lie flat on it; less steep, it stands up and faces the player.
pub const FLAT_PITCH: f32 = 60.0;

/// The `facing` and `top` a block placed against face `face` takes, for a player turned `yaw`
/// degrees (vanilla's: 0 looks south) and `pitch` (positive looks down).
///
/// Against a wall it faces out of the wall, so toward the player. Against a floor or a ceiling
/// it stands up facing the player, as a furnace does, unless the player looks steeply down or
/// up: then it lies flat, its top away from the player on a floor and toward them on a
/// ceiling, so it reads upright either way. A standing block's top is always up (`top` unused).
pub fn placement(face: [i32; 3], yaw: f32, pitch: f32) -> (&'static str, &'static str) {
    let yaw = f64::from(yaw).to_radians();
    let (fx, fz) = (-yaw.sin(), yaw.cos());
    let forward = if fx.abs() > fz.abs() {
        [fx.signum() as i32, 0, 0]
    } else {
        [0, 0, fz.signum() as i32]
    };
    let back = forward.map(|v| -v);
    let flat = match face[1] {
        1 => pitch >= FLAT_PITCH,
        -1 => pitch <= -FLAT_PITCH,
        _ => false,
    };
    let (facing, top) = match (face[1], flat) {
        (0, _) => (face, [0, 0, -1]),
        (_, false) => (back, [0, 0, -1]),
        (1, true) => (face, forward),
        (_, true) => (face, back),
    };
    (
        direction_name(facing).unwrap_or("north"),
        direction_name(top).unwrap_or("north"),
    )
}

/// Which way a screen block shows its picture: out of its front (`normal`), top toward `up`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Facing {
    pub normal: [i32; 3],
    pub up: [i32; 3],
}

impl Facing {
    /// The facing of a block whose `facing` and `top` properties read so.
    pub fn from_properties(facing: &str, top: &str) -> Option<Self> {
        let normal = direction(facing)?;
        let up = if normal[1] == 0 {
            [0, 1, 0]
        } else {
            let up = direction(top)?;
            if up[1] != 0 {
                return None;
            }
            up
        };
        Some(Self { normal, up })
    }

    /// The picture's right, as seen from the front: `up` x `normal`.
    pub fn right(&self) -> [i32; 3] {
        let (a, b) = (self.up, self.normal);
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
}

fn dot(a: [i32; 3], b: [i32; 3]) -> i32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sum(v: [i32; 3]) -> f64 {
    f64::from(v[0] + v[1] + v[2])
}

/// One screen: a rectangle of screen blocks facing the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    pub dimension: String,
    pub facing: Facing,
    /// Blocks across (to the right) and up.
    pub columns: u32,
    pub rows: u32,
    /// The middle of the rectangle's front, a hair in front of it.
    pub center: [f64; 3],
    /// Its blocks, sorted.
    pub blocks: Vec<Pos>,
}

impl Wall {
    /// The picture on this wall for a picture `height / width` of `aspect`: as big as fits in
    /// the rectangle with its shape kept, centred.
    pub fn screen(&self, aspect: f64) -> Screen {
        let (w, h) = (f64::from(self.columns), f64::from(self.rows));
        let width = if aspect.is_finite() && aspect > 0.0 && aspect * w > h {
            h / aspect
        } else {
            w
        };
        Screen {
            center: self.center,
            right: self.facing.right().map(f64::from),
            up: self.facing.up.map(f64::from),
            width,
        }
    }

    /// The window this wall shows: the one most of its blocks were given, the first block's
    /// among equals. `None` when none of its blocks has one.
    pub fn source(&self, saved: &HashMap<Place, Source>) -> Option<Source> {
        let mut counts: Vec<(&Source, usize)> = Vec::new();
        for pos in &self.blocks {
            if let Some(source) = saved.get(&(self.dimension.clone(), *pos)) {
                match counts.iter_mut().find(|(s, _)| *s == source) {
                    Some((_, n)) => *n += 1,
                    None => counts.push((source, 1)),
                }
            }
        }
        // `max_by_key` keeps the last of equals: walk backwards so the first wins.
        counts
            .iter()
            .rev()
            .max_by_key(|(_, n)| *n)
            .map(|(s, _)| (*s).clone())
    }
}

/// The walls the screen blocks `blocks` make, in a fixed order.
pub fn walls(blocks: &BTreeMap<Place, Facing>) -> Vec<Wall> {
    // Group the blocks by dimension, facing and plane, in the plane's own coordinates:
    // `a` along the picture's right, `b` along its up.
    let mut planes: BTreeMap<(String, Facing, i32), BTreeSet<(i32, i32)>> = BTreeMap::new();
    for ((dimension, pos), facing) in blocks {
        let (right, up) = (facing.right(), facing.up);
        planes
            .entry((dimension.clone(), *facing, dot(*pos, facing.normal)))
            .or_default()
            .insert((dot(*pos, right), dot(*pos, up)));
    }
    let mut out = Vec::new();
    for ((dimension, facing, plane), cells) in planes {
        for component in components(&cells) {
            for (a0, b0, a1, b1) in rectangles(component) {
                out.push(wall(&dimension, facing, plane, (a0, b0, a1, b1)));
            }
        }
    }
    out
}

/// The wall covering plane cells `a0..=a1` by `b0..=b1`.
fn wall(dimension: &str, facing: Facing, plane: i32, (a0, b0, a1, b1): (i32, i32, i32, i32)) -> Wall {
    let (normal, up, right) = (facing.normal, facing.up, facing.right());
    // The three are signed unit axes, so a point is the sum of its coordinates along each.
    let at = |a: f64, b: f64, n: f64| [0, 1, 2].map(|i| f64::from(right[i]) * a + f64::from(up[i]) * b + f64::from(normal[i]) * n);
    let mut blocks: Vec<Pos> = (a0..=a1)
        .flat_map(|a| (b0..=b1).map(move |b| (a, b)))
        .map(|(a, b)| [0, 1, 2].map(|i| right[i] * a + up[i] * b + normal[i] * plane))
        .collect();
    blocks.sort_unstable();
    // Block centres sit half a block along each axis's sign from the block's corner; the front
    // is half a block further out along the normal, and the picture 0.01 off it.
    let a = f64::from(a0 + a1) / 2.0 + 0.5 * sum(right);
    let b = f64::from(b0 + b1) / 2.0 + 0.5 * sum(up);
    let n = f64::from(plane) + 0.5 * sum(normal) + 0.51;
    Wall {
        dimension: dimension.to_owned(),
        facing,
        columns: (a1 - a0 + 1) as u32,
        rows: (b1 - b0 + 1) as u32,
        center: at(a, b, n),
        blocks,
    }
}

/// The 4-connected groups of `cells`.
fn components(cells: &BTreeSet<(i32, i32)>) -> Vec<BTreeSet<(i32, i32)>> {
    let mut left = cells.clone();
    let mut out = Vec::new();
    while let Some(start) = left.pop_first() {
        let mut group = BTreeSet::from([start]);
        let mut todo = vec![start];
        while let Some((a, b)) = todo.pop() {
            for next in [(a + 1, b), (a - 1, b), (a, b + 1), (a, b - 1)] {
                if left.remove(&next) {
                    group.insert(next);
                    todo.push(next);
                }
            }
        }
        out.push(group);
    }
    out
}

/// `cells` cut into rectangles, biggest first: `(a0, b0, a1, b1)`, inclusive.
fn rectangles(mut cells: BTreeSet<(i32, i32)>) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    while !cells.is_empty() {
        let rect = largest_rectangle(&cells);
        let (a0, b0, a1, b1) = rect;
        for a in a0..=a1 {
            for b in b0..=b1 {
                cells.remove(&(a, b));
            }
        }
        out.push(rect);
    }
    out
}

/// The largest rectangle `cells` fill (the top one, then the left one, among equals).
fn largest_rectangle(cells: &BTreeSet<(i32, i32)>) -> (i32, i32, i32, i32) {
    let a_min = cells.iter().map(|c| c.0).min().unwrap_or(0);
    let a_max = cells.iter().map(|c| c.0).max().unwrap_or(0);
    let b_min = cells.iter().map(|c| c.1).min().unwrap_or(0);
    let b_max = cells.iter().map(|c| c.1).max().unwrap_or(0);
    let width = (a_max - a_min + 1) as usize;
    // Rows from the top down; `heights[i]` counts filled cells straight up from this row.
    let mut heights = vec![0usize; width];
    let mut best = (0usize, (a_min, b_max, a_min, b_max));
    for b in (b_min..=b_max).rev() {
        for (i, h) in heights.iter_mut().enumerate() {
            *h = if cells.contains(&(a_min + i as i32, b)) { *h + 1 } else { 0 };
        }
        // Largest rectangle under the histogram, with a stack of rising bars.
        let mut stack: Vec<usize> = Vec::new();
        for i in 0..=width {
            let h = if i < width { heights[i] } else { 0 };
            while let Some(&top) = stack.last() {
                if heights[top] <= h {
                    break;
                }
                stack.pop();
                let left = stack.last().map_or(0, |&s| s + 1);
                let area = heights[top] * (i - left);
                if area > best.0 {
                    let rows = heights[top] as i32;
                    best = (
                        area,
                        (a_min + left as i32, b, a_min + i as i32 - 1, b + rows - 1),
                    );
                }
            }
            stack.push(i);
        }
    }
    best.1
}

/// The window chosen for each screen block, as kept in the world's file: one line per block,
/// `dimension x y z source`.
pub fn save_sources(saved: &HashMap<Place, Source>) -> String {
    let mut lines: Vec<String> = saved
        .iter()
        .map(|((dimension, [x, y, z]), source)| format!("{dimension} {x} {y} {z} {}", source.text()))
        .collect();
    lines.sort();
    let mut text = String::from("# WinCraft : la fenêtre de chaque bloc d'écran\n");
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

pub fn load_sources(text: &str) -> HashMap<Place, Source> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.trim().splitn(5, ' ');
            let dimension = parts.next()?.to_owned();
            let mut pos = [0; 3];
            for v in &mut pos {
                *v = parts.next()?.parse().ok()?;
            }
            let source = Source::parse(parts.next()?)?;
            Some(((dimension, pos), source))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = "minecraft:overworld";

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    fn south() -> Facing {
        Facing::from_properties("south", "north").unwrap()
    }

    fn blocks(list: &[(Pos, Facing)]) -> BTreeMap<Place, Facing> {
        list.iter().map(|(p, f)| ((D.to_owned(), *p), *f)).collect()
    }

    #[test]
    fn a_wall_block_reads_left_to_right_for_the_player_in_front() {
        // A block facing south (+z): the player stands south of it looking north, where east
        // (+x) is to their right.
        let facing = south();
        assert_eq!(facing.right(), [1, 0, 0]);
        let walls = walls(&blocks(&[([10, 64, 3], facing)]));
        assert_eq!(walls.len(), 1);
        assert!(close(walls[0].center, [10.5, 64.5, 4.01]));
        let screen = walls[0].screen(1.0);
        let [tl, bl, br, tr] = screen.corners(1.0);
        assert!(close(tl, [10.0, 65.0, 4.01]));
        assert!(close(bl, [10.0, 64.0, 4.01]));
        assert!(close(br, [11.0, 64.0, 4.01]));
        assert!(close(tr, [11.0, 65.0, 4.01]));
    }

    #[test]
    fn floors_and_ceilings_read_upright_for_the_player_who_placed_them() {
        // Looking steeply down and north (yaw 180) at a floor: it lies flat, its top north and
        // its right east.
        let (facing, top) = placement([0, 1, 0], 180.0, 80.0);
        assert_eq!((facing, top), ("up", "north"));
        let floor = Facing::from_properties(facing, top).unwrap();
        assert_eq!(floor.right(), [1, 0, 0]);
        // Looking steeply up at a ceiling while facing north, east is still to the right.
        let (facing, top) = placement([0, -1, 0], 180.0, -80.0);
        let ceiling = Facing::from_properties(facing, top).unwrap();
        assert_eq!(ceiling.right(), [1, 0, 0]);
    }

    #[test]
    fn a_block_stands_up_facing_the_player_unless_they_look_steeply_down() {
        // Put on the ground while looking ahead to the north: it stands, facing south, back at
        // the player.
        assert_eq!(placement([0, 1, 0], 180.0, 30.0).0, "south");
        // Under a ceiling, looking a little up to the east: it faces west.
        assert_eq!(placement([0, -1, 0], -90.0, -20.0).0, "west");
        // Against a wall it faces out of the wall, whatever the look.
        assert_eq!(placement([-1, 0, 0], 90.0, 80.0).0, "west");
    }

    #[test]
    fn every_facing_points_out_with_its_right_hand_rule() {
        for facing in ["north", "south", "east", "west", "up", "down"] {
            for top in ["north", "south", "east", "west"] {
                let Some(f) = Facing::from_properties(facing, top) else { continue };
                let (r, u) = (f.right(), f.up);
                let out = [
                    r[1] * u[2] - r[2] * u[1],
                    r[2] * u[0] - r[0] * u[2],
                    r[0] * u[1] - r[1] * u[0],
                ];
                assert_eq!(out, f.normal, "{facing} {top}");
            }
        }
        // A floor's top can't point up or down.
        assert!(Facing::from_properties("up", "up").is_none());
    }

    #[test]
    fn blocks_side_by_side_make_one_screen_with_the_picture_fitted_inside() {
        let f = south();
        let list: Vec<(Pos, Facing)> = (0..4)
            .flat_map(|x| (0..2).map(move |y| ([x, 64 + y, 0], f)))
            .collect();
        let walls = walls(&blocks(&list));
        assert_eq!(walls.len(), 1);
        let w = &walls[0];
        assert_eq!((w.columns, w.rows, w.blocks.len()), (4, 2, 8));
        assert!(close(w.center, [2.0, 65.0, 1.01]));
        // A 16:9 picture is limited by the width: 4 wide, 2.25 high would not fit 2 rows, so
        // it is 2 high and 2 / (9/16) wide.
        let s = w.screen(9.0 / 16.0);
        assert!((s.width - 2.0 * 16.0 / 9.0).abs() < 1e-9);
        // A very wide picture takes the whole width.
        assert!((w.screen(0.25).width - 4.0).abs() < 1e-9);
    }

    #[test]
    fn different_facings_planes_and_gaps_make_different_screens() {
        let s = south();
        let n = Facing::from_properties("north", "north").unwrap();
        let list = [
            ([0, 0, 0], s),
            ([1, 0, 0], s),
            ([3, 0, 0], s),  // a gap: its own screen
            ([0, 1, 0], n),  // facing the other way
            ([0, 0, 5], s),  // another plane
        ];
        let walls = walls(&blocks(&list));
        assert_eq!(walls.len(), 4);
        assert!(walls.iter().any(|w| w.blocks == vec![[0, 0, 0], [1, 0, 0]]));
    }

    #[test]
    fn an_l_shape_is_cut_into_its_largest_rectangle_and_the_rest() {
        let f = south();
        // A 3x2 block with one more block sticking up at the left.
        let mut list: Vec<(Pos, Facing)> = (0..3)
            .flat_map(|x| (0..2).map(move |y| ([x, y, 0], f)))
            .collect();
        list.push(([0, 2, 0], f));
        let walls = walls(&blocks(&list));
        assert_eq!(walls.len(), 2);
        assert!(walls.iter().any(|w| (w.columns, w.rows) == (3, 2)));
        assert!(walls.iter().any(|w| w.blocks == vec![[0, 2, 0]]));
    }

    #[test]
    fn a_wall_shows_the_window_most_of_its_blocks_were_given() {
        let f = south();
        let walls = walls(&blocks(&[([0, 0, 0], f), ([1, 0, 0], f), ([2, 0, 0], f)]));
        let mut saved = HashMap::new();
        assert_eq!(walls[0].source(&saved), None);
        saved.insert((D.to_owned(), [0, 0, 0]), Source::Monitor(1));
        saved.insert((D.to_owned(), [1, 0, 0]), Source::Window("MATLAB".into()));
        saved.insert((D.to_owned(), [2, 0, 0]), Source::Window("MATLAB".into()));
        // Elsewhere: not counted.
        saved.insert(("minecraft:the_nether".to_owned(), [0, 0, 0]), Source::Monitor(2));
        assert_eq!(walls[0].source(&saved), Some(Source::Window("MATLAB".into())));
        saved.remove(&(D.to_owned(), [2, 0, 0]));
        // One each: the first block's wins.
        assert_eq!(walls[0].source(&saved), Some(Source::Monitor(1)));
    }

    #[test]
    fn choices_survive_the_save_file() {
        let mut saved = HashMap::new();
        saved.insert((D.to_owned(), [-3, 70, 12]), Source::Window("Figure 1 - MATLAB".into()));
        saved.insert(("minecraft:the_nether".to_owned(), [0, 64, 0]), Source::Monitor(2));
        assert_eq!(load_sources(&save_sources(&saved)), saved);
        assert!(load_sources("garbage\nminecraft:overworld 1 2\n").is_empty());
    }
}
