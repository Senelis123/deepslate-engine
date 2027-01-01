//! The jigsaw assembly: the game's `JigsawPlacement`, piece by piece.
//!
//! A structure start is a centre piece drawn from the start pool, and then a queue of pieces each joined to an
//! unfilled jigsaw of an earlier one. Every draw, every comparison and every order here is the game's, because
//! a single extra draw moves every piece after it: the centre's rotation, the centre's template, the shuffled
//! jigsaw list of each piece, the shuffled target list of each pool and the shuffled rotations of each target
//! are all taken off one legacy random seeded by the structure's own chunk.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use ds_noise::legacy::LegacyRandom;

use super::StructureRandom;
use super::pool::{Projection, alias_lookup};
use super::template::{Jigsaw, Template};
use super::{BBox, ROTATIONS, Rotation, Structures, shuffle, shuffled_copy};

/// One jigsaw junction: where two pieces met, and by how much their heights disagreed.
#[derive(Debug, Clone, Copy)]
pub struct Junction {
    /// The x of the jigsaw the junction was made at.
    pub source_x: i32,
    /// The y of the ground at the junction, after the two pieces' heights were reconciled.
    pub source_ground_y: i32,
    /// The z of the jigsaw the junction was made at.
    pub source_z: i32,
    /// How far the joining piece's height moved to meet the piece it joined.
    pub delta_y: i32,
    /// How the joining piece meets the terrain.
    pub dest_projection: Projection,
}

/// One piece of a structure: a template, where it sits and how it is turned.
#[derive(Debug, Clone)]
pub struct Piece {
    /// The template's id.
    pub template: String,
    /// The processors that run over its blocks.
    pub processors: Vec<super::pool::Processor>,
    /// How it meets the terrain.
    pub projection: Projection,
    /// The position the template's own origin sits at.
    pub pos: [i32; 3],
    /// Its rotation.
    pub rotation: Rotation,
    /// Its bounding box.
    pub bbox: BBox,
    /// How far its ground sits from the bottom of its bounding box.
    pub ground_level_delta: i32,
    /// The junctions made at its jigsaws.
    pub junctions: Vec<Junction>,
}

impl Piece {
    /// Shift the piece, and its box, by a height.
    fn move_y(&mut self, dy: i32) {
        self.pos[1] += dy;
        self.bbox = self.bbox.moved([0, dy, 0]);
    }

    /// Whether the piece comes within `radius` of a chunk, which is the test the beardifier makes.
    #[must_use]
    pub fn is_close_to_chunk(&self, chunk: [i32; 2], radius: i32) -> bool {
        let min_x = chunk[0] * 16;
        let min_z = chunk[1] * 16;
        self.bbox.max_x >= min_x - radius
            && self.bbox.min_x <= min_x + 15 + radius
            && self.bbox.max_z >= min_z - radius
            && self.bbox.min_z <= min_z + 15 + radius
    }
}

/// One structure start: the pieces, and the box they fill.
#[derive(Debug, Clone)]
pub struct Start {
    /// The chunk the grid cell put the structure in.
    pub chunk: [i32; 2],
    /// The pieces, the centre first.
    pub pieces: Vec<Piece>,
    /// The box the pieces fill.
    pub bbox: BBox,
}

/// A set of blocks a piece may still be placed into: the region it is allowed to fill, minus what is taken.
struct FreeShape {
    min: [i32; 3],
    dims: [i32; 3],
    bits: Vec<u64>,
}

impl FreeShape {
    fn new(region: &BBox) -> Self {
        let dims = [
            region.max_x - region.min_x + 1,
            region.max_y - region.min_y + 1,
            region.max_z - region.min_z + 1,
        ];
        let count = (dims[0] as usize) * (dims[1] as usize) * (dims[2] as usize);
        Self {
            min: [region.min_x, region.min_y, region.min_z],
            dims,
            bits: vec![0; count.div_ceil(64)],
        }
    }

