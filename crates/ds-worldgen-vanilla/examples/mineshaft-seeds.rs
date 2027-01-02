//! Which chunks the mineshaft placement puts a start in.
//!
//! The game's mineshaft set is `random_spread` with spacing 1 and separation 0, so every chunk is a candidate and the
//! frequency alone decides: a `WorldgenRandom` over a `LegacyRandomSource` seeded with `setLargeFeatureSeed` from the
//! world seed and the chunk, then one `nextDouble` against 0.004.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example mineshaft-seeds -- <seed> <radius>
//!
//! A hit here is a candidate, not a structure: the biome test and the piece builder come after, and the answer key
//! is what says whether a candidate became a start.

use ds_noise::legacy::LegacyRandom;

/// The frequency the mineshaft structure set carries.
const FREQUENCY: f64 = 0.004;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(seed) = arguments.next().and_then(|value| value.parse::<i64>().ok()) else {
        eprintln!("usage: mineshaft-seeds <seed> <radius>");
        return;
    };
    let radius: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(16);
    let mut passing = Vec::new();
    for chunk_x in -radius..=radius {
        for chunk_z in -radius..=radius {
            let mut random = LegacyRandom::new(0);
            random.set_large_feature_seed(seed, chunk_x, chunk_z);
            if random.next_double() < FREQUENCY {
                passing.push((chunk_x, chunk_z));
            }
        }
    }
    let side = u32::try_from(radius * 2 + 1).expect("a sane radius");
    println!(
        "{} of {} chunks pass the frequency in a {side} by {side} window: {passing:?}",
        passing.len(),
        side * side
    );
}
