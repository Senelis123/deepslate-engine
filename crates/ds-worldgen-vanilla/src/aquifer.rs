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

/// The level that means "there is no fluid here at all", which is the game's own sentinel.
///
/// It is not the world's floor and not a plausible level: it is a fixed number below any world this version can
/// build, and it is checked by equality in the lava rule, so its exact value matters.
pub const NO_FLUID: i32 = -32_512;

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

/// How alike two cells are, from the squared distances to them.
///
/// One means the block is the same distance from both, which is the case where a cave's fluid is decided by a
/// coin flip of geometry; anything below the flowing-update threshold means the nearer cell wins outright.
#[must_use]
pub fn similarity(first: i32, second: i32) -> f64 {
    1.0 - f64::from(second - first) / 25.0
}

/// The pressure a pair of cells puts on a block, which decides whether the block is solid after all.
///
/// The two cells' fluid levels average to a midpoint, and the further the block is from that midpoint the
/// weaker the pressure. Two cells of different fluids push the block solid outright, and the barrier noise is
/// what keeps a cave's water from meeting its air in a straight line.
#[must_use]
pub fn pressure(
    y: i32,
    first: FluidStatus,
    second: FluidStatus,
    barrier: impl FnOnce() -> f64,
) -> f64 {
    if first.at(y) != second.at(y) && first.at(y).is_some() && second.at(y).is_some() {
        return 2.0;
    }
    let difference = (first.level - second.level).abs();
    if difference == 0 {
        return 0.0;
    }
    let midpoint = 0.5 * f64::from(first.level + second.level);
    let distance = (f64::from(y) + 0.5) - midpoint;
    let half = f64::from(difference) / 2.0;
    let falloff = half - distance.abs();
    let value = if distance > 0.0 {
        if falloff > 0.0 {
            falloff / 1.5
        } else {
            falloff / 2.5
        }
    } else if 3.0 + falloff > 0.0 {
        (3.0 + falloff) / 3.0
    } else {
        (3.0 + falloff) / 10.0
    };
    if !(-2.0..=2.0).contains(&value) {
        return 2.0 * value;
    }
    2.0 * (barrier() + value)
}

/// Where a cell's centre sits, from the three draws its random source makes.
///
/// The horizontal draws are in `0..10` and the vertical in `0..9`, which keeps the centre inside its cell.
#[must_use]
pub fn cell_centre(
    cell_x: i32,
    cell_y: i32,
    cell_z: i32,
    draw_x: i32,
    draw_y: i32,
    draw_z: i32,
) -> (i32, i32, i32) {
    (
        grid::block_x(cell_x) + draw_x,
        grid::block_y(cell_y) + draw_y,
        grid::block_z(cell_z) + draw_z,
    )
}

/// The thirteen columns, in cells, where the aquifer samples the surface around a block.
///
/// The centre comes first, and it is the one that decides whether the block is far enough above the ground to
/// answer with the world's own fluid. The rest are the near neighbours, and the set is not symmetric: the game
/// samples the west and south more than the east and north, which is a quirk of how it was written rather than a
/// decision, and copying it is what makes a column at the edge of a cave match.
pub const SURFACE_SAMPLING_OFFSETS: [(i32, i32); 13] = [
    (0, 0),
    (-2, -1),
    (-1, -1),
    (0, -1),
    (1, -1),
    (-3, 0),
    (-2, 0),
    (-1, 0),
    (1, 0),
    (-2, 1),
    (-1, 1),
    (0, 1),
    (1, 1),
];

/// The similarity at which two cells are close enough that the block between them may still change.
///
/// It is the similarity of a cell one hundred blocks away against one hundred and forty-four away, which is a
/// squared distance of twelve in each direction: the point where a cave's water is allowed to meet its air.
pub const FLOWING_UPDATE_SIMILARITY: f64 = -0.76;

/// A cell's place on the aquifer grid: sixteen blocks apart horizontally, twelve vertically.
type Cell = (i32, i32, i32);

