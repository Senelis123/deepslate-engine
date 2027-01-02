//! The vanilla generator, assembled: one chunk's blocks from the stages that decide them.
//!
//! Every stage here was measured against the game on its own before this module existed - the density functions,
//! the aquifer, the surface level and the carvers - and each of them lived in a comparison example rather than in
//! the engine. This is where they run together, so that a chunk the server serves and a chunk the comparison
//! measures come from one implementation.
//!
//! The order is the game's: the density function decides rock from open space, a carver's mask removes blocks the
//! carvers dug, and the aquifer decides what fills the space the density left. A carved block is passed to the
//! aquifer as zero density, which is what makes a carved cave fill with water or lava under the sea rather than
//! stay as it was.

use crate::block_state::BlockState;
use std::path::Path;

use crate::aquifer::{Aquifer, GlobalFluid, Substance, SurfaceLevels, skip_sampling_above_y};
use crate::carving::{
    CarveStats, CarverEntry, CarverGeometry, CarverKind, CarvingMask, generate_carving_mask,
};
use std::cell::RefCell;

use crate::climate::{BiomeEntry, TargetPoint};
use crate::compile::{Node, NoiseLookup, compile, eval};
use crate::provider::AnchorContext;
use crate::surface::{Conditions, Rule, Rules, insert, parse_rule, parse_test};
use crate::surface_pass::SurfaceInputs;
use crate::{DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings};

/// Every stage the vanilla generator needs, compiled once and reused for every chunk.
///
/// The noise set is owned here rather than borrowed because the compiled nodes are evaluated against it for
/// every block; the closures the aquifer wants are built inside [`VanillaStages::substances`] so that none of them
/// outlive the set they read.
pub struct VanillaStages {
    noises: NoiseSet,
    world_seed: i64,
    density: Node,
    barrier: Node,
    floodedness: Node,
    spread: Node,
    lava: Node,
    exclusion: Node,
    surface_level: Node,
    /// The pack's material rules, by id, and the one the overworld's settings name.
    rules: Rules,
    root_rule: Rule,
    /// The pack's named material conditions, which the rules ask about a column.
    conditions: Conditions,
    /// The six climate axes, in the order the game builds its climate sampler.
    axes: [Node; 6],
    /// The pack's preliminary surface level, which the `above_preliminary_surface` condition reads.
    preliminary_surface: Node,
    /// The biome parameter list, when the caller supplies one.
    parameters: Vec<BiomeEntry>,
    sea_level: i32,
    min_y: i32,
    max_y: i32,
    /// Each biome's base temperature, which decides whether its surface carries snow.
    biome_temperature: std::collections::BTreeMap<String, f32>,
}

/// Every json file under a directory, following subdirectories, in a stable order.
fn json_files(root: &Path) -> Result<Vec<std::path::PathBuf>, String> {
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
fn id_for(root: &Path, path: &Path) -> String {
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

/// The aquifer's own noises, in the settings' names, as a list so a missing one names itself.
const AQUIFER_NODES: [&str; 6] = [
    "barrier",
    "fluid_level_floodedness",
    "fluid_level_spread",
    "lava",
    "exclusion",
    "surface_level",
];

impl std::fmt::Debug for VanillaStages {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The noise set holds buffers rather than anything worth printing, so the identity of the stages is the
        // seed and the span, which is what a failing comparison needs to see.
        formatter
            .debug_struct("VanillaStages")
            .field("world_seed", &self.world_seed)
            .field("sea_level", &self.sea_level)
            .field("min_y", &self.min_y)
            .field("max_y", &self.max_y)
            .finish_non_exhaustive()
    }
}

/// A chunk's noise values, sampled on the cell grid and interpolated between corners.
///
/// The game does not sample a noise per block. It samples it at the corners of a cell grid - every four blocks in
/// x and z, every eight in y - and trilinearly interpolates. Doing the same turns a chunk's worth of noise
/// evaluations into 5 x 49 x 5 of them, and because the density tree is still walked per block on the interpolated
/// values, the arithmetic that decides rock from air is unchanged.
struct CellNoise<'a> {
    noises: &'a NoiseSet,
    chunk: (i32, i32),
    min_y: i32,
    rows: usize,
    /// One grid per noise node, keyed by the node's identity: two nodes over the same field with different scales
    /// or different shift terms do not share samples.
    grids: RefCell<Grids>,
}

