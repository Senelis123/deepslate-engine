//! The surface pass over a generated chunk: the pack's material rules, applied column by column.
//!
//! The pass itself lives in [`crate::surface::build_column`], which follows the game's own column walk. What this
//! module adds is the column: the blocks the density and the aquifer left, the counts the walk keeps, and the
//! answers the pack's conditions ask for - the surface depth and its secondary noise, the gradients off the
//! neighbouring columns, the minimum surface level, the biome, and the named noises and randoms.
//!
//! Nothing here decides a block the pass did not touch: a solid block the rules say nothing about stays stone,
//! which is the state the game's own noise column starts from.

use crate::NoiseSet;
use crate::aquifer::Substance;
use crate::block_state::BlockState;
use crate::carving::CarvingMask;
use crate::climate::{BiomeEntry, TargetPoint, nearest_biome, quantize};
use crate::compile::{Node, eval};
use crate::provider::AnchorContext;
use crate::surface::{Block, Column, Conditions, Context, Rule, Rules, build_column};
use ds_noise::seed::WorldNoise;

/// The stone a solid block is when the rules say nothing about it, which is what the game's noise column holds.
const STONE: &str = "minecraft:stone";

/// The blocks a carver cannot remove, from the game's own `minecraft:uncarvable` tag.
const UNCARVABLE: [&str; 1] = ["minecraft:bedrock"];

/// The height the game reports for a column that is solid all the way down, which keeps the stone-below count
/// counting from a height no position can have.
const WAY_BELOW_MIN_Y: i32 = -20_000_000;

/// Everything the surface pass needs from the generator, borrowed for the length of a chunk.
pub struct SurfaceInputs<'a> {
    /// The noise set, for the named noises the conditions sample.
    pub noises: &'a NoiseSet,
    /// The pack's material rules, by id.
    pub rules: &'a Rules,
    /// The rule the overworld's settings name.
    pub root_rule: &'a Rule,
    /// The pack's named conditions.
    pub conditions: &'a Conditions,
    /// The six climate axes, in the order the game builds its climate sampler.
    pub axes: &'a [Node; 6],
    /// The biome parameter list, when the caller has one. Empty means every column answers the same biome.
    pub parameters: &'a [BiomeEntry],
    /// The pack's `preliminary_surface_level`, which `above_preliminary_surface` compares against.
    pub preliminary_surface: &'a Node,
    /// The lowest height a chunk holds.
    pub min_y: i32,
    /// The highest height a chunk holds.
    pub max_y: i32,
}

impl std::fmt::Debug for SurfaceInputs<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The noise set holds buffers rather than anything worth printing; the span and the rule count are what a
        // failing comparison needs to see.
        formatter
            .debug_struct("SurfaceInputs")
            .field("rules", &self.rules.len())
            .field("conditions", &self.conditions.len())
            .field("min_y", &self.min_y)
            .field("max_y", &self.max_y)
            .finish_non_exhaustive()
    }
}

