//! Print the seed chain for one world and one field, so the game's own derivation can be compared against it.
//!
//! Usage: cargo run -q -p ds-noise --example chain -- <world seed> <noise name>

use ds_noise::seed::WorldNoise;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let seed: i64 = arguments.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let name = arguments
        .next()
        .unwrap_or_else(|| "minecraft:offset".to_string());
    let world = WorldNoise::new(seed);
    let (low, high) = world.pair();
    println!("factory {low} {high}");
    let source = world.source(&name);
    let (first, second) = source.forks();
    println!("fork1 {} {}", first.0, first.1);
    println!("fork2 {} {}", second.0, second.1);
    for index in [-3, -2, -1] {
        let stream = source.octave_stream(first, index);
        let (low, high) = stream.state();
        println!("octave{index} {low} {high}");
    }
}
