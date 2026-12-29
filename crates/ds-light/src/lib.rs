//! Sky light and block light.
//!
//! Two breadth-first propagations over one grid, and the hard part is not the propagation: it is the
//! incremental case. A server relights after every block change, and an incremental relight that is
//! merely close to a full recompute is a bug that shows up months later as a dark patch nobody can
//! explain. So the tests here do not check that the light "looks right": they apply hundreds of random
//! changes and require the incrementally updated arrays to equal a full recompute, byte for byte.
//!
//! The rules implemented:
//!
//! - Sky light is 15 in every cell that can see the sky, and travels down through transparent blocks
//!   without losing a level. Sideways and upwards it loses one level per step.
//! - Block light starts at 15 at an emitter and loses one level per step in every direction.
//! - Opaque blocks hold no light and pass none.
//! - Removal propagates the same way the light arrived: a cell that was fed by a neighbour is cleared
//!   when that neighbour is cleared, and a cell that has its own source is queued to be re-lit.

use std::collections::VecDeque;

/// Air. Transparent, no emission.
pub const AIR: u16 = 0;
/// Stone. Opaque.
pub const STONE: u16 = 1;
/// Glass. Transparent, and it does not attenuate in this model.
pub const GLASS: u16 = 2;
/// A lamp. Transparent and emits full block light.
pub const LAMP: u16 = 3;

/// Chunk side in blocks.
pub const SIDE: i32 = 16;
/// World height in blocks.
pub const HEIGHT: i32 = 64;

/// Whether light passes through a block.
#[must_use]
pub fn is_transparent(block: u16) -> bool {
    matches!(block, AIR | GLASS | LAMP)
}

/// Whether a block emits light, and how much.
#[must_use]
pub fn emission(block: u16) -> u8 {
    if block == LAMP { 15 } else { 0 }
}

/// Which of the two light kinds a queue entry belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sky,
    Block,
}

/// A grid of blocks with both light arrays.
#[derive(Debug, Clone)]
pub struct LightWorld {
    chunks_x: i32,
    chunks_z: i32,
    blocks: Vec<u16>,
    sky: Vec<u8>,
    block_light: Vec<u8>,
}

impl LightWorld {
    /// An empty world of `chunks_x` by `chunks_z` chunks, all air, fully lit from above.
    #[must_use]
    pub fn new(chunks_x: i32, chunks_z: i32) -> Self {
        let size = (chunks_x * SIDE * chunks_z * SIDE * HEIGHT) as usize;
        let mut world = Self {
            chunks_x,
            chunks_z,
            blocks: vec![AIR; size],
            sky: vec![0; size],
            block_light: vec![0; size],
        };
        world.full_relight();
        world
    }

    /// Width in blocks.
    #[must_use]
    pub fn width(&self) -> i32 {
        self.chunks_x * SIDE
    }

    /// Depth in blocks.
    #[must_use]
    pub fn depth(&self) -> i32 {
        self.chunks_z * SIDE
    }

