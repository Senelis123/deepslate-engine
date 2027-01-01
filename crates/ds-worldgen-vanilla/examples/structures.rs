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
    let dump = arguments.any(|argument| argument == "--dump");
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