/// One sampled grid per noise node: the node's identity and the values over the chunk's cells.
type Grids = Vec<((usize, u64, u64, usize, usize), Vec<f64>)>;

impl<'a> CellNoise<'a> {
    fn new(noises: &'a NoiseSet, chunk: (i32, i32), min_y: i32, max_y: i32) -> Self {
        Self {
            noises,
            chunk,
            min_y,
            rows: ((max_y - min_y) / 8 + 1) as usize,
            grids: RefCell::new(Vec::new()),
        }
    }
}

impl CellNoise<'_> {
    /// Where a block sits in the cell grid, or `None` when it is outside the chunk and has to be answered exactly.
    fn local(&self, x: f64, y: f64, z: f64) -> Option<(f64, f64, f64)> {
        let local_x = (x - f64::from(self.chunk.0 * 16)) / 4.0;
        let local_z = (z - f64::from(self.chunk.1 * 16)) / 4.0;
        let local_y = (y - f64::from(self.min_y)) / 8.0;
        if (0.0..4.0).contains(&local_x)
            && (0.0..4.0).contains(&local_z)
            && (0.0..(self.rows - 1) as f64).contains(&local_y)
        {
            Some((local_x, local_y, local_z))
        } else {
            None
        }
    }

    /// The index of one node's grid, built once from the exact value at every corner.
    ///
    /// A plain vector searched by key rather than a map: a chunk uses a couple of dozen of these, and hashing a
    /// five-part key once per block costs more than comparing a few dozen entries.
    fn grid_index(
        &self,
        key: (usize, u64, u64, usize, usize),
        build: impl Fn(f64, f64, f64) -> f64,
    ) -> usize {
        let mut grids = self.grids.borrow_mut();
        if let Some(index) = grids.iter().position(|(candidate, _)| *candidate == key) {
            return index;
        }
        let mut grid = Vec::with_capacity(5 * self.rows * 5);
        for cell_x in 0..5_i32 {
            let block_x = f64::from(self.chunk.0 * 16 + cell_x * 4);
            for row in 0..self.rows {
                let block_y = f64::from(self.min_y + row as i32 * 8);
                for cell_z in 0..5_i32 {
                    let block_z = f64::from(self.chunk.1 * 16 + cell_z * 4);
                    grid.push(build(block_x, block_y, block_z));
                }
            }
        }
        grids.push((key, grid));
        grids.len() - 1
    }

    /// Trilinear interpolation inside one cell of a grid.
    fn interpolate(grid: &[f64], rows: usize, local: (f64, f64, f64)) -> f64 {
        let (local_x, local_y, local_z) = local;
        let cell_x = local_x.floor() as usize;
        let cell_z = local_z.floor() as usize;
        let cell_y = local_y.floor() as usize;
        let fraction_x = local_x - cell_x as f64;
        let fraction_z = local_z - cell_z as f64;
        let fraction_y = local_y - cell_y as f64;
        let at = |dy: usize, dx: usize, dz: usize| {
            grid[((cell_x + dx) * rows + cell_y + dy) * 5 + cell_z + dz]
        };
        let low = at(0, 0, 0) * (1.0 - fraction_x) * (1.0 - fraction_z)
            + at(0, 1, 0) * fraction_x * (1.0 - fraction_z)
            + at(0, 0, 1) * (1.0 - fraction_x) * fraction_z
            + at(0, 1, 1) * fraction_x * fraction_z;
        let high = at(1, 0, 0) * (1.0 - fraction_x) * (1.0 - fraction_z)
            + at(1, 1, 0) * fraction_x * (1.0 - fraction_z)
            + at(1, 0, 1) * (1.0 - fraction_x) * fraction_z
            + at(1, 1, 1) * fraction_x * fraction_z;
        low * (1.0 - fraction_y) + high * fraction_y
    }
}

