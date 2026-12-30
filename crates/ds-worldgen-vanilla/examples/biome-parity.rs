//! Print the biome at a list of positions, so it can be diffed against the game's own.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example biome-parity -- \
//!            <pack>/data/minecraft/worldgen <parameters json> <world seed> <positions file>
//!
//! Each line of the positions file is `x y z` in block coordinates. The six climate axes come from the router's
//! own functions - temperature, vegetation, continents, erosion, depth and ridges, in that order, which is the
//! order the game builds its climate sampler in - and each is quantized before the biome is chosen, because that
//! is what the game compares.

use std::path::PathBuf;

use ds_worldgen_vanilla::climate::{TargetPoint, load_parameter_list, nearest_biome, quantize};
use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(parameters), Some(seed), Some(positions)) = (
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
    ) else {
        eprintln!(
            "usage: biome-parity <pack>/data/minecraft/worldgen <parameters json> <seed> <positions>"
        );
        return;
    };
    let world_seed: i64 = seed.parse().expect("a world seed");
    let pack = PathBuf::from(pack);
    let entries = load_parameter_list(&PathBuf::from(parameters)).expect("the parameter list");
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions = DensityFunctions::load(&pack.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let axes = [
        "temperature",
        "vegetation",
        "continents",
        "erosion",
        "depth",
        "ridges",
    ]
    .map(|name| {
        compile(&settings.router[name], &functions, &noises)
            .unwrap_or_else(|error| panic!("{name} does not compile: {error:?}"))
    });
    let text = std::fs::read_to_string(&positions).expect("the positions file");
    for line in text.lines() {
        let numbers: Vec<i32> = line
            .split_whitespace()
            .filter_map(|part| part.parse().ok())
            .collect();
        if numbers.len() < 3 {
            continue;
        }
        let (x, y, z) = (numbers[0], numbers[1], numbers[2]);
        let mut values = [0_i64; 6];
        for (index, axis) in axes.iter().enumerate() {
            let value = eval(axis, f64::from(x), f64::from(y), f64::from(z), &noises);
            values[index] = quantize(value as f32);
        }
        let target = TargetPoint::new(
            values[0], values[1], values[2], values[3], values[4], values[5],
        );
        match nearest_biome(&entries, &target) {
            Some(entry) => println!("biome {x} {y} {z} {}", entry.biome),
            None => println!("biome {x} {y} {z} none"),
        }
    }
}
