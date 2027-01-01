//! The carving mask: which blocks of a chunk the carvers remove.
//!
//! The layout is the game's own, column-major, so that a carved column is contiguous in memory:
//!
//! ```text
//! index = (y - min_y) + (z + (x << 4)) * height
//! ```
//!
//! A mask is built for one chunk, with a vertical span the generator decides: the anchor's span, one block in
//! from the bottom and seven in from the top. Carving outside the span is dropped rather than clamped, which is
//! what the game's bit set does too, because a shape that reaches past the span has nothing to remove there.

use ds_noise::legacy::LegacyRandom;

use crate::canyon::{
    CanyonConfig, CanyonEllipsoid, CanyonSink, CanyonStart, create_canyon, should_skip,
};
use crate::carver::{CarveOutput, carve_ellipsoid, skip_below_floor};
use crate::cave::{Tunnel, TunnelStart, WalkSink, can_reach, carve_start, create_tunnel};
use crate::provider::{AnchorContext, FloatProvider, HeightProvider, IntProvider};

/// Which blocks of one chunk a carving removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarvingMask {
    min_y: i32,
    height: i32,
    bits: Vec<u64>,
}

impl CarvingMask {
    /// A mask covering `min_y` up to but not including `max_y`.
    #[must_use]
    pub fn new(min_y: i32, max_y: i32) -> Self {
        let height = (max_y - min_y).max(0);
        let count = 16 * 16 * height as usize;
        Self {
            min_y,
            height,
            bits: vec![0; count.div_ceil(64)],
        }
    }

    /// The lowest height this mask covers.
    #[must_use]
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// One past the highest height this mask covers.
    #[must_use]
    pub fn max_y(&self) -> i32 {
        self.min_y + self.height
    }

    /// The position of a block in the mask, or nothing if it is outside the chunk or the span.
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return None;
        }
        let offset = y - self.min_y;
        if offset < 0 || offset >= self.height {
            return None;
        }
        let index = offset as usize + ((z + (x << 4)) * self.height) as usize;
        (index < 16 * 16 * self.height as usize).then_some(index)
    }

    /// Remove the block at a local position.
    pub fn set(&mut self, x: i32, y: i32, z: i32) {
        if let Some(index) = self.index(x, y, z) {
            self.bits[index / 64] |= 1 << (index % 64);
        }
    }

    /// Whether the block at a local position was removed.
    #[must_use]
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        self.index(x, y, z)
            .is_some_and(|index| self.bits[index / 64] & (1 << (index % 64)) != 0)
    }

    /// How many blocks were removed.
    #[must_use]
    pub fn count(&self) -> usize {
        self.bits
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }
}

impl CarveOutput for CarvingMask {
    fn carve(&mut self, x: i32, y: i32, z: i32) {
        self.set(x, y, z);
    }

    fn min_y(&self) -> i32 {
        self.min_y
    }

    fn max_y(&self) -> i32 {
        self.max_y()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_holds_the_blocks_that_were_set() {
        let mut mask = CarvingMask::new(-64, 320);
        assert_eq!(mask.count(), 0);
        mask.set(3, 12, 7);
        assert!(mask.contains(3, 12, 7));
        assert_eq!(mask.count(), 1);
        assert!(!mask.contains(3, 13, 7));
        mask.set(3, 12, 7);
        assert_eq!(mask.count(), 1, "setting the same block twice is one block");
    }

    /// The layout is column-major, so the span of one column is contiguous and a column's neighbours are one
    /// `height` apart. That is the property the game's index has and the reason this one copies it.
    #[test]
    fn the_layout_is_column_major() {
        let mask = CarvingMask::new(-64, 320);
        let height = 384;
        let index = |x: i32, y: i32, z: i32| mask.index(x, y, z).expect("inside the mask");
        assert_eq!(index(0, -64, 0), 0);
        assert_eq!(index(0, -63, 0), 1);
        assert_eq!(index(0, -64, 1), height as usize);
        assert_eq!(index(1, -64, 0), 16 * height as usize);
        assert_eq!(
            index(15, 319, 15),
            255 * height as usize + height as usize - 1
        );
    }

    #[test]
    fn nothing_outside_the_chunk_or_the_span_is_carved() {
        let mut mask = CarvingMask::new(-64, 320);
        mask.set(-1, 0, 0);
        mask.set(16, 0, 0);
        mask.set(0, -65, 0);
        mask.set(0, 320, 0);
        assert_eq!(mask.count(), 0);
        assert!(!mask.contains(-1, 0, 0));
    }
}

/// What one carver's configuration says about the tunnels it makes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarverGeometry {
    /// How many tunnels this carver starts in a chunk.
    pub count: IntProvider,
    /// Where a tunnel may start vertically.
    pub height: HeightProvider,
    /// The tunnel's thickness.
    pub thickness: FloatProvider,
    /// Whether the thickness is biased by the weird rule: one draw in ten, scaled by up to four.
    pub weird_thickness_bias: bool,
    /// The horizontal radius multiplier.
    pub horizontal: FloatProvider,
    /// The vertical radius multiplier.
    pub vertical: FloatProvider,
    /// The start vertical radius multiplier.
    pub start_vertical: FloatProvider,
    /// How far above the floor a tunnel stops.
    pub floor: FloatProvider,
    /// The room vertical radius multiplier, drawn only when a start turns out to be a room.
    pub room_vertical: FloatProvider,
}

