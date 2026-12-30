//! Compare the surface our `final_density` puts the terrain at against the surface in a generated world.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example terrain-gap -- \
//!            <pack>/data/minecraft/worldgen <region file> <world seed> [columns]
//!
//! This is the parity measurement: `final_density` is what decides whether a block is solid, so the topmost
//! block it makes positive is the surface the game would generate. The column is walked from the top of the
//! world down one block at a time, which is slower than the game's interpolated grid and is not a difference in
//! the answer.
//!
//! The comparison is against the topmost *solid* block in the generated chunk, not against the chunk's stored
//! heightmap: that one counts water, so an ocean column reads as sea level and every such column would look
//! sixteen blocks out.

use std::path::PathBuf;
use std::time::Instant;

use ds_chunk::decode_chunk as decode_sections;
use ds_nbt::Tag;
use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

fn coordinate(root: &Tag, key: &str) -> i32 {
    match root.get(key) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(region)) = (arguments.next(), arguments.next()) else {
        eprintln!(
            "usage: terrain-gap <pack>/data/minecraft/worldgen <region file> <seed> [columns]"
        );
        return;
    };
    let world_seed: i64 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let limit: usize = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(256);
    let pack = PathBuf::from(pack);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions =
        DensityFunctions::load(&pack.join("density_function")).expect("density functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let density = compile(&settings.router["final_density"], &functions, &noises)
        .expect("the density function compiles");

    let bytes = std::fs::read(&region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let top = f64::from(settings.min_y + settings.height) - 1.0;
    let bottom = f64::from(settings.min_y);

    let started = Instant::now();
    let mut compared = 0_usize;
    let mut total = 0.0_f64;
    let mut worst = 0.0_f64;
    let mut exact = 0_usize;
    'outer: for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        if sections
            .iter()
            .all(|section| section.is_uniform() && section.palette[0].name == "minecraft:air")
        {
            continue;
        }
        let chunk_x = coordinate(&root, "xPos");
        let chunk_z = coordinate(&root, "zPos");
        for z in 0..16 {
            for x in 0..16 {
                let world_x = f64::from(chunk_x * 16 + x);
                let world_z = f64::from(chunk_z * 16 + z);
                let mut surface = bottom;
                let mut y = top;
                while y >= bottom {
                    if eval(&density, world_x, y, world_z, &noises) > 0.0 {
                        surface = y;
                        break;
                    }
                    y -= 1.0;
                }
                // The topmost block that is neither air nor a fluid, read out of the chunk itself.
                let mut vanilla = f64::from(settings.min_y);
                'search: for section in sections.iter().rev() {
                    for local_y in (0..16).rev() {
                        let name = section.name_at(x, local_y, z);
                        if !matches!(
                            name,
                            "minecraft:air"
                                | "minecraft:cave_air"
                                | "minecraft:void_air"
                                | "minecraft:water"
                                | "minecraft:lava"
                        ) {
                            vanilla = f64::from(i32::from(section.y) * 16 + local_y);
                            break 'search;
                        }
                    }
                }
                if compared < 5 {
                    println!("column {world_x} {world_z} ours {surface} vanilla {vanilla}");
                }
                let difference = (surface - vanilla).abs();
                total += difference;
                worst = worst.max(difference);
                if difference < 0.5 {
                    exact += 1;
                }
                compared += 1;
                if compared >= limit {
                    break 'outer;
                }
            }
        }
    }
    println!("columns compared: {compared}");
    println!(
        "mean absolute difference: {:.2} blocks",
        total / compared as f64
    );
    println!("worst difference: {worst:.2} blocks");
    println!("exact columns: {exact} of {compared}");
    println!("time: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
}
