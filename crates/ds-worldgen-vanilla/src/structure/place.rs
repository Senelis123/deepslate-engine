//! Writing a structure into the world: the pieces' blocks, and the rock the game pushes around them.
//!
//! A piece's blocks are written in the template's own order, with the game's processors run over each one: the
//! structure blocks are dropped, a jigsaw block becomes its `final_state`, and the element's own processor list
//! weathers copper and refuses to write over protected blocks. Then the beardifier - which is what
//! `terrain_adaptation: encapsulate` means - adds a density term around every rigid piece so the terrain closes
//! over the chamber instead of leaving it in a hole.

use ds_noise::legacy::LegacyRandom;

use super::jigsaw::{Junction, Piece, Start};
use super::pool::Processor;
use super::template::rotate_state;
use super::{BBox, Structures, mth_seed};
use crate::block_state::BlockState;
use crate::feature_stage::World;

impl Structures {
    /// Write a structure start's blocks into a chunk, which is what `StructureStart.placeInChunk` does: every
    /// piece whose box meets the chunk writes its own blocks inside the chunk's writable area.
    pub fn place_start(
        &self,
        world: &mut impl World,
        start: &Start,
        chunk_bbox: &BBox,
        random: &mut LegacyRandom,
    ) {
        for piece in &start.pieces {
            if piece.bbox.intersects(chunk_bbox) {
                self.place_piece(world, piece, chunk_bbox, random);
            }
        }
    }

    /// Write one piece's blocks into a chunk.
    pub fn place_piece(
        &self,
        world: &mut impl World,
        piece: &Piece,
        chunk_bbox: &BBox,
        random: &mut LegacyRandom,
    ) {
        let Some(template) = self.templates.get(&piece.template) else {
            return;
        };
        for block in &template.blocks {
            let local = rotate_state_pos(block.pos, piece.rotation);
            let pos = [
                local[0] + piece.pos[0],
                local[1] + piece.pos[1],
                local[2] + piece.pos[2],
            ];
            if !chunk_bbox.contains(pos) {
                continue;
            }
            let mut state = block.state.clone();
            let mut nbt = block.nbt.clone();
            // `BlockIgnoreProcessor.STRUCTURE_BLOCK`, then `JigsawReplacementProcessor`, then the element's own
            // processors, then the projection's - the order `SinglePoolElement.getSettings` adds them in.
            if state.name() == "minecraft:structure_block" {
                continue;
            }
            if state.name() == "minecraft:jigsaw" {
                let final_state = match &nbt {
                    Some(ds_nbt::Tag::Compound(fields)) => match fields.get("final_state") {
                        Some(ds_nbt::Tag::String(value)) => value.clone(),
                        _ => "minecraft:air".to_owned(),
                    },
                    _ => "minecraft:air".to_owned(),
                };
                let Some(replacement) = parse_block_state(&final_state) else {
                    continue;
                };
                if replacement.name() == "minecraft:structure_void" {
                    continue;
                }
                state = replacement;
                nbt = None;
            }
            let _ = nbt;
            let mut keep = true;
            for processor in &piece.processors {
                match processor {
                    Processor::Rules(rules) => {
                        // `RuleProcessor` seeds its own source from the block's absolute position, so the draws
                        // do not touch the piece stream.
                        let mut draw = LegacyRandom::new(mth_seed(pos));
                        for rule in rules {
                            let matches = match &rule.input {
                                super::pool::BlockTest::Block(name) => state.name() == name,
                                super::pool::BlockTest::RandomBlock(name, probability) => {
                                    state.name() == name && draw.next_float() < *probability
                                }
                            };
                            if matches {
                                state = rule.output.clone();
                                break;
                            }
                        }
                    }
                    Processor::ProtectedBlocks(tag) => {
                        let existing = world
                            .state(pos[0], pos[1], pos[2])
                            .map_or_else(String::new, BlockState::into_name);
                        if self
                            .tags
                            .get(tag)
                            .is_some_and(|names| names.contains(&existing))
                        {
                            keep = false;
                            break;
                        }
                    }
                }
            }
            if !keep {
                continue;
            }
            let written = rotate_state(&state, piece.rotation);
            world.set(pos[0], pos[1], pos[2], &written);
        }
        let _ = random;
    }
}

fn rotate_state_pos(pos: [i32; 3], rotation: super::Rotation) -> [i32; 3] {
    rotation.transform(pos)
}

/// Parse a block state string the way `BlockStateParser.parseForBlock` does, for the states a jigsaw's
/// `final_state` names.
fn parse_block_state(text: &str) -> Option<BlockState> {
    let (name, rest) = match text.split_once('[') {
        Some((name, rest)) => (name, Some(rest)),
        None => (text, None),
    };
    let mut state = BlockState::new(name);
    if let Some(rest) = rest {
        let rest = rest.strip_suffix(']').unwrap_or(rest);
        for pair in rest.split(',') {
            let pair = pair.trim();
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=')?;
            state = state.with(key.trim(), value.trim());
        }
    }
    Some(state)
}

/// The density the terrain adaptation adds around a structure's pieces.
#[derive(Debug)]
pub struct Beard {
    /// The rigid pieces, their boxes and their ground level deltas.
    pub rigids: Vec<(BBox, i32)>,
    /// The junctions where pieces met.
    pub junctions: Vec<Junction>,
    /// The box the term can be non-zero in.
    pub affected: BBox,
}

