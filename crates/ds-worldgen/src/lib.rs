//! World generation as a pipeline of pure stages.
//!
//! The design rule is that a stage is a pure function of (seed, position, inputs) and declares how much
//! of the neighbourhood it reads. That declaration is the proof of parallelism: two chunks can be
//! generated at the same time exactly when their declared neighbourhoods do not overlap, and a chunk
//! generated on its own must be identical to the same chunk generated inside a batch. Both properties
//! are tested rather than assumed.
//!
//! The terrain here is simple on purpose - value noise, a heightmap, stone and dirt and water, a
//! skylight pass - but the per-chunk cost is realistic in shape: every cell of a 16x16x64 column is
//! written, which is what makes the parallel measurement mean something. There is no floating point
//! anywhere: noise is integer arithmetic on a hashed lattice, so a chunk is identical on every machine
//! and every compiler. That is a requirement, not a preference: a differential harness cannot compare
//! worlds that differ by one ulp between machines.

use ds_world::WorkerPool;

/// Chunks are 16 blocks along a side.
pub const SIDE: i32 = 16;
/// Height of the prototype world.
pub const HEIGHT: i32 = 64;
/// Sea level, above which land is dry.
pub const SEA_LEVEL: i32 = 40;

/// Block ids used by the prototype.
pub mod block {
    /// Air.
    pub const AIR: u16 = 0;
    /// Stone.
    pub const STONE: u16 = 1;
    /// Dirt.
    pub const DIRT: u16 = 2;
    /// Grass.
    pub const GRASS: u16 = 3;
    /// Sand.
    pub const SAND: u16 = 4;
    /// Water.
    pub const WATER: u16 = 5;
    /// Bedrock.
    pub const BEDROCK: u16 = 6;
}

/// A chunk coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    /// A position.
    #[must_use]
    pub fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }
}

/// A generated chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub pos: ChunkPos,
    /// Blocks in `y * SIDE * SIDE + z * SIDE + x` order.
    pub blocks: Vec<u16>,
    /// Highest non-air block per column, `z * SIDE + x`.
    pub heightmap: Vec<u8>,
    /// Biome id per column.
    pub biomes: Vec<u8>,
    /// Skylight per block, 0..=15, same order as `blocks`.
    pub light: Vec<u8>,
}

impl Chunk {
    /// A hash of the whole chunk, for comparing runs.
    #[must_use]
    pub fn hash(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(self.pos.x as u64);
        mix(self.pos.z as u64);
        for block in &self.blocks {
            mix(u64::from(*block));
        }
        for height in &self.heightmap {
            mix(u64::from(*height));
        }
        for biome in &self.biomes {
            mix(u64::from(*biome));
        }
        for light in &self.light {
            mix(u64::from(*light));
        }
        hash
    }

    /// The block at a local position.
    #[must_use]
    pub fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
        self.blocks[(y * SIDE * SIDE + z * SIDE + x) as usize]
    }
}

/// How much of the neighbourhood a stage reads, in chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Neighbourhood {
    pub radius: i32,
}

/// The declared neighbourhood of the biome stage: its own chunk only.
pub const BIOME_RADIUS: Neighbourhood = Neighbourhood { radius: 0 };
/// The declared neighbourhood of the terrain stage. Noise is evaluated per world position, so the
/// result is continuous across chunk seams without reading a neighbour: radius 0.
pub const TERRAIN_RADIUS: Neighbourhood = Neighbourhood { radius: 0 };
/// The declared neighbourhood of the skylight stage: its own chunk only.
pub const LIGHT_RADIUS: Neighbourhood = Neighbourhood { radius: 0 };

/// The generator: a seed, and pure stages over it.
#[derive(Debug, Clone, Copy)]
pub struct Generator {
    pub seed: u64,
}

