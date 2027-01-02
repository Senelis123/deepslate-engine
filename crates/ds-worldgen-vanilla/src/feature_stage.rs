//! Running the pack's ore features over a chunk.
//!
//! The ore blob, the placement modifiers and the two seeds are read from the game's own classes and written down in
//! `FEATURES.md`; this module is that reading in code. It places ore features only - the ores are the largest group
//! of blocks the generator is still missing, and a stage that names what it does not do is worth more than one that
//! pretends to place everything.
//!
//! Two things it does not do, both deliberate and both named in the docs: a vein that crosses a chunk edge writes
//! only the blocks inside this chunk, where the game writes into the neighbour; and a target predicate's height
//! bounds are read as always true, because the block tags this reads do not use them to narrow which blocks are
//! replaced.

use crate::block_state::BlockState;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::feature::{
    BiomeFeatures, BlockPredicate, Count, Feature, Foliage, HeightProvider, HeightmapKind,
    IntProvider, Modifier, Ore, PlacedFeature, Speleothem, SpeleothemCluster, Spring, Tags, Tree,
    is_ore, parse_configured,
};
use crate::provider::AnchorContext;
use ds_noise::legacy::LegacyRandom;
use ds_noise::xoroshiro::{WorldgenRandom, Xoroshiro};

/// Every ore feature the pack holds, the placed features that ask for them, and the biomes' steps.
#[derive(Debug)]
pub struct FeatureStage {
    features: BTreeMap<String, Vec<Feature>>,
    /// The game's per-step feature order, when the caller has it: `(step, placed feature)` to its index in the
    /// step's list across every biome.
    order: BTreeMap<(usize, String), usize>,
    placed: BTreeMap<String, PlacedFeature>,
    biomes: BTreeMap<String, BiomeFeatures>,
    tags: Tags,
    world_seed: i64,
    min_y: i32,
    max_y: i32,
}

/// Read the placed features a `random_selector` names, and the configured features they place.
///
/// A selector names placed features, and those are not reachable from any biome: they are read in a second pass so
/// that a tree's own `spruce_checked` placement (its sapling check) runs where the game runs it. One pass is enough
/// because a tree does not select another tree.
fn load_nested_placed(
    placed: &mut BTreeMap<String, PlacedFeature>,
    features: &mut BTreeMap<String, Vec<Feature>>,
    placed_json: &BTreeMap<String, ds_json::Value>,
    configured: &BTreeMap<String, ds_json::Value>,
) {
    let mut nested: BTreeSet<String> = BTreeSet::new();
    for parsed in placed.values() {
        let Some(list) = features.get(&parsed.feature) else {
            continue;
        };
        for feature in list {
            if let Feature::RandomSelector { entries, default } = feature {
                for entry in entries {
                    nested.insert(entry.feature.clone());
                }
                if let Some(default) = default {
                    nested.insert(default.clone());
                }
            }
        }
    }
    for id in nested {
        if placed.contains_key(&id) {
            continue;
        }
        let Some(value) = placed_json.get(&id) else {
            continue;
        };
        let Ok(parsed) = PlacedFeature::parse(value) else {
            continue;
        };
        let Some(list) = configured.get(&parsed.feature) else {
            continue;
        };
        if !is_ore(list) {
            continue;
        }
        if !features.contains_key(&parsed.feature)
            && let Ok(found) = parse_configured(list)
        {
            features.insert(parsed.feature.clone(), found);
        }
        placed.insert(id, parsed);
    }
}

/// One feature's position as it moves through the modifiers.
type Position = (i32, i32, i32);

/// What the placement walk asks its caller for: to place the feature, or to read a height the world holds.
enum Step<'a> {
    /// Place the feature here, if the predicate (when there is one) holds.
    Place(Option<&'a BlockPredicate>),
    /// Read the top of the position's column, as the given heightmap sees it.
    Height(HeightmapKind),
}

/// A draw counter around a generator, so a tree's cost in random values can be compared with the game's.
struct Counted<'a, R: Draw> {
    inner: &'a mut R,
    draws: usize,
}

impl<R: Draw> Draw for Counted<'_, R> {
    fn next_float(&mut self) -> f32 {
        self.draws += 1;
        self.inner.next_float()
    }
    fn next_double(&mut self) -> f64 {
        self.draws += 1;
        self.inner.next_double()
    }
    fn next_int(&mut self, bound: u32) -> u32 {
        self.draws += 1;
        self.inner.next_int(bound)
    }
    fn next_gaussian(&mut self) -> f64 {
        self.draws += 1;
        self.inner.next_gaussian()
    }
    fn next_boolean(&mut self) -> bool {
        self.draws += 1;
        self.inner.next_boolean()
    }
}

/// The height a heightmap reports for a column: the first air above what it counts.
fn height_of<W: World>(world: &W, at: Position, kind: HeightmapKind) -> Option<i32> {
    match kind {
        HeightmapKind::OceanFloor => world.floor(at.0, at.2).map(|top| top + 1),
        HeightmapKind::WorldSurface => world.surface(at.0, at.2).map(|top| top + 1),
    }
}

/// What a feature writes into.
///
/// A vein does not stop at a chunk edge: the game lets a feature started in one chunk write into its neighbours, and
/// a chunk's ores are partly veins started next door. This is the seam that lets a stage be run over a neighbourhood
/// rather than over a single chunk's slice.
pub trait World {
    /// The state at a position, or nothing when it is air.
    fn state(&self, x: i32, y: i32, z: i32) -> Option<BlockState>;
    /// Write a state at a position.
    fn set(&mut self, x: i32, y: i32, z: i32, state: &BlockState);
    /// The highest position in a column that holds a block stopping motion: the game's `OCEAN_FLOOR_WG`
    /// heightmap, which decides whether a vein is worth starting at all.
    fn top(&self, x: i32, z: i32) -> Option<i32>;
    /// The highest position in a column that is not air at all, water and plants included: the game's
    /// `WORLD_SURFACE` heightmap, which is what the water depth filter measures against the floor.
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.top(x, z)
    }
    /// The highest position in a column that stops motion and is not a leaf: the game's `OCEAN_FLOOR`, which
    /// counts a log and not the leaves on it. The pack says the same thing with `blocks_motion_no_leaves`, and a
    /// tree's heightmap step reads this rather than `top`.
    fn floor(&self, x: i32, z: i32) -> Option<i32> {
        self.top(x, z)
    }
}

/// Whether a state stops motion, which is what the ocean-floor heightmap counts. Air is nothing, a fluid is not a
/// floor, and neither is a plant or a snow layer: a column's floor is the block you would stand on.
pub fn stops_motion(state: &str) -> bool {
    !matches!(
        state,
        "minecraft:water"
            | "minecraft:lava"
            | "minecraft:bubble_column"
            | "minecraft:snow"
            | "minecraft:short_grass"
            | "minecraft:tall_grass"
            | "minecraft:fern"
            | "minecraft:large_fern"
            | "minecraft:dandelion"
            | "minecraft:poppy"
            | "minecraft:azure_bluet"
            | "minecraft:oxeye_daisy"
            | "minecraft:cornflower"
            | "minecraft:torchflower"
            | "minecraft:dead_bush"
            | "minecraft:brown_mushroom"
            | "minecraft:red_mushroom"
            | "minecraft:glow_lichen"
            | "minecraft:sugar_cane"
            | "minecraft:pumpkin"
            | "minecraft:firefly_bush"
    )
}

/// How tall a tree can be at a position before something is in its way: the game's `getMaxFreeTreeHeight`.
///
/// Every row the trunk could occupy asks the feature size for the square at that row, the lower size below the
/// limit and the upper size at and above it, and the first block a tree cannot stand in returns that row less two.
fn free_height<W: World>(tree: &Tree, origin: Position, height: i32, world: &W) -> i32 {
    let (x, y, z) = origin;
    for row in 0..=height + 1 {
        let size = if row < tree.limit {
            tree.lower_size
        } else {
            tree.upper_size
        };
        for dx in -size..=size {
            for dz in -size..=size {
                // A log is free to the game's `TrunkPlacer.isFree`, which counts air, the pack's
                // replaceable-by-trees blocks and anything in the `minecraft:logs` tag. Treating another tree's
                // trunk as an obstacle is what made this check reject trees the game keeps.
                let open = world.state(x + dx, y + row, z + dz).is_none_or(|state| {
                    let name = state.name();
                    replaceable_by_tree(name) || is_log(name)
                });
                if !open {
                    return row - 2;
                }
            }
        }
    }
    height
}

/// Whether a block is a log, which the game's trunk space check lets a tree grow through.
fn is_log(state: &str) -> bool {
    matches!(
        state.rsplit_once(':').map(|(_, name)| name),
        Some(
            name
        ) if name.ends_with("_log")
            || name.ends_with("_wood")
            || name.ends_with("_stem")
            || name.ends_with("_hyphae")
    )
}

/// Whether a tree may write over a block: air, or a block the pack lets a tree replace. The game's `validTreePos`.
fn replaceable_by_tree(state: &str) -> bool {
    !stops_motion(state) && !matches!(state, "minecraft:water" | "minecraft:lava")
}

/// One chunk's blocks as a [`World`]: the layout the generator returns, `(z * 16 + x) * height + (y - min_y)`.
#[derive(Debug)]
pub struct ChunkWorld<'a> {
    /// The blocks, column-major.
    pub blocks: &'a mut [Option<BlockState>],
    /// Which chunk they belong to.
    pub chunk: (i32, i32),
    /// The lowest height they cover.
    pub min_y: i32,
    /// How many blocks tall the chunk is.
    pub height: usize,
}

impl World for ChunkWorld<'_> {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        let local_x = x - self.chunk.0 * 16;
        let local_z = z - self.chunk.1 * 16;
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        let slot = usize::try_from(y - self.min_y).ok()?;
        if slot >= self.height {
            return None;
        }
        let at = ((local_z as usize) * 16 + local_x as usize) * self.height + slot;
        self.blocks[at].clone()
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: &BlockState) {
        let local_x = x - self.chunk.0 * 16;
        let local_z = z - self.chunk.1 * 16;
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return;
        }
        let Ok(slot) = usize::try_from(y - self.min_y) else {
            return;
        };
        if slot >= self.height {
            return;
        }
        let at = ((local_z as usize) * 16 + local_x as usize) * self.height + slot;
        self.blocks[at] = Some(state.clone());
    }

    fn floor(&self, x: i32, z: i32) -> Option<i32> {
        let local_x = x - self.chunk.0 * 16;
        let local_z = z - self.chunk.1 * 16;
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        let column = ((local_z as usize) * 16 + local_x as usize) * self.height;
        (0..self.height).rev().find_map(|slot| {
            let state = self.blocks[column + slot].as_ref()?;
            let name = state.name();
            (stops_motion(name) && !name.ends_with("_leaves"))
                .then(|| self.min_y + i32::try_from(slot).expect("inside the span"))
        })
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        let local_x = x - self.chunk.0 * 16;
        let local_z = z - self.chunk.1 * 16;
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        let column = ((local_z as usize) * 16 + local_x as usize) * self.height;
        // Snow does not count: the game's snow is `freeze_top_layer`, the last feature a biome runs, so at the
        // moment a tree asks this question the column has no snow on it. Counting this generator's terrain-pass
        // snow made every snowy column look a block under water, which is exactly the columns the taiga's trees
        // stand on.
        (0..self.height).rev().find_map(|slot| {
            let state = self.blocks[column + slot].as_ref()?;
            (state.name() != "minecraft:snow").then(|| self.min_y + slot as i32)
        })
    }

    fn top(&self, x: i32, z: i32) -> Option<i32> {
        let local_x = x - self.chunk.0 * 16;
        let local_z = z - self.chunk.1 * 16;
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        let column = ((local_z as usize) * 16 + local_x as usize) * self.height;
        (0..self.height).rev().find_map(|slot| {
            let state = self.blocks[column + slot].as_ref()?;
            stops_motion(state.name())
                .then(|| self.min_y + i32::try_from(slot).expect("inside the span"))
        })
    }
}

