//! Print the End's island density at fixed points, for comparing against the game.
//!
//! Usage: `cargo run -q -p ds-noise --example end_islands -- <world seed>`

use ds_noise::end_islands::EndIslands;

fn main() {
    let seed: i64 = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let islands = EndIslands::new(seed);
    for (x, z) in [(0.0, 0.0), (16.0, -32.0), (-100.0, 250.0), (100.0, 100.0)] {
        println!("{x} {z} {}", islands.at(x, z));
    }
}