/// Which kind of carver a biome lists, with the geometry that carver needs.
///
/// A biome's list is `cave`, `cave_extra_underground` and `canyon` in that order, and the index in the list is part
/// of the seed, so the kinds have to be kept in one list rather than run in separate passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CarverKind {
    /// Winding tunnels, and one start in four opens a room.
    Cave(CarverGeometry),
    /// A wide ravine, with its own shape and its own skip test.
    Canyon(CanyonConfig),
}

/// One carver in a biome's list, with the probability it starts in a chunk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarverEntry {
    /// How often the carver starts, against a draw of the chunk's own random source.
    pub probability: f32,
    /// Which carver it is.
    pub kind: CarverKind,
}

/// How far a carver reaches, in chunks. The game's own default, which the cave carver does not override.
pub const RANGE: i32 = 4;

/// What a carver did in a chunk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CarveStats {
    /// How many tunnels walked.
    pub tunnels: u32,
    /// How many rooms were carved.
    pub rooms: u32,
}

/// One carver's carve in one chunk: every tunnel it starts, walked into `mask`.
///
/// The draws are the game's, in the game's order: how many tunnels, then per tunnel its position, its three
/// radius multipliers, its floor, the room-or-tunnel draw, and then the walk's own four draws. Rooms are not
/// implemented; a start that would be a room is counted and skipped, which is a known gap rather than a silent
/// difference.
#[allow(clippy::too_many_arguments)]
pub fn carve(
    random: &mut LegacyRandom,
    this_chunk: (i32, i32),
    source_chunk: (i32, i32),
    context: &AnchorContext,
    geometry: &CarverGeometry,
    mask: &mut CarvingMask,
    stats: &mut CarveStats,
) {
    // The game's own step limit for a tunnel: it converts the carver's range straight to blocks
    // (SectionPos.sectionToBlockCoord(getRange())), which is 64 for a cave, not the 112 an older version used.
    // The game converts the carver's range to blocks after doubling it and taking one off
    // (SectionPos.sectionToBlockCoord(range * 2 - 1)), which is 112 for a cave, not the 64 the range alone
    // gives. The game's own draw log shows it: the per-tunnel step count is steps - nextInt(steps / 4), and
    // nextInt(28) there means 112.
    let steps_limit = (RANGE * 2 - 1) * 16;
    let count = geometry.count.sample(random);
    for _ in 0..count {
        let x = f64::from(source_chunk.0 * 16 + random.next_int_bounded(16));
        let y = f64::from(geometry.height.sample(random, context));
        let z = f64::from(source_chunk.1 * 16 + random.next_int_bounded(16));
        let horizontal = geometry.horizontal.sample(random);
        let vertical = geometry.vertical.sample(random);
        let start_vertical = geometry.start_vertical.sample(random);
        let floor_level = geometry.floor.sample(random);
        // One start in four opens with a room, and a room makes the carve branch into one to four tunnels.
        let mut tunnels = 1;
        if random.next_int_bounded(4) == 0 {
            // The game draws the room's vertical multiplier before the thickness factor, in that order, and
            // getting the order wrong shifts every later draw in the same carve.
            // The game's own room: the vertical multiplier is drawn first, then a thickness of one plus a draw
            // of up to six; the ellipsoid's horizontal radius is 1.5 plus that thickness, its vertical radius is
            // the same times the multiplier, and its centre sits one block east of the start.
            let room_vertical = f64::from(geometry.room_vertical.sample(random));
            let room_thickness = 1.0 + random.next_float() * 6.0;
            let size = 1.5 + f64::from(room_thickness);
            carve_ellipsoid(
                this_chunk.0,
                this_chunk.1,
                x + 1.0,
                y,
                z,
                size,
                size * room_vertical,
                mask,
                |dx, dy, dz, _| skip_below_floor(dx, dy, dz, f64::from(floor_level)),
            );
            stats.rooms += 1;
            tunnels = 1 + random.next_int_bounded(4);
        }
        for _ in 0..tunnels {
            let start = carve_start(random, steps_limit, |r| {
                let thickness = geometry.thickness.sample(r);
                if geometry.weird_thickness_bias && r.next_int_bounded(10) == 0 {
                    thickness * (1.0 + r.next_float() * r.next_float() * 3.0)
                } else {
                    thickness
                }
            });
            let mut sink = MaskSink {
                chunk: this_chunk,
                mask,
                floor: f64::from(floor_level),
            };
            create_tunnel(
                &TunnelStart {
                    seed: start.seed,
                    x,
                    y,
                    z,
                    horizontal,
                    vertical,
                    start_vertical,
                    thickness: start.thickness,
                    yaw: start.yaw,
                    pitch: start.pitch,
                    from_step: 0,
                    max_steps: start.steps,
                },
                &mut sink,
            );
            stats.tunnels += 1;
        }
    }
}