impl FeatureStage {
    /// Read the ores, the placed features, the biomes and the block tags from a pack.
    ///
    /// # Errors
    ///
    /// Returns the file that would not read, or the modifier this code cannot place yet.
    pub fn load(
        pack: &Path,
        tags_directory: &Path,
        world_seed: i64,
        min_y: i32,
        max_y: i32,
    ) -> Result<Self, String> {
        // The configured features are read on demand: only the ones a placed feature actually asks for are parsed,
        // so a feature this code cannot read stops a run only if that feature would have run.
        let mut configured: BTreeMap<String, ds_json::Value> = BTreeMap::new();
        for path in json_files(&pack.join("feature"))? {
            let name = id_for(&pack.join("feature"), &path);
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let value = ds_json::parse(&text).map_err(|error| format!("{name}: {error:?}"))?;
            configured.insert(name, value);
        }
        let mut placed_json: BTreeMap<String, ds_json::Value> = BTreeMap::new();
        for path in json_files(&pack.join("placed_feature"))? {
            let name = id_for(&pack.join("placed_feature"), &path);
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let value = ds_json::parse(&text).map_err(|error| format!("{name}: {error:?}"))?;
            placed_json.insert(name, value);
        }
        let mut placed = BTreeMap::new();
        let mut wanted: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for (name, value) in &placed_json {
            // Only the placed features that ask for a configured feature the pack holds are read: the rest use
            // modifiers this stage does not place, and failing on them would stop a run for work not being done.
            let feature = value
                .get("feature")
                .and_then(ds_json::Value::as_str)
                .unwrap_or_default();
            if !configured.get(feature).is_some_and(is_ore) {
                continue;
            }
            // A placed feature whose placement this stage cannot read is skipped, not fatal: the modifier it asks
            // for is work not being done, and failing here would stop a run for a feature that places nothing.
            let parsed = match PlacedFeature::parse(value) {
                Ok(parsed) => parsed,
                Err(error) => {
                    if std::env::var("DS_SPRING").is_ok() && name.contains("spring") {
                        println!("SPRING skip {name}: {error}");
                    }
                    continue;
                }
            };
            if std::env::var("DS_SPRING").is_ok() && name.contains("spring") {
                println!("SPRING loaded {name} -> {feature}");
            }
            wanted.insert(feature.to_owned());
            placed.insert(name.clone(), parsed);
        }
        let mut features = BTreeMap::new();
        for name in wanted {
            let Some(value) = configured.get(&name) else {
                continue;
            };
            match parse_configured(value) {
                Ok(found) => {
                    features.insert(name, found);
                }
                // A configured feature whose shape this does not read is work not being done, and it is skipped
                // rather than fatal: a pack full of trees this stage cannot grow should measure what is missing,
                // not stop the run. Anything that is not that shape still names itself.
                Err(error)
                    if error.contains("is not a configured feature")
                        || error.contains("reads yet")
                        || error.contains("read yet") => {}
                Err(error) => return Err(format!("{name}: {error}")),
            }
        }
        load_nested_placed(&mut placed, &mut features, &placed_json, &configured);
        let mut biomes = BTreeMap::new();
        for path in json_files(&pack.join("biome"))? {
            let name = id_for(&pack.join("biome"), &path);
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let value = ds_json::parse(&text).map_err(|error| format!("{name}: {error:?}"))?;
            biomes.insert(name, BiomeFeatures::parse(&value)?);
        }
        Ok(Self {
            features,
            order: BTreeMap::new(),
            placed,
            biomes,
            tags: Tags::load(tags_directory)?,
            world_seed,
            min_y,
            max_y,
        })
    }

    /// How many biomes the stage read, and how many placed features one of them asks for.
    #[must_use]
    pub fn biome_features(&self, biome: &str) -> usize {
        self.biomes
            .get(biome)
            .map_or(0, |steps| steps.steps.iter().map(Vec::len).sum())
    }

    /// Whether a tag this stage loaded covers a block, for checking what a predicate will accept.
    #[must_use]
    pub fn tag_contains(&self, tag: &str, block: &str) -> bool {
        self.tags.contains(tag, block)
    }

    /// Every feature of every biome the chunk holds, step by step, the way the game runs a chunk.
    ///
    /// The game decorates a chunk with the features of *all* the biomes in it, not only the one at its centre, and
    /// the biome filter then keeps each position to the biomes that hold that feature. A chunk of plains with a
    /// dripstone cave under it therefore also runs the cave's own ores.
    #[must_use]
    pub fn steps_of(&self, biomes: &[String]) -> BiomeFeatures {
        let mut steps: Vec<Vec<String>> = Vec::new();
        for biome in biomes {
            let Some(found) = self.biomes.get(biome) else {
                continue;
            };
            for (index, step) in found.steps.iter().enumerate() {
                if steps.len() <= index {
                    steps.resize(index + 1, Vec::new());
                }
                for id in step {
                    if !steps[index].contains(id) {
                        steps[index].push(id.clone());
                    }
                }
            }
        }
        BiomeFeatures { steps }
    }

    /// Run the features of every biome a chunk holds.
    pub fn apply_world_biomes<W: World>(
        &self,
        chunk: (i32, i32),
        biomes: &[String],
        world: &mut W,
        only: Option<&str>,
    ) {
        self.apply_world_biomes_with(chunk, biomes, world, only, &|_, _, _| None);
    }

    /// Run the features of every biome a chunk holds, keeping each position only where the biome that holds the
    /// feature is the biome actually there.
    ///
    /// The game decorates a chunk with every biome's features and then filters each position by the biome it landed
    /// in, which is what stops a dripstone cave's copper from being written into the snowy plains above it. Without
    /// that filter the union of every biome's features over-places, which is what the stage measured when it first
    /// ran them together.
    pub fn apply_world_biomes_with<W: World>(
        &self,
        chunk: (i32, i32),
        biomes: &[String],
        world: &mut W,
        only: Option<&str>,
        biome_at: &dyn Fn(i32, i32, i32) -> Option<String>,
    ) {
        let steps = self.steps_of(biomes);
        // Which of the biomes being decorated hold each placed feature. The game's filter asks the position's
        // biome, so a feature is kept only where one of its own biomes is.
        let mut allowed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for biome in biomes {
            let Some(found) = self.biomes.get(biome) else {
                continue;
            };
            for step in &found.steps {
                for id in step {
                    allowed.entry(id.clone()).or_default().insert(biome.clone());
                }
            }
        }
        self.run_steps_with::<WorldgenRandom, _>(
            chunk,
            world,
            &steps,
            only,
            None,
            Some(&allowed),
            biome_at,
        );
    }

    /// Use the game's own per-step feature order instead of a single biome's list order.
    ///
    /// The seed a feature takes is its position in the step's list **across every biome**, not its position in the
    /// biome being decorated: the game sorts all biomes' features for a step into one list and numbers that. The
    /// two agree for the first few entries and part company where another biome adds features of its own.
    pub fn with_feature_order(&mut self, order: BTreeMap<(usize, String), usize>) {
        self.order = order;
    }

    /// How many biomes the stage read.
    #[must_use]
    pub fn biome_count(&self) -> usize {
        self.biomes.len()
    }

    /// How many placed features the stage can run.
    #[must_use]
    pub fn placed_count(&self) -> usize {
        self.placed.len()
    }

    /// Run a biome's ore features over one chunk, writing into the chunk's blocks.
    ///
    /// The blocks are column-major as the generator returns them - `(z * 16 + x) * height + (y - min_y)` - and
    /// nothing means air.
    pub fn apply(&self, chunk: (i32, i32), biome: &str, blocks: &mut [Option<BlockState>]) {
        self.apply_only(chunk, biome, blocks, None);
    }

    /// Run one placed feature of a biome, or every one when `only` is nothing. Used to compare a single vein
    /// against the game's, where a whole step's worth of veins would hide which one is wrong.
    pub fn apply_only(
        &self,
        chunk: (i32, i32),
        biome: &str,
        blocks: &mut [Option<BlockState>],
        only: Option<&str>,
    ) {
        let Some(steps) = self.biomes.get(biome) else {
            return;
        };
        // The game's feature random is a Xoroshiro source. DS_LEGACY runs the same code over the legacy generator so
        // the two can be measured against each other while the stage is being brought into line.
        let height = (self.max_y - self.min_y) as usize;
        let mut world = ChunkWorld {
            blocks,
            chunk,
            min_y: self.min_y,
            height,
        };
        if std::env::var("DS_LEGACY").is_ok() {
            self.run_steps::<LegacyRandom, _>(chunk, &mut world, steps, only, None);
        } else {
            self.run_steps::<WorldgenRandom, _>(chunk, &mut world, steps, only, None);
        }
    }

    /// Run a biome's ore features over a whole neighbourhood, so a vein that crosses a chunk edge is written where
    /// the game writes it. The caller supplies the world and decides what it holds.
    pub fn apply_world<W: World>(
        &self,
        chunk: (i32, i32),
        biome: &str,
        world: &mut W,
        only: Option<&str>,
    ) {
        let Some(steps) = self.biomes.get(biome) else {
            return;
        };
        self.run_steps::<WorldgenRandom, _>(chunk, world, steps, only, None);
    }

    /// Run one placed feature with a seed of the caller's choosing, which is how the seed chain is checked against
    /// the game: if some seed reproduces the game's blocks, the geometry is right and the seeding is not.
    pub fn apply_seed(
        &self,
        chunk: (i32, i32),
        biome: &str,
        blocks: &mut [Option<BlockState>],
        only: &str,
        seed: i64,
    ) {
        let Some(steps) = self.biomes.get(biome) else {
            return;
        };
        let height = (self.max_y - self.min_y) as usize;
        let mut world = ChunkWorld {
            blocks,
            chunk,
            min_y: self.min_y,
            height,
        };
        self.run_steps::<WorldgenRandom, _>(chunk, &mut world, steps, Some(only), Some(seed));
    }

    /// The chunk's decoration seed, for a caller that wants to sweep around it.
    #[must_use]
    pub fn decoration_seed_of(&self, chunk: (i32, i32)) -> i64 {
        self.decoration_seed(chunk)
    }

    /// Every step of a biome, in order, over one generator.
    fn run_steps<R: Draw + FromSeed, W: World>(
        &self,
        chunk: (i32, i32),
        world: &mut W,
        steps: &BiomeFeatures,
        only: Option<&str>,
        seed_override: Option<i64>,
    ) {
        self.run_steps_with::<R, W>(
            chunk,
            world,
            steps,
            only,
            seed_override,
            None,
            &|_, _, _| None,
        );
    }

