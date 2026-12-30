//! Classify every block of a generated chunk as solid, fluid or air, and compare with the game's.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example column-parity -- \
//!            <pack>/data/minecraft/worldgen <region file> <world seed> [chunks]
//!
//! The classification is the simplest thing the density decides: solid where `final_density` is positive,
//! fluid below sea level where it is not, air above it. That is the game's rule with the simplest possible
//! aquifer, so the differences this reports are what the noise-based aquifer and the carvers add on top:
//! a cave the game carved is air or water here and solid there, and a pocket the game flooded is water here
//! and air there. It measures how much of a chunk the density alone already gets right.

use std::path::PathBuf;
use std::time::Instant;

use ds_chunk::decode_chunk as decode_sections;
use ds_nbt::Tag;
use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Solid,
    Fluid,
    Air,
}

fn kind_of(name: &str) -> Kind {
    if matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    ) {
        Kind::Air
    } else if matches!(name, "minecraft:water" | "minecraft:lava") {
        Kind::Fluid
    } else {
        Kind::Solid
    }
}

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
            "usage: column-parity <pack>/data/minecraft/worldgen <region file> <seed> [chunks]"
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
        .unwrap_or(1);
    let pack = PathBuf::from(pack);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions = DensityFunctions::load(&pack.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let density =
        compile(&settings.router["final_density"], &functions, &noises).expect("compiles");

    let bytes = std::fs::read(&region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let started = Instant::now();
    let mut chunks = 0_usize;
    let mut totals = [0_usize; 3];
    let mut agreeing = [0_usize; 3];
    let mut first_differences = 0_usize;
    for chunk in &raw {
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
        for section in &sections {
            for local_y in 0..16 {
                let y = f64::from(i32::from(section.y) * 16 + local_y);
                for z in 0..16 {
                    for x in 0..16 {
                        let name = section.name_at(x, local_y, z);
                        let expected = kind_of(name);
                        let value = eval(
                            &density,
                            f64::from(chunk_x * 16 + x),
                            y,
                            f64::from(chunk_z * 16 + z),
                            &noises,
                        );
                        let ours = if value > 0.0 {
                            Kind::Solid
                        } else if y < f64::from(settings.sea_level) {
                            Kind::Fluid
                        } else {
                            Kind::Air
                        };
                        let index = match expected {
                            Kind::Solid => 0,
                            Kind::Fluid => 1,
                            Kind::Air => 2,
                        };
                        totals[index] += 1;
                        if ours == expected {
                            agreeing[index] += 1;
                        } else if first_differences < 8 {
                            first_differences += 1;
                            println!(
                                "difference {} {} {} game {name} ours {ours:?}",
                                chunk_x * 16 + x,
                                y as i32,
                                chunk_z * 16 + z
                            );
                        }
                    }
                }
            }
        }
        chunks += 1;
        if chunks >= limit {
            break;
        }
    }
    println!("chunks compared: {chunks}");
    for (index, label) in ["solid", "fluid", "air"].iter().enumerate() {
        let total = totals[index];
        if total > 0 {
            println!(
                "{label}: {} of {total} blocks agree ({:.2}%)",
                agreeing[index],
                agreeing[index] as f64 * 100.0 / total as f64
            );
        }
    }
    println!("time: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
}