impl NoiseLookup for CellNoise<'_> {
    fn noise_value(&self, index: usize, x: f64, y: f64, z: f64) -> f64 {
        self.noises.noise_value(index, x, y, z)
    }

    fn blended(
        &self,
        parameters: ds_noise::blended::BlendParameters,
        x: f64,
        y: f64,
        z: f64,
    ) -> f64 {
        self.noises.blended(parameters, x, y, z)
    }

    fn end_islands(&self, x: f64, z: f64) -> f64 {
        self.noises.end_islands(x, z)
    }

    fn noise_node(
        &self,
        index: usize,
        xz_scale: f64,
        y_scale: f64,
        shift_x: &Node,
        shift_z: &Node,
        x: f64,
        y: f64,
        z: f64,
    ) -> f64 {
        let Some(local) = self.local(x, y, z) else {
            let shift_x = eval(shift_x, x, y, z, self.noises);
            let shift_z = eval(shift_z, x, y, z, self.noises);
            return self.noises.noise_value(
                index,
                x * xz_scale + shift_x,
                y * y_scale,
                z * xz_scale + shift_z,
            );
        };
        let key = (
            index,
            xz_scale.to_bits(),
            y_scale.to_bits(),
            std::ptr::from_ref(shift_x) as usize,
            std::ptr::from_ref(shift_z) as usize,
        );
        let index = self.grid_index(key, |block_x, block_y, block_z| {
            // The shift terms are part of the sample, so they are evaluated at the corner as well.
            let shift_x = eval(shift_x, block_x, block_y, block_z, self.noises);
            let shift_z = eval(shift_z, block_x, block_y, block_z, self.noises);
            self.noises.noise_value(
                index,
                block_x * xz_scale + shift_x,
                block_y * y_scale,
                block_z * xz_scale + shift_z,
            )
        });
        let grids = self.grids.borrow();
        Self::interpolate(&grids[index].1, self.rows, local)
    }

    fn upscale_node(
        &self,
        input: &Node,
        axes: [crate::density::UpscaleAxis; 3],
        x: f64,
        y: f64,
        z: f64,
    ) -> f64 {
        let Some(local) = self.local(x, y, z) else {
            return crate::compile::upscale_exact(input, axes, x, y, z, self.noises);
        };
        let mut key = (
            std::ptr::from_ref(input) as usize,
            0_u64,
            0_u64,
            0_usize,
            0_usize,
        );
        for (index, axis) in axes.iter().enumerate() {
            if index == 0 {
                key.1 = axis.cell_size.to_bits();
            } else if index == 1 {
                key.2 = axis.cell_size.to_bits();
            } else {
                key.3 = axis.cell_size.to_bits() as usize;
            }
        }
        key.4 = u64::from(axes[0].mode == crate::density::UpscaleMode::CellIndex) as usize
            + 2 * u64::from(axes[1].mode == crate::density::UpscaleMode::CellIndex) as usize
            + 4 * u64::from(axes[2].mode == crate::density::UpscaleMode::CellIndex) as usize;
        let index = self.grid_index(key, |block_x, block_y, block_z| {
            crate::compile::upscale_exact(input, axes, block_x, block_y, block_z, self.noises)
        });
        let grids = self.grids.borrow();
        Self::interpolate(&grids[index].1, self.rows, local)
    }
}

/// Each biome's base temperature, which is what `Biome.shouldSnow` reads through the precipitation it implies:
/// below 0.15 the precipitation is snow, and a snow layer goes at the column's motion-blocking height.
fn biome_temperatures(pack: &Path) -> Result<std::collections::BTreeMap<String, f32>, String> {
    let mut out: std::collections::BTreeMap<String, f32> = std::collections::BTreeMap::new();
    for path in crate::feature_stage::json_files(&pack.join("biome"))? {
        let name = crate::feature_stage::id_for(&pack.join("biome"), &path);
        let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let value = ds_json::parse(&text).map_err(|error| format!("{name}: {error:?}"))?;
        if let Some(temperature) = value.get("temperature").and_then(ds_json::Value::as_f64) {
            out.insert(name, temperature as f32);
        }
    }
    Ok(out)
}

