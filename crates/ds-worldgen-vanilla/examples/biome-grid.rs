//! Dump the biome this generator resolves for every four-by-four-by-four cell of a chunk.
//!
//! Usage: biome-grid <pack>/data/minecraft/worldgen <world seed> <parameters json> <cx> <cz> [<cx> <cz> ...]
//!
//! One line per cell: the chunk, the cell's quart coordinates, and the biome's id. The game stores a biome per cell
//! in the chunk's own biome storage, so a world the game generated is a line-for-line answer key for this, and the
//! comparison is a diff rather than a number.
//!
//! `DS_BIOME_MODE` selects the coordinate convention under test: `cell` samples the climate at the cell's block
//! corner (the default), `quart` samples it at the cell's quart coordinate read as a block coordinate.

use std::path::PathBuf;

use ds_worldgen_vanilla::climate::load_parameter_list;
use ds_worldgen_vanilla::generate::VanillaStages;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(seed)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: biome-grid <pack> <seed> <parameters json> <cx> <cz> ...");
        return;
    };
    let world_seed: i64 = seed.parse().expect("a world seed");
    let pack = PathBuf::from(pack);
    let parameters = arguments.next().map(PathBuf::from);
    let mut stages = VanillaStages::load(&pack, world_seed).expect("the vanilla stages");
    if let Some(path) = &parameters {
        stages.with_parameters(load_parameter_list(path).expect("the parameter list"));
    }
    let mode: Vec<char> = std::env::var("DS_BIOME_MODE")
        .unwrap_or_else(|_| "bbb".to_owned())
        .chars()
        .collect();
    assert!(mode.len() == 3, "DS_BIOME_MODE is three letters, b or q");
    let climate = std::env::var("DS_CLIMATE").is_ok();
    let rest: Vec<i32> = arguments
        .map(|value| value.parse().expect("a chunk coordinate"))
        .collect();
    for pair in rest.chunks(2) {
        let (chunk_x, chunk_z) = (pair[0], pair[1]);
        for quart_y in stages.min_y() / 4..stages.max_y() / 4 {
            for quart_z in 0..4 {
                for quart_x in 0..4 {
                    let block_x = chunk_x * 16 + quart_x * 4;
                    let block_z = chunk_z * 16 + quart_z * 4;
                    let mut values = String::new();
                    if climate {
                        let target = stages.climate_at(
                            f64::from((block_x >> 2) * 4),
                            f64::from((quart_y * 4 >> 2) * 4),
                            f64::from((block_z >> 2) * 4),
                        );
                        values = format!(
                            "{} {} {} {} {} {} ",
                            target.temperature,
                            target.humidity,
                            target.continentalness,
                            target.erosion,
                            target.depth,
                            target.weirdness
                        );
                    }
                    // Each axis is sampled either at the cell's block corner or at its quart coordinate, so the
                    // conventions can be measured against the game instead of argued about.
                    let axis = |mode: char, block: i32, quart: i32| match mode {
                        'q' => f64::from(quart),
                        // The middle of the cell, which is where a resolver that samples one point per cell
                        // without touching the cell's edges would land.
                        'c' => f64::from(block + 2),
                        _ => f64::from(block),
                    };
                    let name = stages.biome_of(&stages.climate_at(
                        axis(mode[0], block_x, block_x >> 2),
                        axis(mode[1], quart_y * 4, quart_y),
                        axis(mode[2], block_z, block_z >> 2),
                    ));
                    println!(
                        "{chunk_x} {chunk_z} {} {quart_y} {} {values}{name}",
                        block_x >> 2,
                        block_z >> 2
                    );
                }
            }
        }
    }
}
