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
    /// Blocks in `(z * SIDE + x) * HEIGHT + y` order: a column is contiguous, which is what lets the
    /// terrain be written with bulk fills instead of one branch per block.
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
        self.blocks[((z * SIDE + x) * HEIGHT + y) as usize]
    }

    /// The skylight at a local position.
    #[must_use]
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        self.light[((z * SIDE + x) * HEIGHT + y) as usize]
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

        // Stage 1: terrain. Each column is independent and reads no other column, and because the
        // storage is column-major every run of one block type is a single contiguous fill.
        for z in 0..SIDE {
            for x in 0..SIDE {
                let world_x = pos.x * SIDE + x;
                let world_z = pos.z * SIDE + z;
                let height = self.height_at(world_x, world_z);
                let biome = self.biome_at(world_x, world_z, height);
                let column = (z * SIDE + x) as usize;
                heightmap[column] = height as u8;
                biomes[column] = biome;
                let base = column * HEIGHT as usize;
                let slice = &mut blocks[base..base + HEIGHT as usize];

                let stone_top = (height - 3).max(1) as usize;
                slice[0] = block::BEDROCK;
                slice[1..stone_top].fill(block::STONE);
                let filler = if biome == 1 { block::SAND } else { block::DIRT };
                slice[stone_top..height as usize].fill(filler);
                let surface = if height <= SEA_LEVEL || biome == 1 {
                    block::SAND
                } else {
                    block::GRASS
                };
                slice[height as usize] = surface;
                let water_top = (SEA_LEVEL + 1).min(HEIGHT) as usize;
                if (height as usize) + 1 < water_top {
                    slice[height as usize + 1..water_top].fill(block::WATER);
                    slice[water_top..].fill(block::AIR);
                } else {
                    slice[height as usize + 1..].fill(block::AIR);
                }
            }
        }

        // Stage 2: skylight. Straight down each column, decaying by one per block below the surface.
        // The above-surface run is one fill of 15; below it the value falls by one per block.
        let mut light = vec![0u8; cells * HEIGHT as usize];
        for z in 0..SIDE {
            for x in 0..SIDE {
                let column = (z * SIDE + x) as usize;
                let top = i32::from(heightmap[column]);
                let base = column * HEIGHT as usize;
                let slice = &mut light[base..base + HEIGHT as usize];
                let sky_from = (top + 1).clamp(0, HEIGHT) as usize;
                slice[sky_from..].fill(15);
                let mut level = 15_i32;
                for y in (0..sky_from).rev() {
                    level = (level - 1).max(0);
                    slice[y] = level as u8;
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

    /// Generate one chunk straight into a store, which owns every chunk's buffers in a handful of
    /// large allocations instead of four allocations per chunk.
    ///
    /// The output is identical to [`Generator::generate`] - a test compares the hashes - because the
    /// arithmetic does not care where the memory came from. What changes is the allocator's job: one
    /// reservation for the whole region instead of four thousand small ones.
    pub fn generate_into(self, pos: ChunkPos, store: &mut RegionStore) {
        let side = SIDE;
        let height = HEIGHT;
        let base = store.base(pos);
        for z in 0..side {
            for x in 0..side {
                let world_x = pos.x * side + x;
                let world_z = pos.z * side + z;
                let terrain_height = self.height_at(world_x, world_z);
                let biome = self.biome_at(world_x, world_z, terrain_height);
                let column = base + ((z * side + x) * height) as usize;
                let column_index = store.column_index(pos, x, z);
                store.heightmap[column_index] = terrain_height as u8;
                store.biomes[column_index] = biome;
                let slice = &mut store.blocks[column..column + height as usize];

                let stone_top = (terrain_height - 3).max(1) as usize;
                slice[0] = block::BEDROCK;
                slice[1..stone_top].fill(block::STONE);
                let filler = if biome == 1 { block::SAND } else { block::DIRT };
                slice[stone_top..terrain_height as usize].fill(filler);
                let surface = if terrain_height <= SEA_LEVEL || biome == 1 {
                    block::SAND
                } else {
                    block::GRASS
                };
                slice[terrain_height as usize] = surface;
                let water_top = (SEA_LEVEL + 1).min(height) as usize;
                if (terrain_height as usize) + 1 < water_top {
                    slice[terrain_height as usize + 1..water_top].fill(block::WATER);
                    slice[water_top..].fill(block::AIR);
                } else {
                    slice[terrain_height as usize + 1..].fill(block::AIR);
                }

                let sky_from = (terrain_height + 1).clamp(0, height) as usize;
                let light_slice = &mut store.light[column..column + height as usize];
                light_slice[sky_from..].fill(15);
                let mut level = 15_i32;
                for y in (0..sky_from).rev() {
                    level = (level - 1).max(0);
                    light_slice[y] = level as u8;
                }
            }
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

/// Integer ceiling division, without depending on an unstable library feature.
fn div_ceil(value: i32, divisor: i32) -> i32 {
    (value + divisor - 1) / divisor
}

/// One region's worth of chunks, in four large allocations instead of four per chunk.
///
/// A region is the unit of parallelism as well as the unit of storage: it owns its buffers outright, so a
/// worker can take one, generate into it, and hand it back without any borrow crossing a thread boundary.
#[derive(Debug)]
pub struct RegionStore {
    chunks_x: i32,
    chunks_z: i32,
    origin_x: i32,
    origin_z: i32,
    blocks: Vec<u16>,
    light: Vec<u8>,
    heightmap: Vec<u8>,
    biomes: Vec<u8>,
}

impl RegionStore {
    fn new(origin_x: i32, origin_z: i32, chunks_x: i32, chunks_z: i32) -> Self {
        let columns = (chunks_x * SIDE * chunks_z * SIDE) as usize;
        Self {
            chunks_x,
            chunks_z,
            origin_x,
            origin_z,
            blocks: vec![0; columns * HEIGHT as usize],
            light: vec![0; columns * HEIGHT as usize],
            heightmap: vec![0; columns],
            biomes: vec![0; columns],
        }
    }

    /// How many chunks the region holds.
    #[must_use]
    pub fn len(&self) -> usize {
        (self.chunks_x * self.chunks_z) as usize
    }

    /// Whether the region holds no chunks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The storage this region uses, in bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.blocks.len() * 2 + self.light.len() + self.heightmap.len() + self.biomes.len()
    }

    /// Whether a chunk belongs to this region.
    #[must_use]
    pub fn owns(&self, pos: ChunkPos) -> bool {
        pos.x >= self.origin_x
            && pos.z >= self.origin_z
            && pos.x < self.origin_x + self.chunks_x
            && pos.z < self.origin_z + self.chunks_z
    }

    fn chunk_index(&self, pos: ChunkPos) -> usize {
        debug_assert!(self.owns(pos), "chunk {pos:?} is not in this region");
        ((pos.z - self.origin_z) * self.chunks_x + (pos.x - self.origin_x)) as usize
    }

    fn base(&self, pos: ChunkPos) -> usize {
        self.chunk_index(pos) * (SIDE * SIDE * HEIGHT) as usize
    }

    fn column_index(&self, pos: ChunkPos, x: i32, z: i32) -> usize {
        (self.chunk_index(pos) * (SIDE * SIDE) as usize) + (z * SIDE + x) as usize
    }

    /// Generate every chunk in the region, on this thread.
    pub fn generate_all(&mut self, generator: Generator) {
        for z in self.origin_z..self.origin_z + self.chunks_z {
            for x in self.origin_x..self.origin_x + self.chunks_x {
                generator.generate_into(ChunkPos::new(x, z), self);
            }
        }
    }
}

/// A grid of region stores: the arena, split into the pieces a worker can own.
#[derive(Debug)]
pub struct ChunkStore {
    chunks_x: i32,
    chunks_z: i32,
    region_chunks: i32,
    regions: Vec<RegionStore>,
}

impl ChunkStore {
    /// Reserve storage for a square of chunks, in regions of `region_chunks` chunks a side.
    #[must_use]
    pub fn new(chunks_x: i32, chunks_z: i32, region_chunks: i32) -> Self {
        let region_chunks = region_chunks.max(1);
        let regions_x = div_ceil(chunks_x, region_chunks);
        let regions_z = div_ceil(chunks_z, region_chunks);
        let mut regions = Vec::with_capacity((regions_x * regions_z) as usize);
        for rz in 0..regions_z {
            for rx in 0..regions_x {
                let origin_x = rx * region_chunks;
                let origin_z = rz * region_chunks;
                let width = region_chunks.min(chunks_x - origin_x);
                let depth = region_chunks.min(chunks_z - origin_z);
                regions.push(RegionStore::new(origin_x, origin_z, width, depth));
            }
        }
        Self {
            chunks_x,
            chunks_z,
            region_chunks,
            regions,
        }
    }

    /// How many chunks the store holds.
    #[must_use]
    pub fn len(&self) -> usize {
        (self.chunks_x * self.chunks_z) as usize
    }

    /// Whether the store holds no chunks at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many regions the store is split into.
    #[must_use]
    pub fn regions(&self) -> usize {
        self.regions.len()
    }

    /// The storage the world actually uses, in bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.regions.iter().map(RegionStore::bytes).sum()
    }

    /// How many chunks a region holds along a side.
    #[must_use]
    pub fn region_chunks(&self) -> i32 {
        self.region_chunks
    }

    fn region_of(&self, pos: ChunkPos) -> usize {
        let rx = pos.x.div_euclid(self.region_chunks);
        let rz = pos.z.div_euclid(self.region_chunks);
        let regions_x = div_ceil(self.chunks_x, self.region_chunks);
        (rz * regions_x + rx) as usize
    }

    fn region_holding(&self, pos: ChunkPos) -> Option<&RegionStore> {
        self.regions.iter().find(|region| region.owns(pos))
    }

    /// The block at a world position inside the stored region.
    #[must_use]
    pub fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
        let pos = ChunkPos::new(x.div_euclid(SIDE), z.div_euclid(SIDE));
        let region = self.region_holding(pos).expect("chunk is inside the store");
        let base = region.base(pos);
        let local = ((z.rem_euclid(SIDE) * SIDE + x.rem_euclid(SIDE)) * HEIGHT + y) as usize;
        region.blocks[base + local]
    }

    /// The skylight at a world position inside the stored region.
    #[must_use]
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        let pos = ChunkPos::new(x.div_euclid(SIDE), z.div_euclid(SIDE));
        let region = self.region_holding(pos).expect("chunk is inside the store");
        let base = region.base(pos);
        let local = ((z.rem_euclid(SIDE) * SIDE + x.rem_euclid(SIDE)) * HEIGHT + y) as usize;
        region.light[base + local]
    }

    /// The height of a column, from the heightmap.
    #[must_use]
    pub fn height_at(&self, x: i32, z: i32) -> u8 {
        let pos = ChunkPos::new(x.div_euclid(SIDE), z.div_euclid(SIDE));
        let region = self.region_holding(pos).expect("chunk is inside the store");
        region.heightmap[region.column_index(pos, x.rem_euclid(SIDE), z.rem_euclid(SIDE))]
    }

    /// A hash of everything stored, comparable with the hashes of individually generated chunks.
    #[must_use]
    pub fn hash(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for region in &self.regions {
            for block in &region.blocks {
                mix(u64::from(*block));
            }
            for light in &region.light {
                mix(u64::from(*light));
            }
            for height in &region.heightmap {
                mix(u64::from(*height));
            }
            for biome in &region.biomes {
                mix(u64::from(*biome));
            }
        }
        hash
    }

    /// Generate every chunk in the store, on this thread.
    pub fn generate_all(&mut self, generator: Generator) {
        for region in &mut self.regions {
            region.generate_all(generator);
        }
    }

    /// Generate every chunk in the store across a pool, one region per job.
    ///
    /// The regions are moved into the jobs and moved back, which is why this needs no lock and no
    /// unsafe code: ownership is the concurrency control, exactly as in the tick prototype.
    pub fn generate_parallel(&mut self, generator: Generator, pool: &ds_world::WorkerPool) {
        if self.regions.len() < 2 {
            self.generate_all(generator);
            return;
        }
        let regions: Vec<RegionStore> = std::mem::take(&mut self.regions);
        let jobs = regions
            .into_iter()
            .map(|mut region| {
                move || {
                    region.generate_all(generator);
                    region
                }
            })
            .collect::<Vec<_>>();
        self.regions = pool.dispatch(jobs);
    }

    /// The region index a chunk falls in, exposed for tests that check the split.
    #[must_use]
    pub fn region_index_of(&self, pos: ChunkPos) -> usize {
        self.region_of(pos)
    }
}