    /// Whether a coordinate is inside the world.
    #[must_use]
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        x >= 0 && y >= 0 && z >= 0 && x < self.width() && y < HEIGHT && z < self.depth()
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((y * self.depth() + z) * self.width() + x) as usize
    }

    /// The block at a position.
    #[must_use]
    pub fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.blocks[self.index(x, y, z)]
    }

    /// The sky light at a position.
    #[must_use]
    pub fn sky(&self, x: i32, y: i32, z: i32) -> u8 {
        self.sky[self.index(x, y, z)]
    }

    /// The block light at a position.
    #[must_use]
    pub fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.block_light[self.index(x, y, z)]
    }

    /// Place a block without touching the light. Used to build a scene before the first relight.
    pub fn set_block_silently(&mut self, x: i32, y: i32, z: i32, block: u16) {
        if !self.contains(x, y, z) {
            return;
        }
        let index = self.index(x, y, z);
        self.blocks[index] = block;
    }

    /// Fill a box with a block, silently.
    pub fn fill(&mut self, from: (i32, i32, i32), to: (i32, i32, i32), block: u16) {
        for y in from.1..=to.1 {
            for z in from.2..=to.2 {
                for x in from.0..=to.0 {
                    self.set_block_silently(x, y, z, block);
                }
            }
        }
    }

    /// A hash of both light arrays, for comparing an incremental result with a full one.
    #[must_use]
    pub fn light_hash(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for value in &self.sky {
            mix(u64::from(*value));
        }
        for value in &self.block_light {
            mix(u64::from(*value));
        }
        hash
    }

    fn get(&self, kind: Kind, index: usize) -> u8 {
        match kind {
            Kind::Sky => self.sky[index],
            Kind::Block => self.block_light[index],
        }
    }

    fn set(&mut self, kind: Kind, index: usize, value: u8) {
        match kind {
            Kind::Sky => self.sky[index] = value,
            Kind::Block => self.block_light[index] = value,
        }
    }

    /// Recompute both light arrays from nothing.
    pub fn full_relight(&mut self) {
        self.sky.iter_mut().for_each(|v| *v = 0);
        self.block_light.iter_mut().for_each(|v| *v = 0);

        // Sky light: every cell that can see the sky is 15, and the column below an opening stays 15
        // until something opaque stops it. Seeding the whole sky and letting the queue spread handles
        // the sideways spill under an overhang.
        let mut queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();
        for z in 0..self.depth() {
            for x in 0..self.width() {
                for y in (0..HEIGHT).rev() {
                    if !is_transparent(self.block(x, y, z)) {
                        break;
                    }
                    let index = self.index(x, y, z);
                    self.sky[index] = 15;
                    queue.push_back((x, y, z, 15));
                }
            }
        }
        self.propagate(Kind::Sky, &mut queue);

        // Block light: every emitter is a source.
        let mut queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();
        for y in 0..HEIGHT {
            for z in 0..self.depth() {
                for x in 0..self.width() {
                    let level = emission(self.block(x, y, z));
                    if level > 0 {
                        let index = self.index(x, y, z);
                        self.block_light[index] = level;
                        queue.push_back((x, y, z, level));
                    }
                }
            }
        }
        self.propagate(Kind::Block, &mut queue);
    }

    /// Spread light from everything in the queue.
    fn propagate(&mut self, kind: Kind, queue: &mut VecDeque<(i32, i32, i32, u8)>) {
        while let Some((x, y, z, level)) = queue.pop_front() {
            if level <= 1 && kind == Kind::Block {
                continue;
            }
            for (dx, dy, dz) in NEIGHBOURS {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if !self.contains(nx, ny, nz) || !is_transparent(self.block(nx, ny, nz)) {
                    continue;
                }
                // Sky light travelling straight down does not lose a level: a shaft stays at 15.
                let next = if kind == Kind::Sky && dy == -1 && level == 15 {
                    15
                } else {
                    level - 1
                };
                let index = self.index(nx, ny, nz);
                if next > self.get(kind, index) {
                    self.set(kind, index, next);
                    queue.push_back((nx, ny, nz, next));
                }
            }
        }
    }

    /// Place a block and relight only what the change can affect.
    ///
    /// Two things can change a cell's light: the block can stop passing light, or it can stop emitting
    /// it. Both have to run the removal pass, or light that the old block fed survives with nothing
    /// feeding it - which a player sees as a wall that glows in the dark.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, block: u16) {
        if !self.contains(x, y, z) {
            return;
        }
        let index = self.index(x, y, z);
        let old_block = self.blocks[index];
        if old_block == block {
            return;
        }
        let old_emission = emission(old_block);
        let new_emission = emission(block);
        self.blocks[index] = block;
        let now_transparent = is_transparent(block);

        for kind in [Kind::Sky, Kind::Block] {
            let mut removals: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();
            let mut relight: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();
            let current = self.get(kind, index);

            let lost_source = match kind {
                // A block placed where light used to be has to give its light up.
                Kind::Sky => !now_transparent && current > 0,
                // Block light is lost when the cell stops emitting, or stops passing light.
                Kind::Block => new_emission < old_emission || (!now_transparent && current > 0),
            };
            if lost_source && current > 0 {
                self.set(kind, index, 0);
                removals.push_back((x, y, z, current));
                self.remove_light(kind, &mut removals, &mut relight);
            }

            // Seed the cell from its own source, then from every neighbour that still holds light.
            let own = if now_transparent {
                match kind {
                    Kind::Sky => self.sky_from_above(x, y, z),
                    Kind::Block => new_emission,
                }
            } else {
                0
            };
            if own > self.get(kind, index) {
                self.set(kind, index, own);
                relight.push_back((x, y, z, own));
            }
            for (dx, dy, dz) in NEIGHBOURS {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if !self.contains(nx, ny, nz) {
                    continue;
                }
                let level = self.get(kind, self.index(nx, ny, nz));
                if level > 0 {
                    relight.push_back((nx, ny, nz, level));
                }
            }
            self.propagate(kind, &mut relight);
        }
    }

    /// What a cell would receive from directly above, for the sky.
    fn sky_from_above(&self, x: i32, y: i32, z: i32) -> u8 {
        if y + 1 >= HEIGHT {
            return 15;
        }
        let above = self.sky[self.index(x, y + 1, z)];
        if above == 15 {
            15
        } else {
            above.saturating_sub(1)
        }
    }

    /// Clear light that was fed by a cell that no longer holds it.
    fn remove_light(
        &mut self,
        kind: Kind,
        removals: &mut VecDeque<(i32, i32, i32, u8)>,
        relight: &mut VecDeque<(i32, i32, i32, u8)>,
    ) {
        while let Some((x, y, z, old)) = removals.pop_front() {
            for (dx, dy, dz) in NEIGHBOURS {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if !self.contains(nx, ny, nz) || !is_transparent(self.block(nx, ny, nz)) {
                    continue;
                }
                let index = self.index(nx, ny, nz);
                let level = self.get(kind, index);
                if level == 0 {
                    continue;
                }
                // This neighbour was fed by us if it is dimmer than we were, or if it is the same
                // brightness and the feed ran straight down (the sky case, where light does not decay).
                let fed_by_us = level < old || (kind == Kind::Sky && dy == -1 && level == old);
                if fed_by_us {
                    self.set(kind, index, 0);
                    removals.push_back((nx, ny, nz, level));
                } else {
                    relight.push_back((nx, ny, nz, level));
                }
            }
        }
    }
}

/// The six axis neighbours.
const NEIGHBOURS: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];
