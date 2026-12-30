//! What fills the space the density leaves empty: water, lava, or air.
//!
//! The terrain's shape comes from the density functions and is already the game's. What decides whether a
//! position that is not solid holds water or air is the aquifer, and it is not a density function: it is a grid
//! of cells, each holding a fluid level and a fluid type, with a block taking the fluid of the cells around it
//! weighted by distance.
//!
//! This module holds the fluid model and the per-cell decisions. The grid, the four nearest cells and the
//! pressure weighting that picks between them are the next piece, and the shape they will use is described in
//! AQUIFER.md.

/// Which fluid a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fluid {
    /// The world's default fluid, which is water in the overworld.
    Water,
    /// Lava, which the aquifer puts deep down and in pockets.
    Lava,
}

/// A fluid and the level it fills up to: below the level is the fluid, at or above it is air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluidStatus {
    /// The y at or above which there is no fluid.
    pub level: i32,
    /// The fluid below it.
    pub fluid: Fluid,
}

/// The level that means "there is no fluid here at all", which the game writes far below the world.
pub const NO_FLUID: i32 = -20_000_000;

impl FluidStatus {
    /// What is at this height.
    #[must_use]
    pub fn at(&self, y: i32) -> Option<Fluid> {
        if y < self.level {
            Some(self.fluid)
        } else {
            None
        }
    }
}

/// The fluid of a world that has no aquifers at all: water up to sea level, lava at the bottom, air above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalFluid {
    /// The y at or above which the world is air.
    pub sea_level: i32,
    /// The y below which the world is lava.
    pub lava_level: i32,
}

impl GlobalFluid {
    /// The overworld's picker: lava below -54, water up to sea level, air above.
    #[must_use]
    pub fn overworld(sea_level: i32) -> Self {
        GlobalFluid {
            sea_level,
            lava_level: -54,
        }
    }

    /// The fluid of this world at a position, which is what the aquifer answers above the height where it
    /// stops sampling.
    #[must_use]
    pub fn at(&self, y: i32) -> FluidStatus {
        if y < self.lava_level {
            FluidStatus {
                level: self.lava_level,
                fluid: Fluid::Lava,
            }
        } else {
            FluidStatus {
                level: self.sea_level,
                fluid: Fluid::Water,
            }
        }
    }
}

/// The aquifer's grid: sixteen blocks apart horizontally, twelve vertically.
pub mod grid {
    /// The horizontal spacing of the aquifer grid.
    pub const SPACING: i32 = 16;
    /// The vertical spacing of the aquifer grid.
    pub const HEIGHT: i32 = 12;

    /// The cell a block belongs to, horizontally.
    #[must_use]
    pub fn of_x(x: i32) -> i32 {
        x >> 4
    }

    /// The cell a block belongs to, vertically, which floors rather than truncating.
    #[must_use]
    pub fn of_y(y: i32) -> i32 {
        y.div_euclid(HEIGHT)
    }

    /// The cell a block belongs to, horizontally.
    #[must_use]
    pub fn of_z(z: i32) -> i32 {
        z >> 4
    }

    /// The block coordinate a cell starts at, horizontally.
    #[must_use]
    pub fn block_x(cell: i32) -> i32 {
        cell << 4
    }

    /// The block coordinate a cell starts at, vertically.
    #[must_use]
    pub fn block_y(cell: i32) -> i32 {
        cell * HEIGHT
    }

    /// The block coordinate a cell starts at, horizontally.
    #[must_use]
    pub fn block_z(cell: i32) -> i32 {
        cell << 4
    }
}

/// How far the aquifer's surface level sits above the preliminary surface, in blocks.
pub const SURFACE_ADJUSTMENT: i32 = 8;

/// The height above which the aquifer stops sampling and answers with the world's own fluid.
#[must_use]
pub fn adjust_surface_level(level: i32) -> i32 {
    level + SURFACE_ADJUSTMENT
}

/// Map a value from one range onto another, clamped to the input range first, which is the game's `clampedMap`.
fn clamped_map(value: f64, from_low: f64, from_high: f64, to_low: f64, to_high: f64) -> f64 {
    let clamped = value.clamp(from_low, from_high);
    map(clamped, from_low, from_high, to_low, to_high)
}

/// Map a value from one range onto another, which is the game's `map`.
fn map(value: f64, from_low: f64, from_high: f64, to_low: f64, to_high: f64) -> f64 {
    to_low + (value - from_low) * (to_high - to_low) / (from_high - from_low)
}

/// A cell's fluid level, decided from the surface above it and two noises.
///
/// The floodedness noise says how wet this part of the world is; how far below the surface the cell sits says
/// how much of that wetness it gets. A cell near the surface is mostly dry, one far below is mostly wet, and
/// the two thresholds are what make the transition gradual rather than a line.
#[must_use]
pub fn fluid_level(y: i32, surface_level: i32, floodedness: f64, has_fluid: bool) -> (f64, f64) {
    let depth = adjust_surface_level(surface_level) - y;
    let scale = if has_fluid {
        clamped_map(f64::from(depth), 0.0, 64.0, 1.0, 0.0)
    } else {
        0.0
    };
    let floodedness = floodedness.clamp(-1.0, 1.0);
    let wet = floodedness - map(scale, 1.0, 0.0, -0.3, 0.8);
    let damp = floodedness - map(scale, 1.0, 0.0, -0.8, 0.4);
    (wet, damp)
}

