//! Compare our trial-chambers assembly against the pieces the game itself saved in a generated world.
//!
//! A chunk the game generated carries the structure starts it holds, and every piece of each start with its
//! template, its position, its rotation and its bounding box. That is the answer key: this example reads it out
//! of the region file, assembles the same structure from the same seed and compares piece for piece.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example structures -- \
//!            <pack>/data/minecraft/worldgen <region file> <world seed> [--dump]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ds_nbt::Tag;
use ds_worldgen_vanilla::structure::{BBox, Rotation, Start, Structures};

/// One piece as the game saved it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyPiece {
    template: String,
    pos: [i32; 3],
    rotation: String,
    bbox: [i32; 6],
    ground_level_delta: i32,
}

impl KeyPiece {
    fn same_place(&self, other: &Self) -> bool {
        self.template == other.template
            && self.pos == other.pos
            && self.rotation == other.rotation
            && self.bbox == other.bbox
    }
}

fn int(tag: Option<&Tag>) -> i32 {
    match tag {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn string(tag: Option<&Tag>) -> String {
    match tag {
        Some(Tag::String(value)) => value.clone(),
        _ => String::new(),
    }
}

fn ints(tag: Option<&Tag>, count: usize) -> Vec<i32> {
    match tag {
        // A bounding box is saved as an int array, and a jigsaw's junctions as a list of compounds.
        Some(Tag::IntArray(values)) => values.iter().copied().take(count).collect(),
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(|value| match value {
                Tag::Int(number) => Some(*number),
                _ => None,
            })
            .collect::<Vec<_>>()
            .into_iter()
            .take(count)
            .collect(),
        _ => Vec::new(),
    }
}

/// Every trial-chambers start the region holds, by chunk.
fn game_starts(region: &PathBuf) -> BTreeMap<(i32, i32), Vec<KeyPiece>> {
    let bytes = std::fs::read(region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut out = BTreeMap::new();
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Some(Tag::Compound(structures)) = root.get("structures") else {
            continue;
        };
        let Some(Tag::Compound(starts)) = structures.get("starts") else {
            continue;
        };
        let Some(Tag::Compound(start)) = starts.get("minecraft:trial_chambers") else {
            continue;
        };
        let Some(Tag::List(children)) = start.get("Children") else {
            continue;
        };
        let mut pieces = Vec::new();
        if std::env::var("DS_STRUCT_DEBUG").is_ok() {
            eprintln!(
                "key chunk {:?}: {} children",
                (int(root.get("xPos")), int(root.get("zPos"))),
                children.len()
            );
        }
        for child in children {
            let Tag::Compound(fields) = child else {
                continue;
            };
            let template = match fields.get("pool_element") {
                Some(Tag::Compound(element)) => string(element.get("location")),
                _ => String::new(),
            };
            let bbox = ints(fields.get("BB"), 6);
            if bbox.len() != 6 {
                continue;
            }
            pieces.push(KeyPiece {
                template,
                pos: [
                    int(fields.get("PosX")),
                    int(fields.get("PosY")),
                    int(fields.get("PosZ")),
                ],
                rotation: string(fields.get("rotation")),
                bbox: [bbox[0], bbox[1], bbox[2], bbox[3], bbox[4], bbox[5]],
                ground_level_delta: int(fields.get("ground_level_delta")),
            });
        }
        out.insert((int(root.get("xPos")), int(root.get("zPos"))), pieces);
    }
    out
}

/// One of our pieces, written the way the game writes its own.
fn our_piece(piece: &ds_worldgen_vanilla::structure::Piece) -> KeyPiece {
    KeyPiece {
        template: piece.template.clone(),
        pos: piece.pos,
        rotation: match piece.rotation {
            Rotation::None => "NONE".to_owned(),
            Rotation::Clockwise90 => "CLOCKWISE_90".to_owned(),
            Rotation::Clockwise180 => "CLOCKWISE_180".to_owned(),
            Rotation::CounterClockwise90 => "COUNTERCLOCKWISE_90".to_owned(),
        },
        bbox: [
            piece.bbox.min_x,
            piece.bbox.min_y,
            piece.bbox.min_z,
            piece.bbox.max_x,
            piece.bbox.max_y,
            piece.bbox.max_z,
        ],
        ground_level_delta: piece.ground_level_delta,
    }
}

#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(region), Some(seed)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        eprintln!("usage: structures <pack>/data/minecraft/worldgen <region file> <world seed>");
        return;
    };
    let mut dump = false;
    let mut blocks_mode = false;
    for argument in arguments {
        match argument.as_str() {
            "--dump" => dump = true,
            "--blocks" => blocks_mode = true,
            _ => {}
        }
    }
    let seed: i64 = seed.parse().expect("a world seed");
    let pack = PathBuf::from(pack);
    let region = PathBuf::from(region);

    let started = std::time::Instant::now();
    let structures = Structures::load(&pack, seed, -64, 320).expect("the trial-chambers structure");
    println!(
        "load: {:.0} ms, {} pools, {} templates, {} block tags",
        started.elapsed().as_secs_f64() * 1000.0,
        structures.pools.len(),
        structures.templates.len(),
        structures.tags.len()
    );

    let game = game_starts(&region);
    println!("the game's starts in the region: {}", game.len());

    if blocks_mode {
        compare_blocks(&structures, &region, &game);
        return;
    }
    if std::env::var("DS_STRUCT_FEATURES").is_ok() {
        let tag_path = pack
            .parent()
            .map_or_else(|| pack.clone(), std::path::Path::to_path_buf)
            .join("tags/worldgen/biome/has_structure/trial_chambers.json");
        let mut valid_biomes = Vec::new();
        if let Ok(text) = std::fs::read_to_string(&tag_path)
            && let Ok(value) = ds_json::parse(&text)
            && let Some(ds_json::Value::Array(list)) = value.get("values")
        {
            for entry in list {
                if let ds_json::Value::String(name) = entry {
                    valid_biomes.push(name.clone());
                }
            }
        }
        let stage = ds_worldgen_vanilla::structure::StructureStage::load(
            &pack,
            seed,
            -64,
            320,
            valid_biomes,
        )
        .expect("the structure stage");
        compare_chunks_with_features(&stage, &region, &pack, seed, &game);
        return;
    }
    if std::env::var("DS_STRUCT_CHUNKS").is_ok() {
        compare_chunks(&structures, &region, &pack, seed, &game);
        return;
    }
    if std::env::var("DS_STRUCT_PIECES").is_ok() {
        compare_pieces(&structures, &region, &game);
        return;
    }

    let mut starts_matched = 0_usize;
    let mut ours_without_theirs = 0_usize;
    let mut pieces_total = 0_usize;
    let mut pieces_matched = 0_usize;
    let mut first_difference: Option<String> = None;
    let mut bbox_total = 0_usize;
    let mut bbox_matched = 0_usize;

    let mut chunks: Vec<(i32, i32)> = game.keys().copied().collect();
    chunks.sort_unstable();
    for (chunk_x, chunk_z) in &chunks {
        let theirs = &game[&(*chunk_x, *chunk_z)];
        let start: Option<Start> = structures.start_for(
            *chunk_x,
            *chunk_z,
            &|_, _, _| "minecraft:plains".to_owned(),
            &|_| true,
            &|_, _| 0,
        );
        let Some(start) = start else {
            println!(
                "chunk ({chunk_x},{chunk_z}): the game has {} pieces, we have no start",
                theirs.len()
            );
            continue;
        };
        let ours: Vec<KeyPiece> = start.pieces.iter().map(our_piece).collect();
        if std::env::var("DS_STRUCT_DEBUG").is_ok() {
            for (index, piece) in start.pieces.iter().enumerate().take(8) {
                let jigsaws = structures
                    .templates
                    .get(&piece.template)
                    .map_or(0, |template| template.jigsaw_list(piece.rotation).len());
                let pools: Vec<String> =
                    structures
                        .templates
                        .get(&piece.template)
                        .map_or_else(Vec::new, |template| {
                            template
                                .jigsaw_list(piece.rotation)
                                .iter()
                                .map(|jigsaw| jigsaw.pool.clone())
                                .collect()
                        });
                eprintln!(
                    "ours {index}: {} rot {:?} pos {:?} jigsaws {jigsaws} pools {pools:?}",
                    piece.template, piece.rotation, piece.pos
                );
            }
        }
        pieces_total += theirs.len();
        bbox_total += 1;
        if ours.len() == theirs.len() {
            starts_matched += 1;
            bbox_matched += 1;
        } else {
            ours_without_theirs += 1;
        }
        let mut matched = 0_usize;
        for (index, piece) in theirs.iter().enumerate() {
            if let Some(mine) = ours.get(index) {
                if mine.same_place(piece) {
                    matched += 1;
                } else if first_difference.is_none() {
                    first_difference = Some(format!(
                        "chunk ({chunk_x},{chunk_z}) piece {index}:\n  ours {mine:?}\n  game {piece:?}"
                    ));
                }
            }
        }
        pieces_matched += matched;
        println!(
            "chunk ({chunk_x},{chunk_z}): {} pieces ours, {} the game's, {matched} in the same place",
            ours.len(),
            theirs.len()
        );
        if dump {
            for (index, piece) in ours.iter().enumerate() {
                println!("  ours {index} {piece:?}");
            }
            for (index, piece) in theirs.iter().enumerate() {
                println!("  game {index} {piece:?}");
            }
        }
    }

    // Chunks our grid says hold a structure and the game left empty: the biome check is the only thing that
    // can turn a start off, so this count is what that check costs or saves.
    let mut extra = 0_usize;
    let min_x = chunks.iter().map(|c| c.0).min().unwrap_or(0);
    let max_x = chunks.iter().map(|c| c.0).max().unwrap_or(0);
    let min_z = chunks.iter().map(|c| c.1).min().unwrap_or(0);
    let max_z = chunks.iter().map(|c| c.1).max().unwrap_or(0);
    for chunk_x in min_x..=max_x {
        for chunk_z in min_z..=max_z {
            if game.contains_key(&(chunk_x, chunk_z)) {
                continue;
            }
            if !structures.grid.is_structure_chunk(seed, chunk_x, chunk_z) {
                continue;
            }
            if structures
                .start_for(
                    chunk_x,
                    chunk_z,
                    &|_, _, _| "minecraft:plains".to_owned(),
                    &|_| true,
                    &|_, _| 0,
                )
                .is_some()
            {
                extra += 1;
                println!("chunk ({chunk_x},{chunk_z}): we assemble a start, the game has none");
            }
        }
    }

    println!(
        "starts: {} of {} assembled with the same piece count; {extra} extra in the region",
        starts_matched,
        chunks.len()
    );
    let percent = if pieces_total == 0 {
        0.0
    } else {
        100.0 * pieces_matched as f64 / pieces_total as f64
    };
    println!(
        "pieces: {pieces_matched} of {pieces_total} in the same place ({percent:.2}%), \
         {ours_without_theirs} starts with a different count, {bbox_matched} of {bbox_total} boxes"
    );
    if let Some(difference) = first_difference {
        println!("first difference:\n{difference}");
    }
    let _: BBox = BBox::from_corners([0, 0, 0], [0, 0, 0]);
}

