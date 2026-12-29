//! Print the router's outputs at fixed points, so the game's own density functions can be compared against ours.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example density-at -- <pack>/data/minecraft/worldgen <seed>

use std::fmt::Write as _;
use std::path::PathBuf;

use ds_worldgen_vanilla::density::{Context, evaluate};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

fn main() {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: density-at <pack>/data/minecraft/worldgen <seed>");
        return;
    };
    let root = PathBuf::from(root);
    let seed: i64 = std::env::args()
        .nth(2)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let definitions = load_noise_definitions(&root.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(seed, &definitions);
    let functions = DensityFunctions::load(&root.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&root.join("noise_settings/overworld.json")).expect("settings");
    for (x, y, z) in [
        (0.0, 64.0, 0.0),
        (0.0, 0.0, 0.0),
        (16.0, 100.0, -32.0),
        (-100.0, 40.0, 250.0),
        (113.0, 0.0, 26.0),
    ] {
        let context = Context {
            x,
            y,
            z,
            functions: &functions,
            noises: Some(&noises),
        };
        let mut line = format!("{} {} {}", x as i32, y as i32, z as i32);
        for name in [
            "temperature",
            "vegetation",
            "continents",
            "erosion",
            "depth",
            "ridges",
            "chunk_surface_level",
            "final_density",
        ] {
            let value = evaluate(&settings.router[name], &context);
            let rendered = value.map_or_else(
                |error| format!("error {error:?}"),
                |value| format!("{value}"),
            );
            let _ = write!(line, " {name} {rendered}");
        }
        println!("{line}");
    }
}
