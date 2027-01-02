//! One chunk, decorated the way the game decorates it: the terrain, the beard a structure start presses into it, the
//! structure's own pieces, and then the features.
//!
//! The order is the game's and it is load-bearing. The terrain is shaped before anything is placed, so the density
//! evaluation has to know a start exists; the pieces are written at the `underground_structures` step, after the
//! terrain and the carvers and before the features, so a tree is not cut by a corridor and an ore vein does not run
//! through a wall; and the features run over a three-by-three neighbourhood because a feature in a neighbour writes
//! into this chunk.
//!
//! ```text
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
//!     place_beard: true,
//!     place_mineshaft: true,
//!     world_seed: 42,
//!     mineshaft_biomes: &[],
//! };
//! let blocks = decoration.blocks((0, 0));
//! assert_eq!(blocks.len(), 16 * 16 * 384);
//! # Ok(())
//! # }
//! ```

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::block_state::BlockState;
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
    /// Every carver the overworld's biomes list, in the order the game draws them.
    pub carvers: &'a [crate::carving::CarverEntry],
    /// Whether the structure is placed at all, which is what makes a with-and-without pair comparable.
    pub place_structure: bool,
    /// Whether the terrain is shaped by the beard of the starts within reach. Turned off on its own, it measures the
    /// beard's own contribution with the pieces still placed.
    pub place_beard: bool,
    /// Whether the mineshaft stage runs, and the world seed and biomes its starts need.
    pub place_mineshaft: bool,
    /// The seed the mineshaft frequency draw is taken from.
    pub world_seed: i64,
    /// The biomes the game lets a mineshaft start in.
    pub mineshaft_biomes: &'a [String],
    /// Every mineshaft start assembled so far, by its chunk: a start's pieces reach far enough that a chunk needs
    /// the starts of its neighbours, and rebuilding them per chunk would cost more than the placement itself.
    pub mineshaft_starts: &'a std::cell::RefCell<
        BTreeMap<(i32, i32), Option<Rc<crate::structure::mineshaft::Mineshaft>>>,
    >,
}

impl Decoration<'_> {
    /// Every block of one chunk, column-major, the way [`crate::generate::VanillaStages::blocks`] returns them.
    ///
    /// The chunk is decorated as part of its neighbourhood: the beard of every start within reach is pressed into the
    /// terrain of all nine chunks, the pieces are written into whichever of them they cover, and the features of all
    /// nine run before the centre chunk is read back.
    pub fn blocks(&self, chunk: (i32, i32)) -> Vec<Option<BlockState>> {
        let height =
            usize::try_from(self.stages.max_y() - self.stages.min_y()).expect("inside the span");
        let mut out = vec![None; 16 * 16 * height];
        self.blocks_into(chunk, &mut out);
        out
    }

    /// The same blocks written into a buffer the caller already holds, column-major and `16 * 16 * height` long,
    /// which is the shape a comparison harness keeps its own chunk in.
    #[allow(clippy::too_many_lines)]
    pub fn blocks_into(&self, chunk: (i32, i32), out: &mut [Option<BlockState>]) {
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
                let (mask, _) = stages.mask_with(neighbour, self.carvers);
                let starts = starts_near(neighbour);
                let beard = if self.place_structure && self.place_beard {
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
                    if self.place_mineshaft {
                        // A start's pieces reach far past its own chunk, and the game places them into whichever
                        // chunk is being generated, so the chunk needs the starts of its neighbours. Each one is
                        // placed with the random the game seeds for this chunk and this structure.
                        for dz in -6..=6 {
                            for dx in -6..=6 {
                                let origin = (neighbour.0 + dx, neighbour.1 + dz);
                                let cached = self.mineshaft_starts.borrow().get(&origin).cloned();
                                let start = match cached {
                                    Some(known) => known,
                                    None => {
                                        let centre = (origin.0 * 16 + 8, 0, origin.1 * 16 + 8);
                                        let biome = stages.biome_at(centre.0, centre.1, centre.2);
                                        let allowed = self.mineshaft_biomes.is_empty()
                                            || self.mineshaft_biomes.contains(&biome);
                                        let found = allowed
                                            .then(|| {
                                                crate::structure::mineshaft::start_for(
                                                    self.world_seed,
                                                    origin,
                                                )
                                            })
                                            .flatten()
                                            .map(Rc::new);
                                        self.mineshaft_starts
                                            .borrow_mut()
                                            .insert(origin, found.clone());
                                        found
                                    }
                                };
                                let Some(start) = start else {
                                    continue;
                                };
                                let mut placement = ds_noise::legacy::LegacyRandom::new(0);
                                placement.set_seed(
                                    self.features.decoration_seed_of(neighbour) + 1 + 10_000 * 3,
                                );
                                crate::structure::mineshaft::place_in_chunk(
                                    &start,
                                    neighbour,
                                    &mut world,
                                    &mut placement,
                                    min_y,
                                    max_y,
                                );
                            }
                        }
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
        let mut at = 0;
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                for y in min_y..max_y {
                    out[at] = area
                        .blocks
                        .get(&(chunk.0 * 16 + x, y, chunk.1 * 16 + z))
                        .cloned()
                        .flatten();
                    at += 1;
                }
            }
        }
    }
}

/// The same decoration with everything it needs owned, so a harness can build it once and call it per chunk.
#[allow(missing_debug_implementations)]
pub struct Decorator {
    stages: VanillaStages,
    features: FeatureStage,
    structures: StructureStage,
    carvers: Vec<crate::carving::CarverEntry>,
    place_structure: bool,
    place_beard: bool,
    place_mineshaft: bool,
    world_seed: i64,
    mineshaft_biomes: Vec<String>,
    mineshaft_starts: std::cell::RefCell<
        BTreeMap<(i32, i32), Option<Rc<crate::structure::mineshaft::Mineshaft>>>,
    >,
}

