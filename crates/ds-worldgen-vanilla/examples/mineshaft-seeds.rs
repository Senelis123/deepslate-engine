//! Which chunks the mineshaft placement puts a start in.
//!
//! The game's mineshaft set is `random_spread` with spacing 1 and separation 0, so every chunk is a candidate and the
//! frequency alone decides: a `WorldgenRandom` over a `LegacyRandomSource` seeded with `setLargeFeatureSeed` from the
//! world seed and the chunk, then one `nextDouble` against 0.004.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example mineshaft-seeds -- <seed> <radius>
//!
//! A hit here is a candidate, not a structure: the biome test and the piece builder come after, and the answer key
//! is what says whether a candidate became a start.

use ds_noise::legacy::LegacyRandom;

/// A world the pieces can write into: a map of the blocks written so far.
struct MapWorld<'a>(&'a mut std::collections::BTreeMap<(i32, i32, i32), String>);

impl ds_worldgen_vanilla::feature_stage::World for MapWorld<'_> {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<ds_worldgen_vanilla::block_state::BlockState> {
        self.0
            .get(&(x, y, z))
            .map(ds_worldgen_vanilla::block_state::BlockState::new)
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: &ds_worldgen_vanilla::block_state::BlockState) {
        self.0.insert((x, y, z), state.name().to_owned());
    }

    fn top(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }
}


/// The frequency the mineshaft structure set carries.
const FREQUENCY: f64 = 0.004;