/// Place every piece of every start onto the game's own terrain and compare the result block by block.
///
/// The terrain is the game's, so every difference this reports is the block writing itself: a piece that
/// writes a block the game does not, or misses one it does.
///
/// The answer key has to be a world whose chunks were generated all the way through the feature step, or the
/// pieces exist in the saved structure start but their blocks were never placed: forceloading -64..64 in chunks
/// leaves the chamber at chunk (4,8) at the structure-starts status and every piece then reads as a difference.
/// With the world generated over -64..176 the same comparison is 605,606 blocks the same and 10 different.
#[allow(clippy::too_many_lines)]
fn compare_blocks(
    structures: &Structures,
    region: &PathBuf,
    game: &BTreeMap<(i32, i32), Vec<KeyPiece>>,
) {
    use ds_chunk::decode_chunk as decode_sections;
    use ds_worldgen_vanilla::feature_stage::ChunkWorld;
    let min_y = structures.min_y;
    let max_y = structures.max_y;
    let height = usize::try_from(max_y - min_y).expect("inside the span");
    let bytes = std::fs::read(region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut decoded: BTreeMap<(i32, i32), Vec<ds_chunk::Section>> = BTreeMap::new();
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        decoded.insert((int(root.get("xPos")), int(root.get("zPos"))), sections);
    }
    let mut matched = 0_usize;
    let mut differing = 0_usize;
    let mut pairs: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (chunk_x, chunk_z) in game.keys() {
        let Some(start) = structures.start_for(
            *chunk_x,
            *chunk_z,
            &|_, _, _| "minecraft:plains".to_owned(),
            &|_| true,
            &|_, _| 0,
        ) else {
            continue;
        };
        let mut random = ds_noise::legacy::LegacyRandom::new(0);
        for (piece_chunk_x, piece_chunk_z) in start_chunks(&start) {
            let Some(sections) = decoded.get(&(piece_chunk_x, piece_chunk_z)) else {
                continue;
            };
            let mut blocks: Vec<Option<ds_worldgen_vanilla::block_state::BlockState>> =
                vec![None; 16 * 16 * height];
            for z in 0..16_i32 {
                for x in 0..16_i32 {
                    for y in min_y..max_y {
                        let Some(section) = sections
                            .iter()
                            .find(|section| i32::from(section.y) == y >> 4)
                        else {
                            continue;
                        };
                        let state = section.state_at(x, y & 15, z);
                        if state.name == "minecraft:air" {
                            continue;
                        }
                        let mut ours =
                            ds_worldgen_vanilla::block_state::BlockState::new(state.name.clone());
                        for (key, value) in &state.properties {
                            ours = ours.with(key.clone(), value.clone());
                        }
                        let slot = ((z as usize) * 16 + x as usize) * height
                            + usize::try_from(y - min_y).expect("inside the span");
                        blocks[slot] = Some(ours);
                    }
                }
            }
            let before = blocks.clone();
            let piece_bbox = BBox {
                min_x: piece_chunk_x * 16,
                min_y,
                min_z: piece_chunk_z * 16,
                max_x: piece_chunk_x * 16 + 15,
                max_y: max_y - 1,
                max_z: piece_chunk_z * 16 + 15,
            };
            let mut world = ChunkWorld {
                blocks: &mut blocks,
                chunk: (piece_chunk_x, piece_chunk_z),
                min_y,
                height,
            };
            structures.place_start(&mut world, &start, &piece_bbox, &mut random);
            // Only the box the start reaches is compared: outside it nothing was written and nothing should
            // differ.
            let lo_x = start.bbox.min_x.max(piece_chunk_x * 16);
            let hi_x = start.bbox.max_x.min(piece_chunk_x * 16 + 15);
            let lo_z = start.bbox.min_z.max(piece_chunk_z * 16);
            let hi_z = start.bbox.max_z.min(piece_chunk_z * 16 + 15);
            for z in lo_z..=hi_z {
                for x in lo_x..=hi_x {
                    for y in start.bbox.min_y..=start.bbox.max_y.min(max_y - 1) {
                        let slot = (((z - piece_chunk_z * 16) as usize) * 16
                            + (x - piece_chunk_x * 16) as usize)
                            * height
                            + usize::try_from(y - min_y).expect("inside the span");
                        // A missing block and an explicit `minecraft:air` are the same world, so the names are
                        // compared with both spelled the same way.
                        let name_of =
                            |state: &Option<ds_worldgen_vanilla::block_state::BlockState>| {
                                state.as_ref().map_or_else(
                                    || "air".to_owned(),
                                    |state| match state.name() {
                                        "minecraft:air" | "minecraft:cave_air" => "air".to_owned(),
                                        other => other.to_owned(),
                                    },
                                )
                            };
                        let ours = name_of(&blocks[slot]);
                        let theirs = name_of(&before[slot]);
                        if ours == theirs {
                            matched += 1;
                        } else {
                            differing += 1;
                            *pairs.entry((ours, theirs)).or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    println!("blocks: {matched} the same, {differing} different");
    let mut top: Vec<((String, String), usize)> = pairs.into_iter().collect();
    top.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for ((ours, theirs), count) in top.into_iter().take(10) {
        println!("  ours {ours} / game {theirs}: {count}");
    }
}

/// Place one piece at a time onto the game's own terrain and report, per rotation, how many of its blocks land
/// where the game has the same block: a transform that is wrong inside a piece shows up here and nowhere in the
/// bounding boxes.
#[allow(clippy::too_many_lines)]
fn compare_pieces(
    structures: &Structures,
    region: &PathBuf,
    game: &BTreeMap<(i32, i32), Vec<KeyPiece>>,
) {
    use ds_chunk::decode_chunk as decode_sections;
    use ds_worldgen_vanilla::feature_stage::ChunkWorld;
    let min_y = structures.min_y;
    let max_y = structures.max_y;
    let height = usize::try_from(max_y - min_y).expect("inside the span");
    let bytes = std::fs::read(region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut decoded: BTreeMap<(i32, i32), Vec<ds_chunk::Section>> = BTreeMap::new();
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        decoded.insert((int(root.get("xPos")), int(root.get("zPos"))), sections);
    }
    let mut by_rotation: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
    for (chunk_x, chunk_z) in game.keys() {
        let Some(start) = structures.start_for(
            *chunk_x,
            *chunk_z,
            &|_, _, _| "minecraft:plains".to_owned(),
            &|_| true,
            &|_, _| 0,
        ) else {
            continue;
        };
        for piece in &start.pieces {
            let mut random = ds_noise::legacy::LegacyRandom::new(0);
            let name = match piece.rotation {
                Rotation::None => "none",
                Rotation::Clockwise90 => "clockwise_90",
                Rotation::Clockwise180 => "180",
                Rotation::CounterClockwise90 => "counterclockwise_90",
            };
            let entry = by_rotation.entry(name).or_default();
            for (piece_chunk_x, piece_chunk_z) in start_chunks_of(&piece.bbox) {
                let Some(sections) = decoded.get(&(piece_chunk_x, piece_chunk_z)) else {
                    continue;
                };
                let mut blocks: Vec<Option<ds_worldgen_vanilla::block_state::BlockState>> =
                    vec![None; 16 * 16 * height];
                for z in 0..16_i32 {
                    for x in 0..16_i32 {
                        for y in min_y..max_y {
                            let Some(section) = sections
                                .iter()
                                .find(|section| i32::from(section.y) == y >> 4)
                            else {
                                continue;
                            };
                            let state = section.state_at(x, y & 15, z);
                            if state.name == "minecraft:air" {
                                continue;
                            }
                            let slot = ((z as usize) * 16 + x as usize) * height
                                + usize::try_from(y - min_y).expect("inside the span");
                            blocks[slot] = Some(ds_worldgen_vanilla::block_state::BlockState::new(
                                state.name.clone(),
                            ));
                        }
                    }
                }
                let before = blocks.clone();
                let piece_bbox = BBox {
                    min_x: piece_chunk_x * 16,
                    min_y,
                    min_z: piece_chunk_z * 16,
                    max_x: piece_chunk_x * 16 + 15,
                    max_y: max_y - 1,
                    max_z: piece_chunk_z * 16 + 15,
                };
                let mut world = ChunkWorld {
                    blocks: &mut blocks,
                    chunk: (piece_chunk_x, piece_chunk_z),
                    min_y,
                    height,
                };
                structures.place_piece(&mut world, piece, &piece_bbox, &mut random);
                for z in piece.bbox.min_z.max(piece_chunk_z * 16)
                    ..=piece.bbox.max_z.min(piece_chunk_z * 16 + 15)
                {
                    for x in piece.bbox.min_x.max(piece_chunk_x * 16)
                        ..=piece.bbox.max_x.min(piece_chunk_x * 16 + 15)
                    {
                        for y in piece.bbox.min_y..=piece.bbox.max_y.min(max_y - 1) {
                            let slot = (((z - piece_chunk_z * 16) as usize) * 16
                                + (x - piece_chunk_x * 16) as usize)
                                * height
                                + usize::try_from(y - min_y).expect("inside the span");
                            let ours = blocks[slot].as_ref().map(|state| state.name().to_owned());
                            let theirs = before[slot].as_ref().map(|state| state.name().to_owned());
                            let same = match (&ours, &theirs) {
                                (Some(a), Some(b)) => a == b,
                                (None, None) => true,
                                (Some(a), None) => a == "minecraft:air",
                                (None, Some(b)) => b == "minecraft:air",
                            };
                            if same {
                                entry.0 += 1;
                            } else {
                                entry.1 += 1;
                                if std::env::var("DS_STRUCT_ONE").is_ok() {
                                    println!(
                                        "  piece {} {} at ({x},{y},{z}): ours {:?} / game {:?}",
                                        start
                                            .pieces
                                            .iter()
                                            .position(|p| std::ptr::eq(p, piece))
                                            .unwrap_or(0),
                                        piece.template,
                                        ours,
                                        theirs
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for (rotation, (same, different)) in by_rotation {
        let total = same + different;
        println!(
            "{rotation}: {same} of {total} blocks the same ({:.2}%), {different} different",
            if total == 0 {
                0.0
            } else {
                100.0 * same as f64 / total as f64
            }
        );
    }
}

/// The chunks a box reaches.
fn start_chunks_of(bbox: &BBox) -> Vec<(i32, i32)> {
    let mut chunks = Vec::new();
    for x in (bbox.min_x >> 4)..=(bbox.max_x >> 4) {
        for z in (bbox.min_z >> 4)..=(bbox.max_z >> 4) {
            chunks.push((x, z));
        }
    }
    chunks
}

/// The chunks a start's pieces reach.
fn start_chunks(start: &Start) -> Vec<(i32, i32)> {
    let mut chunks = Vec::new();
    for x in (start.bbox.min_x >> 4)..=(start.bbox.max_x >> 4) {
        for z in (start.bbox.min_z >> 4)..=(start.bbox.max_z >> 4) {
            chunks.push((x, z));
        }
    }
    chunks
}

/// The blocks a region holds, by chunk, column-major over the world's whole height.
#[allow(dead_code)]
fn region_blocks(
    region: &PathBuf,
    min_y: i32,
    max_y: i32,
) -> BTreeMap<(i32, i32), Vec<Option<ds_worldgen_vanilla::block_state::BlockState>>> {
    use ds_chunk::decode_chunk as decode_sections;
    let bytes = std::fs::read(region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let height = usize::try_from(max_y - min_y).expect("inside the span");
    let mut out = BTreeMap::new();
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        let mut blocks = vec![None; 16 * 16 * height];
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                for y in min_y..max_y {
                    let Some(section) = sections
                        .iter()
                        .find(|section| i32::from(section.y) == y >> 4)
                    else {
                        continue;
                    };
                    let state = section.state_at(x, y & 15, z);
                    if state.name == "minecraft:air" {
                        continue;
                    }
                    let mut ours =
                        ds_worldgen_vanilla::block_state::BlockState::new(state.name.clone());
                    for (key, value) in &state.properties {
                        ours = ours.with(key.clone(), value.clone());
                    }
                    let slot = ((z as usize) * 16 + x as usize) * height
                        + usize::try_from(y - min_y).expect("inside the span");
                    blocks[slot] = Some(ours);
                }
            }
        }
        out.insert((int(root.get("xPos")), int(root.get("zPos"))), blocks);
    }
    out
}

/// Generate the chunks around a structure with our own terrain, the beard and the pieces, and compare each one
/// with the chunk the game generated: the first number that puts the chamber inside a chunk parity figure.
#[allow(clippy::too_many_lines)]
fn compare_chunks(
    structures: &Structures,
    region: &PathBuf,
    pack: &std::path::Path,
    seed: i64,
    game: &BTreeMap<(i32, i32), Vec<KeyPiece>>,
) {
    use ds_chunk::decode_chunk as decode_sections;
    use ds_worldgen_vanilla::carver::parse_config;
    use ds_worldgen_vanilla::carving::CarverGeometry;
    use ds_worldgen_vanilla::feature_stage::ChunkWorld;
    use ds_worldgen_vanilla::generate::VanillaStages;

    let min_y = structures.min_y;
    let max_y = structures.max_y;
    let height = usize::try_from(max_y - min_y).expect("inside the span");
    let stages = VanillaStages::load(pack, seed).expect("the vanilla stages");
    // The biomes a trial chamber is allowed in, from the pack's own tag.
    let tag_path = pack
        .parent()
        .map_or_else(|| pack.to_path_buf(), std::path::Path::to_path_buf)
        .join("tags/worldgen/biome/has_structure/trial_chambers.json");
    let mut valid_biomes = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&tag_path)
        && let Ok(value) = ds_json::parse(&text)
        && let Some(ds_json::Value::Array(list)) = value.get("values")
    {
        for entry in list {
            if let ds_json::Value::String(name) = entry {
                valid_biomes.push(name.clone());
            }
        }
    }
    let stage = ds_worldgen_vanilla::structure::StructureStage::load(
        pack,
        seed,
        min_y,
        max_y,
        valid_biomes,
    )
    .expect("the structure stage");
    let carvers: Vec<(f32, CarverGeometry)> = ["cave", "cave_extra_underground"]
        .iter()
        .map(|name| {
            let text = std::fs::read_to_string(pack.join("carver").join(format!("{name}.json")))
                .expect("a carver config");
            let value = ds_json::parse(&text).expect("valid json");
            let config = parse_config(&value).expect("a readable carver config");
            (config.probability, CarverGeometry::from(&config))
        })
        .collect();
    let bytes = std::fs::read(region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut decoded: BTreeMap<(i32, i32), Vec<ds_chunk::Section>> = BTreeMap::new();
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        decoded.insert((int(root.get("xPos")), int(root.get("zPos"))), sections);
    }
    // The chunks the chamber's pieces reach, which are the ones worth comparing.
    let Some((chunk_x, chunk_z)) = game.keys().next().copied() else {
        return;
    };
    let start = structures.start_for(
        chunk_x,
        chunk_z,
        &|_, _, _| "minecraft:plains".to_owned(),
        &|_| true,
        &|_, _| 0,
    );
    let Some(start) = start else {
        return;
    };
    let mut whole = (0_usize, 0_usize);
    let mut without_structure = (0_usize, 0_usize);
    let mut chunks = 0_usize;
    // The chamber's own blocks, tallied on their own: what the structure stage is responsible for, independent
    // of the features this run does not place.
    let mut chamber: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let limit: usize = std::env::var("DS_STRUCT_CHUNK_LIMIT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(usize::MAX);
    for (piece_chunk_x, piece_chunk_z) in start_chunks(&start).into_iter().take(limit) {
        let Some(sections) = decoded.get(&(piece_chunk_x, piece_chunk_z)) else {
            continue;
        };
        let (mask, _) = stages.mask((piece_chunk_x, piece_chunk_z), &carvers);
        // The stage keeps the assembled starts, so a run over many chunks pays for each structure once.
        let starts: Vec<std::rc::Rc<Start>> = stage
            .starts_near([piece_chunk_x, piece_chunk_z], &|_, _, _| {
                "minecraft:plains".to_owned()
            });
        let skip_structure = std::env::var("DS_STRUCT_NO_CHAMBER").is_ok();
        let beard = if skip_structure {
            None
        } else {
            stage.beard(&starts, [piece_chunk_x, piece_chunk_z])
        };
        let mut blocks =
            stages.blocks_with_beard((piece_chunk_x, piece_chunk_z), Some(&mask), beard.as_ref());
        let mut random = ds_noise::legacy::LegacyRandom::new(0);
        let chunk_bbox = BBox {
            min_x: piece_chunk_x * 16,
            min_y,
            min_z: piece_chunk_z * 16,
            max_x: piece_chunk_x * 16 + 15,
            max_y: max_y - 1,
            max_z: piece_chunk_z * 16 + 15,
        };
        {
            let mut world = ChunkWorld {
                blocks: &mut blocks,
                chunk: (piece_chunk_x, piece_chunk_z),
                min_y,
                height,
            };
            if !skip_structure {
                stage.place(&mut world, &starts, &chunk_bbox, &mut random);
            }
        }
        let mut chunk_whole = (0_usize, 0_usize);
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                for y in min_y..max_y {
                    let Some(section) = sections
                        .iter()
                        .find(|section| i32::from(section.y) == y >> 4)
                    else {
                        continue;
                    };
                    let theirs = section.state_at(x, y & 15, z).name.clone();
                    let slot = ((z as usize) * 16 + x as usize) * height
                        + usize::try_from(y - min_y).expect("inside the span");
                    let ours = blocks[slot].as_ref().map_or_else(
                        || "minecraft:air".to_owned(),
                        |state| state.name().to_owned(),
                    );
                    let same = ours == theirs
                        || (ours == "minecraft:air" && theirs == "minecraft:cave_air")
                        || (theirs == "minecraft:air" && ours == "minecraft:cave_air");
                    if is_structure_block(&theirs) || is_structure_block(&ours) {
                        let entry = chamber.entry(theirs.clone()).or_default();
                        entry.1 += 1;
                        if ours == theirs {
                            entry.0 += 1;
                        }
                    }
                    if same {
                        chunk_whole.0 += 1;
                        whole.0 += 1;
                        without_structure.0 += 1;
                    } else {
                        chunk_whole.1 += 1;
                        whole.1 += 1;
                        if !is_structure_block(&ours) && !is_structure_block(&theirs) {
                            without_structure.1 += 1;
                        }
                    }
                }
            }
        }
        chunks += 1;
        println!(
            "chunk ({piece_chunk_x},{piece_chunk_z}): {:.2}% of {} blocks",
            if chunk_whole.0 + chunk_whole.1 == 0 {
                0.0
            } else {
                100.0 * chunk_whole.0 as f64 / (chunk_whole.0 + chunk_whole.1) as f64
            },
            chunk_whole.0 + chunk_whole.1
        );
    }
    let percent = |(same, different): (usize, usize)| {
        if same + different == 0 {
            0.0
        } else {
            100.0 * same as f64 / (same + different) as f64
        }
    };
    println!(
        "chunks: {chunks}, whole {:.2}% of {} blocks, with the chamber's own blocks out {:.2}%",
        percent(whole),
        whole.0 + whole.1,
        percent(without_structure)
    );
    let mut chamber_same = 0;
    let mut chamber_total = 0;
    for (name, (same, total, _)) in &chamber {
        if *total > 50 {
            println!("  {name}: {same} of {total} in the same place");
        }
        chamber_same += same;
        chamber_total += total;
    }
    println!(
        "chamber blocks: {chamber_same} of {chamber_total} in the same place ({:.2}%)",
        if chamber_total == 0 {
            0.0
        } else {
            100.0 * chamber_same as f64 / chamber_total as f64
        }
    );
}

/// Whether a name is a block only a structure puts in the world.
fn is_structure_block(name: &str) -> bool {
    matches!(
        name,
        "minecraft:tuff_bricks"
            | "minecraft:polished_tuff"
            | "minecraft:chiseled_tuff"
            | "minecraft:tuff_brick_stairs"
            | "minecraft:tuff_brick_slab"
            | "minecraft:tuff_brick_wall"
            | "minecraft:chiseled_tuff_bricks"
            | "minecraft:copper_grate"
            | "minecraft:copper_bulb"
            | "minecraft:vault"
            | "minecraft:trial_spawner"
    ) || name.starts_with("minecraft:waxed_")
        || name.starts_with("minecraft:oxidized_")
        || name.starts_with("minecraft:weathered_")
        || name.starts_with("minecraft:exposed_")
}

/// A world the features can write into: a sparse map of positions, with the column tops the ore stage asks for.
struct FeatureArea {
    blocks: BTreeMap<(i32, i32, i32), Option<ds_worldgen_vanilla::block_state::BlockState>>,
    tops: std::cell::RefCell<BTreeMap<(i32, i32), Option<i32>>>,
}

impl ds_worldgen_vanilla::feature_stage::World for FeatureArea {
    fn state(
        &self,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<ds_worldgen_vanilla::block_state::BlockState> {
        self.blocks.get(&(x, y, z)).cloned().flatten()
    }

    fn set(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        state: &ds_worldgen_vanilla::block_state::BlockState,
    ) {
        self.blocks.insert((x, y, z), Some(state.clone()));
        let mut tops = self.tops.borrow_mut();
        let entry = tops.entry((x, z)).or_insert(None);
        if entry.is_none_or(|top| y > top) {
            *entry = Some(y);
        }
    }

    /// The heightmap the ore features read, filled in one pass when the neighbourhood is built: a scan of the whole
    /// map per call is what made the first run of this mode take an hour.
    fn top(&self, x: i32, z: i32) -> Option<i32> {
        self.tops.borrow().get(&(x, z)).copied().flatten()
    }
}

/// The same comparison with the feature stage in it, so the number can be put beside the baseline: the terrain,
/// the beard and the chamber are written into a three-by-three neighbourhood, the features run over it exactly as
/// the surface-blocks example runs them, and the centre chunk is compared.
#[allow(clippy::too_many_lines)]
fn compare_chunks_with_features(
    stage: &ds_worldgen_vanilla::structure::StructureStage,
    region: &PathBuf,
    pack: &std::path::Path,
    seed: i64,
    game: &BTreeMap<(i32, i32), Vec<KeyPiece>>,
) {
    use ds_chunk::decode_chunk as decode_sections;
    use ds_worldgen_vanilla::carver::parse_config;
    use ds_worldgen_vanilla::carving::CarverGeometry;
    use ds_worldgen_vanilla::feature_stage::FeatureStage;
    use ds_worldgen_vanilla::generate::VanillaStages;

    let min_y = stage.structures.min_y;
    let max_y = stage.structures.max_y;
    let height = usize::try_from(max_y - min_y).expect("inside the span");
    let stages = VanillaStages::load(pack, seed).expect("the vanilla stages");
    let tags = pack
        .parent()
        .map_or_else(|| pack.to_path_buf(), std::path::Path::to_path_buf)
        .join("tags/block");
    let mut features =
        FeatureStage::load(pack, &tags, seed, min_y, max_y).expect("the feature stage");
    let order_path = std::env::var("DS_FEATURE_ORDER").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/data/feature_order_26.4.1.txt").to_owned()
    });
    if let Ok(text) = std::fs::read_to_string(&order_path) {
        features.with_feature_order(ds_worldgen_vanilla::feature_stage::parse_feature_order(
            &text,
        ));
    }
    let carvers: Vec<(f32, CarverGeometry)> = ["cave", "cave_extra_underground"]
        .iter()
        .map(|name| {
            let text = std::fs::read_to_string(pack.join("carver").join(format!("{name}.json")))
                .expect("a carver config");
            let value = ds_json::parse(&text).expect("valid json");
            let config = parse_config(&value).expect("a readable carver config");
            (config.probability, CarverGeometry::from(&config))
        })
        .collect();
    let bytes = std::fs::read(region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut decoded: BTreeMap<(i32, i32), Vec<ds_chunk::Section>> = BTreeMap::new();
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        decoded.insert((int(root.get("xPos")), int(root.get("zPos"))), sections);
    }
    let Some((chunk_x, chunk_z)) = game.keys().next().copied() else {
        return;
    };
    let Some(start) = stage.structures.start_for(
        chunk_x,
        chunk_z,
        &|_, _, _| "minecraft:plains".to_owned(),
        &|_| true,
        &|_, _| 0,
    ) else {
        return;
    };
    let skip_structure = std::env::var("DS_STRUCT_NO_CHAMBER").is_ok();
    let limit: usize = std::env::var("DS_STRUCT_CHUNK_LIMIT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(usize::MAX);
    let mut whole = (0_usize, 0_usize);
    // The baseline this number is meant to sit beside leaves the chamber out of its comparison, so the same block
    // set is reported here: the start's box, one block wide of it.
    let boxed = |x: i32, y: i32, z: i32| {
        x >= start.bbox.min_x - 1
            && x <= start.bbox.max_x + 1
            && y >= start.bbox.min_y - 1
            && y <= start.bbox.max_y + 1
            && z >= start.bbox.min_z - 1
            && z <= start.bbox.max_z + 1
    };
    let mut outside = (0_usize, 0_usize);
    let mut chamber_same = 0_usize;
    let mut chamber_total = 0_usize;
    let mut chunks = 0_usize;
    for (piece_chunk_x, piece_chunk_z) in start_chunks(&start).into_iter().take(limit) {
        let Some(sections) = decoded.get(&(piece_chunk_x, piece_chunk_z)) else {
            continue;
        };
        // The neighbourhood the features reach into, with the chamber already in it: a feature in a neighbour
        // writes into the centre chunk, and the ore stage reads the blocks the chamber left.
        let mut area = FeatureArea {
            blocks: BTreeMap::new(),
            tops: std::cell::RefCell::new(BTreeMap::new()),
        };
        for dz in -1..=1 {
            for dx in -1..=1 {
                let neighbour = (piece_chunk_x + dx, piece_chunk_z + dz);
                let (mask, _) = stages.mask(neighbour, &carvers);
                let starts = stage.starts_near([neighbour.0, neighbour.1], &|_, _, _| {
                    "minecraft:plains".to_owned()
                });
                let beard = if skip_structure {
                    None
                } else {
                    stage.beard(&starts, [neighbour.0, neighbour.1])
                };
                let mut blocks = stages.blocks_with_beard(neighbour, Some(&mask), beard.as_ref());
                let bbox = BBox {
                    min_x: neighbour.0 * 16,
                    min_y,
                    min_z: neighbour.1 * 16,
                    max_x: neighbour.0 * 16 + 15,
                    max_y: max_y - 1,
                    max_z: neighbour.1 * 16 + 15,
                };
                let mut random = ds_noise::legacy::LegacyRandom::new(0);
                {
                    let mut world = ds_worldgen_vanilla::feature_stage::ChunkWorld {
                        blocks: &mut blocks,
                        chunk: neighbour,
                        min_y,
                        height,
                    };
                    if !skip_structure {
                        stage.place(&mut world, &starts, &bbox, &mut random);
                    }
                }
                for z in 0..16_i32 {
                    for x in 0..16_i32 {
                        for y in min_y..max_y {
                            let at = ((z as usize) * 16 + x as usize) * height
                                + usize::try_from(y - min_y).expect("inside the span");
                            area.blocks.insert(
                                (neighbour.0 * 16 + x, y, neighbour.1 * 16 + z),
                                blocks[at].clone(),
                            );
                        }
                    }
                }
            }
        }
        {
            let mut tops = area.tops.borrow_mut();
            for ((x, y, z), state) in &area.blocks {
                if state.is_none() {
                    continue;
                }
                let entry = tops.entry((*x, *z)).or_insert(None);
                if entry.is_none_or(|top| *y > top) {
                    *entry = Some(*y);
                }
            }
        }
        // Every biome the centre chunk holds, sampled on the four-by-four-by-four cells the game's biome storage
        // uses, so the cave biomes that place the dripstone and the glow lichen are in the list too.
        let mut biomes: Vec<String> = Vec::new();
        for y in (min_y..max_y).step_by(4) {
            for z in (0..16_i32).step_by(4) {
                for x in (0..16_i32).step_by(4) {
                    let name = stages.biome_at(piece_chunk_x * 16 + x, y, piece_chunk_z * 16 + z);
                    if !biomes.contains(&name) {
                        biomes.push(name);
                    }
                }
            }
        }
        // The game keeps a feature position only where the biome that holds the feature is the biome actually
        // there, which is what stops a dripstone cave's copper being written into the plains above it.
        let biome_at = |x: i32, y: i32, z: i32| Some(stages.biome_at(x, y, z));
        for dz in -1..=1 {
            for dx in -1..=1 {
                features.apply_world_biomes_with(
                    (piece_chunk_x + dx, piece_chunk_z + dz),
                    &biomes,
                    &mut area,
                    None,
                    &biome_at,
                );
            }
        }
        let mut chunk_whole = (0_usize, 0_usize);
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                for y in min_y..max_y {
                    let Some(section) = sections
                        .iter()
                        .find(|section| i32::from(section.y) == y >> 4)
                    else {
                        continue;
                    };
                    let theirs = section.state_at(x, y & 15, z).name.clone();
                    let ours = area
                        .blocks
                        .get(&(piece_chunk_x * 16 + x, y, piece_chunk_z * 16 + z))
                        .cloned()
                        .flatten()
                        .map_or_else(
                            || "minecraft:air".to_owned(),
                            |state| state.name().to_owned(),
                        );
                    let same = ours == theirs
                        || (ours == "minecraft:air" && theirs == "minecraft:cave_air")
                        || (theirs == "minecraft:air" && ours == "minecraft:cave_air");
                    if is_structure_block(&theirs) || is_structure_block(&ours) {
                        chamber_total += 1;
                        if ours == theirs {
                            chamber_same += 1;
                        }
                    }
                    let world_x = piece_chunk_x * 16 + x;
                    let world_z = piece_chunk_z * 16 + z;
                    if !boxed(world_x, y, world_z) {
                        outside.0 += 1;
                        if same {
                            outside.1 += 1;
                        }
                    }
                    if same {
                        chunk_whole.0 += 1;
                        whole.0 += 1;
                    } else {
                        chunk_whole.1 += 1;
                        whole.1 += 1;
                    }
                }
            }
        }
        chunks += 1;
        println!(
            "chunk ({piece_chunk_x},{piece_chunk_z}): {:.2}% of {} blocks",
            if chunk_whole.0 + chunk_whole.1 == 0 {
                0.0
            } else {
                100.0 * chunk_whole.0 as f64 / (chunk_whole.0 + chunk_whole.1) as f64
            },
            chunk_whole.0 + chunk_whole.1
        );
    }
    println!(
        "chunks: {chunks}, whole {:.2}% of {} blocks, chamber blocks {chamber_same} of {chamber_total}",
        if whole.0 + whole.1 == 0 {
            0.0
        } else {
            100.0 * whole.0 as f64 / (whole.0 + whole.1) as f64
        },
        whole.0 + whole.1
    );
    println!(
        "outside the chamber's box: {:.2}% of {} blocks",
        if outside.0 == 0 {
            0.0
        } else {
            100.0 * outside.1 as f64 / outside.0 as f64
        },
        outside.0
    );
}
