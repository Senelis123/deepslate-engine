//! Mineshaft placement over a whole region, against the answer key's own blocks.
//!
//! The key world holds the game's mineshafts. Every piece of them was placed against the terrain the game had at the
//! decoration step, so the only way to compare a piece's placement honestly is to give it the same surroundings: a
//! world backed by the key's own chunks, with the mineshaft's own materials taken out (a piece reading back the wood
//! it wrote would decline to write it again), plus everything this run writes.
//!
//! Usage: mineshaft-region <seed> <region.mca> [index]
//!
//! `index` is the mineshaft structure's place inside the `underground_structures` step, which seeds the per-chunk
//! placement random: setFeatureSeed(decorationSeed, index, step).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use ds_noise::legacy::LegacyRandom;
use ds_worldgen_vanilla::block_state::BlockState;
use ds_worldgen_vanilla::feature_stage::World;
use ds_worldgen_vanilla::structure::mineshaft::{self, Mineshaft};

/// The blocks a mineshaft is made of. They are the game's own output, so a run cannot read them back as input.
fn is_mineshaft_material(name: &str) -> bool {
    matches!(
        name,
        "minecraft:oak_planks"
            | "minecraft:oak_log"
            | "minecraft:oak_fence"
            | "minecraft:dark_oak_planks"
            | "minecraft:dark_oak_log"
            | "minecraft:dark_oak_fence"
            | "minecraft:rail"
            | "minecraft:cobweb"
            | "minecraft:chest"
            | "minecraft:spawner"
            | "minecraft:iron_chain"
    )
}

/// The piece boxes of the given starts that reach a chunk.
fn piece_boxes(
    starts: &[Mineshaft],
    chunk: (i32, i32),
) -> Vec<ds_worldgen_vanilla::structure::BBox> {
    let mut boxes = Vec::new();
    for start in starts {
        for piece in &start.pieces {
            let bbox = piece.bbox;
            if (bbox.min_x >> 4..=bbox.max_x >> 4).contains(&chunk.0)
                && (bbox.min_z >> 4..=bbox.max_z >> 4).contains(&chunk.1)
            {
                boxes.push(bbox);
            }
        }
    }
    boxes
}

/// A world backed by the answer key's region, plus the blocks this run writes.
type Sections = Rc<Vec<ds_chunk::Section>>;

struct RegionWorld {
    regions: Vec<(i32, i32, Vec<ds_trace::RawChunk>)>,
    at: BTreeMap<(i32, i32), (usize, usize)>,
    cache: RefCell<BTreeMap<(i32, i32), Sections>>,
    written: BTreeMap<(i32, i32, i32), String>,
}

impl RegionWorld {
    /// A world over every region given. A mineshaft's start is recorded in the region that holds its own chunk, and
    /// its pieces run far enough to cross into the neighbours, so a measurement needs all of them at once.
    fn new(regions: Vec<(i32, i32, Vec<ds_trace::RawChunk>)>) -> Self {
        let mut at = BTreeMap::new();
        for (region, (origin_x, origin_z, chunks)) in regions.iter().enumerate() {
            for (position, chunk) in chunks.iter().enumerate() {
                // A region stores its chunks at `x + z * 32`, counted from that region's own corner.
                let x = origin_x + i32::try_from(chunk.index % 32).expect("a chunk x");
                let z = origin_z + i32::try_from(chunk.index / 32).expect("a chunk z");
                at.insert((x, z), (region, position));
            }
        }
        Self {
            regions,
            at,
            cache: RefCell::new(BTreeMap::new()),
            written: BTreeMap::new(),
        }
    }

    fn sections(&self, chunk: (i32, i32)) -> Option<Sections> {
        if let Some(hit) = self.cache.borrow().get(&chunk) {
            return Some(hit.clone());
        }
        let (region, position) = *self.at.get(&chunk)?;
        let (_, root) = ds_trace::decode_chunk(&self.regions[region].2[position]).ok()?;
        let sections = Rc::new(ds_chunk::decode_chunk(&root).ok()?);
        self.cache.borrow_mut().insert(chunk, sections.clone());
        Some(sections)
    }