impl VanillaStages {
    /// Compile every stage from a data pack and a world seed.
    ///
    /// # Errors
    ///
    /// Returns the stage that would not compile, by name.
    pub fn load(pack: &Path, world_seed: i64) -> Result<Self, String> {
        let definitions =
            load_noise_definitions(&pack.join("noise")).map_err(|error| error.to_string())?;
        let noises = NoiseSet::from_definitions(world_seed, &definitions);
        let functions =
            DensityFunctions::load(&pack.join("density_function")).map_err(|e| e.to_string())?;
        let settings = load_noise_settings(&pack.join("noise_settings/overworld.json"))
            .map_err(|error| error.to_string())?;
        let aquifers = settings
            .document
            .get("aquifers")
            .ok_or_else(|| "the settings name no aquifers".to_owned())?;
        let mut compiled = Vec::with_capacity(AQUIFER_NODES.len());
        for name in AQUIFER_NODES {
            let value = aquifers
                .get(name)
                .ok_or_else(|| format!("the settings name no aquifer {name}"))?;
            compiled
                .push(compile(value, &functions, &noises).map_err(|e| format!("{name}: {e:?}"))?);
        }
        let density = settings
            .router
            .get("final_density")
            .ok_or_else(|| "the settings have no final_density".to_owned())?;
        let density = compile(density, &functions, &noises)
            .map_err(|error| format!("final_density: {error:?}"))?;
        let [barrier, floodedness, spread, lava, exclusion, surface_level]: [Node; 6] = compiled
            .try_into()
            .map_err(|_| "six aquifer nodes".to_owned())?;
        // The surface rule set: every rule file the pack holds, then the one the settings name. Loading them here
        // means a pack with a rule or a condition this code cannot read fails at load, loudly, rather than at
        // generation time.
        // The rules are nested by directory and their ids keep the path - `overworld/surface` is
        // `minecraft:overworld/surface`, which is how the root rule names it - so the walk keeps the relative path.
        let mut rules = Rules::new();
        let rule_root = pack.join("material_rule");
        for path in json_files(&rule_root)? {
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let value = ds_json::parse(&text).map_err(|error| format!("{error:?}"))?;
            insert(&mut rules, &id_for(&rule_root, &path), &value)?;
        }
        // The pack's named conditions, which the rules above ask by id. Loaded for the same reason the rules are:
        // a condition this code cannot read should fail here, naming itself, rather than during generation.
        let mut conditions = Conditions::new();
        let condition_root = pack.join("material_condition");
        for path in json_files(&condition_root)? {
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let value = ds_json::parse(&text).map_err(|error| format!("{error:?}"))?;
            conditions.insert(id_for(&condition_root, &path), parse_test(&value)?);
        }
        let root_rule = match settings.document.get("material_rule") {
            Some(ds_json::Value::String(id)) => rules
                .get(id)
                .cloned()
                .ok_or_else(|| format!("the settings name {id}, which the pack does not hold"))?,
            Some(value) => parse_rule(value)?,
            None => return Err("the settings name no material rule".to_owned()),
        };
        let axes = [
            "temperature",
            "vegetation",
            "continents",
            "erosion",
            "depth",
            "ridges",
        ]
        .map(|name| {
            settings.router.get(name).map_or_else(
                || Err(format!("the settings have no {name}")),
                |value| {
                    compile(value, &functions, &noises)
                        .map_err(|error| format!("{name}: {error:?}"))
                },
            )
        })
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
        let axes: [Node; 6] = axes.try_into().map_err(|_| "six climate axes".to_owned())?;
        let preliminary_surface = compile(
            &ds_json::Value::String("minecraft:overworld/preliminary_surface_level".to_owned()),
            &functions,
            &noises,
        )
        .map_err(|error| format!("preliminary_surface_level: {error:?}"))?;
        let biome_temperature = biome_temperatures(pack)?;
        Ok(Self {
            noises,
            world_seed,
            density,
            barrier,
            floodedness,
            spread,
            lava,
            exclusion,
            surface_level,
            rules,
            root_rule,
            conditions,
            axes,
            preliminary_surface,
            parameters: Vec::new(),
            sea_level: settings.sea_level,
            min_y: -64,
            max_y: 320,
            biome_temperature,
        })
    }

    /// The pack's material rules, by id.
    ///
    /// The per-column pass that turns a solid substance into a block state applies [`Self::root_rule`] against
    /// these, and a rule that names another by id resolves through this map.
    #[must_use]
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The rule the overworld's settings name, which is what the surface is built from.
    #[must_use]
    pub fn root_rule(&self) -> &Rule {
        &self.root_rule
    }

