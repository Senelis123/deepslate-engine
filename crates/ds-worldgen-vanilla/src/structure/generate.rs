//! One chunk, decorated the way the game decorates it: the terrain, the beard a structure start presses into it, the
//! structure's own pieces, and then the features.
//!
//! The order is the game's and it is load-bearing. The terrain is shaped before anything is placed, so the density
//! evaluation has to know a start exists; the pieces are written at the `underground_structures` step, after the
//! terrain and the carvers and before the features, so a tree is not cut by a corridor and an ore vein does not run
//! through a wall; and the features run over a three-by-three neighbourhood because a feature in a neighbour writes
//! into this chunk.
//!
//! ```no_run
//! # use std::path::Path;
//! # fn run(pack: &Path) -> Result<(), String> {
//! let stages = ds_worldgen_vanilla::generate::VanillaStages::load(pack, 42).map_err(|e| e.to_string())?;
//! let features = ds_worldgen_vanilla::feature_stage::FeatureStage::load(
//!     pack,
//!     &pack.parent().unwrap_or(pack).join("tags/block"),
//!     42,
//!     stages.min_y(),
//!     stages.max_y(),
//! )
//! .map_err(|e| e.to_string())?;
//! let structures =
//!     ds_worldgen_vanilla::structure::StructureStage::load(pack, 42, stages.min_y(), stages.max_y(), Vec::new())
//!         .map_err(|e| e.to_string())?;
//! let decoration = ds_worldgen_vanilla::structure::generate::Decoration {
//!     stages: &stages,
//!     features: &features,
//!     structures: &structures,
//!     carvers: &[],
//!     place_structure: true,
//! };
//! let blocks = decoration.blocks((0, 0));
//! assert_eq!(blocks.len(), 16 * 16 * 384);
//! # Ok(())
//! # }
//! ```

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::block_state::BlockState;
use crate::carving::CarverGeometry;
use crate::feature_stage::{ChunkWorld, FeatureStage, World};
use crate::generate::VanillaStages;
use crate::structure::{BBox, Start, StructureStage};

/// The blocks of a chunk the features write into, held sparsely: a feature can reach into any column of the
/// neighbourhood, and most of the volume is air.
struct Area {
    blocks: BTreeMap<(i32, i32, i32), Option<BlockState>>,
    /// The heightmap the ore features read, filled in one pass when the neighbourhood is built. Scanning the map per
    /// call is what made an early version of this run take an hour instead of ninety seconds.
    tops: BTreeMap<(i32, i32), Option<i32>>,
}

impl Area {
    fn new() -> Self {
        Self {
            blocks: BTreeMap::new(),
            tops: BTreeMap::new(),
        }
    }

    fn fill_tops(&mut self) {
        for ((x, y, z), state) in &self.blocks {
            if state.is_none() {
                continue;
            }
            let entry = self.tops.entry((*x, *z)).or_insert(None);
            if entry.is_none_or(|top| *y > top) {
                *entry = Some(*y);
            }
        }
    }
}

impl World for Area {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        self.blocks.get(&(x, y, z)).cloned().flatten()
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: &BlockState) {
        self.blocks.insert((x, y, z), Some(state.clone()));
        let entry = self.tops.entry((x, z)).or_insert(None);
        if entry.is_none_or(|top| y > top) {
            *entry = Some(y);
        }
    }

    fn top(&self, x: i32, z: i32) -> Option<i32> {
        self.tops.get(&(x, z)).copied().flatten()
    }
}

/// Everything the decoration of a chunk needs, borrowed for the whole run.
#[allow(missing_debug_implementations)]
pub struct Decoration<'a> {
    /// The terrain, the carvers and the biomes.
    pub stages: &'a VanillaStages,
    /// The placed features, in the game's order.
    pub features: &'a FeatureStage,
    /// The structures, with their starts assembled once and kept.
    pub structures: &'a StructureStage,
    /// The two cave carvers the overworld's biomes list, in the order the game draws them.
    pub carvers: &'a [(f32, CarverGeometry)],
    /// Whether the structure is placed at all, which is what makes a with-and-without pair comparable.
    pub place_structure: bool,
}