/// A walk that writes into one chunk's mask.
struct MaskSink<'a> {
    /// The level below which a tunnel does not carve. The game builds its skip checker from the floor value it
    /// drew, and the checker it hands to every ellipsoid is that floor compared against the block's own vertical
    /// offset; this is that comparison. It is read off the game's bytecode and its block counts, not from a
    /// written-down rule, so treat it as the best fit until a case contradicts it.
    floor: f64,
    chunk: (i32, i32),
    mask: &'a mut CarvingMask,
}

impl WalkSink for MaskSink<'_> {
    fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool {
        can_reach(self.chunk.0, self.chunk.1, x, z, step, max_steps, thickness)
    }

    fn carve(&mut self, tunnel: &Tunnel) {
        // Every ellipsoid a chunk's carving writes, so a missing block can be measured against the shapes that
        // should have covered it rather than guessed at from the block counts.
        if std::env::var("DS_CARVE_DUMP").is_ok() {
            println!(
                "CARVE {} {} {:.4} {:.4} {:.4} {:.4} {:.4}",
                self.chunk.0,
                self.chunk.1,
                tunnel.x,
                tunnel.y,
                tunnel.z,
                tunnel.radius_xz,
                tunnel.radius_y
            );
        }
        carve_ellipsoid(
            self.chunk.0,
            self.chunk.1,
            tunnel.x,
            tunnel.y,
            tunnel.z,
            tunnel.radius_xz,
            tunnel.radius_y,
            self.mask,
            |dx, dy, dz, _| skip_below_floor(dx, dy, dz, self.floor),
        );
    }
}