/// The level a partly flooded cell's fluid settles at, which is the surface above it moved by a noise.
///
/// The noise is sampled by the caller, on a grid of sixteen blocks horizontally and forty vertically, which is
/// what makes the pockets it creates large rather than per-block.
#[must_use]
pub fn randomized_fluid_level(y: i32, surface_level: i32, spread: f64) -> i32 {
    let base = y.div_euclid(40) * 40 + 20;
    let noise = spread * 10.0;
    let quantized = (noise / 3.0).floor() * 3.0;
    surface_level.min(base + quantized as i32)
}

/// Whether a cell that would be water is lava instead.
///
/// Deep down, and in pockets where the lava noise swings hard, the fluid is lava. The noise is sampled on a
/// coarser grid than the water's, which is what makes the pockets large.
#[must_use]
pub fn fluid_type(level: i32, lava_noise: f64) -> Fluid {
    if level <= -10 && level != NO_FLUID && lava_noise.abs() > 0.3 {
        Fluid::Lava
    } else {
        Fluid::Water
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_floors_rather_than_truncating() {
        assert_eq!(grid::of_y(-1), -1);
        assert_eq!(grid::of_y(-12), -1);
        assert_eq!(grid::of_y(-13), -2);
        assert_eq!(grid::of_x(-1), -1);
        assert_eq!(grid::block_y(grid::of_y(-13)), -24);
    }

    #[test]
    fn the_worlds_own_fluid_is_lava_deep_water_up_to_the_sea_and_air_above() {
        let global = GlobalFluid::overworld(63);
        // Below the lava level the world is lava, up to sea level it is water, and above it there is nothing.
        assert_eq!(global.at(-60).fluid, Fluid::Lava);
        assert_eq!(global.at(-60).at(-60), Some(Fluid::Lava));
        assert_eq!(global.at(-54).fluid, Fluid::Water);
        assert_eq!(global.at(0).at(0), Some(Fluid::Water));
        assert_eq!(global.at(63).at(63), None);
    }

    #[test]
    fn a_cell_near_the_surface_is_flooded_to_the_sea_and_a_deep_one_is_not() {
        // Near the surface the wetness is above zero, which is the case that fills the cell to the world's own
        // fluid level. Deep down it is not, and only the damper threshold is, which is the case that settles the
        // cell at its own noisy level instead.
        let (shallow_wet, shallow_damp) = fluid_level(60, 63, 0.0, true);
        let (deep_wet, deep_damp) = fluid_level(0, 63, 0.6, true);
        assert!(
            shallow_wet > 0.0,
            "a cell just under the surface should be flooded: {shallow_wet}"
        );
        assert!(shallow_damp > 0.0);
        assert!(
            deep_wet <= 0.0,
            "a deep cell should not reach the sea: {deep_wet}"
        );
        assert!(
            deep_damp > 0.0,
            "but it is still wet enough to hold fluid: {deep_damp}"
        );
        // A deep cell in a part of the world that is not wet holds nothing at all: that is a dry cave.
        let (dry_wet, dry_damp) = fluid_level(0, 63, 0.0, true);
        assert!(dry_wet <= 0.0 && dry_damp <= 0.0, "{dry_wet} {dry_damp}");
    }

    #[test]
    fn a_cell_without_fluid_is_drier_than_one_with_it() {
        // Near the surface, where the depth still counts, a cell that cannot hold fluid is drier than one that
        // can; deep down the depth has saturated and the two agree.
        let (with, _) = fluid_level(60, 63, 0.0, true);
        let (without, _) = fluid_level(60, 63, 0.0, false);
        assert!(
            without < with,
            "a cell that cannot hold fluid is drier: {without} against {with}"
        );
    }

    #[test]
    fn a_partly_flooded_cell_settles_below_its_surface() {
        // The level is the cell's own noisy band, never above the surface above it.
        let level = randomized_fluid_level(0, 63, 0.0);
        assert!(level <= 63, "{level}");
        let deeper = randomized_fluid_level(0, 63, -1.0);
        assert!(deeper <= level, "{deeper} against {level}");
    }

    #[test]
    fn lava_needs_depth_and_a_swing() {
        assert_eq!(fluid_type(-20, 0.5), Fluid::Lava);
        assert_eq!(fluid_type(-20, 0.1), Fluid::Water);
        assert_eq!(fluid_type(-5, 0.5), Fluid::Water);
        assert_eq!(fluid_type(NO_FLUID, 0.5), Fluid::Water);
    }
}
