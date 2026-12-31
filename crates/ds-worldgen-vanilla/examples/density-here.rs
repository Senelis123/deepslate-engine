//! Print our `final_density` at a list of block positions.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example density-here -- \
//!            <pack>/data/minecraft/worldgen <seed> <points file>
//!
//! Each line of the points file is `x y z` in block coordinates, and each output line is the same position
//! followed by the value the density function gives there. Positive is rock. This exists so a single block from
//! a comparison can be asked about directly instead of being inferred from a class.

use std::path::PathBuf;

use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(seed), Some(points)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        eprintln!("usage: density-here <pack>/data/minecraft/worldgen <seed> <points file>");
        return;
    };
    let world_seed: i64 = seed.parse().expect("a world seed");
    let pack = PathBuf::from(pack);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions = DensityFunctions::load(&pack.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let density =
        compile(&settings.router["final_density"], &functions, &noises).expect("final density");
    let text = std::fs::read_to_string(&points).expect("the points file");
    for line in text.lines() {
        let numbers: Vec<f64> = line
            .split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect();
        if numbers.len() < 3 {
            continue;
        }
        let value = eval(&density, numbers[0], numbers[1], numbers[2], &noises);
        println!("{} {} {} {value}", numbers[0], numbers[1], numbers[2]);
    }
}
