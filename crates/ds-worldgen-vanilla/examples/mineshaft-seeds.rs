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
    // A chunk's room box, drawn the way the structure draws it: the same large-feature seed, one nextDouble thrown
    // away, then the three spans.
    if let Ok(chunk) = std::env::var("DS_MINESHAFT_CHUNK") {
        let parts: Vec<i32> = chunk
            .split(',')
            .filter_map(|part| part.trim().parse().ok())
            .collect();
        if let [chunk_x, chunk_z] = parts.as_slice() {
            let mut random = LegacyRandom::new(0);
            random.set_large_feature_seed(seed, *chunk_x, *chunk_z);
            let thrown = random.next_double();
            // The box is inclusive at both ends: the game writes its far corner as `west + 7 + rand(6)`.
            let far_x = 7 + random.next_int_bounded(6);
            let far_y = 4 + random.next_int_bounded(6);
            let far_z = 7 + random.next_int_bounded(6);
            println!(
                "chunk ({chunk_x},{chunk_z}): first double {thrown}, room box {} 50 {} to {} {} {} before the move",
                chunk_x * 16 + 2,
                chunk_z * 16 + 2,
                chunk_x * 16 + 2 + far_x,
                50 + far_y,
                chunk_z * 16 + 2 + far_z
            );
        }
    }
    // One mineshaft, piece by piece, in the order the game adds them.
    if let Ok(chunk) = std::env::var("DS_MINESHAFT_START") {
        let parts: Vec<i32> = chunk
            .split(',')
            .filter_map(|part| part.trim().parse().ok())
            .collect();
        if let [chunk_x, chunk_z] = parts.as_slice() {
            match ds_worldgen_vanilla::structure::mineshaft::start_for(seed, (*chunk_x, *chunk_z)) {
                Some(mineshaft) => {
                    println!(
                        "start ({chunk_x},{chunk_z}): {} pieces",
                        mineshaft.pieces.len()
                    );
                    for piece in &mineshaft.pieces {
                        println!(
                            "  {:?} {} {} {} {} {} {} depth {} rails {} spider {} sections {} two {} {}",
                            piece.kind,
                            piece.bbox.min_x,
                            piece.bbox.min_y,
                            piece.bbox.min_z,
                            piece.bbox.max_x,
                            piece.bbox.max_y,
                            piece.bbox.max_z,
                            piece.depth,
                            piece.has_rails,
                            piece.spider_corridor,
                            piece.sections,
                            piece.two_floored,
                            piece.orientation.name()
                        );
                    }
                }
                None => println!("start ({chunk_x},{chunk_z}): none"),
            }
        }
    }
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