    /// The same walk, with the biome filter: `allowed` names the biomes holding each feature, and `biome_at`
    /// answers which biome a position is in. Both are absent for a single-biome run, where every position is
    /// already inside the biome that asked for it.
    ///
    /// One match over every feature type, so it reads long by nature: each arm is the whole of one feature's
    /// call, and splitting them would put the dispatch a screen away from the types it dispatches on.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn run_steps_with<R: Draw + FromSeed, W: World>(
        &self,
        chunk: (i32, i32),
        world: &mut W,
        steps: &BiomeFeatures,
        only: Option<&str>,
        seed_override: Option<i64>,
        allowed: Option<&BTreeMap<String, BTreeSet<String>>>,
        biome_at: &dyn Fn(i32, i32, i32) -> Option<String>,
    ) {
        let anchor = AnchorContext {
            min_y: self.min_y,
            max_y: self.max_y,
        };
        if std::env::var("DS_SPRING").is_ok() {
            let springs: Vec<(usize, &String)> = steps
                .steps
                .iter()
                .enumerate()
                .flat_map(|(index, step)| step.iter().map(move |id| (index, id)))
                .filter(|(_, id)| id.contains("spring"))
                .collect();
            println!(
                "SPRING steps {} chunk {chunk:?} springs {:?}",
                steps.steps.len(),
                springs
            );
        }
        let decoration_seed = self.decoration_seed(chunk);
        // The position a feature starts from is the chunk's origin, at the bottom of the world.
        let origin = (chunk.0 * 16, self.min_y, chunk.1 * 16);
        for (step_index, step) in steps.steps.iter().enumerate() {
            for (index, id) in step.iter().enumerate() {
                if only.is_some_and(|only| only != id) {
                    continue;
                }
                let Some(placed) = self.placed.get(id) else {
                    continue;
                };
                let Some(features) = self.features.get(&placed.feature) else {
                    continue;
                };
                // Each feature takes its own stream off the chunk's decoration seed, so skipping a feature here
                // does not move another one's draws.
                let index = self
                    .order
                    .get(&(step_index, id.clone()))
                    .copied()
                    .unwrap_or(index);
                // A diagnostic for the tree: the game's index for a step's feature is the only number in the seed
                // that is not read from the pack, so it is worth being able to try its neighbours.
                let index = match std::env::var("DS_TREE_INDEX") {
                    Ok(text) if id.contains("trees_taiga") => text.parse().unwrap_or(index),
                    _ => index,
                };
                let index = match std::env::var("DS_CLUSTER_INDEX") {
                    Ok(text) if id.contains("dripstone_cluster") => text.parse().unwrap_or(index),
                    _ => index,
                };
                let step_for_seed = match std::env::var("DS_TREE_STEP") {
                    Ok(text) if id.contains("trees_taiga") => text.parse().unwrap_or(step_index),
                    _ => step_index,
                };
                // A step can be overridden for any feature, so a suspect seed can be tested against the game
                // instead of argued about: `DS_FEATURE_STEP` with `DS_FEATURE_STEP_ID` moves one feature's seed.
                let step_for_seed = match std::env::var("DS_FEATURE_STEP") {
                    Ok(text)
                        if std::env::var("DS_FEATURE_STEP_ID")
                            .is_ok_and(|wanted| wanted == *id) =>
                    {
                        text.parse().unwrap_or(step_for_seed)
                    }
                    _ => step_for_seed,
                };
                // A feature's place in its step's list is our sort of the pack's features, and the game's is its
                // own. `DS_FEATURE_SEED_OFFSET` shifts one feature's seed by that many indices, so the sort can be
                // tested against the game instead of argued about.
                let offset = match std::env::var("DS_FEATURE_SEED_OFFSET") {
                    Ok(text)
                        if std::env::var("DS_FEATURE_STEP_ID")
                            .is_ok_and(|wanted| wanted == *id) =>
                    {
                        text.parse().unwrap_or(0)
                    }
                    _ => 0,
                };
                let feature_seed = seed_override.unwrap_or(
                    decoration_seed + index as i64 + offset + 10_000 * step_for_seed as i64,
                );
                let seed_filter = std::env::var("DS_FEATURE_SEED_ID").ok();
                let wanted = seed_filter
                    .as_deref()
                    .map_or_else(|| id.contains("dripstone"), |wanted| id == wanted);
                if std::env::var("DS_FEATURE_SEED").is_ok() && wanted {
                    println!(
                        "  {id} step {step_index} index {index} seed {feature_seed} for chunk {chunk:?}"
                    );
                }
                if let Ok(mut slot) = cluster_stats::CURRENT_FEATURE.lock() {
                    slot.clear();
                    slot.push_str(id);
                }
                if let Ok(mut slot) = cluster_stats::CURRENT_CHUNK.lock() {
                    *slot = Some(chunk);
                }
                let mut random = R::from_seed(feature_seed);
                if std::env::var("DS_ORE_DEBUG").is_ok() {
                    println!("  {id} modifiers {:?}", placed.modifiers);
                }
                // The game's placement is a lazy stream: each position is produced, placed, and only then is the
                // next one drawn. Expanding every position first and placing afterwards draws the same numbers in
                // a different order, which puts every vein somewhere else.
                let debug = std::env::var("DS_ORE_POSITIONS").is_ok() && only.is_some();
                let mut seen = 0_usize;
                let mut delivered = 0_usize;
                let mut sink =
                    |position: Position, step: Step<'_>, random: &mut R| -> Option<i32> {
                        match step {
                            Step::Place(predicate) => {
                                if debug
                                    && seen < 400
                                    && position.0.div_euclid(16) == chunk.0
                                    && position.2.div_euclid(16) == chunk.1
                                {
                                    seen += 1;
                                    println!("  position {position:?}");
                                }
                                delivered += 1;
                                if let Some(predicate) = predicate
                                    && !self.predicate_holds(predicate, world, position)
                                {
                                    return None;
                                }
                                self.apply_feature(
                                    features, position, world, random, anchor, biome_at, 0,
                                );
                                None
                            }
                            Step::Height(kind) => height_of(world, position, kind),
                        }
                    };
                let names = allowed.and_then(|map| map.get(id));
                walk(
                    &placed.modifiers,
                    0,
                    origin,
                    &mut random,
                    anchor,
                    &mut sink,
                    names,
                    biome_at,
                );
                // How many positions a placed feature actually handed to its feature: the count modifiers
                // multiplied out, after the biome filter. A doubled number here with every block in the right
                // place means the placements, not the feature, are what differ from the game's.
                let count_filter = std::env::var("DS_PLACE_COUNT").ok();
                if (id.contains("trees_taiga") && std::env::var("DS_TREE_POS").is_ok())
                    || count_filter
                        .as_deref()
                        .is_some_and(|wanted| id.contains(wanted))
                {
                    println!("  {id} delivered {delivered} positions in chunk {chunk:?}");
                }
            }
        }
    }

    /// Place one configured feature's list at a position. A list is a sequence: each feature runs in order, and a
    /// feature that nests a placed feature re-enters the placement layer here.
    #[allow(clippy::too_many_arguments)]
    fn apply_feature<R: Draw, W: World>(
        &self,
        features: &[Feature],
        position: Position,
        world: &mut W,
        random: &mut R,
        anchor: AnchorContext,
        biome_at: &dyn Fn(i32, i32, i32) -> Option<String>,
        depth: usize,
    ) {
        // A pack could nest a feature inside itself; the cap ends that without trusting the pack.
        if depth > 4 {
            return;
        }
        for feature in features {
            match feature {
                Feature::Ore(ore) => self.place_ore(ore, position, world, random),
                // The dripstone stage is not written yet; a speleothem read from the pack places nothing until it
                // is, and the comparison counts what that costs.
                Feature::Speleothem(speleothem) => {
                    self.place_speleothem(speleothem, position, world, random);
                }
                Feature::SpeleothemCluster(cluster) => {
                    self.place_speleothem_cluster(cluster, position, world, random);
                }
                Feature::MonsterRoom(_) => {
                    // The dungeon is a stage of its own for measurement: turning it off is what makes a
                    // with-and-without pair comparable.
                    if std::env::var("DS_NO_DUNGEON").is_err() {
                        Self::place_monster_room(position, world, random);
                    }
                }
                Feature::Spring(spring) => {
                    Self::place_spring(spring, position, world);
                }
                Feature::Tree(tree) => {
                    if std::env::var("DS_TREE_COUNT").is_ok() {
                        let mut counted = Counted {
                            inner: random,
                            draws: 0,
                        };
                        Self::place_tree(tree, position, world, &mut counted);
                        println!("  tree draws {} at {position:?}", counted.draws);
                    } else {
                        Self::place_tree(tree, position, world, random);
                    }
                }
                Feature::Selector(entries) => {
                    if entries.is_empty() {
                        continue;
                    }
                    let picked = random.next_int(entries.len() as u32) as usize;
                    let entry = &entries[picked];
                    let Some(found) = self.scan(position, entry, world) else {
                        continue;
                    };
                    match entry.feature.as_ref() {
                        Feature::Ore(ore) => self.place_ore(ore, found, world, random),
                        Feature::Speleothem(speleothem) => {
                            self.place_speleothem(speleothem, found, world, random);
                        }
                        Feature::SpeleothemCluster(cluster) => {
                            self.place_speleothem_cluster(cluster, found, world, random);
                        }
                        Feature::Spring(spring) => {
                            Self::place_spring(spring, found, world);
                        }
                        Feature::Selector(_)
                        | Feature::RandomSelector { .. }
                        | Feature::Tree(_)
                        | Feature::MonsterRoom(_) => {}
                    }
                }
                // The trees are chosen this way: the entries name *placed* features, so each draw runs that
                // placed feature's own modifiers from the position this one reached.
                Feature::RandomSelector { entries, default } => {
                    if std::env::var("DS_TREE_POS").is_ok() {
                        println!("  selector at {position:?}");
                    }
                    let mut chosen = None;
                    for entry in entries {
                        if random.next_float() < entry.chance {
                            chosen = Some(&entry.feature);
                            break;
                        }
                    }
                    let id = chosen.or(default.as_ref());
                    if let Some(id) = id {
                        self.apply_placed(id, position, world, random, anchor, biome_at, depth + 1);
                    }
                }
            }
        }
    }

    /// Run one placed feature from inside another, which is what a `random_selector` names: its modifiers walk from
    /// the position the outer feature reached, on the same random stream, and its configured feature places there.
    #[allow(clippy::too_many_arguments)]
    fn apply_placed<R: Draw, W: World>(
        &self,
        id: &str,
        position: Position,
        world: &mut W,
        random: &mut R,
        anchor: AnchorContext,
        biome_at: &dyn Fn(i32, i32, i32) -> Option<String>,
        depth: usize,
    ) {
        let debug = std::env::var("DS_TREE_DEBUG").is_ok();
        if std::env::var("DS_SPRING").is_ok() && id.contains("spring") {
            println!("SPRING apply {id} at {position:?}");
        }
        let Some(placed) = self.placed.get(id) else {
            if std::env::var("DS_SPRING").is_ok() && id.contains("spring") {
                println!("SPRING apply {id}: not in placed map");
            }
            if debug {
                println!("  nested {id}: no placed feature");
            }
            return;
        };
        let Some(features) = self.features.get(&placed.feature) else {
            if debug {
                println!("  nested {id}: no configured feature {}", placed.feature);
            }
            return;
        };
        let mut sink = |at: Position, step: Step<'_>, random: &mut R| -> Option<i32> {
            match step {
                Step::Place(predicate) => {
                    if let Some(predicate) = predicate
                        && !self.predicate_holds(predicate, world, at)
                    {
                        return None;
                    }
                    self.apply_feature(features, at, world, random, anchor, biome_at, depth);
                    None
                }
                Step::Height(kind) => height_of(world, at, kind),
            }
        };
        walk(
            &placed.modifiers,
            0,
            position,
            random,
            anchor,
            &mut sink,
            None,
            biome_at,
        );
    }

    /// Place a spruce: the trunk, the ground under it, then the crown row by row.
    ///
    /// The height is the trunk placer's `base + draw(a) + draw(b)`, the crown's height is the trunk's less a drawn
    /// trunk height and never under four rows, and the rows widen to the drawn radius cap and then narrow again,
    /// with the far corners of each square skipped. Two things the game does that this does not: the
    /// `two_layers_feature_size` space check (a tree here grows through anything above it) and the leaf distance
    /// flood fill (the leaves carry the pack's own `distance`, not the distance to the trunk).
    fn place_tree<R: Draw, W: World>(tree: &Tree, origin: Position, world: &mut W, random: &mut R) {
        if std::env::var("DS_TREE_DEBUG").is_ok() {
            println!("  tree at {origin:?} {}", tree.trunk_block);
        }
        let height = tree.trunk.base_height
            + random.next_int((tree.trunk.height_rand_a + 1) as u32) as i32
            + random.next_int((tree.trunk.height_rand_b + 1) as u32) as i32;
        // The order of the draws is the game's: the trunk's height, then the crown's height, then the crown's
        // radius, and only when the crown is placed its offset. A tree that drew the offset before the radius put
        // every tree after it in the chunk somewhere else.
        let (foliage_height, radius_cap, offset) = match &tree.foliage {
            Foliage::Spruce(spruce) => {
                let foliage_height = (height - sample_int(&spruce.trunk_height, random)).max(4);
                let radius_cap = sample_int(&spruce.radius, random);
                (
                    foliage_height,
                    radius_cap,
                    sample_int(&spruce.offset, random),
                )
            }
            Foliage::Pine(pine) => {
                let foliage_height = sample_int(&pine.height, random);
                let radius_cap = sample_int(&pine.radius, random);
                (foliage_height, radius_cap, sample_int(&pine.offset, random))
            }
        };
        // A tree that does not fit is not placed at all, and its draws are already spent, which is why the space
        // check runs after the sampling.
        let (x, y, z) = origin;
        if free_height(tree, origin, height, world) < height {
            return;
        }
        // The ground under the trunk becomes the pack's soil: the game replaces it whenever the block there is
        // not air or a plant, which is every grass block a taiga tree stands on.
        if let Some(soil) = &tree.below_trunk {
            let valid = world
                .state(x, y - 1, z)
                .is_none_or(|state| replaceable_by_tree(state.name()));
            if !valid {
                world.set(x, y - 1, z, &BlockState::new(soil.clone()));
            }
        }
        let log = BlockState::new(tree.trunk_block.clone()).with("axis", tree.trunk_axis.clone());
        for step in 0..height {
            world.set(x, y + step, z, &log);
        }
        let leaf = BlockState::new(tree.foliage_block.clone())
            .with("distance", "7")
            .with("persistent", "false")
            .with("waterlogged", "false");
        let attach = y + height;
        let (top, bottom, mut radius, mut max_radius, mut last) = match &tree.foliage {
            // A spruce starts its radius at a coin, widens to the cap and narrows again.
            Foliage::Spruce(_) => (
                attach + offset,
                attach - foliage_height,
                random.next_int(2) as i32,
                1,
                0,
            ),
            // A pine starts at nothing, widens to the cap and loses one row at the bottom.
            Foliage::Pine(_) => (attach + offset, attach + offset - foliage_height, 0, 0, 0),
        };
        let mut row = top;
        while row >= bottom {
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    // The far corners are the spruce's own `shouldSkipLocation`: both offsets at the radius, and
                    // only when the radius is positive. It draws nothing, and a crown that drew a coin here moved
                    // every later position in the chunk.
                    if dx.abs() == radius && dz.abs() == radius && radius > 0 {
                        continue;
                    }
                    let (leaf_x, leaf_z) = (x + dx, z + dz);
                    let open = world
                        .state(leaf_x, row, leaf_z)
                        .is_none_or(|state| replaceable_by_tree(state.name()));
                    if open {
                        world.set(leaf_x, row, leaf_z, &leaf);
                    }
                }
            }
            match &tree.foliage {
                Foliage::Spruce(_) => {
                    if radius >= max_radius {
                        radius = last;
                        last = 1;
                        max_radius = (max_radius + 1).min(radius_cap);
                    } else {
                        radius += 1;
                    }
                }
                // The pine's rule, read from the jar: lose one row when the radius is at least one and the loop
                // is one row above its bottom, and otherwise widen towards the cap.
                Foliage::Pine(_) => {
                    if radius >= 1 && row == bottom + 1 {
                        radius -= 1;
                    } else if radius < radius_cap {
                        radius += 1;
                    }
                }
            }
            row -= 1;
        }
    }

    /// Whether a block predicate holds at a position.
    ///
    /// `would_survive` is read for the blocks the trees check with it: a sapling needs ground under it that the
    /// `minecraft:dirt` tag covers, or farmland, mud or moss, and the position itself has to be free of anything
    /// that stops motion.
    fn predicate_holds<W: World>(
        &self,
        predicate: &BlockPredicate,
        world: &W,
        at: Position,
    ) -> bool {
        match predicate {
            BlockPredicate::WouldSurvive { .. } => {
                if world
                    .state(at.0, at.1, at.2)
                    .is_some_and(|state| stops_motion(state.name()))
                {
                    return false;
                }
                let below = world
                    .state(at.0, at.1 - 1, at.2)
                    .map(|state| state.name().to_owned());
                if std::env::var("DS_TREE_DEBUG").is_ok() {
                    println!(
                        "  predicate at {at:?} below {below:?} dirt {}",
                        below
                            .as_deref()
                            .is_some_and(|name| self.tags.contains("minecraft:dirt", name))
                    );
                }
                // This version splits the ground a sapling stands on across two tags: `minecraft:dirt` holds
                // dirt, coarse dirt and rooted dirt, and `minecraft:grass_blocks` holds grass, podzol and
                // mycelium. A soil check that reads only the first tag never passes on a taiga's grass, which is
                // what a tree stood on in every column this was tried on.
                below.is_some_and(|name| {
                    self.tags.contains("minecraft:dirt", &name)
                        || self.tags.contains("minecraft:grass_blocks", &name)
                        || matches!(
                            name.as_str(),
                            "minecraft:farmland"
                                | "minecraft:mud"
                                | "minecraft:moss_block"
                                | "minecraft:muddy_mangrove_roots"
                        )
                })
            }
            BlockPredicate::MatchingBlocks(wanted) => {
                wanted.iter().any(|want| match want.strip_prefix('#') {
                    Some(tag) => world
                        .state(at.0, at.1, at.2)
                        .is_some_and(|state| self.tags.contains(tag, state.name())),
                    None => world
                        .state(at.0, at.1, at.2)
                        .is_some_and(|state| state.name() == want),
                })
            }
        }
    }

    /// The chunk's decoration seed, as the game draws it.
    fn decoration_seed(&self, chunk: (i32, i32)) -> i64 {
        // The game's own random, whose draws are not the source's: a `nextLong` here is two top-32-bit draws.
        let mut random = WorldgenRandom::new(self.world_seed);
        let first = random.next_long() | 1;
        let second = random.next_long() | 1;
        // The seed is drawn from the chunk's block coordinates, not from the chunk's.
        let block_x = i64::from(chunk.0) * 16;
        let block_z = i64::from(chunk.1) * 16;
        (block_x * first + block_z * second) ^ self.world_seed
    }

    /// Find where a selector entry's scan lands: walk in its direction through air and water until a solid block,
    /// then step the entry's own offset, which is the cell the speleothem grows from.
    fn scan<W: World>(
        &self,
        origin: Position,
        entry: &crate::feature::SelectorEntry,
        world: &W,
    ) -> Option<Position> {
        let (x, mut y, z) = origin;
        // The scan starts in the open: a position already inside rock has no cave to grow into, and the game's
        // `allowed_search_condition` is the first test it makes.
        if world.state(x, y, z).is_some_and(|state| {
            !matches!(
                state.name(),
                "minecraft:air" | "minecraft:cave_air" | "minecraft:water"
            )
        }) {
            return None;
        }
        for _ in 0..entry.max_steps {
            let next = y + entry.direction;
            if next < self.min_y || next >= self.max_y {
                return None;
            }
            // This world says air by holding nothing, so nothing is open space rather than the end of the scan.
            let open = world.state(x, next, z).is_none_or(|state| {
                matches!(
                    state.name(),
                    "minecraft:air" | "minecraft:cave_air" | "minecraft:water"
                )
            });
            if open {
                y = next;
                continue;
            }
            return Some((x, next + entry.offset_y, z));
        }
        None
    }

    /// Place one cluster of speleothems, the game's `SpeleothemClusterFeature.place`: the height, the wetness,
    /// the density and the two radii drawn once, then a column at every offset inside the radius box.
    fn place_speleothem_cluster<R: Draw, W: World>(
        &self,
        cluster: &SpeleothemCluster,
        origin: Position,
        world: &mut W,
        random: &mut R,
    ) {
        cluster_stats::bump(&cluster_stats::CLUSTERS);
        let (x, y, z) = origin;
        if !is_empty_or_water(&name_at(world, x, y, z)) {
            cluster_stats::bump(&cluster_stats::REFUSED);
            return;
        }
        if std::env::var("DS_CLUSTER_ORIGINS").is_ok() {
            let source = cluster_stats::CURRENT_CHUNK
                .lock()
                .ok()
                .and_then(|slot| *slot);
            let id = cluster_stats::CURRENT_FEATURE
                .lock()
                .map_or_else(|_| String::new(), |slot| slot.clone());
            println!(
                "  cluster origin {origin:?} in chunk ({}, {}) from source {source:?} feature {id}",
                origin.0.div_euclid(16),
                origin.2.div_euclid(16)
            );
        }
        // The order the game draws them in: height, wetness, density, then a radius for each axis.
        let height = cluster.height.sample(random);
        let wetness = cluster.wetness.sample(random);
        let density = cluster.density.sample(random);
        let x_radius = cluster.radius.sample(random);
        let z_radius = cluster.radius.sample(random);
        for dx in -x_radius..=x_radius {
            for dz in -z_radius..=z_radius {
                let chance = cluster.chance_of_speleothem(x_radius, z_radius, dx, dz);
                self.place_cluster_column(
                    cluster,
                    (x + dx, y, z + dz),
                    dx,
                    dz,
                    wetness,
                    chance,
                    height,
                    density,
                    world,
                    random,
                );
            }
        }
    }

    /// Place one column of a cluster: the game's `placeColumn`, which scans for a floor and a ceiling, rolls a
    /// pool, a stalactite and a stalagmite in that order, and grows whichever of the two it decided on.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn place_cluster_column<R: Draw, W: World>(
        &self,
        cluster: &SpeleothemCluster,
        position: Position,
        dx: i32,
        dz: i32,
        wetness: f32,
        chance: f64,
        cluster_height: i32,
        density: f32,
        world: &mut W,
        random: &mut R,
    ) {
        let (x, y, z) = position;
        let range = cluster.floor_to_ceiling_search_range;
        let ceiling = scan_column(world, x, y, z, 1, range);
        let mut floor = scan_column(world, x, y, z, -1, range);
        cluster_stats::bump(&cluster_stats::COLUMNS);
        if ceiling.is_some() {
            cluster_stats::bump(&cluster_stats::CEILINGS);
        }
        if floor.is_some() {
            cluster_stats::bump(&cluster_stats::FLOORS);
        }
        if ceiling.is_none() && floor.is_none() {
            return;
        }
        // A column needs room to grow in: the game's `Column.create` is empty when the floor and the ceiling are
        // less than two blocks apart, so a crack a block tall is not a column at all.
        if let (Some(ceiling_y), Some(floor_y)) = (ceiling, floor)
            && ceiling_y - floor_y < 2
        {
            return;
        }
        // The pool is rolled before either speleothem, and a pool that lands moves the floor down one.
        if random.next_float() < wetness
            && let Some(floor_y) = floor
            && self.can_place_pool(cluster, world, (x, floor_y, z))
        {
            world.set(
                x,
                floor_y,
                z,
                &BlockState::new("minecraft:water".to_owned()),
            );
            floor = Some(floor_y - 1);
        }
        // A stalactite is capped by the room it hangs in: in the default `floor_and_ceiling` mode the game takes
        // `min(cluster height, ceiling - floor)` with the floor the pool may have moved down. The stalagmite is
        // not: the game's `getMaxHeightForThisColumn` returns the height unchanged in that same mode, so a
        // stalagmite with no ceiling above it grows to the cluster's full height.
        let stalactite_max_height = match (ceiling, floor) {
            (Some(ceiling_y), Some(floor_y)) => cluster_height.min(ceiling_y - floor_y),
            _ => cluster_height,
        };
        // Both coins are drawn whether or not there is anything to grow them from, so the stream stays aligned.
        let want_stalactite = random.next_double() < chance;
        let mut stalactite = 0;
        let mut thickness_seen = 0;
        if let Some(ceiling_y) = ceiling
            && want_stalactite
            && name_at(world, x, ceiling_y, z) != "minecraft:lava"
        {
            let thickness = cluster.speleothem_block_layer_thickness.sample(random);
            thickness_seen = thickness;
            self.replace_with_base(cluster, world, (x, ceiling_y, z), thickness, 1);
            if stalactite_max_height <= 1 {
                cluster_stats::bump(&cluster_stats::TIGHT);
            }
            stalactite = cluster.height_of_column(random, dx, dz, density, stalactite_max_height);
            if stalactite == 0 {
                cluster_stats::bump(&cluster_stats::GATE_ZERO);
            }
        }
        let want_stalagmite = random.next_double() < chance;
        let mut stalagmite = 0;
        if let Some(floor_y) = floor
            && want_stalagmite
            && name_at(world, x, floor_y, z) != "minecraft:lava"
        {
            let thickness = cluster.speleothem_block_layer_thickness.sample(random);
            thickness_seen = thickness;
            self.replace_with_base(cluster, world, (x, floor_y, z), thickness, -1);
            stalagmite = if ceiling.is_some() {
                let difference = random_between_inclusive(
                    random,
                    -cluster.max_stalagmite_stalactite_height_diff,
                    cluster.max_stalagmite_stalactite_height_diff,
                );
                (stalactite + difference).max(0)
            } else {
                cluster.height_of_column(random, dx, dz, density, cluster_height)
            };
        }
        // When the two speleothems would meet, the game picks the seam with one int and splits the room between
        // them: `SpeleothemClusterFeature.placeColumn` offsets 482-602, `Mth.randomBetweenInclusive(random,
        // max(ceiling - stalactite, floor + 1), min(floor + stalagmite, ceiling - 1) + 1)`, then
        // `stalactite = ceiling - pick` and `stalagmite = pick - 1 - floor`. The draw only happens in the
        // overlapping case, so skipping it shifts every later draw in the stream.
        if let (Some(ceiling_y), Some(floor_y)) = (ceiling, floor)
            && ceiling_y - stalactite <= floor_y + stalagmite
        {
            let low = (ceiling_y - stalactite).max(floor_y + 1);
            let high = (floor_y + stalagmite).min(ceiling_y - 1);
            let pick = low + random.next_int((high + 2 - low) as u32) as i32;
            stalactite = ceiling_y - pick;
            stalagmite = pick - 1 - floor_y;
        }
        // A height is only as tall as the room in front of it.
        if let Some(ceiling_y) = ceiling {
            let before = stalactite;
            stalactite = available_height(world, x, ceiling_y - 1, z, -1, stalactite);
            if before > 0 && stalactite == 0 {
                cluster_stats::bump(&cluster_stats::ROOM_ZERO);
            }
        }
        if let Some(floor_y) = floor {
            stalagmite = available_height(world, x, floor_y + 1, z, 1, stalagmite);
        }
        // One column's whole decision, for the runs that ask: `DS_CLUSTER_COLUMN=x,z` prints every column at
        // that world column, which is how a block written where the game has none can be traced to the scan, a
        // coin or a thickness rather than guessed at.
        if std::env::var("DS_CLUSTER_ALL").is_ok() {
            println!(
                "  allcolumn dx {dx} dz {dz} at {x} {y} {z}: ceiling {ceiling:?} floor {floor:?} \
                 chance {chance:.3} thickness {thickness_seen} stalactite {stalactite} \
                 stalagmite {stalagmite}"
            );
        }
        if let Ok(wanted) = std::env::var("DS_CLUSTER_COLUMN") {
            let mut parts = wanted.split(',').map(|part| part.trim().parse::<i32>());
            if let (Some(Ok(want_x)), Some(Ok(want_z))) = (parts.next(), parts.next())
                && want_x == x
                && want_z == z
            {
                println!(
                    "  column {x} {y} {z}: ceiling {ceiling:?} floor {floor:?} wetness {wetness:.3} \
                     chance {chance:.3} density {density:.3} cluster height {cluster_height} \
                     stalactite {stalactite} stalagmite {stalagmite}"
                );
            }
        }
        // Counted after the room clamp, because a height that survives the draw and not the clamp grows nothing.
        if stalactite > 0 {
            cluster_stats::bump(&cluster_stats::STALACTITES);
        }
        if stalagmite > 0 {
            cluster_stats::bump(&cluster_stats::STALAGMITES);
        }
        // The coin is drawn before anything is compared, so a column with nothing to merge still spends it.
        let merged = random.next_boolean()
            && stalactite > 0
            && stalagmite > 0
            && match (ceiling, floor) {
                (Some(ceiling_y), Some(floor_y)) => {
                    stalactite + stalagmite == ceiling_y - floor_y - 1
                }
                _ => false,
            };
        if let Some(ceiling_y) = ceiling {
            self.grow_cluster_column(
                cluster,
                (x, ceiling_y - 1, z),
                -1,
                stalactite,
                merged,
                world,
            );
        }
        if let Some(floor_y) = floor {
            self.grow_cluster_column(cluster, (x, floor_y + 1, z), 1, stalagmite, merged, world);
        }
    }

    /// Grow one column of pointed blocks: the game's `growSpeleothem`, whose base sits against the block behind
    /// it and whose tip is marked as merged when the two tips of a column met.
    fn grow_cluster_column<W: World>(
        &self,
        cluster: &SpeleothemCluster,
        start: Position,
        step: i32,
        height: i32,
        merged: bool,
        world: &mut W,
    ) {
        if height <= 0 {
            return;
        }
        let (x, y, z) = start;
        let behind = name_at(world, x, y - step, z);
        if !cluster.is_base(&self.tags, &behind) {
            return;
        }
        let direction = if step < 0 { "down" } else { "up" };
        let mut position = start;
        for index in 0..height {
            let thickness = if height >= 3 && index == 0 {
                "base"
            } else if height >= 3 && index < height - 2 {
                "middle"
            } else if height >= 2 && index == height - 2 {
                "frustum"
            } else if merged {
                "tip_merge"
            } else {
                "tip"
            };
            let water = name_at(world, position.0, position.1, position.2) == "minecraft:water";
            let state = BlockState::new(cluster.pointed_block.clone())
                .with("vertical_direction", direction)
                .with("thickness", thickness)
                .with("waterlogged", if water { "true" } else { "false" });
            world.set(position.0, position.1, position.2, &state);
            cluster_stats::bump(&cluster_stats::WRITTEN);
            position = (position.0, position.1 + step, position.2);
        }
    }

    /// Write the patch of base block under or over a column: the game's `replaceBlocksWithBaseBlocks`, which only
    /// writes where the block there is one the feature may replace.
    fn replace_with_base<W: World>(
        &self,
        cluster: &SpeleothemCluster,
        world: &mut W,
        from: Position,
        thickness: i32,
        step: i32,
    ) {
        cluster_stats::bump(&cluster_stats::PATCHES);
        let (x, y, z) = from;
        for index in 0..thickness {
            let cursor = y + step * index;
            let name = name_at(world, x, cursor, z);
            // The game stops at the first block it may not replace, so a patch never reaches past stone it
            // cannot take: `placeBaseBlockIfPossible` returns false and `replaceBlocksWithBaseBlocks` returns.
            if !cluster.may_replace(&self.tags, &name) {
                return;
            }
            world.set(x, cursor, z, &BlockState::new(cluster.base_block.clone()));
            cluster_stats::bump(&cluster_stats::BASE_WRITTEN);
        }
    }

    /// Whether a pool may sit at a position: the block there is neither water nor the cluster's own blocks, the
    /// block above it is not water, and the stone it sits in is stone or water on every side.
    fn can_place_pool<W: World>(
        &self,
        cluster: &SpeleothemCluster,
        world: &W,
        position: Position,
    ) -> bool {
        let (x, y, z) = position;
        let here = name_at(world, x, y, z);
        if here == "minecraft:water" || here == cluster.base_block || here == cluster.pointed_block
        {
            return false;
        }
        if name_at(world, x, y + 1, z) == "minecraft:water" {
            return false;
        }
        let stone = |name: &str| {
            name == "minecraft:water" || self.tags.contains("minecraft:base_stone_overworld", name)
        };
        stone(&name_at(world, x, y - 1, z))
            && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .all(|(dx, dz)| stone(&name_at(world, x + dx, y, z + dz)))
    }

    /// Write the base block at a position if the block there is one the speleothem may replace.
    fn place_base_block<W: World>(
        &self,
        world: &mut W,
        speleothem: &Speleothem,
        position: Position,
    ) {
        let (x, y, z) = position;
        let Some(state) = world.state(x, y, z) else {
            return;
        };
        if self.tags.contains(&speleothem.replaceable, state.name()) {
            world.set(x, y, z, &BlockState::new(speleothem.base_block.clone()));
        }
    }

    #[allow(clippy::too_many_lines)]
    /// Place one speleothem, the game's own order: pick the tip's direction from the block above or below, write
    /// the patch of base blocks around its root, then grow the column of pointed blocks from the root to the tip.
    ///
    /// The three properties every pointed block carries are written here rather than dropped: a tip is
    /// `tip_direction` (down or up), `thickness` (tip, frustum, middle, base) and whether the position is water.
    fn place_speleothem<R: Draw, W: World>(
        &self,
        speleothem: &Speleothem,
        origin: Position,
        world: &mut W,
        random: &mut R,
    ) {
        let is_base = |name: &str| {
            name == speleothem.base_block || self.tags.contains(&speleothem.replaceable, name)
        };
        let (x, y, z) = origin;
        // A tip points down when the block above it is a base and up when the block below is, and a coin decides
        // when both are.
        let can_above = is_base(&name_at(world, x, y + 1, z));
        let can_below = is_base(&name_at(world, x, y - 1, z));
        let down = match (can_above, can_below) {
            // The game's `getTipDirection` draws a boolean here, not an int: the two consume different numbers
            // of bits from the stream, and every coin after this one lands elsewhere if the wrong one is drawn.
            (true, true) => random.next_boolean(),
            (true, false) => true,
            (false, true) => false,
            (false, false) => return,
        };
        let step = if down { -1 } else { 1 };
        // The root is the base block the column grows out of, on the far side of the origin from the tip.
        let root = (x, y - step, z);
        self.place_base_block(world, speleothem, root);
        // The four horizontal directions in the game's own order, which is the order it spends its draws in:
        // `Direction.Plane.HORIZONTAL` runs north, south, west, east.
        let horizontal: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
        // A further hop goes in any of the six directions, because the game draws it with `Direction.getRandom`,
        // which is `nextInt(6)` over every direction and not a pick among the horizontal four.
        let six: [(i32, i32, i32); 6] = [
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
            (-1, 0, 0),
            (1, 0, 0),
        ];
        for (dx, dz) in horizontal {
            if random.next_float() > speleothem.chance_of_directional_spread {
                continue;
            }
            let first = (root.0 + dx, root.1, root.2 + dz);
            self.place_base_block(world, speleothem, first);
            if random.next_float() > speleothem.chance_of_spread_radius2 {
                continue;
            }
            let (sx, sy, sz) = six[random.next_int(6) as usize];
            let second = (first.0 + sx, first.1 + sy, first.2 + sz);
            self.place_base_block(world, speleothem, second);
            if random.next_float() > speleothem.chance_of_spread_radius3 {
                continue;
            }
            let (tx, ty, tz) = six[random.next_int(6) as usize];
            self.place_base_block(
                world,
                speleothem,
                (second.0 + tx, second.1 + ty, second.2 + tz),
            );
        }
        let taller = random.next_float() < speleothem.chance_of_taller_generation && {
            let next = name_at(world, x, y + step, z);
            next == "minecraft:air" || next == "minecraft:water"
        };
        let height = if taller { 2 } else { 1 };
        // The column only grows when the origin itself is a base: the game checks the block behind its first
        // pointed block, and that block sits one step past the origin, so the block behind it is the origin. The
        // patch above can have just written a base there, which is why the check comes after it.
        if !is_base(&name_at(world, x, y, z)) {
            return;
        }
        let direction = if down { "down" } else { "up" };
        // The first pointed block is one step past the origin, not at it.
        let mut position = (x, y + step, z);
        for index in 0..height {
            let thickness = if height >= 3 && index == 0 {
                "base"
            } else if height >= 3 && index < height - 2 {
                "middle"
            } else if index == height - 2 && height >= 2 {
                "frustum"
            } else {
                "tip"
            };
            let water = name_at(world, position.0, position.1, position.2) == "minecraft:water";
            let state = BlockState::new(speleothem.pointed_block.clone())
                .with("vertical_direction", direction)
                .with("thickness", thickness)
                .with("waterlogged", if water { "true" } else { "false" });
            world.set(position.0, position.1, position.2, &state);
            position = (position.0, position.1 + step, position.2);
        }
    }

    /// Place one ore at one position, exactly as `OreFeature.place` and `doPlace` do.
    // The body is the game's own `place` and `doPlace` in order, and splitting it would hide which draw is which.
    // The halvings are the game's own arithmetic, kept as written so they can be read against its bytecode.
    #[allow(clippy::too_many_lines, clippy::manual_midpoint)]
    fn place_ore<R: Draw, W: World>(
        &self,
        ore: &Ore,
        origin: Position,
        world: &mut W,
        random: &mut R,
    ) {
        let size = ore.size;
        if size <= 0 {
            return;
        }
        let (origin_x, origin_y, origin_z) = origin;
        let angle = random.next_float() * std::f32::consts::PI;
        let spread = size as f32 / 8.0;
        let half = (((size as f32 / 16.0) * 2.0 + 1.0) * 0.5).ceil() as i32;
        let min_x = f64::from(origin_x) + f64::from(angle.sin()) * f64::from(spread);
        let max_x = f64::from(origin_x) - f64::from(angle.sin()) * f64::from(spread);
        let min_z = f64::from(origin_z) + f64::from(angle.cos()) * f64::from(spread);
        let max_z = f64::from(origin_z) - f64::from(angle.cos()) * f64::from(spread);
        let min_y = f64::from(origin_y + random.next_int(3) as i32 - 2);
        let max_y = f64::from(origin_y + random.next_int(3) as i32 - 2);
        // The box the vein is allowed to write in, and its side: the game passes the corner and the side to
        // `doPlace`, not the three coordinates, and the corner's height is only used for the heightmap check.
        let box_x = origin_x - spread.ceil() as i32 - half;
        let box_z = origin_z - spread.ceil() as i32 - half;
        // The game's own side: twice the spread plus one half, not twice the sum.
        let box_size = 2 * spread.ceil() as i32 + half;

        // The vein only starts if some column of its box has a floor at or above the box's bottom. Without this
        // test a vein in open air still draws its steps, and every vein after it in the chunk lands elsewhere:
        // the ores whose height range reaches above the terrain drift, the ones below it do not.
        let floor = origin_y - 2 - half;
        let highest = (box_x..box_x + box_size)
            .filter_map(|x| {
                (box_z..box_z + box_size)
                    .filter_map(|z| world.top(x, z))
                    .max()
            })
            .max();
        // The game asks its `OCEAN_FLOOR_WG` heightmap whether any column of the box reaches the box's bottom. A
        // heightmap value is the first free height above a column's top block, which is one more than the top
        // block this asks for, and a gate that forgets that drops the veins that start exactly at a column's top.
        let has_floor = highest.is_some_and(|top| top + 1 >= floor);
        if std::env::var("DS_ORE_GATE").is_ok() {
            println!("  gate {origin:?} floor {floor} highest {highest:?} runs {has_floor}");
        }
        if !has_floor && std::env::var("DS_ORE_NO_GATE").is_err() {
            return;
        }

        // The steps along the vein, each with a radius.
        let size_usize = size as usize;
        let mut steps: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(size_usize);
        let mut widest = 0.0_f64;
        for step in 0..size_usize {
            let along = step as f32 / size as f32;
            let x = lerp(f64::from(along), min_x, max_x);
            let y = lerp(f64::from(along), min_y, max_y);
            let z = lerp(f64::from(along), min_z, max_z);
            let drawn = random.next_double() * f64::from(size) / 16.0;
            let radius =
                ((f64::from((std::f32::consts::PI * along).sin()) + 1.0) * drawn + 1.0) * 0.5;
            widest = widest.max(radius);
            steps.push((x, y, z, radius));
        }

        // A step that swallows another replaces it.
        let step_length = (length(max_x - min_x, max_z - min_z, max_y - min_y)) / f64::from(size);
        for first in 0..size_usize.saturating_sub(1) {
            if steps[first].3 <= 0.0 {
                continue;
            }
            for second in first + 1..size_usize {
                if steps[second].3 <= 0.0 {
                    continue;
                }
                let apart = (second - first) as f64 * step_length;
                let difference = steps[first].3 - steps[second].3;
                if difference * difference > apart * apart {
                    if difference > 0.0 {
                        steps[second].3 = -1.0;
                    } else {
                        steps[first].3 = -1.0;
                        break;
                    }
                }
                if apart > widest {
                    break;
                }
            }
        }

        // The vertical span of every column the vein reaches, as the union of the steps' slices.
        let columns = (box_size * box_size).max(1) as usize;
        let mut lower = vec![i32::MAX; columns];
        let mut upper = vec![i32::MIN; columns];
        let (mut tracked_min_x, mut tracked_max_x) = (box_size, -1);
        let (mut tracked_min_z, mut tracked_max_z) = (box_size, -1);
        for (x, y, z, radius) in &steps {
            if *radius < 0.0 {
                continue;
            }
            let radius_sq = radius * radius;
            let min_cell_x = (x - radius).floor() as i32;
            let min_cell_z = (z - radius).floor() as i32;
            let min_cell_x = min_cell_x.max(box_x);
            let min_cell_z = min_cell_z.max(box_z);
            let max_cell_x = ((x + radius).floor() as i32).clamp(min_cell_x, box_x + box_size - 1);
            let max_cell_z = ((z + radius).floor() as i32).clamp(min_cell_z, box_z + box_size - 1);
            tracked_min_x = tracked_min_x.min(min_cell_x - box_x);
            tracked_max_x = tracked_max_x.max(max_cell_x - box_x);
            tracked_min_z = tracked_min_z.min(min_cell_z - box_z);
            tracked_max_z = tracked_max_z.max(max_cell_z - box_z);
            for cell_x in min_cell_x..=max_cell_x {
                let dx = f64::from(cell_x) + 0.5 - x;
                let remaining_x = radius_sq - dx * dx;
                if remaining_x <= 0.0 {
                    continue;
                }
                for cell_z in min_cell_z..=max_cell_z {
                    let dz = f64::from(cell_z) + 0.5 - z;
                    let remaining = remaining_x - dz * dz;
                    if remaining <= 0.0 {
                        continue;
                    }
                    let root = remaining.sqrt();
                    let low = ((y - 0.5 - root).floor() as i32 + 1).max(self.min_y);
                    let high = ((y - 0.5 + root).ceil() as i32 - 1).min(self.max_y);
                    if low > high {
                        continue;
                    }
                    let index = ((cell_x - box_x) * box_size + (cell_z - box_z)) as usize;
                    if index >= columns {
                        continue;
                    }
                    lower[index] = lower[index].min(low);
                    upper[index] = upper[index].max(high);
                }
            }
        }

        let debug = std::env::var("DS_ORE_DEBUG").is_ok();
        if debug {
            let alive = steps.iter().filter(|step| step.3 > 0.0).count();
            let columns_with_spans = lower
                .iter()
                .zip(upper.iter())
                .filter(|(low, _)| **low != i32::MAX)
                .count();
            println!(
                "  vein at {origin:?}: size {size}, half {half}, box {box_size}, steps alive {alive}/{size_usize}, \
                 tracked x {tracked_min_x}..={tracked_max_x} z {tracked_min_z}..={tracked_max_z}, \
                 columns with a span {columns_with_spans}"
            );
        }
        // Write.
        let mut written = 0_usize;
        for offset_x in tracked_min_x..=tracked_max_x {
            for offset_z in tracked_min_z..=tracked_max_z {
                if offset_x < 0 || offset_z < 0 || offset_x >= box_size || offset_z >= box_size {
                    continue;
                }
                let index = (offset_x * box_size + offset_z) as usize;
                let low = lower[index];
                if low == i32::MAX {
                    continue;
                }
                let x = box_x + offset_x;
                let z = box_z + offset_z;
                for y in low..=upper[index] {
                    let current = world.state(x, y, z);
                    let current = current.as_ref().map_or("minecraft:air", BlockState::name);
                    for target in &ore.targets {
                        if !target.predicate.test(&self.tags, current, y) {
                            continue;
                        }
                        // The game's `checkAirExposure`: the discard chance is drawn first, but it only
                        // refuses a block that is actually next to air. Applying it to every block - which this
                        // did - throws away about half of a vein like coal's, whose chance is a half.
                        if !air_exposure_allows(ore.discard_on_air, world, x, y, z, random) {
                            break;
                        }
                        world.set(x, y, z, &BlockState::new(target.state.clone()));
                        written += 1;
                        break;
                    }
                }
            }
        }
        if debug {
            println!("  vein at {origin:?} wrote {written} blocks");
        }
    }
}

