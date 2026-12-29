//! Print every named density function's value at fixed points, one line per function, so the game's own
//! registry can be put beside ours line for line.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example density-parity -- <pack>/data/minecraft/worldgen <seed>

use std::fmt::Write as _;
use std::path::PathBuf;

use ds_worldgen_vanilla::density::{Context, evaluate};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

const POINTS: [(f64, f64, f64); 4] = [
    (0.0, 64.0, 0.0),
    (0.0, 0.0, 0.0),
    (16.0, 100.0, -32.0),
    (-100.0, 40.0, 250.0),
];

fn main() {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: density-parity <pack>/data/minecraft/worldgen <seed>");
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
    let mut names: Vec<&String> = functions.ids().collect();
    names.sort();
    for name in names {
        let document = functions.get(name).expect("a listed function");
        let mut line = name.clone();
        for (x, y, z) in POINTS {
            let context = Context {
                x,
                y,
                z,
                functions: &functions,
                noises: Some(&noises),
            };
            match evaluate(document, &context) {
                Ok(value) => {
                    let _ = write!(line, " {value}");
                }
                Err(error) => {
                    let _ = write!(line, " error {error:?}");
                    break;
                }
            }
        }
        println!("{line}");
    }
    // The router's own outputs are not files, so they are printed after the named ones.
    let mut router: Vec<&String> = settings.router.keys().collect();
    router.sort();
    for name in router {
        let mut line = format!("router:{name}");
        for (x, y, z) in POINTS {
            let context = Context {
                x,
                y,
                z,
                functions: &functions,
                noises: Some(&noises),
            };
            match evaluate(&settings.router[name], &context) {
                Ok(value) => {
                    let _ = write!(line, " {value}");
                }
                Err(error) => {
                    let _ = write!(line, " error {error:?}");
                    break;
                }
            }
        }
        println!("{line}");
    }
}
