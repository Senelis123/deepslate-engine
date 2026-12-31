//! Print the seeds and draws a chunk's features start from, so they can be held against the game's own.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example seed-probe -- <world seed>
//!
//! The values this prints are the ones `SeedProbe.java` prints from the game's classes; the two should agree
//! digit for digit, and when they do not, this is where the difference is.

use ds_noise::xoroshiro::{WorldgenRandom, Xoroshiro};

fn main() {
    let seed: i64 = std::env::args()
        .nth(1)
        .expect("a world seed")
        .parse()
        .expect("a number");
    let mut source = Xoroshiro::from_seed(seed);
    println!(
        "first two longs {} {}",
        source.next_long() as i64,
        source.next_long() as i64
    );
    for chunk_x in 0..=1_i64 {
        let mut random = WorldgenRandom::new(seed);
        let first = random.next_long() | 1;
        let second = random.next_long() | 1;
        let block_x = chunk_x * 16;
        let block_z = 0_i64;
        let decoration = (block_x * first + block_z * second) ^ seed;
        println!("decoration chunk {chunk_x} = {decoration}");
        for (index, step) in [(0_i64, 0_i64), (3, 6)] {
            let mut feature = WorldgenRandom::new(decoration + index + 10_000 * step);
            println!(
                "  feature {index},{step} nextFloat {} nextInt16 {}",
                feature.next_float(),
                feature.next_int_bounded(16)
            );
        }
    }
}