/// The game's `checkAirExposure`: whether a block may be written given the ore's discard chance.
///
/// `shouldSkipAirCheck` answers true without drawing when the chance is zero, and false without drawing when it is
/// one; between the two it draws once and skips the air check when the draw is at or above the chance. A block that
/// does not skip the check is written only when it is not next to air.
fn air_exposure_allows<R: Draw, W: World>(
    chance: f32,
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    random: &mut R,
) -> bool {
    let skip = if chance <= 0.0 {
        true
    } else if chance >= 1.0 {
        false
    } else {
        random.next_float() >= chance
    };
    skip || !is_adjacent_to_air(world, x, y, z)
}

/// Whether any of a position's six neighbours is air: the game's `isAdjacentToAir`.
fn is_adjacent_to_air<W: World>(world: &W, x: i32, y: i32, z: i32) -> bool {
    [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ]
    .iter()
    .any(|(dx, dy, dz)| name_at(world, x + dx, y + dy, z + dz) == "minecraft:air")
}

/// The draws a feature makes. Both generators the game uses for features answer these, so the stage can be run
/// over either while it is being brought into line with the game.
/// The blocks a dungeon will not write over: the game's `FEATURES_CANNOT_REPLACE` tag, read from the pack.
const CANNOT_REPLACE: [&str; 7] = [
    "minecraft:bedrock",
    "minecraft:spawner",
    "minecraft:chest",
    "minecraft:end_portal_frame",
    "minecraft:reinforced_deepslate",
    "minecraft:trial_spawner",
    "minecraft:vault",
];

