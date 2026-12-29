//! Print a noise stack's values at fixed points, so the game's own code can be compared against it.
//!
//! Usage: cargo run -q -p ds-noise --example stack -- <world seed> <name> <base octave> <base amplitude> <modifiers>

use ds_noise::seed::{NoiseDefinition, VanillaNoise, WorldNoise};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let seed: i64 = arguments.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let name = arguments
        .next()
        .unwrap_or_else(|| "minecraft:offset".to_string());
    let base_octave: i32 = arguments.next().and_then(|v| v.parse().ok()).unwrap_or(-3);
    let base_amplitude: f64 = arguments
        .next()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.938_173_258_775_100_5);
    let modifiers: Vec<f64> = arguments
        .next()
        .unwrap_or_else(|| "1,1,1,0".to_string())
        .split(',')
        .filter_map(|value| value.parse().ok())
        .collect();
    let definition = NoiseDefinition {
        base_octave,
        base_amplitude,
        octave_count: modifiers.len(),
        amplitude_modifiers: modifiers,
    };
    let world = WorldNoise::new(seed);
    let noise = VanillaNoise::new(&world, &name, &definition);
    println!("normalisation {:.17}", noise.normalisation());
    for (x, y, z) in [(1.5, 2.5, 3.5), (0.0, 0.0, 0.0), (123.25, 64.5, -77.75)] {
        println!("{}", noise.at(x, y, z));
    }
}