impl Decorator {
    /// Apply the game's own biome parameter list to the stages this decorator owns.
    ///
    /// The list is not in the data pack - the overworld's 7595 points are built into the game - so a caller that
    /// does not hand one over gets whatever the pack's own files say, which resolves the climate to a single biome
    /// and costs every cold column its snow and every biome its own features. One call fixes both.
    ///
    /// # Errors
    ///
    /// Returns what the parameter list could not be read as.
    pub fn with_parameters(&mut self, path: &std::path::Path) -> Result<(), String> {
        let parameters = crate::climate::load_parameter_list(path)?;
        self.stages.with_parameters(parameters);
        Ok(())
    }

    /// Load every stage once. `feature_order` is the game's `feature_order.json` flattened to the text
    /// `parse_feature_order` reads; without it the features run in the order the pack lists them, which is not the
    /// game's.
    pub fn load(
        pack: &std::path::Path,
        seed: i64,
        carvers: Vec<crate::carving::CarverEntry>,
        feature_order: Option<&std::path::Path>,
        valid_biomes: Vec<String>,
    ) -> Result<Self, String> {
        let stages = VanillaStages::load(pack, seed).map_err(|error| error.clone())?;
        let tags = pack
            .parent()
            .map_or_else(|| pack.to_path_buf(), std::path::Path::to_path_buf)
            .join("tags/block");
        let mut features = FeatureStage::load(pack, &tags, seed, stages.min_y(), stages.max_y())
            .map_err(|error| error.clone())?;
        if let Some(path) = feature_order
            && let Ok(text) = std::fs::read_to_string(path)
        {
            features.with_feature_order(crate::feature_stage::parse_feature_order(&text));
        }
        let structures =
            StructureStage::load(pack, seed, stages.min_y(), stages.max_y(), valid_biomes)
                .map_err(|error| format!("{error}"))?;
        Ok(Self {
            stages,
            features,
            structures,
            carvers,
            place_structure: true,
            place_beard: true,
            place_mineshaft: true,
            world_seed: seed,
            mineshaft_biomes: Vec::new(),
            mineshaft_starts: std::cell::RefCell::new(BTreeMap::new()),
        })
    }

    /// Whether the structure is placed at all. Turning it off is what makes a with-and-without pair comparable.
    pub fn place_structure(&mut self, place: bool) {
        self.place_structure = place;
    }

    /// Whether the beard shapes the terrain. Off on its own measures the beard with the pieces still placed.
    pub fn place_beard(&mut self, place: bool) {
        self.place_beard = place;
    }

    /// Whether the mineshaft stage runs at all, which is what makes a with-and-without pair comparable.
    pub fn place_mineshaft(&mut self, place: bool) {
        self.place_mineshaft = place;
    }

    /// The biomes the game lets a mineshaft start in, from the pack's own `has_structure/mineshaft` tag.
    pub fn with_mineshaft_biomes(&mut self, biomes: Vec<String>) {
        self.mineshaft_biomes = biomes;
    }

    /// The stages, for a harness that needs the terrain or the biomes on their own.
    pub fn stages(&self) -> &VanillaStages {
        &self.stages
    }

    /// The structures, for a harness that needs the start a chunk holds.
    pub fn structures(&self) -> &StructureStage {
        &self.structures
    }

    /// The decoration of one chunk, borrowing what this holds.
    pub fn decoration(&self) -> Decoration<'_> {
        Decoration {
            stages: &self.stages,
            features: &self.features,
            structures: &self.structures,
            carvers: &self.carvers,
            place_structure: self.place_structure,
            place_beard: self.place_beard,
            place_mineshaft: self.place_mineshaft,
            world_seed: self.world_seed,
            mineshaft_biomes: &self.mineshaft_biomes,
            mineshaft_starts: &self.mineshaft_starts,
        }
    }

    /// Every block of one chunk, column-major.
    pub fn blocks(&self, chunk: (i32, i32)) -> Vec<Option<BlockState>> {
        self.decoration().blocks(chunk)
    }

    /// The same blocks written into a buffer the caller already holds.
    #[allow(clippy::too_many_lines)]
    pub fn blocks_into(&self, chunk: (i32, i32), out: &mut [Option<BlockState>]) {
        self.decoration().blocks_into(chunk, out);
    }
}

/// The biomes trial chambers are allowed to sit in, read from the pack's own tag.
pub fn mineshaft_biomes(pack: &std::path::Path) -> Vec<String> {
    let path = pack
        .parent()
        .map_or_else(|| pack.to_path_buf(), std::path::Path::to_path_buf)
        .join("tags/worldgen/biome/has_structure/mineshaft.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(value) = ds_json::parse(&text) else {
        return Vec::new();
    };
    let Some(ds_json::Value::Array(list)) = value.get("values") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| match entry {
            ds_json::Value::String(name) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

pub fn trial_chamber_biomes(pack: &std::path::Path) -> Vec<String> {
    let path = pack
        .parent()
        .map_or_else(|| pack.to_path_buf(), std::path::Path::to_path_buf)
        .join("tags/worldgen/biome/has_structure/trial_chambers.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(value) = ds_json::parse(&text) else {
        return Vec::new();
    };
    let Some(ds_json::Value::Array(list)) = value.get("values") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| match entry {
            ds_json::Value::String(name) => Some(name.clone()),
            _ => None,
        })
        .collect()
}