/// What a block turns out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Substance {
    /// Rock, which the density already decided.
    Solid,
    /// Nothing.
    Air,
    /// Water.
    Water,
    /// Lava.
    Lava,
}

impl Substance {
    fn of(fluid: Option<Fluid>) -> Self {
        match fluid {
            None => Substance::Air,
            Some(Fluid::Water) => Substance::Water,
            Some(Fluid::Lava) => Substance::Lava,
        }
    }
}

/// A column's surface level, sampled on the four-block grid the game caches it on.
///
/// The surface is the preliminary estimate the terrain shape makes before anything is carved, which is the same
/// estimate the density pipeline uses to place the ground. Sampling it on a four-block grid is the game's own
/// shortcut and it is visible: two columns in the same four-block cell share a level even when the density
/// would give them different ones.
pub struct SurfaceLevels<F: FnMut(i32, i32) -> i32> {
    sample: F,
    cache: std::collections::HashMap<(i32, i32), i32>,
}

impl<F: FnMut(i32, i32) -> i32> std::fmt::Debug for SurfaceLevels<F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SurfaceLevels")
            .field("columns", &self.cache.len())
            .finish_non_exhaustive()
    }
}

impl<F: FnMut(i32, i32) -> i32> SurfaceLevels<F> {
    /// Build a surface sampler from a function of a column, which is the preliminary surface evaluated at y=0.
    pub fn new(sample: F) -> Self {
        SurfaceLevels {
            sample,
            cache: std::collections::HashMap::new(),
        }
    }

    /// The surface level of the column, snapped to the four-block grid.
    pub fn level(&mut self, x: i32, z: i32) -> i32 {
        let key = ((x >> 2) << 2, (z >> 2) << 2);
        if let Some(level) = self.cache.get(&key) {
            return *level;
        }
        let level = (self.sample)(key.0, key.1);
        self.cache.insert(key, level);
        level
    }

    /// The highest surface level anywhere in a box, which is what sets how high the aquifer may stop sampling.
    pub fn max_in(&mut self, x0: i32, z0: i32, x1: i32, z1: i32) -> i32 {
        let mut highest = i32::MIN;
        let mut x = (x0 >> 2) << 2;
        while x <= x1 {
            let mut z = (z0 >> 2) << 2;
            while z <= z1 {
                highest = highest.max(self.level(x, z));
                z += 4;
            }
            x += 4;
        }
        highest
    }

    /// Forget every column, which is what a new chunk needs.
    pub fn clear(&mut self) {
        self.cache.clear();
    }
}

/// The height above which the aquifer stops sampling, from the highest surface it will look at.
///
/// Above this height a block takes the world's own fluid without asking the aquifer, and the value is a cell
/// boundary a little above the highest ground so that the two answers never disagree.
#[must_use]
pub fn skip_sampling_above_y(highest_surface: i32) -> i32 {
    let adjusted = adjust_surface_level(highest_surface) + 12;
    grid::block_y(grid::of_y(adjusted) - 1) + 10
}

/// The aquifer: a grid of cells, each with a fluid level, and the rule that picks the fluid for a block.
///
/// The cells are sixteen blocks apart horizontally and twelve vertically, which is what makes the pockets they
/// describe larger than a block and smaller than a cave system. Each cell's centre is a random point inside it,
/// drawn from a stream keyed on the cell's own coordinates, so the grid is the same everywhere in the world.
pub struct Aquifer<'a, F: FnMut(i32, i32) -> i32> {
    /// The surface levels the cells are decided from.
    pub surface: &'a mut SurfaceLevels<F>,
    /// The fluid of a world with no aquifer at all, which is what sits above the highest ground.
    pub global: GlobalFluid,
    /// The height above which the world's own fluid answers without sampling.
    pub skip_sampling_above_y: i32,
    /// How wet this part of the world is.
    pub floodedness: &'a dyn Fn(i32, i32, i32) -> f64,
    /// How far a cell's fluid level may wander from the surface above it.
    pub spread: &'a dyn Fn(i32, i32, i32) -> f64,
    /// The noise that keeps water and air from meeting in a straight line.
    pub barrier: &'a dyn Fn(i32, i32, i32) -> f64,
    /// Where the lava pockets are.
    pub lava: &'a dyn Fn(i32, i32, i32) -> f64,
    /// Where aquifers are switched off altogether, which is the deep dark.
    pub exclusion: &'a dyn Fn(i32, i32, i32) -> f64,
    /// The stream a cell draws its centre from, keyed on the cell's own block coordinates.
    pub at: &'a dyn Fn(i32, i32, i32) -> ds_noise::xoroshiro::Xoroshiro,
    cells: std::collections::HashMap<(i32, i32, i32), FluidStatus>,
    schedule_fluid_update: bool,
}