/// The lowest block of the overworld, which is what the game compares against before it opens a hole in a floor.
const WORLD_MIN_Y: i32 = -64;

impl FeatureStage {
    /// One cell of a dungeon's shell or interior, written the way the game writes it.
    fn write_room_cell<W: World, R: Draw>(
        world: &mut W,
        random: &mut R,
        at: Position,
        y: i32,
        shell: bool,
    ) {
        let state = world.state(at.0, at.1, at.2);
        if shell {
            let floor_open = at.1 >= WORLD_MIN_Y
                && !world
                    .state(at.0, at.1 - 1, at.2)
                    .is_some_and(|state| stops_motion(state.name()));
            if floor_open {
                // `MonsterRoomFeature.AIR` is `Blocks.CAVE_AIR.defaultBlockState()`, not plain air: every cell the
                // room clears is cave_air, and the comparison counts a plain air as a different block.
                world.set(at.0, at.1, at.2, &BlockState::new("minecraft:cave_air"));
            } else if state
                .as_ref()
                .is_some_and(|state| stops_motion(state.name()))
                && !is_named(state.as_ref(), "minecraft:chest")
            {
                let block = if y == -1 && random.next_int(4) != 0 {
                    "minecraft:mossy_cobblestone"
                } else {
                    "minecraft:cobblestone"
                };
                safe_set(world, at, block);
            }
        } else if !is_named(state.as_ref(), "minecraft:chest")
            && !is_named(state.as_ref(), "minecraft:spawner")
        {
            safe_set(world, at, "minecraft:cave_air");
        }
    }

