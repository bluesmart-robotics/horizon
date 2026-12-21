//! The `wincraft:ecran` block: which way it faces when placed, and how the client learns where
//! screen blocks are.
//!
//! The block is declared in `data/wincraft/horizon/block/ecran.json` with two properties,
//! `facing` (out of its front) and `top` (the picture's top, on a floor or a ceiling). Its block
//! entity does nothing on the server; on the client it ticks, and each tick tells
//! [`SEEN`] that the block is still there. That covers every way a block comes and goes (placed,
//! broken, a chunk loading or unloading, single player or a server) without scanning the world.

use crate::walls::{self, Facing, Place, Pos};
use mod_api::{
    BlockEntityClientTickEvent, BlockEntityClientTicksEvent, BlockEntityPart, BlockKey, BlockPart,
    BlockState, ClientHost, LevelHost, StateForPlacementEvent,
};
use std::collections::HashMap;
use std::sync::Mutex;

/// The screen block.
pub const BLOCK_ID: &str = "wincraft:ecran";

/// Ticks a screen block may go unseen before it counts as gone (its chunk unloaded, or the
/// player went to another dimension). Breaking it is told at once by `forget`.
const GRACE_TICKS: u64 = 40;

/// The screen blocks the client has seen lately.
#[derive(Default)]
pub struct Seen {
    pub blocks: HashMap<Place, Block>,
    /// Client ticks counted while the level runs.
    pub tick: u64,
    /// Something came or went since the walls were last worked out.
    pub changed: bool,
    /// The screen block's key, once one has been seen.
    pub key: Option<BlockKey>,
}

#[derive(Clone, Copy)]
pub struct Block {
    pub facing: Facing,
    state: BlockState,
    tick: u64,
}

pub static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// Runs `f` on the seen blocks.
pub fn with_seen<T>(f: impl FnOnce(&mut Seen) -> T) -> T {
    let mut seen = SEEN.lock().unwrap();
    f(seen.get_or_insert_with(Seen::default))
}

impl Seen {
    /// One client tick of the level: blocks not seen for a while are gone.
    pub fn level_ticked(&mut self) {
        self.tick += 1;
        let tick = self.tick;
        let before = self.blocks.len();
        self.blocks.retain(|_, b| b.tick + GRACE_TICKS >= tick);
        self.changed |= self.blocks.len() != before;
    }

    /// The block at `place` was replaced by something else.
    pub fn forget(&mut self, place: &Place) {
        self.changed |= self.blocks.remove(place).is_some();
    }

    pub fn clear(&mut self) {
        self.changed |= !self.blocks.is_empty();
        self.blocks.clear();
    }

    pub fn facings(&self) -> std::collections::BTreeMap<Place, Facing> {
        self.blocks.iter().map(|(p, b)| (p.clone(), b.facing)).collect()
    }
}

/// The block's part: its placement on both sides, its client ticks.
pub struct Ecran;

#[mod_api::horizon_part]
impl BlockPart for Ecran {
    /// Placed against a screen block, it takes that block's facing, so a wall grows by clicking
    /// on the sides of its blocks. Placed elsewhere, it turns toward the player (`walls::placement`).
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let context = event.context;
        let clicked = [context.hit_pos.x, context.hit_pos.y, context.hit_pos.z];
        let (facing, top) = match level.block_state(clicked) {
            Some(state) if level.state_block(state) == Some(BLOCK_ID) => (
                level.state_property(state, "facing")?.to_owned(),
                level.state_property(state, "top").unwrap_or("north").to_owned(),
            ),
            _ => {
                let face = context.face as u8;
                let face = match face {
                    0 => [0, -1, 0],
                    1 => [0, 1, 0],
                    2 => [0, 0, -1],
                    3 => [0, 0, 1],
                    4 => [-1, 0, 0],
                    _ => [1, 0, 0],
                };
                let (facing, top) = walls::placement(face, context.yaw, context.pitch);
                (facing.to_owned(), top.to_owned())
            }
        };
        let state = level.state_with_property(event.state, "facing", &facing)?;
        let state = level.state_with_property(state, "top", &top)?;
        Some(Some(state))
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Ecran {
    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        // The part sits on the screen block's type only.
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        let pos: Pos = event.pos;
        let dimension = host.dimension().to_owned();
        let place = (dimension.clone(), pos);
        let mut seen = SEEN.lock().unwrap();
        let seen = seen.get_or_insert_with(Seen::default);
        let tick = seen.tick;
        if seen.key.is_none() {
            seen.key = Some(event.state.block());
        }
        if let Some(block) = seen.blocks.get_mut(&place)
            && block.state == event.state
        {
            block.tick = tick;
            return;
        }
        // New, or turned: read which way it faces.
        let Some(level) = host.level(&dimension) else { return };
        let facing = level.block_property(host, pos, "facing");
        let top = level.block_property(host, pos, "top");
        let Some(facing) = facing.and_then(|f| Facing::from_properties(&f, top.as_deref().unwrap_or("north"))) else {
            return;
        };
        seen.blocks.insert(place, Block { facing, state: event.state, tick });
        seen.changed = true;
    }
}