/// Build the mask for one chunk from every carver its neighbourhood starts.
///
/// The neighbourhood is the eight chunks around it in each direction, and the carvers are the ones the *source*
/// chunk's biome lists, resolved at that chunk's minimum corner in quart coordinates and at quart height zero.
/// `carvers_at` answers that question for a source chunk; it returns each carver's probability and geometry in
/// the biome's own order, because the index in that list is part of the seed.
pub fn generate_carving_mask(
    world_seed: i64,
    chunk: (i32, i32),
    min_y: i32,
    max_y: i32,
    context: &AnchorContext,
    mut carvers_at: impl FnMut(i32, i32) -> Vec<CarverEntry>,
) -> (CarvingMask, CarveStats) {
    let mut mask = CarvingMask::new(min_y, max_y);
    let mut stats = CarveStats::default();
    let mut random = LegacyRandom::new(0);
    for dx in -8..=8 {
        for dz in -8..=8 {
            let source = (chunk.0 + dx, chunk.1 + dz);
            for (index, entry) in carvers_at(source.0, source.1).iter().enumerate() {
                random.set_large_feature_seed(world_seed + index as i64, source.0, source.1);
                if random.next_float() > entry.probability {
                    continue;
                }
                match &entry.kind {
                    CarverKind::Cave(geometry) => carve(
                        &mut random,
                        chunk,
                        source,
                        context,
                        geometry,
                        &mut mask,
                        &mut stats,
                    ),
                    CarverKind::Canyon(config) => carve_canyon(
                        &mut random,
                        chunk,
                        source,
                        context,
                        *config,
                        &mut mask,
                        &mut stats,
                        entry.probability,
                    ),
                }
            }
        }
    }
    (mask, stats)
}

/// One canyon's carve in one chunk.
///
/// The draws are the game's, in the game's order: a position, a yaw, a vertical rotation, the shape's y-scale, its
/// thickness, how much of the walk's length the ravine runs, and the walk's own seed. A canyon starts once per
/// chunk it is rolled in - it has no count provider, unlike the cave.
#[allow(clippy::too_many_arguments, clippy::trivially_copy_pass_by_ref)]
fn carve_canyon(
    random: &mut LegacyRandom,
    this_chunk: (i32, i32),
    source_chunk: (i32, i32),
    context: &AnchorContext,
    config: CanyonConfig,
    mask: &mut CarvingMask,
    stats: &mut CarveStats,
    probability: f32,
) {
    let steps_limit = (RANGE * 2 - 1) * 16;
    let x = f64::from(source_chunk.0 * 16 + random.next_int_bounded(16));
    let y = f64::from(config.height.sample(random, context));
    let z = f64::from(source_chunk.1 * 16 + random.next_int_bounded(16));
    let yaw = random.next_float() * std::f32::consts::TAU;
    let vertical_rotation = config.vertical_rotation.sample(random);
    let y_scale = config.shape.y_scale.sample(random);
    let thickness = config.shape.thickness.sample(random);
    // The walk's length is the step limit scaled by a draw between three quarters and one, truncated.
    #[allow(clippy::cast_possible_truncation)]
    let max_steps = (steps_limit as f32 * config.shape.distance_factor.sample(random)) as i32;
    let seed = random.next_long();
    if std::env::var("DS_CANYON_DUMP").is_ok() {
        println!(
            "CANYON source ({}, {}) start {x:.1} {y:.1} {z:.1} steps {max_steps} thickness {thickness:.2} p {:.3}",
            source_chunk.0, source_chunk.1, probability
        );
    }
    let mut sink = CanyonMaskSink {
        chunk: this_chunk,
        mask,
        factors: Vec::new(),
        min_y: context.min_y,
    };
    create_canyon(
        &CanyonStart {
            seed,
            x,
            y,
            z,
            thickness,
            yaw,
            vertical_rotation,
            from_step: 0,
            max_steps,
            y_scale: f64::from(y_scale),
        },
        &config.shape,
        usize::try_from(context.max_y - context.min_y).unwrap_or(0),
        &mut sink,
    );
    stats.tunnels += 1;
}

/// A canyon's ellipsoids written into one chunk's mask.
struct CanyonMaskSink<'a> {
    chunk: (i32, i32),
    mask: &'a mut CarvingMask,
    factors: Vec<f32>,
    min_y: i32,
}

impl CanyonSink for CanyonMaskSink<'_> {
    fn width_factors(&mut self, factors: &[f32]) {
        self.factors = factors.to_vec();
    }

    fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool {
        can_reach(self.chunk.0, self.chunk.1, x, z, step, max_steps, thickness)
    }

    fn carve(&mut self, ellipsoid: &CanyonEllipsoid) {
        let CanyonMaskSink {
            chunk,
            mask,
            factors,
            min_y,
        } = self;
        let step = ellipsoid.step;
        let min_y = *min_y;
        carve_ellipsoid(
            chunk.0,
            chunk.1,
            ellipsoid.x,
            ellipsoid.y,
            ellipsoid.z,
            ellipsoid.radius_xz,
            ellipsoid.radius_y,
            *mask,
            |offset_x, offset_y, offset_z, _| {
                should_skip(factors, min_y, step, offset_x, offset_y, offset_z)
            },
        );
    }
}