    /// The chunks whose own NBT records a mineshaft start: the starts the game actually made, as opposed to every
    /// chunk whose frequency draw passed.
    fn key_start_chunks(&self) -> Vec<(i32, i32)> {
        let mut found = Vec::new();
        for chunk in self.at.keys() {
            let Some(sections) = self.sections(*chunk) else {
                continue;
            };
            drop(sections);
            let (region, position) = self.at[chunk];
            let Ok((_, root)) = ds_trace::decode_chunk(&self.regions[region].2[position]) else {
                continue;
            };
            let Some(ds_nbt::Tag::Compound(structures)) = root.get("structures") else {
                continue;
            };
            let Some(ds_nbt::Tag::Compound(starts)) = structures.get("starts") else {
                continue;
            };
            if starts.keys().any(|name| name.contains("mineshaft")) {
                found.push(*chunk);
            }
        }
        found.sort_unstable();
        found
    }

    fn key_name(&self, x: i32, y: i32, z: i32) -> Option<String> {
        let sections = self.sections((x >> 4, z >> 4))?;
        let section = sections
            .iter()
            .find(|section| i32::from(section.y) == y >> 4)?;
        Some(section.name_at(x & 15, y & 15, z & 15).to_owned())
    }
}

impl World for RegionWorld {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        if let Some(written) = self.written.get(&(x, y, z)) {
            return Some(BlockState::new(written));
        }
        let name = self.key_name(x, y, z)?;
        if name == "minecraft:air" || is_mineshaft_material(&name) {
            return None;
        }
        Some(BlockState::new(&name))
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: &BlockState) {
        self.written.insert((x, y, z), state.name().to_owned());
    }

    fn top(&self, x: i32, z: i32) -> Option<i32> {
        (i32::from(i8::MIN)..=319)
            .rev()
            .find(|y| self.state(x, *y, z).is_some())
    }
}

/// The placement random for one chunk and one structure: the decoration seed plus the structure's index inside its
/// step plus ten thousand times the step.
fn placement_random(seed: i64, chunk: (i32, i32), index: i64, step: i64) -> LegacyRandom {
    let mut decoration = ds_noise::xoroshiro::WorldgenRandom::new(seed);
    let first = decoration.next_long() | 1;
    let second = decoration.next_long() | 1;
    let decoration_seed =
        (i64::from(chunk.0) * 16 * first + i64::from(chunk.1) * 16 * second) ^ seed;
    let mut random = LegacyRandom::new(0);
    random.set_seed(decoration_seed + index + 10_000 * step);
    random
}