impl Beard {
    /// The beard a chunk needs, from every structure start that reaches it.
    #[must_use]
    pub fn for_chunk(starts: &[&Start], chunk: [i32; 2]) -> Option<Self> {
        let mut rigids = Vec::new();
        let mut junctions = Vec::new();
        let mut any: Option<BBox> = None;
        for start in starts {
            for piece in &start.pieces {
                if !piece.is_close_to_chunk(chunk, 12) {
                    continue;
                }
                if piece.projection == super::pool::Projection::Rigid {
                    rigids.push((piece.bbox, piece.ground_level_delta));
                    any = Some(match any {
                        Some(box_) => {
                            let mut box_ = box_;
                            box_.encapsulate(&piece.bbox);
                            box_
                        }
                        None => piece.bbox,
                    });
                }
                for junction in &piece.junctions {
                    let in_chunk = junction.source_x > chunk[0] * 16 - 12
                        && junction.source_z > chunk[1] * 16 - 12
                        && junction.source_x < chunk[0] * 16 + 15 + 12
                        && junction.source_z < chunk[1] * 16 + 15 + 12;
                    if !in_chunk {
                        continue;
                    }
                    junctions.push(*junction);
                    let point = BBox::from_corners(
                        [
                            junction.source_x,
                            junction.source_ground_y,
                            junction.source_z,
                        ],
                        [
                            junction.source_x,
                            junction.source_ground_y,
                            junction.source_z,
                        ],
                    );
                    any = Some(match any {
                        Some(box_) => {
                            let mut box_ = box_;
                            box_.encapsulate(&point);
                            box_
                        }
                        None => point,
                    });
                }
            }
        }
        any.map(|affected| Self {
            rigids,
            junctions,
            affected: affected.inflated(24),
        })
    }

    /// The density term at a block, which the terrain's own density has added to it before the aquifer sees it.
    #[must_use]
    pub fn sample(&self, block_x: i32, block_y: i32, block_z: i32) -> f32 {
        if !self.affected.contains([block_x, block_y, block_z]) {
            return 0.0;
        }
        let mut noise = 0.0_f32;
        for (box_, _) in &self.rigids {
            let dx = 0.max(0.max(box_.min_x - block_x).max(block_x - box_.max_x));
            let dz = 0.max(0.max(box_.min_z - block_z).max(block_z - box_.max_z));
            let dy = 0.max(0.max(box_.min_y - block_y).max(block_y - box_.max_y));
            noise += bury_contribution(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8;
        }
        for junction in &self.junctions {
            let dx = block_x - junction.source_x;
            let dy = block_y - junction.source_ground_y;
            let dz = block_z - junction.source_z;
            noise += beard_contribution(dx, dy, dz, dy) * 0.4;
        }
        noise
    }
}

/// `Beardifier.getBuryContribution`: a cone of radius six around the box, halved along each axis by the caller.
fn bury_contribution(dx: f32, dy: f32, dz: f32) -> f32 {
    let distance_sq = dx * dx + dy * dy + dz * dz;
    if distance_sq >= 36.0 {
        0.0
    } else {
        1.0 - distance_sq.sqrt() / 6.0
    }
}

/// The 24-cube kernel the game precomputes for the beard.
#[allow(clippy::large_stack_arrays)]
fn beard_kernel() -> &'static [f32; 13824] {
    use std::sync::OnceLock;
    static KERNEL: OnceLock<[f32; 13824]> = OnceLock::new();
    KERNEL.get_or_init(|| {
        let mut kernel = [0.0_f32; 13824];
        for zi in 0..24 {
            for xi in 0..24 {
                for yi in 0..24 {
                    let dx = xi as f64 - 12.0;
                    let dy = yi as f64 - 12.0 + 0.5;
                    let dz = zi as f64 - 12.0;
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    kernel[zi * 24 * 24 + xi * 24 + yi] = (-distance_sq / 16.0).exp() as f32;
                }
            }
        }
        kernel
    })
}

fn beard_contribution(dx: i32, dy: i32, dz: i32, y_to_ground: i32) -> f32 {
    let xi = dx + 12;
    let yi = dy + 12;
    let zi = dz + 12;
    let in_range = |v: i32| (0..24).contains(&v);
    if !(in_range(xi) && in_range(yi) && in_range(zi)) {
        return 0.0;
    }
    let dy_with_offset = y_to_ground as f32 + 0.5;
    let distance_sq = (dx * dx + dz * dz) as f32 + dy_with_offset * dy_with_offset;
    let value = -dy_with_offset * fast_inv_sqrt(distance_sq / 2.0) / 2.0;
    value * beard_kernel()[(zi * 24 * 24 + xi * 24 + yi) as usize]
}

/// `Mth.fastInvSqrt`: the bit-twiddling reciprocal square root the game uses here.
fn fast_inv_sqrt(x: f32) -> f32 {
    let half = 0.5 * x;
    let bits = x.to_bits();
    let bits = 0x5f37_5a86_u32.wrapping_sub(bits >> 1);
    let y = f32::from_bits(bits);
    y * (1.5 - half * y * y)
}