    /// A dungeon: a cobblestone room with air inside, chests in the walls and a spawner at its centre.
    ///
    /// The room is the game's own shape - a radius of two or three in x and z, five blocks tall - and it is only
    /// built where the rock above and below is solid and its walls hold between one and five open cells. The
    /// interior is air, which is why a dungeon reads as cave volume in a block comparison.
    /// A spring: one fluid block, placed only where the rock around the position has the shape the pack asks
    /// for. The game reads `requires_block_below` as true, `rock_count` as 4 and `hole_count` as 1 when the pack
    /// leaves them out, which every spring in the 26.4 pack does.
    fn place_spring<W: World>(spring: &Spring, position: Position, world: &mut W) {
        let (x, y, z) = position;
        if std::env::var("DS_SPRING").is_ok() {
            println!("SPRING attempt at {position:?}");
        }
        let rock = |world: &W, x: i32, y: i32, z: i32| {
            world.state(x, y, z).is_some_and(|state| {
                spring
                    .valid_blocks
                    .iter()
                    .any(|block| block == state.name())
            })
        };
        let empty = |world: &W, x: i32, y: i32, z: i32| {
            world.state(x, y, z).is_none_or(|state| {
                matches!(
                    state.name(),
                    "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                )
            })
        };
        if !rock(world, x, y + 1, z) {
            return;
        }
        if spring.requires_block_below && !rock(world, x, y - 1, z) {
            return;
        }
        // The position itself has to be air or rock: the game refuses a spring inside anything else.
        if world.state(x, y, z).is_some_and(|state| {
            !matches!(
                state.name(),
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            ) && !spring
                .valid_blocks
                .iter()
                .any(|block| block == state.name())
        }) {
            return;
        }
        let neighbours = [
            (x - 1, y, z),
            (x + 1, y, z),
            (x, y, z - 1),
            (x, y, z + 1),
            (x, y - 1, z),
        ];
        let rocks = neighbours
            .iter()
            .filter(|(nx, ny, nz)| rock(world, *nx, *ny, *nz))
            .count() as i32;
        let holes = neighbours
            .iter()
            .filter(|(nx, ny, nz)| empty(world, *nx, *ny, *nz))
            .count() as i32;
        if rocks != spring.rock_count || holes != spring.hole_count {
            return;
        }
        world.set(x, y, z, &spring.state);
    }

    fn place_monster_room<W: World, R: Draw>(origin: Position, world: &mut W, random: &mut R) {
        if std::env::var("DS_ROOM_COUNT").is_ok() {
            println!("ROOM attempt at {origin:?}");
        }
        let (ox, oy, oz) = origin;
        let radius_x = i32::try_from(random.next_int(2)).unwrap_or(0) + 2;
        let radius_z = i32::try_from(random.next_int(2)).unwrap_or(0) + 2;
        let (x0, x1) = (-radius_x - 1, radius_x + 1);
        let (z0, z1) = (-radius_z - 1, radius_z + 1);
        // The game asks `BlockState.isSolid()`, which is false for air, fluids and anything without a full
        // collision shape. `stops_motion` alone answers true for air, so a room could be built in open sky: that
        // is where a spurious dungeon comes from.
        let solid = |world: &W, x: i32, y: i32, z: i32| {
            world.state(x, y, z).is_some_and(|state| {
                let name = state.name();
                stops_motion(name)
                    && !matches!(
                        name,
                        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                    )
            })
        };
        let empty = |world: &W, x: i32, y: i32, z: i32| {
            world.state(x, y, z).is_none_or(|state| {
                matches!(
                    state.name(),
                    "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                )
            })
        };
        // The room needs rock above and below, and one to five open cells in its walls, which is what keeps a
        // dungeon out of open air.
        let mut open = 0;
        for x in x0..=x1 {
            for y in -1..=4 {
                for z in z0..=z1 {
                    let here = solid(world, ox + x, oy + y, oz + z);
                    if y == -1 && !here {
                        return;
                    }
                    if y == 4 && !here {
                        return;
                    }
                    if (x == x0 || x == x1 || z == z0 || z == z1)
                        && y == 0
                        && empty(world, ox + x, oy, oz + z)
                        && empty(world, ox + x, oy + 1, oz + z)
                    {
                        open += 1;
                    }
                }
            }
        }
        if !(1..=5).contains(&open) {
            if std::env::var("DS_ROOM_COUNT").is_ok() {
                println!("ROOM rejected: {open} open cells");
            }
            return;
        }
        for x in x0..=x1 {
            for y in (-1..=3).rev() {
                for z in z0..=z1 {
                    let shell = x == x0 || y == -1 || z == z0 || x == x1 || y == 4 || z == z1;
                    Self::write_room_cell(world, random, (ox + x, oy + y, oz + z), y, shell);
                }
            }
        }
        for _ in 0..2 {
            for _ in 0..3 {
                let cx = ox
                    + i32::try_from(random.next_int(radius_x.unsigned_abs() * 2 + 1)).unwrap_or(0)
                    - radius_x;
                let cz = oz
                    + i32::try_from(random.next_int(radius_z.unsigned_abs() * 2 + 1)).unwrap_or(0)
                    - radius_z;
                let at = (cx, oy, cz);
                if !empty(world, cx, oy, cz) {
                    continue;
                }
                let mut walls = 0;
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if solid(world, cx + dx, oy, cz + dz) {
                        walls += 1;
                    }
                }
                if walls != 1 {
                    continue;
                }
                safe_set(world, at, "minecraft:chest");
                break;
            }
        }
        safe_set(world, origin, "minecraft:spawner");
    }
}

/// Whether a state is the named block.
fn is_named(state: Option<&BlockState>, name: &str) -> bool {
    state.is_some_and(|state| state.name() == name)
}

/// Write a block, unless it is one the game's features are not allowed to replace.
fn safe_set<W: World>(world: &mut W, at: Position, block: &str) {
    if world
        .state(at.0, at.1, at.2)
        .is_some_and(|state| CANNOT_REPLACE.contains(&state.name()))
    {
        return;
    }
    world.set(at.0, at.1, at.2, &BlockState::new(block));
}

pub trait Draw {
    /// A value in `[0, 1)` with a float's precision.
    fn next_float(&mut self) -> f32;
    /// A value in `[0, 1)` with a double's.
    fn next_double(&mut self) -> f64;
    /// A value in `[0, bound)`.
    fn next_int(&mut self, bound: u32) -> u32;
    /// A value off a normal curve, which is what a clamped normal provider draws.
    fn next_gaussian(&mut self) -> f64;
    /// A coin, which costs one bit rather than a bounded draw.
    fn next_boolean(&mut self) -> bool;
    /// The stream's state, for a trace that has to line up with the game's own stream.
    fn state(&self) -> String {
        "?".to_owned()
    }
}

impl Draw for Xoroshiro {
    fn next_float(&mut self) -> f32 {
        Self::next_float(self)
    }
    fn next_double(&mut self) -> f64 {
        Self::next_double(self)
    }
    fn next_int(&mut self, bound: u32) -> u32 {
        Self::next_int(self, bound)
    }
    fn next_boolean(&mut self) -> bool {
        // One whole generator output, keeping its top bit, which is the game's `nextBoolean` on this source.
        self.next_long() >> 63 != 0
    }
    fn next_gaussian(&mut self) -> f64 {
        // The bare source holds no gaussian state, so the draw is built from its own doubles and nothing is
        // cached; a caller that needs the cache draws through `WorldgenRandom`.
        let (first, squared) = loop {
            let first = 2.0 * self.next_double() - 1.0;
            let second = 2.0 * self.next_double() - 1.0;
            let squared = first * first + second * second;
            if squared < 1.0 && squared != 0.0 {
                break (first, squared);
            }
        };
        first * (-2.0 * squared.ln() / squared).sqrt()
    }
}

impl Draw for WorldgenRandom {
    fn state(&self) -> String {
        let (low, high, cached) = WorldgenRandom::state(self);
        format!("{low}:{high}:g{}", u8::from(cached))
    }
    fn next_float(&mut self) -> f32 {
        Self::next_float(self)
    }
    fn next_gaussian(&mut self) -> f64 {
        Self::next_gaussian(self)
    }
    fn next_boolean(&mut self) -> bool {
        Self::next_boolean(self)
    }
    fn next_double(&mut self) -> f64 {
        Self::next_double(self)
    }
    fn next_int(&mut self, bound: u32) -> u32 {
        Self::next_int_bounded(self, bound as i32) as u32
    }
}

impl Draw for LegacyRandom {
    fn next_float(&mut self) -> f32 {
        Self::next_float(self)
    }
    fn next_gaussian(&mut self) -> f64 {
        Self::next_gaussian(self)
    }
    fn next_boolean(&mut self) -> bool {
        Self::next_boolean(self)
    }
    fn next_double(&mut self) -> f64 {
        Self::next_double(self)
    }
    fn next_int(&mut self, bound: u32) -> u32 {
        Self::next_int_bounded(self, bound as i32) as u32
    }
}

/// How much work the cluster did, for the runs that ask: a feature that places nothing and a feature that was
/// never called look the same in a block count, and telling them apart is what this is for.
pub mod cluster_stats {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The feature being placed right now, for the chain trace: the id is not carried into the walk.
    pub static CURRENT_FEATURE: Mutex<String> = Mutex::new(String::new());