impl<F: FnMut(i32, i32) -> i32> std::fmt::Debug for Aquifer<'_, F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Aquifer")
            .field("global", &self.global)
            .field("skip_sampling_above_y", &self.skip_sampling_above_y)
            .field("cells", &self.cells.len())
            .finish_non_exhaustive()
    }
}

impl<'a, F: FnMut(i32, i32) -> i32> Aquifer<'a, F> {
    /// Build an aquifer over a surface sampler.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        surface: &'a mut SurfaceLevels<F>,
        global: GlobalFluid,
        skip_sampling_above_y: i32,
        floodedness: &'a dyn Fn(i32, i32, i32) -> f64,
        spread: &'a dyn Fn(i32, i32, i32) -> f64,
        barrier: &'a dyn Fn(i32, i32, i32) -> f64,
        lava: &'a dyn Fn(i32, i32, i32) -> f64,
        exclusion: &'a dyn Fn(i32, i32, i32) -> f64,
        at: &'a dyn Fn(i32, i32, i32) -> ds_noise::xoroshiro::Xoroshiro,
    ) -> Self {
        Aquifer {
            surface,
            global,
            skip_sampling_above_y,
            floodedness,
            spread,
            barrier,
            lava,
            exclusion,
            at,
            cells: std::collections::HashMap::new(),
            schedule_fluid_update: false,
        }
    }

    /// Whether the block just placed should be marked for a fluid update once the chunk is live.
    ///
    /// This does not change the terrain; it is what the game records so that water next to a cave flows into it
    /// on the first tick. Carried so the answer can be compared against the game's own.
    #[must_use]
    pub fn schedule_fluid_update(&self) -> bool {
        self.schedule_fluid_update
    }

    /// Forget every cell, which is what a new chunk needs.
    pub fn clear(&mut self) {
        self.cells.clear();
        self.surface.clear();
    }

    /// The status of one cell, drawn from its centre and the surface above it.
    fn cell(&mut self, cell_x: i32, cell_y: i32, cell_z: i32) -> FluidStatus {
        if let Some(status) = self.cells.get(&(cell_x, cell_y, cell_z)) {
            return *status;
        }
        let (draw_x, draw_y, draw_z) = self.centre_draws(cell_x, cell_y, cell_z);
        let (x, y, z) = cell_centre(cell_x, cell_y, cell_z, draw_x, draw_y, draw_z);
        let status = self.fluid_at(x, y, z);
        self.cells.insert((cell_x, cell_y, cell_z), status);
        status
    }

    /// The three draws a cell's random source makes for its centre.
    fn centre_draws(&self, cell_x: i32, cell_y: i32, cell_z: i32) -> (i32, i32, i32) {
        // The stream is keyed on the cell's own index, not on its corner block: the grid is indexed in cells.
        let mut random = (self.at)(cell_x, cell_y, cell_z);
        (
            random.next_int(10) as i32,
            random.next_int(9) as i32,
            random.next_int(10) as i32,
        )
    }

    /// The fluid a block holds, which is the whole of the aquifer's decision.
    pub fn fluid_at(&mut self, x: i32, y: i32, z: i32) -> FluidStatus {
        let global = self.global.at(y);
        let mut lowest = i32::MAX;
        let ceiling = y + 12;
        let floor = y - 12;
        let mut has_fluid = false;
        for (offset_x, offset_z) in SURFACE_SAMPLING_OFFSETS {
            let column_x = x + (offset_x << 4);
            let column_z = z + (offset_z << 4);
            let surface = self.surface.level(column_x, column_z);
            let adjusted = adjust_surface_level(surface);
            let centre = offset_x == 0 && offset_z == 0;
            if centre && floor > adjusted {
                return global;
            }
            let above = ceiling > adjusted;
            if above || centre {
                let sampled = self.global.at(adjusted);
                if sampled.at(adjusted).is_some() {
                    if centre {
                        has_fluid = true;
                    }
                    if above {
                        return sampled;
                    }
                }
            }
            lowest = lowest.min(surface);
        }
        let level = self.level_for(x, y, z, global, lowest, has_fluid);
        FluidStatus {
            level,
            fluid: self.fluid_type_for(x, y, z, global, level),
        }
    }

    /// The level a cell's fluid settles at.
    fn level_for(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        global: FluidStatus,
        lowest: i32,
        has_fluid: bool,
    ) -> i32 {
        let (wet, damp) = if (self.exclusion)(x, y, z) > 0.0 {
            (-1.0, -1.0)
        } else {
            fluid_level(y, lowest, (self.floodedness)(x, y, z), has_fluid)
        };
        if std::env::var("DS_AQUIFER_VERBOSE").is_ok() && (-58..=-50).contains(&y) {
            println!(
                "CELL {x} {y} {z} lowest {lowest} adjusted {} floodedness {:.4} has_fluid {has_fluid} wet {wet:.4} damp {damp:.4} global {:?}",
                adjust_surface_level(lowest),
                (self.floodedness)(x, y, z),
                global.level
            );
        }
        if wet > 0.0 {
            return global.level;
        }
        if damp > 0.0 {
            // The spread noise is sampled on the same coarse grid the level it moves sits on, not per block.
            return randomized_fluid_level(
                y,
                lowest,
                (self.spread)(x.div_euclid(16), y.div_euclid(40), z.div_euclid(16)),
            );
        }
        NO_FLUID
    }

    /// Whether a cell that would be water is lava instead.
    fn fluid_type_for(&self, x: i32, y: i32, z: i32, global: FluidStatus, level: i32) -> Fluid {
        let mut fluid = global.fluid;
        if level <= -10 && level != NO_FLUID && fluid != Fluid::Lava {
            let lava = (self.lava)(x.div_euclid(64), y.div_euclid(40), z.div_euclid(64));
            if lava.abs() > 0.3 {
                fluid = Fluid::Lava;
            }
        }
        fluid
    }

    /// The four cells nearest a block, and how far it is from each, which is what picks the fluid.
    ///
    /// The search covers two cells either side horizontally and one above and below, and it keeps the four
    /// closest by squared distance from the block to each cell's centre. Ties go to the cell found first, which
    /// is why the order of the loop matters.
    fn nearest_cells(&mut self, x: i32, y: i32, z: i32) -> ([i32; 4], [Option<Cell>; 4]) {
        let first_cell_x = grid::of_x(x - 5);
        let first_cell_y = grid::of_y(y + 1);
        let first_cell_z = grid::of_z(z - 5);
        let mut nearest = [i32::MAX; 4];
        let mut slots: [Option<Cell>; 4] = [None; 4];
        for step_x in 0..=1 {
            for step_y in -1..=1 {
                for step_z in 0..=1 {
                    let cell_x = first_cell_x + step_x;
                    let cell_y = first_cell_y + step_y;
                    let cell_z = first_cell_z + step_z;
                    let (centre_x, centre_y, centre_z) = self.centre(cell_x, cell_y, cell_z);
                    let dx = centre_x - x;
                    let dy = centre_y - y;
                    let dz = centre_z - z;
                    let distance = dx * dx + dy * dy + dz * dz;
                    if nearest[0] >= distance {
                        nearest.copy_within(0..3, 1);
                        slots.copy_within(0..3, 1);
                        nearest[0] = distance;
                        slots[0] = Some((cell_x, cell_y, cell_z));
                    } else if nearest[1] >= distance {
                        nearest.copy_within(1..3, 2);
                        slots.copy_within(1..3, 2);
                        nearest[1] = distance;
                        slots[1] = Some((cell_x, cell_y, cell_z));
                    } else if nearest[2] >= distance {
                        nearest[2] = nearest[3];
                        slots[2] = slots[3];
                        nearest[2] = distance;
                        slots[2] = Some((cell_x, cell_y, cell_z));
                    } else if nearest[3] >= distance {
                        nearest[3] = distance;
                        slots[3] = Some((cell_x, cell_y, cell_z));
                    }
                }
            }
        }
        (nearest, slots)
    }

    /// What a block is, given the density the terrain shape produced at it.
    pub fn substance(&mut self, x: i32, y: i32, z: i32, density: f64) -> Substance {
        if density > 0.0 {
            self.schedule_fluid_update = false;
            return Substance::Solid;
        }
        let global = self.global.at(y);
        if y > self.skip_sampling_above_y {
            self.schedule_fluid_update = false;
            return Substance::of(global.at(y));
        }
        if global.at(y) == Some(Fluid::Lava) {
            self.schedule_fluid_update = false;
            return Substance::Lava;
        }
        let (nearest, slots) = self.nearest_cells(x, y, z);
        let first = self.cell_of(slots[0]);
        let second = self.cell_of(slots[1]);
        let similarity_first = similarity(nearest[0], nearest[1]);
        // One position, asked for by name: the whole decision in one line, which is what a side-by-side against
        // the game's own aquifer needs.
        if let Ok(text) = std::env::var("DS_AQUIFER_AT") {
            let mut parts = text.split(',').map(|value| value.trim().parse::<i32>());
            let wanted = match (parts.next(), parts.next(), parts.next()) {
                (Some(Ok(at_x)), Some(Ok(at_y)), Some(Ok(at_z))) => Some((at_x, at_y, at_z)),
                _ => None,
            };
            if wanted == Some((x, y, z)) {
                println!(
                    "AQUIFER {x} {y} {z} density {density:.4} global {:?} first {:?} level {} second {:?} level {} similarity {similarity_first:.4} cells {nearest:?}",
                    self.global.at(y),
                    first.fluid,
                    first.level,
                    second.fluid,
                    second.level
                );
            }
        }
        let result = Substance::of(first.at(y));
        if similarity_first <= 0.0 {
            self.schedule_fluid_update =
                similarity_first >= FLOWING_UPDATE_SIMILARITY && first != second;
            return result;
        }
        if first.at(y) == Some(Fluid::Water) && self.global.at(y - 1).at(y - 1) == Some(Fluid::Lava)
        {
            self.schedule_fluid_update = true;
            return result;
        }
        let pressure = similarity_first * self.pressure_at(x, y, z, first, second);
        if density + pressure > 0.0 {
            self.schedule_fluid_update = false;
            return Substance::Solid;
        }
        let third = self.cell_of(slots[2]);
        let similarity_third = similarity(nearest[0], nearest[2]);
        if similarity_third > 0.0 {
            let pressure =
                similarity_first * similarity_third * self.pressure_at(x, y, z, first, third);
            if density + pressure > 0.0 {
                self.schedule_fluid_update = false;
                return Substance::Solid;
            }
        }
        let similarity_second_third = similarity(nearest[1], nearest[2]);
        if similarity_second_third > 0.0 {
            let pressure = similarity_first
                * similarity_second_third
                * self.pressure_at(x, y, z, second, third);
            if density + pressure > 0.0 {
                self.schedule_fluid_update = false;
                return Substance::Solid;
            }
        }
        let fourth = self.cell_of(slots[3]);
        if first != second
            || (similarity_second_third >= FLOWING_UPDATE_SIMILARITY && second != third)
            || (similarity_third >= FLOWING_UPDATE_SIMILARITY && first != third)
        {
            self.schedule_fluid_update = true;
        } else {
            self.schedule_fluid_update = similarity_third >= FLOWING_UPDATE_SIMILARITY
                && similarity(nearest[0], nearest[3]) >= FLOWING_UPDATE_SIMILARITY
                && first != fourth;
        }
        result
    }

    /// The status of the cell in a slot, which the selection always fills.
    fn cell_of(&mut self, slot: Option<Cell>) -> FluidStatus {
        match slot {
            Some((cell_x, cell_y, cell_z)) => self.cell(cell_x, cell_y, cell_z),
            None => FluidStatus {
                level: NO_FLUID,
                fluid: Fluid::Water,
            },
        }
    }

    /// A cell's centre, which the selection needs before it can weigh anything.
    fn centre(&mut self, cell_x: i32, cell_y: i32, cell_z: i32) -> (i32, i32, i32) {
        if let Some(status) = self.cells.get(&(cell_x, cell_y, cell_z)) {
            let _ = status;
        }
        let (draw_x, draw_y, draw_z) = self.centre_draws(cell_x, cell_y, cell_z);
        cell_centre(cell_x, cell_y, cell_z, draw_x, draw_y, draw_z)
    }

    /// The pressure a pair of cells puts on a block at this position.
    fn pressure_at(&self, x: i32, y: i32, z: i32, first: FluidStatus, second: FluidStatus) -> f64 {
        pressure(y, first, second, || (self.barrier)(x, y, z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_no_fluid_sentinel_is_the_games() {
        // The game compares this value by equality in its lava rule, so it is not free to be any number far
        // below the world: it is the number its DimensionType carries.
        assert_eq!(NO_FLUID, -32_512);
    }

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

    #[test]
    fn two_cells_the_same_distance_away_are_alike() {
        assert!((similarity(16, 16) - 1.0).abs() < 1e-12);
        assert!((similarity(0, 25)).abs() < 1e-12);
        assert!(
            similarity(0, 30) < 0.0,
            "a cell much further away is past the flowing threshold"
        );
    }

    #[test]
    fn pressure_pushes_towards_solid_and_two_fluids_push_hardest() {
        let first = FluidStatus {
            level: 40,
            fluid: Fluid::Water,
        };
        let second = FluidStatus {
            level: 60,
            fluid: Fluid::Water,
        };
        // Two cells at the same level are in equilibrium: no pressure at all.
        assert!(pressure(50, first, first, || 0.0).abs() < 1e-12);
        // Two cells of different fluids push the block solid whatever the height.
        let lava = FluidStatus {
            level: 20,
            fluid: Fluid::Lava,
        };
        // At a height where both cells actually hold a fluid, and they differ, the block is solid outright.
        assert!((pressure(10, first, lava, || 0.0) - 2.0).abs() < 1e-12);
        // Between two water cells the pressure is positive, which is what holds a cave's walls, and the
        // barrier noise adds to it rather than replacing it.
        // Just outside the pair's band the pressure is small enough that the barrier noise counts, and it
        // adds to it. Inside the band the pressure is past the clamp and the barrier is not consulted at all.
        let with_barrier = pressure(60, first, second, || 1.0);
        let without = pressure(60, first, second, || 0.0);
        assert!(with_barrier > without, "{with_barrier} against {without}");
        assert!((with_barrier - 2.0 * (1.0 + without / 2.0)).abs() < 1e-12);
    }

    #[test]
    fn a_cell_centre_stays_inside_its_cell() {
        let (x, y, z) = cell_centre(2, -3, -1, 9, 8, 9);
        assert_eq!((x, y, z), (32 + 9, -36 + 8, -16 + 9));
        assert_eq!(grid::of_x(x), 2);
        assert_eq!(grid::of_y(y), -3);
        assert_eq!(grid::of_z(z), -1);
    }
}