    /// Give the stages a biome parameter list, so a column can say which biome it is in.
    ///
    /// The list is game data rather than pack data - the pack names a preset and the points live in the jar - so a
    /// caller supplies it, and without it every column answers `minecraft:plains`.
    pub fn with_parameters(&mut self, parameters: Vec<BiomeEntry>) {
        self.parameters = parameters;
    }

    /// The six quantized climate axes at a position, in the coordinates the density functions take.
    #[must_use]
    pub fn climate_at(&self, block_x: f64, block_y: f64, block_z: f64) -> TargetPoint {
        crate::climate::sample(&self.axes, block_x, block_y, block_z, &self.noises)
    }

    /// The biome the climate resolves to at a block position.
    ///
    /// The game stores one biome per four-by-four-by-four cell and answers every position inside a cell with that
    /// cell's biome, so the position is snapped to the cell's corner before the climate is sampled.
    #[must_use]
    pub fn biome_at(&self, block_x: i32, block_y: i32, block_z: i32) -> String {
        self.biome_of(&self.climate_at(
            f64::from((block_x >> 2) * 4),
            f64::from((block_y >> 2) * 4),
            f64::from((block_z >> 2) * 4),
        ))
    }

    /// The biome a climate target resolves to, from the parameter list the caller supplied.
    #[must_use]
    pub fn biome_of(&self, target: &TargetPoint) -> String {
        crate::climate::nearest_biome(&self.parameters, target).map_or_else(
            || "minecraft:plains".to_owned(),
            |entry| entry.biome.clone(),
        )
    }

    /// The block state of every block of one chunk, after the surface pass, column-major as [`Self::substances`]
    /// returns them. Nothing means air.
    #[must_use]
    pub fn blocks(&self, chunk: (i32, i32), mask: Option<&CarvingMask>) -> Vec<Option<BlockState>> {
        self.blocks_with_beard(chunk, mask, None)
    }

    /// The block state of every block of one chunk, with a structure's terrain adaptation added to the density
    /// before the aquifer sees it, which is what `terrain_adaptation: encapsulate` means: the rock closes over
    /// the chamber instead of the chamber sitting in a hole.
    #[must_use]
    pub fn blocks_with_beard(
        &self,
        chunk: (i32, i32),
        mask: Option<&CarvingMask>,
        beard: Option<&crate::structure::Beard>,
    ) -> Vec<Option<BlockState>> {
        let substances = self.substances_with_beard(chunk, mask, beard);
        let mut blocks = SurfaceInputs {
            noises: &self.noises,
            rules: &self.rules,
            root_rule: &self.root_rule,
            conditions: &self.conditions,
            axes: &self.axes,
            parameters: &self.parameters,
            preliminary_surface: &self.preliminary_surface,
            min_y: self.min_y,
            max_y: self.max_y,
        }
        .blocks(chunk, &substances, mask);
        self.snow(chunk, &mut blocks);
        mark_snowy_grass(&mut blocks, self.min_y, self.max_y);
        blocks
    }

