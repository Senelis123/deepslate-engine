//! The primitive's properties: deterministic, continuous, bounded, and shaped by its octaves.
//!
//! These are properties of the implementation, not a comparison with the game. Nothing here says the field is
//! the game's field; that needs the game's seed derivation, which this crate does not reproduce.

use ds_noise::{Lattice, NormalNoise, Perlin};

#[test]
fn the_same_seed_gives_the_same_field() {
    let first = Perlin::new(0x1234_5678);
    let second = Perlin::new(0x1234_5678);
    let other = Perlin::new(0x1234_5679);
    for index in 0..64 {
        let x = f64::from(index) * 0.37;
        let y = f64::from(index) * 0.11;
        let z = f64::from(index) * 0.53;
        assert_eq!(first.at(x, y, z), second.at(x, y, z));
    }
    assert_ne!(
        first.at(1.5, 2.5, 3.5),
        other.at(1.5, 2.5, 3.5),
        "a different seed is a different field"
    );
}

#[test]
fn the_lattice_is_a_permutation_of_every_index() {
    let lattice = Lattice::from_seed(7);
    // Every hash lands inside the table, and the hash of a lattice point is stable.
    for x in -300..300 {
        for z in -3..3 {
            let _ = lattice.hash(x, 0, z);
        }
    }
    // The doubled table means a hash is always in range, and every index is reachable.
    let mut counts = [0_usize; 256];
    for x in 0..256 {
        counts[lattice.hash(x, 0, 0) % 256] += 1;
    }
    assert!(
        counts.iter().all(|count| *count > 0),
        "every index is reachable"
    );
    for x in 0..300 {
        assert!(
            lattice.hash(x, x, x) < 512,
            "a hash is always inside the table"
        );
    }
}

#[test]
fn values_stay_in_range() {
    let perlin = Perlin::new(99);
    let mut lowest = f64::INFINITY;
    let mut highest = f64::NEG_INFINITY;
    for index in 0..20_000 {
        let x = f64::from(index) * 0.017;
        let value = perlin.at(x, x * 0.31, x * 0.77);
        lowest = lowest.min(value);
        highest = highest.max(value);
    }
    assert!(
        lowest > -1.5,
        "the field should not run away downwards, saw {lowest}"
    );
    assert!(
        highest < 1.5,
        "the field should not run away upwards, saw {highest}"
    );
    assert!(
        highest - lowest > 0.2,
        "the field should vary, saw a range of {}",
        highest - lowest
    );
}

#[test]
fn the_field_is_continuous_across_lattice_cells() {
    // A step of a thousandth of a block must not jump: terrain is built from this, and a discontinuity would
    // be a wall in the world.
    let perlin = Perlin::new(5);
    let mut worst = 0.0_f64;
    let mut x = 0.0;
    let mut previous = perlin.at(x, 0.5, 0.5);
    while x < 20.0 {
        x += 0.001;
        let value = perlin.at(x, 0.5, 0.5);
        worst = worst.max((value - previous).abs());
        previous = value;
    }
    assert!(
        worst < 0.02,
        "the largest step over a thousandth of a block was {worst}"
    );
}

#[test]
fn a_stack_of_octaves_is_normalised_and_shaped_by_its_amplitudes() {
    let single = NormalNoise::new(11, 0, &[1.0]);
    assert_eq!(single.octaves(), 1);
    let stacked = NormalNoise::new(11, 0, &[1.0, 0.5, 0.25]);
    assert_eq!(stacked.octaves(), 3);

    let mut highest = 0.0_f64;
    for index in 0..5_000 {
        let x = f64::from(index) * 0.013;
        highest = highest.max(stacked.at(x, 0.5, 0.5).abs());
    }
    assert!(
        highest <= 1.0 + 1e-9,
        "a normalised stack stays inside the range, saw {highest}"
    );

    // The first octave dominates: with a large first amplitude the stack is close to that octave alone.
    let dominated = NormalNoise::new(11, 0, &[1000.0, 1.0]);
    let single = NormalNoise::new(11, 0, &[1000.0]);
    let mut difference = 0.0_f64;
    for index in 0..200 {
        let x = f64::from(index) * 0.1;
        difference += (dominated.at(x, 0.5, 0.5) - single.at(x, 0.5, 0.5)).abs();
    }
    assert!(
        difference / 200.0 < 0.01,
        "a dominant octave should dominate, mean difference {difference}"
    );
}

#[test]
fn a_starting_octave_scales_the_field() {
    let coarse = NormalNoise::new(3, 0, &[1.0]);
    let fine = NormalNoise::new(3, 3, &[1.0]);
    let mut coarse_change = 0.0;
    let mut fine_change = 0.0;
    for index in 0..200 {
        let a = f64::from(index) * 0.1;
        let b = a + 0.1;
        coarse_change += (coarse.at(a, 0.0, 0.0) - coarse.at(b, 0.0, 0.0)).abs();
        fine_change += (fine.at(a, 0.0, 0.0) - fine.at(b, 0.0, 0.0)).abs();
    }
    assert!(
        fine_change > coarse_change * 2.0,
        "a higher starting octave varies faster"
    );
}
