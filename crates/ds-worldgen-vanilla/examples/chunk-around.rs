//! Print the blocks a generated chunk actually holds around one position.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example chunk-around -- \
//!            <region file> <chunkX> <chunkZ> <x> <y> <z> [radius]
//!
//! A comparison tells you a block differs; it does not tell you what is around it. A pocket of air under a shell
//! of amethyst is a geode, a corridor with rails is a mineshaft, and both are stages this engine does not have -
//! where a lone air block in rock is a density or aquifer question. This prints the neighbourhood so the answer
//! is read rather than guessed.

use std::path::PathBuf;

use ds_chunk::decode_chunk as decode_sections;
use ds_nbt::Tag;
use std::fmt::Write as _;

fn coordinate(root: &Tag, key: &str) -> i32 {
    match root.get(key) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(region), Some(chunk_x), Some(chunk_z), Some(x), Some(y), Some(z)) = (
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
    ) else {
        eprintln!("usage: chunk-around <region file> <chunkX> <chunkZ> <x> <y> <z> [radius]");
        return;
    };
    let chunk_x: i32 = chunk_x.parse().expect("a chunk x");
    let chunk_z: i32 = chunk_z.parse().expect("a chunk z");
    let (x, y, z): (i32, i32, i32) = (
        x.parse().expect("an x"),
        y.parse().expect("a y"),
        z.parse().expect("a z"),
    );
    let radius: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2);
    let bytes = std::fs::read(PathBuf::from(region)).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        if coordinate(&root, "xPos") != chunk_x || coordinate(&root, "zPos") != chunk_z {
            continue;
        }
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        for dy in -radius..=radius {
            for dz in -radius..=radius {
                let mut line = String::new();
                for dx in -radius..=radius {
                    let bx = x + dx;
                    let by = y + dy;
                    let bz = z + dz;
                    let local_x = bx - chunk_x * 16;
                    let local_z = bz - chunk_z * 16;
                    let section_y = by.div_euclid(16);
                    let local_y = by.rem_euclid(16);
                    let name = sections
                        .iter()
                        .find(|section| i32::from(section.y) == section_y)
                        .map_or("?", |section| section.name_at(local_x, local_y, local_z));
                    let short = name.strip_prefix("minecraft:").unwrap_or(name);
                    let _ = write!(line, "{short:>14}");
                }
                println!("y {:>5} z {:>4} {line}", y + dy, z + dz);
            }
        }
        return;
    }
    eprintln!("chunk {chunk_x} {chunk_z} not found in the region");
}
