//! Evaluate the overworld router at a grid of positions and report what worked, what did not, and the cost.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example evaluate -- <pack>/data/minecraft/worldgen

use std::path::PathBuf;
use std::time::Instant;

use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::density::{Context, evaluate};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

/// The cost of one chunk of one router output: 16 x 16 columns of the world's full height.
fn chunk_cost(
    settings: &ds_worldgen_vanilla::NoiseSettings,
    functions: &DensityFunctions,
    noises: &NoiseSet,
    name: &str,
) {
    let started = Instant::now();
    let mut evaluated = 0_usize;
    for x in 0..16 {
        for z in 0..16 {
            let mut y = f64::from(settings.min_y);
            while y < f64::from(settings.min_y + settings.height) {
                let context = Context {
                    x: f64::from(x),
                    y,
                    z: f64::from(z),
                    functions,
                    noises: Some(noises),
                };
                if evaluate(&settings.router[name], &context).is_ok() {
                    evaluated += 1;
                }
                y += 1.0;
            }
        }
    }
    println!(
        "one chunk of {name}: {evaluated} evaluations in {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
}

#[allow(clippy::too_many_lines)]
fn main() {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: evaluate <pack>/data/minecraft/worldgen");
        return;
    };
    let root = PathBuf::from(root);
    let definitions = load_noise_definitions(&root.join("noise")).expect("noise definitions");
    let world_seed: i64 = std::env::args()
        .nth(2)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0x5eed);
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions =
        DensityFunctions::load(&root.join("density_function")).expect("density functions");
    let settings =
        load_noise_settings(&root.join("noise_settings/overworld.json")).expect("settings");
    println!(
        "fields: {} functions: {} router outputs: {}",
        noises.len(),
        functions.len(),
        settings.router.len()
    );

    let mut names: Vec<&String> = settings.router.keys().collect();
    names.sort();
    let grid: Vec<(f64, f64, f64)> = (0..16)
        .flat_map(|x| {
            (0..16).flat_map(move |z| {
                [-64.0_f64, 0.0, 64.0, 200.0]
                    .map(move |y| (f64::from(x) * 16.0, y, f64::from(z) * 16.0))
            })
        })
        .collect();

    for name in names {
        let function = &settings.router[name];
        let mut lowest = f64::INFINITY;
        let mut highest = f64::NEG_INFINITY;
        let mut failure = None;
        let mut values = 0;
        for &(x, y, z) in &grid {
            let context = Context {
                x,
                y,
                z,
                functions: &functions,
                noises: Some(&noises),
            };
            match evaluate(function, &context) {
                Ok(value) => {
                    lowest = lowest.min(value);
                    highest = highest.max(value);
                    values += 1;
                }
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        match failure {
            Some(error) => println!("{name}: stopped after {values} values: {error}"),
            None => println!("{name}: {values} values in {lowest:.3}..{highest:.3}"),
        }
    }

    chunk_cost(&settings, &functions, &noises, "depth");

    // The compiled tree against the interpreter, on the same graph and the same positions.
    let compiled = compile(&settings.router["depth"], &functions, &noises).expect("compiles");
    let started = Instant::now();
    let mut checksum = 0.0;
    for &(x, y, z) in &grid {
        checksum += eval(&compiled, x, y, z, &noises);
    }
    let compiled_elapsed = started.elapsed();
    println!(
        "depth compiled: {} evaluations in {:.3} ms ({:.3} us each), checksum {checksum:.6}",
        grid.len(),
        compiled_elapsed.as_secs_f64() * 1000.0,
        compiled_elapsed.as_secs_f64() * 1_000_000.0 / grid.len() as f64
    );

    let chunk_started = Instant::now();
    let mut evaluated = 0_usize;
    for x in 0..16 {
        for z in 0..16 {
            let mut y = f64::from(settings.min_y);
            while y < f64::from(settings.min_y + settings.height) {
                std::hint::black_box(eval(&compiled, f64::from(x), y, f64::from(z), &noises));
                evaluated += 1;
                y += 1.0;
            }
        }
    }
    println!(
        "one chunk of depth, compiled: {evaluated} evaluations in {:.1} ms",
        chunk_started.elapsed().as_secs_f64() * 1000.0
    );

    let depth = &settings.router["depth"];
    let started = Instant::now();
    let mut total = 0_usize;
    for &(x, y, z) in &grid {
        let context = Context {
            x,
            y,
            z,
            functions: &functions,
            noises: Some(&noises),
        };
        if evaluate(depth, &context).is_ok() {
            total += 1;
        }
    }
    let elapsed = started.elapsed();
    println!(
        "depth: {total} evaluations in {:.3} ms ({:.2} us each)",
        elapsed.as_secs_f64() * 1000.0,
        elapsed.as_secs_f64() * 1_000_000.0 / total as f64
    );
}
