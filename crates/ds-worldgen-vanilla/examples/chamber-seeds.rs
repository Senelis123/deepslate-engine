//! Find seeds whose trial-chamber grid puts several starts close together, so a second answer key can hold more than
//! one chamber.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example chamber-seeds -- [radius] [wanted]
//!
//! The grid only decides which chunk a cell picks; whether a start survives the biome test and the jigsaw is the
//! structure stage's business, so a hit here is a candidate and the structures example has to confirm it.

use ds_worldgen_vanilla::structure::Grid;

fn main() {
    let radius: i32 = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(16);
    let wanted: usize = std::env::args()
        .nth(2)
        .and_then(|value| value.parse().ok())
        .unwrap_or(2);
    let limit: usize = std::env::args()
        .nth(3)
        .and_then(|value| value.parse().ok())
        .unwrap_or(12);
    // The trial_chambers structure set: spacing 34, separation 12, salt 94251327.
    let grid = Grid {
        spacing: 34,
        separation: 12,
        salt: 94_251_327,
    };
    let mut found = 0;
    for seed in 1..=5_000_i64 {
        let mut starts: Vec<[i32; 2]> = Vec::new();
        for chunk_x in -radius..=radius {
            for chunk_z in -radius..=radius {
                if grid.is_structure_chunk(seed, chunk_x, chunk_z) {
                    starts.push([chunk_x, chunk_z]);
                }
            }
        }
        if starts.len() >= wanted {
            println!("{seed}: {} starts {starts:?}", starts.len());
            found += 1;
            if found >= limit {
                return;
            }
        }
    }
}
