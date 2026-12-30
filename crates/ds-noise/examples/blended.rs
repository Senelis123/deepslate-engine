//! Print the blended noise's values at fixed points, so the game's own can be compared against it.
//!
//! Usage: cargo run -q -p ds-noise --example blended -- <world seed>

use ds_noise::blended::{BlendParameters, BlendedNoise};
use ds_noise::seed::WorldNoise;

fn main() {
    let seed: i64 = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let parameters = BlendParameters {
        xz_scale: 0.25,
        y_scale: 0.125,
        xz_factor: 80.0,
        y_factor: 160.0,
        smear_scale_multiplier: 8.0,
    };
    let noise = BlendedNoise::new(&WorldNoise::new(seed), parameters);
    for (x, y, z) in [
        (0.0, 64.0, 0.0),
        (0.0, 0.0, 0.0),
        (16.0, 100.0, -32.0),
        (-100.0, 40.0, 250.0),
    ] {
        println!("{}", noise.at(x, y, z));
    }
}
