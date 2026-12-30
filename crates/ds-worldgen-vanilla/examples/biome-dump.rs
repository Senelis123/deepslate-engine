//! Print the biome our parameter list picks at a list of positions.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example biome-dump -- \
//!            <parameters json> <positions file>
//!
//! Each line of the positions file is `temperature humidity continentalness erosion depth weirdness`, in the
//! game's unquantized climate units. The dump the game writes is quantized, so the axes are quantized here the
//! same way before the comparison, which is the whole point: a biome is chosen on the quantized values.

use std::path::PathBuf;

use ds_worldgen_vanilla::climate::{TargetPoint, load_parameter_list, nearest_biome, quantize};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(parameters), Some(positions)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: biome-dump <parameters json> <positions file>");
        return;
    };
    let entries = load_parameter_list(&PathBuf::from(parameters)).expect("the parameter list");
    let text = std::fs::read_to_string(&positions).expect("the positions file");
    for line in text.lines() {
        let numbers: Vec<f32> = line
            .split_whitespace()
            .filter_map(|part| part.parse().ok())
            .collect();
        if numbers.len() < 6 {
            continue;
        }
        let target = TargetPoint::new(
            quantize(numbers[0]),
            quantize(numbers[1]),
            quantize(numbers[2]),
            quantize(numbers[3]),
            quantize(numbers[4]),
            quantize(numbers[5]),
        );
        match nearest_biome(&entries, &target) {
            Some(entry) => println!("biome {} {}", entry.biome, line.trim()),
            None => println!("biome none {}", line.trim()),
        }
    }
}