#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(seed) = arguments.next().and_then(|value| value.parse::<i64>().ok()) else {
        eprintln!("usage: mineshaft-region <seed> <region.mca> [index]");
        return;
    };
    let paths: Vec<String> = arguments.collect();
    if paths.is_empty() {
        eprintln!("usage: mineshaft-region <seed> <region.mca>...");
        return;
    }
    let index: i64 = std::env::var("DS_MINESHAFT_INDEX")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1);
    // Every region's own corner, from its name: `r.<x>.<z>.mca` covers chunks `x * 32` to `x * 32 + 31`.
    let mut regions = Vec::new();
    for path in &paths {
        let name = path.rsplit('/').next().unwrap_or(path);
        let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
        let (Some(region_x), Some(region_z)) = (
            parts.get(1).and_then(|value| value.parse::<i32>().ok()),
            parts.get(2).and_then(|value| value.parse::<i32>().ok()),
        ) else {
            eprintln!("cannot read a region corner from {name}");
            return;
        };
        let bytes = std::fs::read(path).expect("the region file");
        let chunks = ds_trace::read_region(&bytes).expect("a readable region");
        regions.push((region_x * 32, region_z * 32, chunks));
    }
    let mut world = RegionWorld::new(regions);
    let chunks: Vec<(i32, i32)> = world.at.keys().copied().collect();

    // Every start whose pieces could reach the region: a start's pieces run a long way from its own chunk.
    let (min_x, max_x) = chunks
        .iter()
        .fold((i32::MAX, i32::MIN), |(low, high), chunk| {
            (low.min(chunk.0), high.max(chunk.0))
        });
    let (min_z, max_z) = chunks
        .iter()
        .fold((i32::MAX, i32::MIN), |(low, high), chunk| {
            (low.min(chunk.1), high.max(chunk.1))
        });
    let from_key = std::env::var("DS_MINESHAFT_KEY_STARTS").is_ok();
    let mut starts: Vec<Mineshaft> = Vec::new();
    if from_key {
        // Only the starts the key's own chunks record: the biome test and the room's own rejection are the game's,
        // and a start it never made is not something this run should invent.
        for chunk in world.key_start_chunks() {
            if let Some(found) = mineshaft::start_for(seed, chunk) {
                starts.push(found);
            }
        }
    } else {
        for chunk_z in min_z - 4..=max_z + 4 {
            for chunk_x in min_x - 4..=max_x + 4 {
                if let Some(found) = mineshaft::start_for(seed, (chunk_x, chunk_z)) {
                    starts.push(found);
                }
            }
        }
    }
    // A chunk counts as built only where the key holds a mineshaft block inside one of our pieces' boxes: planks,
    // chains and rails belong to other structures too, and a trial chamber's chains are not a mineshaft.
    let mut built: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    for chunk in &chunks {
        let Some(sections) = world.sections(*chunk) else {
            continue;
        };
        let boxes = piece_boxes(&starts, *chunk);
        if boxes.is_empty() {
            continue;
        }
        let mut here = 0;
        for section in sections.iter() {
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        if !is_mineshaft_material(section.name_at(x, y, z)) {
                            continue;
                        }
                        let position = (
                            chunk.0 * 16 + x,
                            i32::from(section.y) * 16 + y,
                            chunk.1 * 16 + z,
                        );
                        if boxes
                            .iter()
                            .any(|bbox| bbox.contains([position.0, position.1, position.2]))
                        {
                            here += 1;
                        }
                    }
                }
            }
        }
        if here > 0 {
            built.insert(*chunk, here);
        }
    }
    if from_key {
        let before = starts.len();
        starts.retain(|start| {
            start.pieces.iter().any(|piece| {
                (piece.bbox.min_z >> 4..=piece.bbox.max_z >> 4).any(|chunk_z| {
                    (piece.bbox.min_x >> 4..=piece.bbox.max_x >> 4)
                        .any(|chunk_x| built.contains_key(&(chunk_x, chunk_z)))
                })
            })
        });
        println!(
            "kept {}/{} starts that the key actually built",
            starts.len(),
            before
        );
    }

    {
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for start in &starts {
            for piece in &start.pieces {
                *kinds.entry(format!("{:?}", piece.kind)).or_default() += 1;
            }
        }
        println!("pieces by kind: {kinds:?}");
    }

    // Which pieces reach which chunk, in the order the game places them.
    let mut reaching: BTreeMap<(i32, i32), Vec<(usize, usize)>> = BTreeMap::new();
    for (start_index, start) in starts.iter().enumerate() {
        for (piece_index, piece) in start.pieces.iter().enumerate() {
            for chunk_z in piece.bbox.min_z >> 4..=piece.bbox.max_z >> 4 {
                for chunk_x in piece.bbox.min_x >> 4..=piece.bbox.max_x >> 4 {
                    reaching
                        .entry((chunk_x, chunk_z))
                        .or_default()
                        .push((start_index, piece_index));
                }
            }
        }
    }
    println!(
        "{} starts over {} chunks, {} chunks reachable",
        starts.len(),
        chunks.len(),
        reaching.len()
    );

    for chunk in &chunks {
        let Some(placed) = reaching.get(chunk) else {
            continue;
        };
        let mut random = placement_random(seed, *chunk, index, 3);
        for (start_index, piece_index) in placed {
            let piece = &starts[*start_index].pieces[*piece_index];
            mineshaft::place_piece(piece, *chunk, &mut world, &mut random, -64, 320);
        }
    }

    // The tally: the game's mineshaft blocks, and what this run wrote over them.
    let mut game: BTreeMap<String, usize> = BTreeMap::new();
    let mut hit: BTreeMap<String, usize> = BTreeMap::new();
    let mut spurious = 0;
    let mut chunks_compared = 0;
    for chunk in &chunks {
        let Some(sections) = world.sections(*chunk) else {
            continue;
        };
        let boxes = piece_boxes(&starts, *chunk);
        let mut here = 0;
        for section in sections.iter() {
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let name = section.name_at(x, y, z);
                        if !is_mineshaft_material(name) {
                            continue;
                        }
                        let position = (
                            chunk.0 * 16 + x,
                            i32::from(section.y) * 16 + y,
                            chunk.1 * 16 + z,
                        );
                        if !boxes
                            .iter()
                            .any(|bbox| bbox.contains([position.0, position.1, position.2]))
                        {
                            continue;
                        }
                        here += 1;
                        *game.entry(name.to_owned()).or_default() += 1;
                        if world
                            .written
                            .get(&position)
                            .is_some_and(|ours| ours == name)
                        {
                            *hit.entry(name.to_owned()).or_default() += 1;
                        }
                    }
                }
            }
        }
        for ((x, y, z), ours) in &world.written {
            if (x >> 4, z >> 4) != *chunk || !built.contains_key(chunk) {
                continue;
            }
            if !is_mineshaft_material(ours) {
                continue;
            }
            let theirs = world.key_name(*x, *y, *z);
            if theirs.as_deref() != Some(ours.as_str()) {
                spurious += 1;
            }
        }
        if here > 0 {
            chunks_compared += 1;
            if std::env::var("DS_MINESHAFT_DEBUG").is_ok() {
                let mut ours = 0;
                let mut matched = 0;
                for section in sections.iter() {
                    for y in 0..16 {
                        for z in 0..16 {
                            for x in 0..16 {
                                let name = section.name_at(x, y, z);
                                if !is_mineshaft_material(name) {
                                    continue;
                                }
                                let position = (
                                    chunk.0 * 16 + x,
                                    i32::from(section.y) * 16 + y,
                                    chunk.1 * 16 + z,
                                );
                                if let Some(written) = world.written.get(&position) {
                                    ours += 1;
                                    if written == name {
                                        matched += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                println!("  chunk {chunk:?}: game {here}, we wrote {ours}, matched {matched}");
                if let Ok(only) = std::env::var("DS_MINESHAFT_DEBUG_CHUNK")
                    && only == format!("{},{}", chunk.0, chunk.1)
                {
                    let mut missed = Vec::new();
                    for section in sections.iter() {
                        for y in 0..16 {
                            for z in 0..16 {
                                for x in 0..16 {
                                    let name = section.name_at(x, y, z);
                                    if !is_mineshaft_material(name) {
                                        continue;
                                    }
                                    let position = (
                                        chunk.0 * 16 + x,
                                        i32::from(section.y) * 16 + y,
                                        chunk.1 * 16 + z,
                                    );
                                    if !world.written.contains_key(&position) {
                                        missed.push(format!(
                                            "({},{},{}) {}",
                                            position.0,
                                            position.1,
                                            position.2,
                                            name.trim_start_matches("minecraft:")
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    missed.sort();
                    println!("    missed here: {}", missed.join(" "));
                }
            }
        }
    }
    println!(
        "chunks holding mineshaft blocks: {chunks_compared}; wrote {} blocks",
        world.written.len()
    );
    let mut ours_by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for name in world.written.values() {
        if is_mineshaft_material(name) {
            *ours_by_name.entry(name.as_str()).or_default() += 1;
        }
    }
    for (name, total) in &game {
        let got = hit.get(name).copied().unwrap_or(0);
        let ours = ours_by_name.get(name.as_str()).copied().unwrap_or(0);
        println!("  {name}: {got} of {total} (we wrote {ours})");
    }
    println!("  written where the game has none or something else: {spurious}");
}
