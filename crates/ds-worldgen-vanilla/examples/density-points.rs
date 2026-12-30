//! Evaluate the router's final density at points read from stdin, one `x y z` per line.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example density-points -- \
//!            <pack>/data/minecraft/worldgen <seed> < points.txt

use std::io::BufRead;
use std::path::PathBuf;

use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(seed)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: density-points <pack>/data/minecraft/worldgen <seed> < points");
        return;
    };
    let pack = PathBuf::from(pack);
    let seed: i64 = seed.parse().unwrap_or(0);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(seed, &definitions);
    let functions = DensityFunctions::load(&pack.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let density =
        compile(&settings.router["final_density"], &functions, &noises).expect("compiles");
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { continue };
        let mut parts = line.split_whitespace();
        let (Some(x), Some(y), Some(z)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(x), Ok(y), Ok(z)) = (x.parse::<f64>(), y.parse::<f64>(), z.parse::<f64>()) else {
            continue;
        };
        println!(
            "density {} {} {} {}",
            x,
            y,
            z,
            eval(&density, x, y, z, &noises)
        );
    }
}
