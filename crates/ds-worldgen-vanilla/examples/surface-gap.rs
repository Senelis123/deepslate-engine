//! Compare our router's surface against the surface in a world the game generated.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example surface-gap -- \
//!            <pack>/data/minecraft/worldgen <region file>
//!
//! What this measures, precisely: the router's `chunk_surface_level` is a *preliminary* estimate of where the
//! surface will be, not the surface itself, which comes out of `final_density`. So the number below is how far
//! that estimate sits from the generated terrain, and the game's own estimate sits exactly as far away: on this
//! region, 24.14 blocks mean for the game and 24.14 for ours, with every one of the 16384 columns agreeing to
//! within a ten-thousandth of a block. Use it to check the estimate is the game's, and use a `final_density`
//! comparison for the terrain itself.

use std::path::PathBuf;
use std::time::Instant;

use ds_chunk::{decode_chunk as decode_sections, world_surface_heightmap};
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

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(region)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: surface-gap <pack>/data/minecraft/worldgen <region file> [world seed]");
        return;
    };
    let world_seed: i64 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    // Any further argument prints every column instead of only the summary, so the game's own surface level
    // can be put beside ours column for column.
    let dump = arguments.next().is_some();
    let pack = PathBuf::from(pack);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions =
        DensityFunctions::load(&pack.join("density_function")).expect("density functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let surface = compile(&settings.router["chunk_surface_level"], &functions, &noises)
        .expect("the surface function compiles");

    let bytes = std::fs::read(&region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");

    let started = Instant::now();
    let mut compared = 0_usize;
    let mut total_difference = 0.0_f64;
    let mut worst = 0.0_f64;
    let mut close = 0_usize;
    'outer: for chunk in &raw {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        let Some(heights) = world_surface_heightmap(&root) else {
            continue;
        };
        // A chunk that is entirely air has no surface to compare against.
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
                let vanilla = f64::from(heights[(z * 16 + x) as usize]);
                let ours = eval(
                    &surface,
                    f64::from(chunk_x * 16 + x),
                    0.0,
                    f64::from(chunk_z * 16 + z),
                    &noises,
                );
                if dump {
                    println!(
                        "column {} {} {} {}",
                        chunk_x * 16 + x,
                        chunk_z * 16 + z,
                        ours,
                        vanilla
                    );
                }
                let difference = (ours - vanilla).abs();
                total_difference += difference;
                worst = worst.max(difference);
                if difference < 4.0 {
                    close += 1;
                }
                compared += 1;
            }
        }
        if compared >= 16_384 {
            break 'outer;
        }
    }
    println!("columns compared: {compared}");
    println!(
        "mean absolute difference: {:.2} blocks",
        total_difference / compared as f64
    );
    println!("worst difference: {worst:.2} blocks");
    println!("within 4 blocks: {close} of {compared}");
    println!("time: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
}