impl SurfaceInputs<'_> {
    /// The block state of every block of one chunk, column-major as the substances are:
    /// `(z * 16 + x) * height + (y - min_y)`. Nothing means air.
    #[must_use]
    pub fn blocks(
        &self,
        chunk: (i32, i32),
        substances: &[Substance],
        mask: Option<&CarvingMask>,
    ) -> Vec<Option<BlockState>> {
        let height = (self.max_y - self.min_y) as usize;
        let mut out = vec![None; 256 * height];
        // The top of the terrain in every column, which the steep condition reads off the neighbours.
        let mut tops = [[self.min_y; 16]; 16];
        for (z, row) in tops.iter_mut().enumerate() {
            for (x, slot) in row.iter_mut().enumerate() {
                let base = (z * 16 + x) * height;
                for index in (0..height).rev() {
                    if substances[base + index] == Substance::Solid {
                        *slot = self.min_y + index as i32;
                        break;
                    }
                }
            }
        }
        let world_noise = self.noises.world();
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                let base = ((z as usize) * 16 + x as usize) * height;
                let block_x = chunk.0 * 16 + x;
                let block_z = chunk.1 * 16 + z;
                let neighbour = |dx: i32, dz: i32| -> i32 {
                    // The game reads the neighbouring columns of its own density volume, which reaches past this
                    // chunk; at the edge here the column itself stands in, so the gradient is zero across it.
                    let nx = (x + dx).clamp(0, 15) as usize;
                    let nz = (z + dz).clamp(0, 15) as usize;
                    tops[nz][nx]
                };
                let mut column = SurfaceColumn {
                    substances,
                    base,
                    height: height as i32,
                    mask,
                    x,
                    z,
                    block_x,
                    block_z,
                    min_y: self.min_y,
                    max_y: self.max_y,
                    y: self.min_y,
                    above: 0,
                    below: 0,
                    water_height: None,
                    biome: self.biome(block_x, block_z, tops[z as usize][x as usize]),
                    surface_depth: self.surface_depth(block_x, block_z, world_noise),
                    surface_secondary: self.surface_secondary(block_x, block_z),
                    gradient: (
                        neighbour(1, 0) - neighbour(-1, 0),
                        neighbour(0, 1) - neighbour(0, -1),
                    ),
                    min_surface_level: eval(
                        self.preliminary_surface,
                        f64::from(block_x),
                        0.0,
                        f64::from(block_z),
                        self.noises,
                    )
                    .floor() as i32,
                    noises: self.noises,
                    world_noise,
                    placed: vec![None; height],
                };
                build_column(&mut column, self.root_rule, self.rules, self.conditions);
                for index in 0..height {
                    out[base + index] =
                        column.placed[index]
                            .clone()
                            .or_else(|| match substances[base + index] {
                                Substance::Solid => Some(BlockState::new(STONE)),
                                Substance::Water => Some(BlockState::new("minecraft:water")),
                                Substance::Lava => Some(BlockState::new("minecraft:lava")),
                                Substance::Air => None,
                            });
                }
            }
        }
        out
    }

    /// The biome a column answers, from the six climate axes at the top of its terrain.
    ///
    /// The game resolves the biome per position, so a column whose biome changes with height answers this with the
    /// biome at its surface, which is the height the surface rule is deciding blocks for.
    fn biome(&self, block_x: i32, block_z: i32, top: i32) -> String {
        if self.parameters.is_empty() {
            return "minecraft:plains".to_owned();
        }
        let mut values = [0_i64; 6];
        for (index, axis) in self.axes.iter().enumerate() {
            let value = eval(
                axis,
                f64::from(block_x),
                f64::from(top),
                f64::from(block_z),
                self.noises,
            );
            values[index] = quantize(value as f32);
        }
        let target = TargetPoint::new(
            values[0], values[1], values[2], values[3], values[4], values[5],
        );
        nearest_biome(self.parameters, &target).map_or_else(
            || "minecraft:plains".to_owned(),
            |entry| entry.biome.clone(),
        )
    }

    /// The surface depth the pack's conditions count: a noise, a floor of three, and a quarter-block jitter from
    /// the world's own positional random.
    fn surface_depth(&self, block_x: i32, block_z: i32, world: Option<&WorldNoise>) -> i32 {
        let noise = self.noises.get("minecraft:surface").map_or(0.0, |noise| {
            f64::from(noise.at(f64::from(block_x), 0.0, f64::from(block_z)))
        });
        let jitter = world.map_or(0.0, |world| {
            world.positional_at(block_x, 0, block_z).next_double()
        });
        (noise * 2.75 + 3.0 + jitter * 0.25) as i32
    }

    /// The secondary surface noise, which the stone depth condition maps onto a range.
    fn surface_secondary(&self, block_x: i32, block_z: i32) -> f64 {
        self.noises
            .get("minecraft:surface_secondary")
            .map_or(0.0, |noise| {
                f64::from(noise.at(f64::from(block_x), 0.0, f64::from(block_z)))
            })
    }
}

/// One column of a chunk, as the surface pass sees it.
struct SurfaceColumn<'a> {
    /// The chunk's substances, column-major.
    substances: &'a [Substance],
    /// Where this column starts in them.
    base: usize,
    /// How many blocks tall the chunk is.
    height: i32,
    /// The carve mask, which says where a carver removed a block.
    mask: Option<&'a CarvingMask>,
    /// This column's place in the chunk.
    x: i32,
    /// This column's place in the chunk.
    z: i32,
    /// This column's place in the world.
    block_x: i32,
    /// This column's place in the world.
    block_z: i32,
    /// The lowest height a chunk holds.
    min_y: i32,
    /// The highest height a chunk holds.
    max_y: i32,
    /// The height being asked about.
    y: i32,
    /// How much stone is above the position.
    above: i32,
    /// How much stone is below it, counting from the top of the run.
    below: i32,
    /// The column's water height, when it holds water.
    water_height: Option<i32>,
    /// The biome the column answers.
    biome: String,
    /// The surface depth the conditions count.
    surface_depth: i32,
    /// The secondary surface noise.
    surface_secondary: f64,
    /// The slope of the terrain across the column.
    gradient: (i32, i32),
    /// The height above which the surface is built at all.
    min_surface_level: i32,
    /// The noise set, for the named noises a condition samples.
    noises: &'a NoiseSet,
    /// The world seed as a source of named randoms, when the stages were built from one.
    world_noise: Option<&'a WorldNoise>,
    /// What the rule placed, by index.
    placed: Vec<Option<BlockState>>,
}