    /// The chunk whose decoration is running, so a placement can be attributed to the chain that produced it.
    /// A feature started in one chunk can land in another, and only the source chunk names the seed.
    pub static CURRENT_CHUNK: Mutex<Option<(i32, i32)>> = Mutex::new(None);

    /// Clusters the stage was asked to place.
    pub static CLUSTERS: AtomicUsize = AtomicUsize::new(0);
    /// Columns those clusters walked.
    pub static COLUMNS: AtomicUsize = AtomicUsize::new(0);
    /// Columns that found a floor.
    pub static FLOORS: AtomicUsize = AtomicUsize::new(0);
    /// Columns that found a ceiling.
    pub static CEILINGS: AtomicUsize = AtomicUsize::new(0);
    /// Stalactites grown.
    pub static STALACTITES: AtomicUsize = AtomicUsize::new(0);
    /// Stalagmites grown.
    pub static STALAGMITES: AtomicUsize = AtomicUsize::new(0);
    /// Pointed blocks written, whether or not the world kept them.
    pub static WRITTEN: AtomicUsize = AtomicUsize::new(0);
    /// Clusters refused because the origin was neither air nor water, which is the game's own gate.
    pub static REFUSED: AtomicUsize = AtomicUsize::new(0);
    /// Base blocks written under and over the columns.
    pub static BASE_WRITTEN: AtomicUsize = AtomicUsize::new(0);
    /// Patches attempted, which is one per branch that grew far enough to want one.
    pub static PATCHES: AtomicUsize = AtomicUsize::new(0);
    /// Columns whose stalactite height came out zero, and why: the density gate or the room clamp.
    pub static GATE_ZERO: AtomicUsize = AtomicUsize::new(0);
    /// Columns whose stalactite height was cut to zero by the room in front of it.
    pub static ROOM_ZERO: AtomicUsize = AtomicUsize::new(0);
    /// Stalactite branches whose tallest possible height was one block or none at all.
    pub static TIGHT: AtomicUsize = AtomicUsize::new(0);

    /// Add one to a counter.
    pub fn bump(counter: &AtomicUsize) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// The counters, in the order they are named above.
    #[must_use]
    pub fn read() -> [usize; 13] {
        [
            CLUSTERS.load(Ordering::Relaxed),
            COLUMNS.load(Ordering::Relaxed),
            FLOORS.load(Ordering::Relaxed),
            CEILINGS.load(Ordering::Relaxed),
            STALACTITES.load(Ordering::Relaxed),
            STALAGMITES.load(Ordering::Relaxed),
            WRITTEN.load(Ordering::Relaxed),
            REFUSED.load(Ordering::Relaxed),
            BASE_WRITTEN.load(Ordering::Relaxed),
            PATCHES.load(Ordering::Relaxed),
            GATE_ZERO.load(Ordering::Relaxed),
            ROOM_ZERO.load(Ordering::Relaxed),
            TIGHT.load(Ordering::Relaxed),
        ]
    }
}

/// A generator a feature's stream can be started on.
trait FromSeed {
    /// Start the stream at a seed.
    fn from_seed(seed: i64) -> Self;
}

impl FromSeed for Xoroshiro {
    fn from_seed(seed: i64) -> Self {
        Self::from_seed(seed)
    }
}

impl FromSeed for WorldgenRandom {
    fn from_seed(seed: i64) -> Self {
        Self::new(seed)
    }
}

impl FromSeed for LegacyRandom {
    fn from_seed(seed: i64) -> Self {
        Self::new(seed)
    }
}

/// Read a per-step feature order file: one `step index id` per line, `#` starting a comment.
///
/// The file is the game's own answer for a version, printed from its sorter; see `data/feature_order_26.4.1.txt`.
#[must_use]
pub fn parse_feature_order(text: &str) -> BTreeMap<(usize, String), usize> {
    let mut order = BTreeMap::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut parts = line.split_whitespace();
        let (Some(step), Some(index), Some(id)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(step), Ok(index)) = (step.parse::<usize>(), index.parse::<usize>()) else {
            continue;
        };
        order.insert((step, format!("minecraft:{id}")), index);
    }
    order
}

/// A height from a provider, with the draws the game makes.
fn sample_height<R: Draw>(provider: &HeightProvider, random: &mut R, anchor: AnchorContext) -> i32 {
    let between = |random: &mut R, low: i32, high: i32| -> i32 {
        if high < low {
            return low;
        }
        low + random.next_int((high - low + 1) as u32) as i32
    };
    match provider {
        HeightProvider::Uniform { min, max } => {
            between(random, min.resolve(&anchor), max.resolve(&anchor))
        }
        HeightProvider::Trapezoid { min, max, plateau } => {
            let low = min.resolve(&anchor);
            let high = max.resolve(&anchor);
            if low > high {
                return low;
            }
            let range = high - low;
            if *plateau >= range {
                return between(random, low, high);
            }
            let half = (range - *plateau) / 2;
            let other = range - half;
            low + between(random, 0, other) + between(random, 0, half)
        }
    }
}