impl From<&crate::carver::CarverConfig> for CarverGeometry {
    fn from(config: &crate::carver::CarverConfig) -> Self {
        Self {
            count: config.count,
            height: config.y,
            thickness: config.thickness,
            weird_thickness_bias: config.weird_thickness_bias,
            horizontal: config.horizontal,
            vertical: config.vertical,
            start_vertical: config.start_vertical,
            floor: config.floor,
            room_vertical: config.room_vertical,
        }
    }
}

#[cfg(test)]
mod driver_tests {
    use super::*;
    fn geometry() -> CarverGeometry {
        CarverGeometry {
            count: IntProvider::Uniform { min: 1, max: 3 },
            height: HeightProvider {
                min: crate::provider::VerticalAnchor::Absolute(20),
                max: crate::provider::VerticalAnchor::Absolute(40),
            },
            thickness: FloatProvider::Uniform { min: 0.7, max: 1.4 },
            weird_thickness_bias: false,
            horizontal: FloatProvider::Uniform { min: 1.0, max: 1.0 },
            vertical: FloatProvider::Uniform { min: 1.0, max: 1.0 },
            start_vertical: FloatProvider::Uniform { min: 1.0, max: 1.0 },
            floor: FloatProvider::Uniform { min: 0.0, max: 0.0 },
            room_vertical: FloatProvider::Uniform { min: 1.0, max: 1.0 },
        }
    }

    fn context() -> AnchorContext {
        AnchorContext {
            min_y: -64,
            max_y: 320,
        }
    }

    /// The same seed, the same chunk and the same carvers carve the same blocks.
    #[test]
    fn the_mask_is_deterministic() {
        let one = generate_carving_mask(430_752_881, (0, 0), -63, 313, &context(), |_, _| {
            vec![CarverEntry {
                probability: 0.15,
                kind: CarverKind::Cave(geometry()),
            }]
        });
        let two = generate_carving_mask(430_752_881, (0, 0), -63, 313, &context(), |_, _| {
            vec![CarverEntry {
                probability: 0.15,
                kind: CarverKind::Cave(geometry()),
            }]
        });
        assert_eq!(one.0, two.0);
        assert!(
            one.1.tunnels > 0,
            "a carver with probability 0.15 starts somewhere"
        );
    }

    /// Everything the mask holds is inside the chunk and inside the span it was built with.
    #[test]
    fn nothing_is_carved_outside_the_span() {
        let (mask, _) = generate_carving_mask(430_752_881, (0, 0), -63, 313, &context(), |_, _| {
            vec![CarverEntry {
                probability: 1.0,
                kind: CarverKind::Cave(geometry()),
            }]
        });
        assert!(mask.count() > 0);
        for x in 0..16 {
            for z in 0..16 {
                for y in -64..320 {
                    if mask.contains(x, y, z) {
                        assert!(y >= mask.min_y() && y < mask.max_y());
                    }
                }
            }
        }
        assert!(!mask.contains(0, -64, 0));
        assert!(!mask.contains(0, 313, 0));
    }

    /// The index in the biome's carver list is part of the seed, so swapping two carvers changes the mask.
    #[test]
    fn the_carver_index_is_part_of_the_seed() {
        let mut other = geometry();
        other.thickness = FloatProvider::Uniform { min: 1.4, max: 1.4 };
        let one = generate_carving_mask(1, (0, 0), -63, 313, &context(), |_, _| {
            vec![
                CarverEntry {
                    probability: 0.5,
                    kind: CarverKind::Cave(geometry()),
                },
                CarverEntry {
                    probability: 0.5,
                    kind: CarverKind::Cave(other),
                },
            ]
        });
        let two = generate_carving_mask(1, (0, 0), -63, 313, &context(), |_, _| {
            vec![
                CarverEntry {
                    probability: 0.5,
                    kind: CarverKind::Cave(other),
                },
                CarverEntry {
                    probability: 0.5,
                    kind: CarverKind::Cave(geometry()),
                },
            ]
        });
        assert_ne!(one.0, two.0);
    }
}