#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(seed) = arguments.next().and_then(|value| value.parse::<i64>().ok()) else {
        eprintln!("usage: mineshaft-seeds <seed> <radius>");
        return;
    };
    let radius: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(16);
    // A chunk's room box, drawn the way the structure draws it: the same large-feature seed, one nextDouble thrown
    // away, then the three spans.
    if let Ok(chunk) = std::env::var("DS_MINESHAFT_CHUNK") {
        let parts: Vec<i32> = chunk
            .split(',')
            .filter_map(|part| part.trim().parse().ok())
            .collect();
        if let [chunk_x, chunk_z] = parts.as_slice() {
            let mut random = LegacyRandom::new(0);
            random.set_large_feature_seed(seed, *chunk_x, *chunk_z);
            let thrown = random.next_double();
            // The box is inclusive at both ends: the game writes its far corner as `west + 7 + rand(6)`.
            let far_x = 7 + random.next_int_bounded(6);
            let far_y = 4 + random.next_int_bounded(6);
            let far_z = 7 + random.next_int_bounded(6);
            println!(
                "chunk ({chunk_x},{chunk_z}): first double {thrown}, room box {} 50 {} to {} {} {} before the move",
                chunk_x * 16 + 2,
                chunk_z * 16 + 2,
                chunk_x * 16 + 2 + far_x,
                50 + far_y,
                chunk_z * 16 + 2 + far_z
            );
        }
    }
    // One mineshaft, piece by piece, in the order the game adds them.
    if let Ok(chunk) = std::env::var("DS_MINESHAFT_START") {
        let parts: Vec<i32> = chunk
            .split(',')
            .filter_map(|part| part.trim().parse().ok())
            .collect();
        if let [chunk_x, chunk_z] = parts.as_slice() {
            match ds_worldgen_vanilla::structure::mineshaft::start_for(seed, (*chunk_x, *chunk_z)) {
                Some(mineshaft) => {
                    println!(
                        "start ({chunk_x},{chunk_z}): {} pieces",
                        mineshaft.pieces.len()
                    );
                    for piece in &mineshaft.pieces {
                        println!(
                            "  {:?} {} {} {} {} {} {} depth {} rails {} spider {} sections {} two {} {}",
                            piece.kind,
                            piece.bbox.min_x,
                            piece.bbox.min_y,
                            piece.bbox.min_z,
                            piece.bbox.max_x,
                            piece.bbox.max_y,
                            piece.bbox.max_z,
                            piece.depth,
                            piece.has_rails,
                            piece.spider_corridor,
                            piece.sections,
                            piece.two_floored,
                            piece.orientation.name()
                        );
                    }
                }
                None => println!("start ({chunk_x},{chunk_z}): none"),
            }
        }
    }
    // Which chunks of a region hold any mineshaft wood at all.
    if let Ok(path) = std::env::var("DS_MINESHAFT_SCAN") {
        let bytes = std::fs::read(path).expect("the region file");
        let raw = ds_trace::read_region(&bytes).expect("a readable region");
        for chunk in &raw {
            let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
                continue;
            };
            let Ok(sections) = ds_chunk::decode_chunk(&root) else {
                continue;
            };
            let mut planks = 0;
            for section in &sections {
                for y in 0..16 {
                    for z in 0..16 {
                        for x in 0..16 {
                            if section.name_at(x, y, z) == "minecraft:oak_planks" {
                                planks += 1;
                            }
                        }
                    }
                }
            }
            if planks > 0 {
                let int = |tag: Option<&ds_nbt::Tag>| match tag {
                    Some(ds_nbt::Tag::Int(value)) => *value,
                    _ => 0,
                };
                println!(
                    "chunk ({},{}) holds {planks} oak_planks",
                    int(root.get("xPos")),
                    int(root.get("zPos"))
                );
            }
        }
    }
    // What the pieces write, against what the game's chunk holds where they wrote it.
    if let Ok(spec) = std::env::var("DS_MINESHAFT_COMPARE") {
        let parts: Vec<String> = spec.split(',').map(|part| part.trim().to_owned()).collect();
        if let [path, chunk_x, chunk_z] = parts.as_slice() {
            let chunk_x: i32 = chunk_x.parse().expect("a chunk x");
            let chunk_z: i32 = chunk_z.parse().expect("a chunk z");
            let bytes = std::fs::read(path).expect("the region file");
            let raw = ds_trace::read_region(&bytes).expect("a readable region");
            let mut sections = None;
            for chunk in &raw {
                let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
                    continue;
                };
                let int = |tag: Option<&ds_nbt::Tag>| match tag {
                    Some(ds_nbt::Tag::Int(value)) => *value,
                    _ => 0,
                };
                let x = int(root.get("xPos"));
                let z = int(root.get("zPos"));
                if x == chunk_x && z == chunk_z {
                    sections = Some(ds_chunk::decode_chunk(&root).expect("a chunk"));
                }
            }
            let sections = sections.expect("the chunk");
            // Every start whose pieces can reach this chunk: the chunk's own and its neighbours'.
            let mut mineshafts = Vec::new();
            for dz in -4..=4 {
                for dx in -4..=4 {
                    if let Some(found) = ds_worldgen_vanilla::structure::mineshaft::start_for(
                        seed,
                        (chunk_x + dx, chunk_z + dz),
                    ) {
                        mineshafts.push(found);
                    }
                }
            }
            println!("starts near ({chunk_x},{chunk_z}): {}", mineshafts.len());
            for mineshaft in &mineshafts {
                let bbox = mineshaft.bbox();
                println!(
                    "  start {:?}: {} pieces, box {} {} {} to {} {} {}",
                    mineshaft.chunk,
                    mineshaft.pieces.len(),
                    bbox.min_x,
                    bbox.min_y,
                    bbox.min_z,
                    bbox.max_x,
                    bbox.max_y,
                    bbox.max_z
                );
            }
            let mut world: std::collections::BTreeMap<(i32, i32, i32), String> =
                std::collections::BTreeMap::new();


                fn state(
                    &self,
                    x: i32,
                    y: i32,
                    z: i32,
                ) -> Option<ds_worldgen_vanilla::block_state::BlockState> {
                    self.0
                        .get(&(x, y, z))
                        .map(ds_worldgen_vanilla::block_state::BlockState::new)
                }
                fn set(
                    &mut self,
                    x: i32,
                    y: i32,
                    z: i32,
                    state: &ds_worldgen_vanilla::block_state::BlockState,
                ) {
                    self.0.insert((x, y, z), state.name().to_owned());
                }
                fn top(&self, _x: i32, _z: i32) -> Option<i32> {
                    None
                }
            }
            let mut random = LegacyRandom::new(0);
            random.set_large_feature_seed(seed, chunk_x, chunk_z);
            for mineshaft in &mineshafts {
                ds_worldgen_vanilla::structure::mineshaft::place_in_chunk(
                    mineshaft,
                    (chunk_x, chunk_z),
                    &mut MapWorld(&mut world),
                    &mut random,
                    -64,
                    320,
                );
            }
            let mut pairs: std::collections::BTreeMap<(String, String), usize> =
                std::collections::BTreeMap::new();
            for ((x, y, z), ours) in &world {
                let theirs = sections
                    .iter()
                    .find(|section| i32::from(section.y) == y >> 4)
                    .map_or_else(
                        || "?".to_owned(),
                        |section| section.name_at(x & 15, y & 15, z & 15).to_owned(),
                    );
                *pairs.entry((ours.clone(), theirs)).or_default() += 1;
            }
            println!(
                "wrote {} blocks in chunk ({chunk_x},{chunk_z})",
                world.len()
            );
            {
                let mut counts: std::collections::BTreeMap<String, usize> =
                    std::collections::BTreeMap::new();
                for section in &sections {
                    for y in 0..16 {
                        for z in 0..16 {
                            for x in 0..16 {
                                *counts
                                    .entry(section.name_at(x, y, z).to_owned())
                                    .or_default() += 1;
                            }
                        }
                    }
                }
                let mut list: Vec<_> = counts.clone().into_iter().collect();
                list.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
                for (name, count) in list.iter().take(12) {
                    println!("  game chunk holds {count} {name}");
                }
                for name in [
                    "minecraft:oak_planks",
                    "minecraft:oak_fence",
                    "minecraft:rail",
                    "minecraft:cave_air",
                    "minecraft:cobweb",
                    "minecraft:water",
                    "minecraft:lava",
                ] {
                    println!(
                        "  game chunk holds {} {name}",
                        counts.get(name).copied().unwrap_or(0)
                    );
                }
            }
            for (x, y, z) in [
                (180, 42, 245),
                (182, 43, 247),
                (180, 46, 245),
                (185, 44, 249),
            ] {
                let theirs = sections
                    .iter()
                    .find(|section| i32::from(section.y) == y >> 4)
                    .map_or_else(
                        || "?".to_owned(),
                        |section| section.name_at(x & 15, y & 15, z & 15).to_owned(),
                    );
                println!("  at ({x},{y},{z}) the game has {theirs}");
            }
            let mut list: Vec<_> = pairs.into_iter().collect();
            list.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            for ((ours, theirs), count) in list.iter().take(10) {
                println!("  {count} ours {ours} game {theirs}");
            }
        }
    }
    let mut passing = Vec::new();
    for chunk_x in -radius..=radius {
        for chunk_z in -radius..=radius {
            let mut random = LegacyRandom::new(0);
            random.set_large_feature_seed(seed, chunk_x, chunk_z);
            if random.next_double() < FREQUENCY {
                passing.push((chunk_x, chunk_z));
            }
        }
    }
    let side = u32::try_from(radius * 2 + 1).expect("a sane radius");
    println!(
        "{} of {} chunks pass the frequency in a {side} by {side} window: {passing:?}",
        passing.len(),
        side * side
    );
}