impl Decoration<'_> {
    /// Every block of one chunk, column-major, the way [`crate::generate::VanillaStages::blocks`] returns them.
    ///
    /// The chunk is decorated as part of its neighbourhood: the beard of every start within reach is pressed into the
    /// terrain of all nine chunks, the pieces are written into whichever of them they cover, and the features of all
    /// nine run before the centre chunk is read back.
    pub fn blocks(&self, chunk: (i32, i32)) -> Vec<Option<BlockState>> {
        let stages = self.stages;
        let min_y = stages.min_y();
        let max_y = stages.max_y();
        let height = usize::try_from(max_y - min_y).expect("inside the span");
        let starts_near = |at: (i32, i32)| -> Vec<Rc<Start>> {
            self.structures
                .starts_near([at.0, at.1], &|x, y, z| stages.biome_at(x, y, z))
        };
        let mut area = Area::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                let neighbour = (chunk.0 + dx, chunk.1 + dz);
                let (mask, _) = stages.mask(neighbour, self.carvers);
                let starts = starts_near(neighbour);
                let beard = if self.place_structure {
                    self.structures.beard(&starts, [neighbour.0, neighbour.1])
                } else {
                    None
                };
                let mut blocks = stages.blocks_with_beard(neighbour, Some(&mask), beard.as_ref());
                let bbox = BBox {
                    min_x: neighbour.0 * 16,
                    min_y,
                    min_z: neighbour.1 * 16,
                    max_x: neighbour.0 * 16 + 15,
                    max_y: max_y - 1,
                    max_z: neighbour.1 * 16 + 15,
                };
                let mut random = ds_noise::legacy::LegacyRandom::new(0);
                {
                    let mut world = ChunkWorld {
                        blocks: &mut blocks,
                        chunk: neighbour,
                        min_y,
                        height,
                    };
                    if self.place_structure {
                        self.structures
                            .place(&mut world, &starts, &bbox, &mut random);
                    }
                }
                for z in 0..16_i32 {
                    for x in 0..16_i32 {
                        for y in min_y..max_y {
                            let at = ((z as usize) * 16 + x as usize) * height
                                + usize::try_from(y - min_y).expect("inside the span");
                            area.blocks.insert(
                                (neighbour.0 * 16 + x, y, neighbour.1 * 16 + z),
                                blocks[at].clone(),
                            );
                        }
                    }
                }
            }
        }
        area.fill_tops();
        // Every biome the chunk holds, sampled on the four-by-four-by-four cells the game's biome storage uses, so
        // the cave biomes that place the dripstone and the glow lichen are in the list too.
        let mut biomes: Vec<String> = Vec::new();
        for y in (min_y..max_y).step_by(4) {
            for z in (0..16_i32).step_by(4) {
                for x in (0..16_i32).step_by(4) {
                    let name = stages.biome_at(chunk.0 * 16 + x, y, chunk.1 * 16 + z);
                    if !biomes.contains(&name) {
                        biomes.push(name);
                    }
                }
            }
        }
        // The game keeps a feature position only where the biome that holds the feature is the biome actually there,
        // which is what stops a dripstone cave's copper being written into the plains above it. Without the filter
        // every biome's features run everywhere, and the union over-places by about five points.
        let biome_at = |x: i32, y: i32, z: i32| Some(stages.biome_at(x, y, z));
        for dz in -1..=1 {
            for dx in -1..=1 {
                self.features.apply_world_biomes_with(
                    (chunk.0 + dx, chunk.1 + dz),
                    &biomes,
                    &mut area,
                    None,
                    &biome_at,
                );
            }
        }
        let mut out = Vec::with_capacity(16 * 16 * height);
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                for y in min_y..max_y {
                    out.push(
                        area.blocks
                            .get(&(chunk.0 * 16 + x, y, chunk.1 * 16 + z))
                            .cloned()
                            .flatten(),
                    );
                }
            }
        }
        out
    }
}
