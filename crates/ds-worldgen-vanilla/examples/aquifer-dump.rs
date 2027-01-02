//! Print what our aquifer decides at a list of positions, to compare against the game's own.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example aquifer-dump -- \
//!            <pack>/data/minecraft/worldgen <world seed> <positions file>
//!
//! Each line of the positions file is `x y z`. The output is the cell's fluid level and its fluid, which is what
//! the game's own aquifer answers for the same coordinates through `computeFluid`. Comparing the two is the only
//! way to tell a wrong level from a wrong cell centre.

use std::path::PathBuf;

use ds_worldgen_vanilla::aquifer::{Aquifer, Fluid, GlobalFluid, SurfaceLevels};
use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

/// One node of the aquifer's configuration, which the settings file keeps beside the router.
fn node(aquifers: &ds_json::Value, key: &str) -> ds_json::Value {
    aquifers
        .get(key)
        .unwrap_or_else(|| panic!("the settings name the aquifer's {key}"))
        .clone()
}

#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(seed), Some(positions)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        eprintln!("usage: aquifer-dump <pack>/data/minecraft/worldgen <seed> <positions file>");
        return;
    };
    let world_seed: i64 = seed.parse().expect("a world seed");
    let pack = PathBuf::from(pack);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions = DensityFunctions::load(&pack.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let aquifers = settings
        .document
        .get("aquifers")
        .expect("the settings name the aquifer's noises");
    let barrier = compile(&node(aquifers, "barrier"), &functions, &noises).expect("barrier");
    let floodedness = compile(
        &node(aquifers, "fluid_level_floodedness"),
        &functions,
        &noises,
    )
    .expect("floodedness");
    let spread =
        compile(&node(aquifers, "fluid_level_spread"), &functions, &noises).expect("spread");
    let lava = compile(&node(aquifers, "lava"), &functions, &noises).expect("lava");
    let exclusion = compile(&node(aquifers, "exclusion"), &functions, &noises).expect("exclusion");
    let surface = compile(&node(aquifers, "surface_level"), &functions, &noises).expect("surface");
    let floodedness = |x: i32, y: i32, z: i32| {
        eval(
            &floodedness,
            f64::from(x),
            f64::from(y),
            f64::from(z),
            &noises,
        )
    };
    let spread =
        |x: i32, y: i32, z: i32| eval(&spread, f64::from(x), f64::from(y), f64::from(z), &noises);
    let barrier =
        |x: i32, y: i32, z: i32| eval(&barrier, f64::from(x), f64::from(y), f64::from(z), &noises);
    let lava =
        |x: i32, y: i32, z: i32| eval(&lava, f64::from(x), f64::from(y), f64::from(z), &noises);
    let exclusion = |x: i32, y: i32, z: i32| {
        eval(
            &exclusion,
            f64::from(x),
            f64::from(y),
            f64::from(z),
            &noises,
        )
    };
    let factory = noises
        .world()
        .expect("a world seed")
        .source("minecraft:aquifer");
    let at = |x: i32, y: i32, z: i32| factory.at(x, y, z);
    let mut levels = SurfaceLevels::new(|x: i32, z: i32| {
        eval(&surface, f64::from(x), 0.0, f64::from(z), &noises).floor() as i32
    });
    let surface_probe =
        compile(&node(aquifers, "surface_level"), &functions, &noises).expect("surface");
    let mut aquifer = Aquifer::new(
        &mut levels,
        GlobalFluid::overworld(settings.sea_level),
        i32::MAX,
        &floodedness,
        &spread,
        &barrier,
        &lava,
        &exclusion,
        &at,
    );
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
        let status = aquifer.fluid_at(x, y, z);
        let fluid = match status.fluid {
            Fluid::Water => "water",
            Fluid::Lava => "lava",
        };
        println!(
            "cell {x} {y} {z} {} {fluid} surface {:.1} flooded {:.6} spread {:.6} barrier {:.6}",
            status.level,
            eval(&surface_probe, f64::from(x), 0.0, f64::from(z), &noises),
            floodedness(x, y, z),
            spread(x, y, z),
            barrier(x, y, z)
        );
    }
}
