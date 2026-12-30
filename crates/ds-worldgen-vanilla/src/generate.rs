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

use std::path::Path;

use crate::aquifer::{Aquifer, GlobalFluid, Substance, SurfaceLevels, skip_sampling_above_y};
use crate::carving::{CarveStats, CarverGeometry, CarvingMask, generate_carving_mask};
use crate::compile::{Node, compile, eval};
use crate::provider::AnchorContext;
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
    sea_level: i32,
    min_y: i32,
    max_y: i32,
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
            compiled.push(compile(value, &functions, &noises).map_err(|e| format!("{name}: {e:?}"))?);
        }
        let density = settings
            .router
            .get("final_density")
            .ok_or_else(|| "the settings have no final_density".to_owned())?;
        let density =
            compile(density, &functions, &noises).map_err(|error| format!("final_density: {error:?}"))?;
        let [barrier, floodedness, spread, lava, exclusion, surface_level]: [Node; 6] =
            compiled.try_into().map_err(|_| "six aquifer nodes".to_owned())?;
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
            sea_level: settings.sea_level,
            min_y: -64,
            max_y: 320,
        })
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
            |_, _| carvers.to_vec(),
        )
    }

    /// What fills every block of one chunk, column-major: `(z * 16 + x) * height + (y - min_y)`.
    #[must_use]
    pub fn substances(&self, chunk: (i32, i32), mask: Option<&CarvingMask>) -> Vec<Substance> {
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
        let floodedness =
            |x: i32, y: i32, z: i32| eval(&self.floodedness, f64::from(x), f64::from(y), f64::from(z), noises);
        let spread =
            |x: i32, y: i32, z: i32| eval(&self.spread, f64::from(x), f64::from(y), f64::from(z), noises);
        let barrier =
            |x: i32, y: i32, z: i32| eval(&self.barrier, f64::from(x), f64::from(y), f64::from(z), noises);
        let lava =
            |x: i32, y: i32, z: i32| eval(&self.lava, f64::from(x), f64::from(y), f64::from(z), noises);
        let exclusion =
            |x: i32, y: i32, z: i32| eval(&self.exclusion, f64::from(x), f64::from(y), f64::from(z), noises);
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
                        eval(&self.density, f64::from(block_x), f64::from(y), f64::from(block_z), noises)
                    };
                    out.push(aquifer.substance(block_x, y, block_z, density));
                }
            }
        }
        out
    }
}