    fn index(&self, p: [i32; 3]) -> Option<usize> {
        let x = p[0] - self.min[0];
        let y = p[1] - self.min[1];
        let z = p[2] - self.min[2];
        if x < 0 || y < 0 || z < 0 {
            return None;
        }
        if x > self.dims[0] - 1 || y > self.dims[1] - 1 || z > self.dims[2] - 1 {
            return None;
        }
        Some(
            ((x as usize) * (self.dims[1] as usize) + (y as usize)) * (self.dims[2] as usize)
                + z as usize,
        )
    }

    fn set(&mut self, p: [i32; 3], value: bool) {
        if let Some(index) = self.index(p) {
            let word = index / 64;
            let bit = 1u64 << (index % 64);
            if value {
                self.bits[word] |= bit;
            } else {
                self.bits[word] &= !bit;
            }
        }
    }

    fn fill(&mut self, box_: &BBox, value: bool) {
        for x in box_.min_x..=box_.max_x {
            for y in box_.min_y..=box_.max_y {
                for z in box_.min_z..=box_.max_z {
                    self.set([x, y, z], value);
                }
            }
        }
    }

    fn contains_box(&self, box_: &BBox) -> bool {
        for x in box_.min_x..=box_.max_x {
            for y in box_.min_y..=box_.max_y {
                for z in box_.min_z..=box_.max_z {
                    let Some(index) = self.index([x, y, z]) else {
                        return false;
                    };
                    if self.bits[index / 64] & (1u64 << (index % 64)) == 0 {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// The game's `SequencedPriorityIterator`: the highest priority first, first in first out within one.
#[derive(Default)]
struct PriorityQueue {
    queues: BTreeMap<i32, VecDeque<usize>>,
    highest: Option<i32>,
}

impl PriorityQueue {
    fn add(&mut self, priority: i32, value: usize) {
        self.queues.entry(priority).or_default().push_back(value);
        if self.highest.is_none_or(|highest| priority >= highest) {
            self.highest = Some(priority);
        }
    }

    fn next(&mut self) -> Option<usize> {
        loop {
            let highest = self.highest?;
            if let Some(value) = self
                .queues
                .get_mut(&highest)
                .and_then(std::collections::VecDeque::pop_front)
            {
                return Some(value);
            }
            let next = self
                .queues
                .iter()
                .rev()
                .find(|(_, queue)| !queue.is_empty())
                .map(|(priority, _)| *priority)?;
            self.highest = Some(next);
        }
    }
}

/// What a caller has to supply that this crate cannot: the world surface a non-rigid piece is dropped onto.
pub type SurfaceHeight<'a> = &'a dyn Fn(i32, i32) -> i32;

impl Structures {
    /// The structure start a chunk holds, when the chunk is the one its grid cell picked and the biome at the
    /// structure's own position accepts it.
    #[must_use]
    #[allow(clippy::manual_midpoint)]
    pub fn start_for(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        biome_at: &dyn Fn(i32, i32, i32) -> String,
        valid_biome: &dyn Fn(&str) -> bool,
        surface: SurfaceHeight<'_>,
    ) -> Option<Start> {
        if !self.grid.is_structure_chunk(self.seed, chunk_x, chunk_z) {
            return None;
        }
        let mut random = LegacyRandom::new(0);
        random.set_large_feature_seed(self.seed, chunk_x, chunk_z);
        // The start height first, then the centre's rotation, then the centre's template: the order the game
        // draws them in `JigsawStructure.findGenerationPoint` and `JigsawPlacement.addPieces`.
        let span = self.config.max_height - self.config.min_height + 1;
        let height = self.config.min_height + random.next_int_bound(span);
        let rotation = Rotation::from_index(random.next_int_bound(4) as u32);
        let pos = [chunk_x * 16, height, chunk_z * 16];
        let aliases = alias_lookup(&self.config.aliases, self.seed, pos);
        let start_pool = aliases
            .get(&self.config.start_pool)
            .cloned()
            .unwrap_or_else(|| self.config.start_pool.clone());
        let pool = self.pools.get(&start_pool)?;
        let element_index = pool.random_element(&mut random)?;
        let element = pool.elements.get(element_index)?;
        if element.empty {
            return None;
        }
        let template = self.templates.get(&element.template)?;
        let mut pieces: Vec<Piece> = vec![Piece {
            template: element.template.clone(),
            processors: element.processors.clone(),
            projection: element.projection,
            pos,
            rotation,
            bbox: template.bounds_at(pos, rotation),
            ground_level_delta: 1,
            junctions: Vec::new(),
        }];
        let center_bbox = pieces[0].bbox;
        let center_x = (center_bbox.max_x + center_bbox.min_x) / 2;
        let center_z = (center_bbox.max_z + center_bbox.min_z) / 2;
        // `project_start_to_heightmap` is absent for the trial chambers, so the bottom is the sampled height.
        let bottom_y = height;
        let old_absolute_ground = pieces[0].bbox.min_y + pieces[0].ground_level_delta;
        pieces[0].move_y(bottom_y - old_absolute_ground);
        let center_bbox = pieces[0].bbox;
        let min_y = self.min_y + self.config.padding_bottom;
        let max_y = self.max_y - self.config.padding_top;
        if center_bbox.min_y < min_y || center_bbox.max_y > max_y {
            return None;
        }
        let center_y = bottom_y;
        if !valid_biome(&biome_at(center_x, center_y, center_z)) {
            return None;
        }
        // The region a piece may fill: the centre's box plus `max_distance_from_center` in every direction,
        // clipped to the world's own height and to the structure's dimension padding.
        let horizontal = self.config.max_distance_horizontal;
        let vertical = self.config.max_distance_vertical;
        let region = BBox {
            min_x: center_x - horizontal,
            min_y: (center_y - vertical).max(min_y),
            min_z: center_z - horizontal,
            max_x: center_x + horizontal,
            max_y: (center_y + vertical).min(max_y),
            max_z: center_z + horizontal,
        };
        let mut free = FreeShape::new(&region);
        free.fill(&region, true);
        free.fill(&center_bbox, false);
        let free = Rc::new(RefCell::new(free));
        let mut placer = Placer {
            structures: self,
            aliases: &aliases,
            max_depth: self.config.max_depth,
            pieces,
            queue: PriorityQueue::default(),
            queued: BTreeMap::new(),
            surface,
        };
        placer.try_placing_children(0, free.clone(), 0, &mut random);
        while let Some(index) = placer.queue.next() {
            let (free, depth) = placer.queued.remove(&index).unwrap_or((free.clone(), 0));
            placer.try_placing_children(index, free, depth, &mut random);
        }
        let pieces = placer.pieces;
        let mut bbox = pieces[0].bbox;
        for piece in &pieces[1..] {
            bbox.encapsulate(&piece.bbox);
        }
        Some(Start {
            chunk: [chunk_x, chunk_z],
            pieces,
            bbox,
        })
    }
}

struct Placer<'a> {
    structures: &'a Structures,
    aliases: &'a BTreeMap<String, String>,
    max_depth: i32,
    pieces: Vec<Piece>,
    queue: PriorityQueue,
    queued: BTreeMap<usize, (Rc<RefCell<FreeShape>>, i32)>,
    surface: SurfaceHeight<'a>,
}

impl Placer<'_> {
    #[allow(clippy::unused_self)]
    fn shuffled_jigsaws(
        &self,
        template: &Template,
        rotation: Rotation,
        offset: [i32; 3],
        random: &mut LegacyRandom,
    ) -> Vec<Jigsaw> {
        let mut jigsaws: Vec<Jigsaw> = template
            .jigsaw_list(rotation)
            .iter()
            .map(|jigsaw| {
                let mut copy = jigsaw.clone();
                copy.pos = [
                    copy.pos[0] + offset[0],
                    copy.pos[1] + offset[1],
                    copy.pos[2] + offset[2],
                ];
                copy
            })
            .collect();
        shuffle(&mut jigsaws, random);
        // `sortBySelectionPriority` is a stable sort on the selection priority, highest first.
        jigsaws.sort_by_key(|jigsaw| std::cmp::Reverse(jigsaw.selection_priority));
        jigsaws
    }

    #[allow(clippy::too_many_lines, clippy::needless_pass_by_value)]
    fn try_placing_children(
        &mut self,
        source_index: usize,
        context_free: Rc<RefCell<FreeShape>>,
        depth: i32,
        random: &mut LegacyRandom,
    ) {
        let source = self.pieces[source_index].clone();
        let Some(source_template) = self.structures.templates.get(&source.template) else {
            return;
        };
        let source_rigid = source.projection == Projection::Rigid;
        let source_box = source.bbox;
        let source_box_y = source_box.min_y;
        let source_ground_level_delta = source.ground_level_delta;
        let mut source_free: Option<Rc<RefCell<FreeShape>>> = None;
        let mut source_jigsaw_base_height: Option<i32> = None;
        let jigsaws = self.shuffled_jigsaws(source_template, source.rotation, source.pos, random);

        'source: for source_jigsaw in jigsaws {
            let source_direction = source_jigsaw.front;
            let source_jigsaw_pos = source_jigsaw.pos;
            let target_jigsaw_pos = [
                source_jigsaw_pos[0] + source_direction.step()[0],
                source_jigsaw_pos[1] + source_direction.step()[1],
                source_jigsaw_pos[2] + source_direction.step()[2],
            ];
            let source_jigsaw_local_y = source_jigsaw_pos[1] - source_box_y;
            let pool_name = self
                .aliases
                .get(&source_jigsaw.pool)
                .cloned()
                .unwrap_or_else(|| source_jigsaw.pool.clone());
            let Some(target_pool) = self.structures.pools.get(&pool_name) else {
                continue;
            };
            let attach_inside_source = source_box.contains(target_jigsaw_pos);
            let children_free = if attach_inside_source {
                source_free
                    .get_or_insert_with(|| {
                        let mut shape = FreeShape::new(&source_box);
                        shape.fill(&source_box, true);
                        Rc::new(RefCell::new(shape))
                    })
                    .clone()
            } else {
                context_free.clone()
            };
            // The pool's own elements first, then its fallback's, each shuffled in that order.
            let mut targets: Vec<(String, usize)> = Vec::new();
            if depth != self.max_depth {
                targets.extend(
                    target_pool
                        .shuffled(random)
                        .into_iter()
                        .map(|index| (pool_name.clone(), index)),
                );
            }
            if let Some(fallback) = self.structures.pools.get(&target_pool.fallback) {
                targets.extend(
                    fallback
                        .shuffled(random)
                        .into_iter()
                        .map(|index| (target_pool.fallback.clone(), index)),
                );
            }
            let placement_priority = source_jigsaw.placement_priority;
            for (target_pool_name, target_index) in targets {
                let Some(target_element) = self
                    .structures
                    .pools
                    .get(&target_pool_name)
                    .and_then(|pool| pool.elements.get(target_index))
                else {
                    continue;
                };
                if target_element.empty {
                    break;
                }
                let Some(target_template) = self.structures.templates.get(&target_element.template)
                else {
                    continue;
                };
                for target_rotation in shuffled_copy(&ROTATIONS, random) {
                    let target_jigsaws =
                        self.shuffled_jigsaws(target_template, target_rotation, [0, 0, 0], random);
                    let hack_box = target_template.bounds_at([0, 0, 0], target_rotation);
                    let _ = hack_box;
                    for target_jigsaw in &target_jigsaws {
                        if !source_jigsaw.can_attach(target_jigsaw) {
                            continue;
                        }
                        let target_jigsaw_local_pos = target_jigsaw.pos;
                        let raw_target_box_pos = [
                            target_jigsaw_pos[0] - target_jigsaw_local_pos[0],
                            target_jigsaw_pos[1] - target_jigsaw_local_pos[1],
                            target_jigsaw_pos[2] - target_jigsaw_local_pos[2],
                        ];
                        let raw_target_bbox =
                            target_template.bounds_at(raw_target_box_pos, target_rotation);
                        let raw_target_y = raw_target_bbox.min_y;
                        let target_rigid = target_element.projection == Projection::Rigid;
                        let target_jigsaw_local_y = target_jigsaw_local_pos[1];
                        let delta_y = source_jigsaw_local_y - target_jigsaw_local_y
                            + source_direction.step_y();
                        let target_box_y = if source_rigid && target_rigid {
                            source_box_y + delta_y
                        } else {
                            let base = *source_jigsaw_base_height.get_or_insert_with(|| {
                                (self.surface)(source_jigsaw_pos[0], source_jigsaw_pos[2])
                            });
                            base - target_jigsaw_local_y
                        };
                        let y_offset = target_box_y - raw_target_y;
                        let target_bbox = raw_target_bbox.moved([0, y_offset, 0]);
                        let target_box_position = [
                            raw_target_box_pos[0],
                            raw_target_box_pos[1] + y_offset,
                            raw_target_box_pos[2],
                        ];
                        // The placement is refused unless the target's box is entirely inside the free space, and
                        // placing it takes that box out of the space: `joinUnoptimized(free, box, ONLY_FIRST)` is
                        // `free \ box`, so a piece may never overlap one already placed.
                        if !children_free.borrow().contains_box(&target_bbox) {
                            continue;
                        }
                        children_free.borrow_mut().fill(&target_bbox, false);
                        let target_ground_level_delta = if target_rigid {
                            source_ground_level_delta - delta_y
                        } else {
                            1
                        };
                        let junction_y = if source_rigid {
                            source_box_y + source_jigsaw_local_y
                        } else if target_rigid {
                            target_box_y + target_jigsaw_local_y
                        } else {
                            let base = *source_jigsaw_base_height.get_or_insert_with(|| {
                                (self.surface)(source_jigsaw_pos[0], source_jigsaw_pos[2])
                            });
                            base + delta_y / 2
                        };
                        self.pieces[source_index].junctions.push(Junction {
                            source_x: target_jigsaw_pos[0],
                            source_ground_y: junction_y - source_jigsaw_local_y
                                + source_ground_level_delta,
                            source_z: target_jigsaw_pos[2],
                            delta_y,
                            dest_projection: target_element.projection,
                        });
                        let new_index = self.pieces.len();
                        if std::env::var("DS_STRUCT_TRACE").is_ok() {
                            eprintln!(
                                "place {new_index} {} parent {source_index} ({}) attach_inside {attach_inside_source} jigsaw {:?} rot {target_rotation:?} depth {depth} bbox {:?}",
                                target_element.template,
                                self.pieces[source_index].template,
                                source_jigsaw_pos,
                                target_bbox
                            );
                        }
                        self.pieces.push(Piece {
                            template: target_element.template.clone(),
                            processors: target_element.processors.clone(),
                            projection: target_element.projection,
                            pos: target_box_position,
                            rotation: target_rotation,
                            bbox: target_bbox,
                            ground_level_delta: target_ground_level_delta,
                            junctions: vec![Junction {
                                source_x: source_jigsaw_pos[0],
                                source_ground_y: junction_y - target_jigsaw_local_y
                                    + target_ground_level_delta,
                                source_z: source_jigsaw_pos[2],
                                delta_y: -delta_y,
                                dest_projection: source.projection,
                            }],
                        });
                        if depth < self.max_depth {
                            self.queue.add(placement_priority, new_index);
                            self.queued
                                .insert(new_index, (children_free.clone(), depth + 1));
                        }
                        continue 'source;
                    }
                }
            }
        }
    }
}