    /// The snow layer the game leaves on a cold column, at the column's motion-blocking height.
    ///
    /// `Biome.shouldSnow` asks the precipitation, which is snow wherever the biome's temperature is below 0.15, and
    /// the layer goes at the first free height above the column's motion-blocking top - which is the block above a
    /// plant as readily as the block above the ground, so the height is the column's, not the terrain's.
    fn snow(&self, chunk: (i32, i32), blocks: &mut [Option<BlockState>]) {
        let height = usize::try_from(self.max_y - self.min_y).unwrap_or(0);
        if height == 0 {
            return;
        }
        let debug = std::env::var("DS_SNOW_DEBUG").is_ok();
        let mut cold_columns = 0_usize;
        let mut placed = 0_usize;
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                let column = ((z as usize) * 16 + x as usize) * height;
                let top = (self.min_y..self.max_y).rev().find(|y| {
                    let at = column + usize::try_from(*y - self.min_y).unwrap_or(0);
                    blocks[at].is_some()
                });
                let Some(top) = top else { continue };
                let y = top + 1;
                if y >= self.max_y {
                    continue;
                }
                let biome = self.biome_at(chunk.0 * 16 + x, y, chunk.1 * 16 + z);
                let cold = self
                    .biome_temperature
                    .get(&biome)
                    .is_some_and(|temperature| *temperature < 0.15);
                if debug && x < 4 && z < 4 {
                    println!(
                        "SNOW column ({x}, {z}) top {top} biome {biome} temperature {:?} cold {cold}",
                        self.biome_temperature.get(&biome)
                    );
                }
                if !cold {
                    continue;
                }
                cold_columns += 1;
                let at = column + usize::try_from(y - self.min_y).unwrap_or(0);
                if blocks[at].is_none() {
                    blocks[at] = Some(BlockState::new("minecraft:snow"));
                    placed += 1;
                }
            }
        }
        if debug {
            println!("SNOW chunk {chunk:?}: {cold_columns} cold columns, {placed} snow placed");
        }
    }

    /// The pack's named material conditions, by id.
    ///
    /// A rule's test that names a condition resolves through this map.
    #[must_use]
    pub fn conditions(&self) -> &Conditions {
        &self.conditions
    }

    /// The lowest height this generator writes.
    #[must_use]
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// The highest height this generator writes, exclusive.
    #[must_use]
    pub fn max_y(&self) -> i32 {
        self.max_y
    }

    /// The blocks the carvers remove from one chunk.
    ///
    /// `carvers` is the answer for a source chunk: each carver's probability and its geometry, in the order the
    /// biome lists them, because that order is part of the seed.
    #[must_use]
    pub fn mask(
        &self,
        chunk: (i32, i32),
        carvers: &[(f32, CarverGeometry)],
    ) -> (CarvingMask, CarveStats) {
        let anchor = AnchorContext {
            min_y: self.min_y,
            max_y: self.max_y,
        };
        generate_carving_mask(
            self.world_seed,
            chunk,
            self.min_y,
            self.max_y,
            &anchor,
            |_, _| {
                carvers
                    .iter()
                    .map(|(probability, geometry)| CarverEntry {
                        probability: *probability,
                        kind: CarverKind::Cave(*geometry),
                    })
                    .collect()
            },
        )
    }

    /// The same mask, from a carver list that carries every kind of carver a biome lists.
    ///
    /// A biome's list is `cave`, `cave_extra_underground` and `canyon`, and the index in that list is part of each
    /// carver's seed, so a caller that leaves the canyon out gets the caves right and the ravine missing.
    #[must_use]
    pub fn mask_with(
        &self,
        chunk: (i32, i32),
        carvers: &[CarverEntry],
    ) -> (CarvingMask, CarveStats) {
        let anchor = AnchorContext {
            min_y: self.min_y,
            max_y: self.max_y,
        };
        generate_carving_mask(
            self.world_seed,
            chunk,
            self.min_y,
            self.max_y,
            &anchor,
            |_, _| carvers.to_vec(),
        )
    }

    /// What fills every block of one chunk, column-major: `(z * 16 + x) * height + (y - min_y)`.
    #[must_use]
    pub fn substances(&self, chunk: (i32, i32), mask: Option<&CarvingMask>) -> Vec<Substance> {
        self.substances_with_beard(chunk, mask, None)
    }

    /// The same, with a beardifier's contribution added to every block's density before the aquifer decides what
    /// fills it.
    #[must_use]
    pub fn substances_with_beard(
        &self,
        chunk: (i32, i32),
        mask: Option<&CarvingMask>,
        beard: Option<&crate::structure::Beard>,
    ) -> Vec<Substance> {
        let watch = density_watch();
        let noises = &self.noises;
        let mut levels = SurfaceLevels::new(|x: i32, z: i32| {
            eval(&self.surface_level, f64::from(x), 0.0, f64::from(z), noises).floor() as i32
        });
        // The game takes the highest surface over the box its own cells cover, which reaches one cell past the
        // chunk on the west and south and a cell and a half past on the east and north.
        let highest = levels.max_in(
            chunk.0 * 16 - 16,
            chunk.1 * 16 - 16,
            chunk.0 * 16 + 25,
            chunk.1 * 16 + 25,
        );
        let skip = skip_sampling_above_y(highest);
        let cell = CellNoise::new(&self.noises, chunk, self.min_y, self.max_y);
        let floodedness = |x: i32, y: i32, z: i32| {
            eval(
                &self.floodedness,
                f64::from(x),
                f64::from(y),
                f64::from(z),
                &cell,
            )
        };
        let spread = |x: i32, y: i32, z: i32| {
            eval(
                &self.spread,
                f64::from(x),
                f64::from(y),
                f64::from(z),
                &cell,
            )
        };
        let barrier = |x: i32, y: i32, z: i32| {
            eval(
                &self.barrier,
                f64::from(x),
                f64::from(y),
                f64::from(z),
                &cell,
            )
        };
        let lava = |x: i32, y: i32, z: i32| {
            eval(&self.lava, f64::from(x), f64::from(y), f64::from(z), &cell)
        };
        let exclusion = |x: i32, y: i32, z: i32| {
            eval(
                &self.exclusion,
                f64::from(x),
                f64::from(y),
                f64::from(z),
                &cell,
            )
        };
        let factory = self
            .noises
            .world()
            .expect("the noise set was built from a world seed")
            .source("minecraft:aquifer");
        let at = |x: i32, y: i32, z: i32| factory.at(x, y, z);
        let mut aquifer = Aquifer::new(
            &mut levels,
            GlobalFluid::overworld(self.sea_level),
            skip,
            &floodedness,
            &spread,
            &barrier,
            &lava,
            &exclusion,
            &at,
        );
        let height = (self.max_y - self.min_y) as usize;
        let mut out = Vec::with_capacity(256 * height);
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                let block_x = chunk.0 * 16 + x;
                let block_z = chunk.1 * 16 + z;
                for y in self.min_y..self.max_y {
                    let carved = mask.is_some_and(|mask| mask.contains(x, y, z));
                    let density = if carved {
                        0.0
                    } else {
                        let density = eval(
                            &self.density,
                            f64::from(block_x),
                            f64::from(y),
                            f64::from(block_z),
                            &cell,
                        );
                        match beard {
                            Some(beard) => density + f64::from(beard.sample(block_x, y, block_z)),
                            None => density,
                        }
                    };
                    print_watched_density(watch.as_ref(), (block_x, y, block_z), density, carved);
                    out.push(aquifer.substance(block_x, y, block_z, density));
                }
            }
        }
        out
    }
}