/// Walk one position through the placement modifiers, placing as soon as the last one has run.
///
/// This is the game's own order: a stream of positions, each drawn and then handed to the feature before the next
/// one is drawn. Batching the expansion and placing afterwards draws the same numbers in a different order.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn walk<R: Draw>(
    modifiers: &[Modifier],
    at: usize,
    position: Position,
    random: &mut R,
    anchor: AnchorContext,
    sink: &mut impl FnMut(Position, Step<'_>, &mut R) -> Option<i32>,
    allowed: Option<&BTreeSet<String>>,
    biome_at: &dyn Fn(i32, i32, i32) -> Option<String>,
) {
    let Some(modifier) = modifiers.get(at) else {
        sink(position, Step::Place(None), random);
        return;
    };
    let (x, y, z) = position;
    match modifier {
        Modifier::Count(count) => {
            let times = match count {
                Count::Constant(value) => *value,
                Count::Uniform { min, max } => {
                    if *max < *min {
                        *min
                    } else {
                        *min + random.next_int((*max - *min + 1) as u32) as i32
                    }
                }
                // A weighted list draws one index from the total weight and walks it, which is the game's
                // `WeightedList.getOrThrow`.
                Count::Weighted(list) => {
                    let total: i32 = list.iter().map(|(_, weight)| weight.max(&0)).sum();
                    if total <= 0 {
                        0
                    } else {
                        let mut pick = random.next_int(total as u32) as i32;
                        let mut chosen = list.first().map_or(0, |(value, _)| *value);
                        for (value, weight) in list {
                            pick -= weight.max(&0);
                            if pick < 0 {
                                chosen = *value;
                                break;
                            }
                        }
                        if std::env::var("DS_TREE_POS").is_ok() {
                            println!("  weighted count {chosen}");
                        }
                        chosen
                    }
                }
            };
            if let Ok(wanted) = std::env::var("DS_CHAIN_TRACE") {
                let id = cluster_stats::CURRENT_FEATURE
                    .lock()
                    .map_or_else(|_| String::new(), |slot| slot.clone());
                if id.contains(&wanted) {
                    println!("  inner {times} at {position:?} state {}", random.state());
                }
            }
            for _ in 0..times {
                walk(
                    modifiers,
                    at + 1,
                    position,
                    random,
                    anchor,
                    sink,
                    allowed,
                    biome_at,
                );
            }
        }
        Modifier::Rarity(chance) => {
            if random.next_float() < 1.0 / *chance {
                walk(
                    modifiers,
                    at + 1,
                    position,
                    random,
                    anchor,
                    sink,
                    allowed,
                    biome_at,
                );
            }
        }
        Modifier::InSquare => {
            let next_x = x + random.next_int(16) as i32;
            let next_z = z + random.next_int(16) as i32;
            if let Ok(wanted) = std::env::var("DS_CHAIN_TRACE") {
                let id = cluster_stats::CURRENT_FEATURE
                    .lock()
                    .map_or_else(|_| String::new(), |slot| slot.clone());
                if id.contains(&wanted) {
                    println!("  square {next_x} {y} {next_z} state {}", random.state());
                }
            }
            walk(
                modifiers,
                at + 1,
                (next_x, y, next_z),
                random,
                anchor,
                sink,
                allowed,
                biome_at,
            );
        }
        Modifier::HeightRange(provider) => {
            let next_y = sample_height(provider, random, anchor);
            if let Ok(wanted) = std::env::var("DS_CHAIN_TRACE") {
                let id = cluster_stats::CURRENT_FEATURE
                    .lock()
                    .map_or_else(|_| String::new(), |slot| slot.clone());
                if id.contains(&wanted) {
                    println!("  height {x} {next_y} {z} state {}", random.state());
                }
            }
            walk(
                modifiers,
                at + 1,
                (x, next_y, z),
                random,
                anchor,
                sink,
                allowed,
                biome_at,
            );
        }
        // The game's biome filter: the position survives only where the biome there is one of the biomes that hold
        // this feature. A single-biome run has nothing to filter, and answers without asking.
        Modifier::Offset {
            x: dx,
            y: dy,
            z: dz,
        } => {
            let offset_x = sample_int(dx, random);
            let offset_y = sample_int(dy, random);
            let offset_z = sample_int(dz, random);
            walk(
                modifiers,
                at + 1,
                (x + offset_x, y + offset_y, z + offset_z),
                random,
                anchor,
                sink,
                allowed,
                biome_at,
            );
        }
        // The trees' check: the position has to hold ground the sapling can stand on. The predicate is answered by
        // the caller, which holds the world, and it places the feature itself when it holds.
        Modifier::BlockPredicateFilter(predicate) => {
            sink(position, Step::Place(Some(predicate)), random);
        }
        // The column's top, read from the world the caller holds: the trees are placed on the surface.
        Modifier::Heightmap(kind) => {
            let found = sink(position, Step::Height(*kind), random);
            if found.is_none() && std::env::var("DS_TREE_POS").is_ok() {
                println!("  heightmap none at {position:?}");
            }
            if let Some(next_y) = found {
                walk(
                    modifiers,
                    at + 1,
                    (x, next_y, z),
                    random,
                    anchor,
                    sink,
                    allowed,
                    biome_at,
                );
            }
        }
        // The game measures the water over a column as the gap between its surface and its floor, and keeps the
        // position only when that is shallow enough.
        Modifier::SurfaceWaterDepth { max_water_depth } => {
            let floor = sink(position, Step::Height(HeightmapKind::OceanFloor), random);
            let surface = sink(position, Step::Height(HeightmapKind::WorldSurface), random);
            if std::env::var("DS_TREE_POS").is_ok()
                && let (Some(floor), Some(surface)) = (floor, surface)
                && surface - floor > *max_water_depth
            {
                println!(
                    "  water drop {position:?} floor {floor} surface {surface} depth {}",
                    surface - floor
                );
            }
            if let (Some(floor), Some(surface)) = (floor, surface)
                && surface - floor <= *max_water_depth
            {
                walk(
                    modifiers,
                    at + 1,
                    position,
                    random,
                    anchor,
                    sink,
                    allowed,
                    biome_at,
                );
            }
        }
        Modifier::Biome => {
            let found = biome_at(x, y, z);
            let keep = allowed.is_none_or(|names| {
                let keep = found.as_ref().is_some_and(|name| names.contains(name));
                if !keep && std::env::var("DS_BIOME_DEBUG").is_ok() {
                    println!("  drop {x} {y} {z} biome {found:?}");
                }
                keep
            });
            if keep {
                walk(
                    modifiers,
                    at + 1,
                    position,
                    random,
                    anchor,
                    sink,
                    allowed,
                    biome_at,
                );
            }
        }
    }
}

/// The length of a vector, as the game's `Mth.length`.
fn length(x: f64, y: f64, z: f64) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

/// The game's `Mth.lerp`: `start + delta * amount`.
fn lerp(amount: f64, start: f64, end: f64) -> f64 {
    start + (end - start) * amount
}

/// Every json file under a directory, following subdirectories, in a stable order.
pub(crate) fn json_files(root: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(std::ffi::OsStr::to_str) == Some("json") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The id a pack file goes by: its path under the directory it was found in, without the extension.
pub(crate) fn id_for(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    format!(
        "minecraft:{}",
        relative
            .with_extension("")
            .display()
            .to_string()
            .replace('\\', "/")
    )
}

/// Draw one value from an int provider the way the game does.
fn sample_int<R: Draw>(provider: &IntProvider, random: &mut R) -> i32 {
    match provider {
        IntProvider::Constant(value) => *value,
        IntProvider::Uniform { min, max } => {
            if max < min {
                *min
            } else {
                *min + random.next_int((*max - *min + 1) as u32) as i32
            }
        }
        IntProvider::ClampedNormal {
            mean,
            deviation,
            min,
            max,
        } => {
            // `ClampedNormalInt.sample` is `(int) Mth.clamp(Mth.normal(random, mean, deviation), min, max)`: the
            // clamp happens in float and the cast TRUNCATES toward zero, so a mean of 0 with a deviation of 3
            // gives 2 for a draw of 2.9, not 3. Rounding here puts every offset up to one block out and lands a
            // different column.
            let draw = normal(random, *mean, *deviation);
            draw.clamp(*min as f32, *max as f32) as i32
        }
    }
}

/// A normal draw from the two uniforms the game's own `nextGaussian` uses.
fn normal<R: Draw>(random: &mut R, mean: f32, deviation: f32) -> f32 {
    // The game's `nextGaussian` is the polar method with a cached second value, not Box-Muller over two floats:
    // the two consume different draws, and every position after a clamped normal lands elsewhere if it is wrong.
    mean + deviation * random.next_gaussian() as f32
}

/// Walk a column from a position while the blocks are air or water and return the first that is neither: the
/// game's `Column.scan`, once down for a floor and once up for a ceiling.
fn scan_column<W: World>(world: &W, x: i32, y: i32, z: i32, step: i32, range: i32) -> Option<i32> {
    // The game's `Column.scanDirection`: walk while the block is empty or water (the default placement options
    // set `allow_water_placement`, so `canPlaceAt` accepts water as the search medium), at most `range - 1`
    // moves, then require the block it stopped on to be neither empty nor water. Reading `PlacementOptions.DEFAULT`
    // off the jar is what settles the water question: the third constructor argument is `iconst_1`.
    let mut cursor = y;
    let mut steps = 1;
    while steps < range && is_empty_or_water(&name_at(world, x, cursor, z)) {
        cursor += step;
        steps += 1;
    }
    if is_neither_empty_nor_water(&name_at(world, x, cursor, z)) {
        Some(cursor)
    } else {
        None
    }
}

/// The game's `SpeleothemUtils.isNeitherEmptyNorWater`, the target a column's scan has to land on.
fn is_neither_empty_nor_water(name: &str) -> bool {
    !is_empty_or_water(name)
}

/// How much room there is in front of a column, capped at the height it asked for: the game's
/// `getAvailableSpeleothemHeight`.
fn available_height<W: World>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    step: i32,
    max_height: i32,
) -> i32 {
    let mut found = 0;
    let mut cursor = y;
    while found < max_height && is_empty_or_water(&name_at(world, x, cursor, z)) {
        found += 1;
        cursor += step;
    }
    found
}

/// A whole number between two bounds, both included: the game's `Mth.randomBetweenInclusive`.
fn random_between_inclusive<R: Draw>(random: &mut R, min: i32, max: i32) -> i32 {
    if max <= min {
        return min;
    }
    min + random.next_int((max - min + 1) as u32) as i32
}

/// Whether a block is air or water, which is what a speleothem grows through.
fn is_empty_or_water(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water"
    )
}

/// The block name at a position, with air for nothing.
fn name_at<W: World>(world: &W, x: i32, y: i32, z: i32) -> String {
    world
        .state(x, y, z)
        .map_or_else(|| "minecraft:air".to_owned(), BlockState::into_name)
}

#[cfg(test)]
mod tests {
    use super::{AnchorContext, Draw, HeightProvider, LegacyRandom, WorldgenRandom, sample_height};
    use crate::feature::VerticalAnchor;

    /// The heights the game's own providers draw, from `TrapezoidProbe.java`: `RandomSource.create(987654321L)`
    /// with a `VerticalAnchor.Context(-64, 384, -64)`.
    #[test]
    fn the_height_providers_draw_what_the_game_draws() {
        let anchor = AnchorContext {
            min_y: -64,
            max_y: 320,
        };
        let trapezoid = HeightProvider::Trapezoid {
            min: VerticalAnchor::Absolute(0),
            max: VerticalAnchor::Absolute(160),
            plateau: 0,
        };
        let uniform = HeightProvider::Uniform {
            min: VerticalAnchor::AboveBottom(0),
            max: VerticalAnchor::Absolute(72),
        };
        let mut random = LegacyRandom::new(987_654_321);
        let drawn: Vec<i32> = (0..8)
            .map(|_| sample_height(&trapezoid, &mut random, anchor))
            .collect();
        assert_eq!(drawn, vec![90, 133, 47, 33, 88, 45, 73, 115], "trapezoid");
        let mut random = LegacyRandom::new(987_654_321);
        let drawn: Vec<i32> = (0..8)
            .map(|_| sample_height(&uniform, &mut random, anchor))
            .collect();
        assert_eq!(drawn, vec![-16, 35, -14, 21, 16, 29, 65, 17], "uniform");
    }

    /// The ints the game's own `WorldgenRandom.nextInt` returns, from `IntProbe.java`.
    #[test]
    fn the_random_draws_the_ints_the_game_draws() {
        let expected: [(&str, i32, [i32; 5]); 9] = [
            ("3", 3, [1, 2, 0, 2, 1]),
            ("16", 16, [11, 15, 9, 3, 2]),
            ("72", 72, [40, 62, 30, 62, 37]),
            ("97", 97, [93, 59, 90, 35, 28]),
            ("161", 161, [40, 13, 5, 10, 50]),
            ("192", 192, [160, 86, 174, 86, 157]),
            ("320", 320, [224, 150, 174, 86, 29]),
            ("384", 384, [352, 86, 366, 86, 157]),
            ("225", 225, [184, 170, 39, 206, 109]),
        ];
        for (name, bound, want) in expected {
            let mut random = WorldgenRandom::new(987_654_321);
            let drawn: Vec<i32> = (0..5)
                .map(|_| Draw::next_int(&mut random, bound as u32) as i32)
                .collect();
            assert_eq!(drawn, want.to_vec(), "bound {name}");
        }
    }

    /// The shipped order is the game's own, so the numbers this stage depends on must not drift.
    #[test]
    fn the_feature_order_is_the_games() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/data/feature_order_26.4.1.txt");
        let text = std::fs::read_to_string(path).expect("the shipped order");
        let order = super::parse_feature_order(&text);
        let at = |step: usize, id: &str| order.get(&(step, format!("minecraft:{id}"))).copied();
        assert_eq!(at(6, "ore_dirt"), Some(0));
        assert_eq!(at(6, "ore_tuff"), Some(8));
        // The ice caves' own ores come in at index 9, so everything after them shifts.
        assert_eq!(at(6, "ice_cave_ore_coal_upper"), Some(9));
        assert_eq!(at(6, "ore_coal_lower"), Some(31));
        assert_eq!(at(6, "ore_iron_middle"), Some(33));
        assert_eq!(at(6, "ore_iron_small"), Some(34));
        assert_eq!(at(6, "ore_copper_large"), Some(45));
        assert_eq!(at(6, "ore_copper"), Some(46));
    }
}