/// A 64-bit hash of a seed and two integers. Deterministic across machines and versions, which a hasher
/// from the standard library does not promise.
#[must_use]
pub fn hash3(seed: u64, x: i32, z: i32) -> u64 {
    let mut value = seed ^ (u64::from(x as u32) << 32) ^ u64::from(z as u32);
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// Value noise on a lattice of `spacing` blocks, in `0..=amplitude`.
///
/// Integer arithmetic with fixed-point smoothstep, so the same inputs give the same output everywhere.
fn value_noise(seed: u64, x: i32, z: i32, spacing: i32, amplitude: i32) -> i32 {
    let cell_x = x.div_euclid(spacing);
    let cell_z = z.div_euclid(spacing);
    let step = (1_i64 << 16) / i64::from(spacing);
    let fx = i64::from(x.rem_euclid(spacing)) * step;
    let fz = i64::from(z.rem_euclid(spacing)) * step;
    let smooth = |t: i64| -> i64 {
        let t = t.clamp(0, 1 << 16);
        (((t * t) >> 16) * (3 * (1 << 16) - 2 * t)) >> 16
    };
    let sx = smooth(fx);
    let sz = smooth(fz);
    let corner = |cx: i32, cz: i32| -> i64 { (hash3(seed, cx, cz) >> 40) as i64 };
    let n00 = corner(cell_x, cell_z);
    let n10 = corner(cell_x + 1, cell_z);
    let n01 = corner(cell_x, cell_z + 1);
    let n11 = corner(cell_x + 1, cell_z + 1);
    let top = n00 * ((1 << 16) - sx) + n10 * sx;
    let bottom = n01 * ((1 << 16) - sx) + n11 * sx;
    let value = (top * ((1 << 16) - sz) + bottom * sz) >> 32;
    ((value * i64::from(amplitude)) >> 24) as i32
}

impl Generator {
    /// A generator for a seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { seed }
    }

    /// Biome for a column: 0 plains, 1 desert, 2 ocean.
    fn biome_at(self, x: i32, z: i32, height: i32) -> u8 {
        if height < SEA_LEVEL - 2 {
            return 2;
        }
        u8::from(value_noise(self.seed ^ 0x5eed_1234, x, z, 64, 100) > 62)
    }

    /// The terrain height of a column, before any block is written.
    fn height_at(self, x: i32, z: i32) -> i32 {
        let coarse = value_noise(self.seed, x, z, 32, 24);
        let fine = value_noise(self.seed ^ 0x1234, x, z, 8, 6);
        (32 + coarse + fine).clamp(2, HEIGHT - 2)
    }

    /// Generate a whole chunk: terrain, then surface decoration, then skylight.
    #[must_use]
    pub fn generate(self, pos: ChunkPos) -> Chunk {
        let cells = (SIDE * SIDE) as usize;
        let mut blocks = vec![block::AIR; cells * HEIGHT as usize];
        let mut heightmap = vec![0u8; cells];
        let mut biomes = vec![0u8; cells];

        // Stage 1: terrain. Each column is independent and reads no other column.
        for z in 0..SIDE {
            for x in 0..SIDE {
                let world_x = pos.x * SIDE + x;
                let world_z = pos.z * SIDE + z;
                let height = self.height_at(world_x, world_z);
                let biome = self.biome_at(world_x, world_z, height);
                let column = (z * SIDE + x) as usize;
                heightmap[column] = height as u8;
                biomes[column] = biome;
                for y in 0..HEIGHT {
                    let id = if y == 0 {
                        block::BEDROCK
                    } else if y < height - 3 {
                        block::STONE
                    } else if y < height {
                        if biome == 1 { block::SAND } else { block::DIRT }
                    } else if y == height {
                        if height <= SEA_LEVEL || biome == 1 {
                            block::SAND
                        } else {
                            block::GRASS
                        }
                    } else if y <= SEA_LEVEL {
                        block::WATER
                    } else {
                        block::AIR
                    };
                    blocks[(y * SIDE * SIDE + z * SIDE + x) as usize] = id;
                }
            }
        }

        // Stage 2: skylight. Straight down each column, decaying by one per block below the surface.
        let mut light = vec![0u8; cells * HEIGHT as usize];
        for z in 0..SIDE {
            for x in 0..SIDE {
                let column = (z * SIDE + x) as usize;
                let top = i32::from(heightmap[column]);
                let mut level = 15_i32;
                for y in (0..HEIGHT).rev() {
                    level = if y > top { 15 } else { (level - 1).max(0) };
                    light[(y * SIDE * SIDE + z * SIDE + x) as usize] = level as u8;
                }
            }
        }

        Chunk {
            pos,
            blocks,
            heightmap,
            biomes,
            light,
        }
    }

    /// Generate many chunks on one thread, in the order given.
    #[must_use]
    pub fn generate_serial(self, positions: &[ChunkPos]) -> Vec<Chunk> {
        positions.iter().map(|pos| self.generate(*pos)).collect()
    }

    /// Generate many chunks across `pool`, one batched job per worker, results sorted by position.
    ///
    /// The batching matters for the same reason it did in the tick: a job per chunk costs more in
    /// channel traffic than a chunk costs to generate at this size.
    #[must_use]
    pub fn generate_parallel(
        self,
        positions: &[ChunkPos],
        pool: &WorkerPool,
        workers: usize,
    ) -> Vec<Chunk> {
        if workers <= 1 || positions.len() < 2 {
            let mut chunks = self.generate_serial(positions);
            chunks.sort_by_key(|chunk| (chunk.pos.z, chunk.pos.x));
            return chunks;
        }
        let workers = workers.min(positions.len());
        let mut batches: Vec<Vec<ChunkPos>> = (0..workers).map(|_| Vec::new()).collect();
        for (index, pos) in positions.iter().enumerate() {
            batches[index % workers].push(*pos);
        }
        let generator = self;
        let jobs = batches
            .into_iter()
            .map(move |batch| {
                let generator = generator;
                move || {
                    batch
                        .into_iter()
                        .map(|pos| generator.generate(pos))
                        .collect::<Vec<Chunk>>()
                }
            })
            .collect::<Vec<_>>();
        let mut chunks: Vec<Chunk> = pool.dispatch(jobs).into_iter().flatten().collect();
        chunks.sort_by_key(|chunk| (chunk.pos.z, chunk.pos.x));
        chunks
    }
}