/// Print one block's density when the caller asked to watch it.
fn print_watched_density(
    watch: Option<&std::collections::HashSet<(i32, i32, i32)>>,
    at: (i32, i32, i32),
    density: f64,
    carved: bool,
) {
    if let Some(watch) = watch
        && watch.contains(&at)
    {
        println!("DENSITY {} {} {} {density:.6} {carved}", at.0, at.1, at.2);
    }
}

/// A list of positions whose density is printed as a chunk is walked, so a block the game carves and we do not can
/// be measured against the field that decided it rather than argued about from counts.
fn density_watch() -> Option<std::collections::HashSet<(i32, i32, i32)>> {
    std::env::var("DS_DENSITY_FILE").ok().map(|path| {
        std::fs::read_to_string(path)
            .expect("a density watch list")
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                Some((
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                ))
            })
            .collect()
    })
}

/// Set `snowy` on every grass block from whether a snow layer sits on it.
///
/// The game writes grass with the flag, not as a bare name: a column the snow pass covered has
/// `grass_block[snowy=true]` and every other one has `grass_block[snowy=false]`. Without the flag the comparison
/// sees a match on the name and a wrong state underneath it.
pub(crate) fn mark_snowy_grass(blocks: &mut [Option<BlockState>], min_y: i32, max_y: i32) {
    let height = usize::try_from(max_y - min_y).unwrap_or(0);
    if height == 0 {
        return;
    }
    for z in 0..16_usize {
        for x in 0..16_usize {
            let column = (z * 16 + x) * height;
            for slot in 0..height.saturating_sub(1) {
                let at = column + slot;
                let Some(state) = blocks[at].as_ref() else {
                    continue;
                };
                if state.name() != "minecraft:grass_block" {
                    continue;
                }
                let covered = blocks[at + 1]
                    .as_ref()
                    .is_some_and(|above| above.name() == "minecraft:snow");
                let snowy = if covered { "true" } else { "false" };
                blocks[at] = Some(BlockState::new("minecraft:grass_block").with("snowy", snowy));
            }
        }
    }
}