impl SurfaceColumn<'_> {
    /// What the density and the aquifer left at an index.
    fn substance(&self, index: i32) -> Substance {
        self.substances[self.base + index as usize]
    }

    /// The game's three-way split of a substance.
    fn block_of(substance: Substance) -> Block {
        match substance {
            Substance::Solid => Block::Solid,
            Substance::Air => Block::Air,
            Substance::Water => Block::Fluid("minecraft:water".to_owned()),
            Substance::Lava => Block::Fluid("minecraft:lava".to_owned()),
        }
    }
}

impl Context for SurfaceColumn<'_> {
    fn biome(&self) -> &str {
        &self.biome
    }
    fn block_y(&self) -> i32 {
        self.y
    }
    fn surface_depth(&self) -> i32 {
        self.surface_depth
    }
    fn surface_secondary(&self) -> f64 {
        self.surface_secondary
    }
    fn min_surface_level(&self) -> i32 {
        self.min_surface_level
    }
    fn stone_depth_above(&self) -> i32 {
        self.above
    }
    fn stone_depth_below(&self) -> i32 {
        self.below
    }
    fn surface_gradient_x(&self) -> i32 {
        self.gradient.0
    }
    fn surface_gradient_z(&self) -> i32 {
        self.gradient.1
    }
    fn anchor_context(&self) -> AnchorContext {
        AnchorContext {
            min_y: self.min_y,
            max_y: self.max_y,
        }
    }
    fn noise(&self, id: &str, three_d: bool) -> f64 {
        let y = if three_d { f64::from(self.y) } else { 0.0 };
        self.noises.get(id).map_or(0.0, |noise| {
            f64::from(noise.at(f64::from(self.block_x), y, f64::from(self.block_z)))
        })
    }
    fn random_float(&self, name: &str) -> f32 {
        // The pack's random name seeds a factory of its own, the same way the game hashes the identifier.
        self.world_noise.map_or(0.0, |world| {
            world
                .source(name)
                .at(self.block_x, self.y, self.block_z)
                .next_float()
        })
    }
    fn water_height(&self) -> Option<i32> {
        self.water_height
    }
}

impl Column for SurfaceColumn<'_> {
    fn top_index(&self) -> Option<i32> {
        (0..self.height)
            .rev()
            .find(|index| self.substance(*index) != Substance::Air)
    }
    fn height_at(&self, index: i32) -> i32 {
        self.min_y + index
    }
    fn block(&self, index: i32) -> Block {
        Self::block_of(self.substance(index))
    }
    fn ceiling_below_index(&self, index: i32) -> i32 {
        // The game walks down while the blocks are solid and returns the first non-solid index plus one, so the
        // count starts at one for the shallowest block of the run.
        let mut cursor = index - 1;
        while cursor >= 0 && self.substance(cursor) == Substance::Solid {
            cursor -= 1;
        }
        if cursor < 0 {
            return WAY_BELOW_MIN_Y;
        }
        cursor + 1
    }
    fn carved(&self, index: i32) -> bool {
        self.mask
            .is_some_and(|mask| mask.contains(self.x, self.height_at(index), self.z))
    }
    fn uncarvable(&self, state: &str) -> bool {
        UNCARVABLE.contains(&state)
    }
    fn is_dirt(&self, state: &str) -> bool {
        state == "minecraft:dirt"
    }
    fn aquifer_block(&self, index: i32) -> Block {
        Self::block_of(self.substance(index))
    }
    fn set_position(
        &mut self,
        block_y: i32,
        stone_depth_above: i32,
        stone_depth_below: i32,
        water_height: Option<i32>,
    ) {
        self.y = block_y;
        self.above = stone_depth_above;
        self.below = stone_depth_below;
        self.water_height = water_height;
    }
    fn place(&mut self, index: i32, state: &str) {
        self.placed[index as usize] = Some(BlockState::new(state));
    }
}
