//! MD5 against the RFC's own vectors, and the generator's own properties.
//!
//! A hand-written MD5 is only trustworthy if it reproduces the published digests, and a generator is only useful
//! if it is deterministic and does not repeat. Neither test says the game's noise matches; that is the surface
//! comparison's job.

use ds_noise::md5::digest;
use ds_noise::xoroshiro::Xoroshiro;

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[test]
fn md5_matches_the_published_vectors() {
    assert_eq!(hex(&digest(b"")), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(hex(&digest(b"a")), "0cc175b9c0f1b6a831c399e269772661");
    assert_eq!(hex(&digest(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        hex(&digest(b"message digest")),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );
    assert_eq!(
        hex(&digest(b"abcdefghijklmnopqrstuvwxyz")),
        "c3fcd3d76192e4007dfb496cca67e13b"
    );
    // A string longer than one block, which is where padding bugs show up.
    assert_eq!(
        hex(&digest(
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
        )),
        "d174ab98d277d9f5a5611c2c9f419d9f"
    );
    assert_eq!(
        hex(&digest(
            b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
        )),
        "57edf4a22be3c955ac49da2e2107b67a"
    );
}

#[test]
fn the_generator_is_deterministic_and_does_not_repeat_itself() {
    let mut first = Xoroshiro::new(0x0123_4567_89ab_cdef, 0x0fed_cba9_8765_4321);
    let mut second = Xoroshiro::new(0x0123_4567_89ab_cdef, 0x0fed_cba9_8765_4321);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..10_000 {
        let value = first.next_long();
        assert_eq!(
            value,
            second.next_long(),
            "the same seed must give the same stream"
        );
        assert!(
            seen.insert(value),
            "a 64-bit stream should not repeat within ten thousand draws"
        );
    }
}

#[test]
fn doubles_stay_inside_the_unit_interval_and_bounds_are_respected() {
    let mut generator = Xoroshiro::new(1, 2);
    let mut lowest = 1.0_f64;
    let mut highest = 0.0_f64;
    for _ in 0..20_000 {
        let value = generator.next_double();
        assert!(
            (0.0..1.0).contains(&value),
            "a double outside [0, 1): {value}"
        );
        lowest = lowest.min(value);
        highest = highest.max(value);
    }
    assert!(
        lowest < 0.01 && highest > 0.99,
        "the stream should cover the interval: {lowest}..{highest}"
    );

    let mut counts = [0_usize; 7];
    for _ in 0..70_000 {
        counts[generator.next_int(7) as usize] += 1;
    }
    assert!(
        counts.iter().all(|count| *count > 9_000),
        "every value in a small bound should appear: {counts:?}"
    );
}

#[test]
fn an_all_zero_seed_is_replaced_rather_than_sticking() {
    let mut generator = Xoroshiro::new(0, 0);
    let first = generator.next_long();
    let second = generator.next_long();
    assert_ne!(first, 0);
    assert_ne!(first, second);
}
#[test]
fn the_vanilla_field_is_deterministic_bounded_and_continuous() {
    use ds_noise::vanilla::VanillaField;

    let build = || {
        let mut stream = Xoroshiro::new(0x1111_2222_3333_4444, 0x5555_6666_7777_8888);
        VanillaField::new(&mut stream)
    };
    let field = build();
    let same = build();
    let mut lowest = f32::INFINITY;
    let mut highest = f32::NEG_INFINITY;
    for index in 0..2_000 {
        let x = f64::from(index) * 0.37;
        let value = field.get(x, x * 0.5, x * 0.25);
        assert_eq!(
            value,
            same.get(x, x * 0.5, x * 0.25),
            "the same seed must give the same field"
        );
        lowest = lowest.min(value);
        highest = highest.max(value);
    }
    assert!(
        lowest > -1.0 && highest < 1.0,
        "values ran from {lowest} to {highest}"
    );
    assert!(
        highest - lowest > 0.2,
        "the field should vary: {lowest}..{highest}"
    );

    let mut other_stream = Xoroshiro::new(0x1111_2222_3333_4445, 0x5555_6666_7777_8888);
    let other = VanillaField::new(&mut other_stream);
    assert_ne!(field.get(1.5, 2.5, 3.5), other.get(1.5, 2.5, 3.5));

    let mut worst = 0.0_f32;
    let mut x = 0.0;
    let mut previous = field.get(x, 0.5, 0.5);
    while x < 10.0 {
        x += 0.001;
        let value = field.get(x, 0.5, 0.5);
        worst = worst.max((value - previous).abs());
        previous = value;
    }
    assert!(
        worst < 0.02,
        "largest step over a thousandth of a block: {worst}"
    );
}

fn octave_fields(
    world: &ds_noise::seed::WorldNoise,
    name: &str,
    index: i32,
) -> (
    ds_noise::vanilla::VanillaField,
    ds_noise::vanilla::VanillaField,
) {
    let source = world.source(name);
    let (first, second) = source.forks();
    let mut first_stream = source.octave_stream(first, index);
    let mut second_stream = source.octave_stream(second, index);
    (
        ds_noise::vanilla::VanillaField::new(&mut first_stream),
        ds_noise::vanilla::VanillaField::new(&mut second_stream),
    )
}

#[test]
fn the_seed_chain_is_a_function_of_the_world_seed_and_the_name() {
    use ds_noise::seed::WorldNoise;

    let world = WorldNoise::new(1234);
    let (first_a, second_a) = octave_fields(&world, "minecraft:offset", 0);
    let (first_b, second_b) = octave_fields(&world, "minecraft:offset", 0);
    assert_eq!(
        first_a.get(1.5, 2.5, 3.5),
        first_b.get(1.5, 2.5, 3.5),
        "the same request is the same field"
    );
    assert_eq!(second_a.get(1.5, 2.5, 3.5), second_b.get(1.5, 2.5, 3.5));

    // The two fields of one octave are different fields, or the pairing would do nothing.
    assert_ne!(first_a.get(1.5, 2.5, 3.5), second_a.get(1.5, 2.5, 3.5));

    // A different noise name, a different octave, and a different world seed are three different fields.
    let (other_name, _) = octave_fields(&world, "minecraft:continentalness", 0);
    assert_ne!(first_a.get(1.5, 2.5, 3.5), other_name.get(1.5, 2.5, 3.5));
    let (other_octave, _) = octave_fields(&world, "minecraft:offset", 1);
    assert_ne!(first_a.get(1.5, 2.5, 3.5), other_octave.get(1.5, 2.5, 3.5));
    let (other_world, _) = octave_fields(&WorldNoise::new(1235), "minecraft:offset", 0);
    assert_ne!(first_a.get(1.5, 2.5, 3.5), other_world.get(1.5, 2.5, 3.5));
}

#[test]
fn a_whole_noise_stack_matches_the_game_at_fixed_points() {
    // These three values were printed by the game's own `NormalNoise` for the world seed 430752881 and the
    // pack's `minecraft:offset` definition, built through the same chain we build it through: the seed
    // upgrade, the world fork, the field's own stream, its two forks, and the octave streams. They are the
    // whole stack, not one layer, so they pin the composition as well as the field: the octave amplitudes,
    // the pairing constant on the second field's frequency, and the single-precision sum.
    use ds_noise::seed::{NoiseDefinition, VanillaNoise, WorldNoise};

    let definition = NoiseDefinition {
        base_octave: -3,
        base_amplitude: 0.938_173_258_775_100_5,
        octave_count: 4,
        amplitude_modifiers: vec![1.0, 1.0, 1.0, 0.0],
    };
    let noise = VanillaNoise::new(
        &WorldNoise::new(430_752_881),
        "minecraft:offset",
        &definition,
    );
    assert_eq!(
        noise.layers(),
        6,
        "the zero-amplitude octave is not built at all"
    );
    for ((x, y, z), expected) in [
        ((1.5, 2.5, 3.5), -0.122_014_1_f32),
        ((0.0, 0.0, 0.0), -0.067_661_18_f32),
        ((123.25, 64.5, -77.75), 0.222_310_16_f32),
    ] {
        assert_eq!(noise.at(x, y, z), expected, "at {x},{y},{z}");
    }
}

#[test]
fn the_blended_noise_matches_the_game_at_fixed_points() {
    // The game's own `BlendedNoise` for world seed 430752881 and the overworld's parameters, at the same four
    // points the router comparison uses. These pin the three stacks' seeds and order, the amplitude and
    // frequency ramp, and the smear: the smear snaps the position for the gradients only, while the
    // interpolation keeps the true fraction, which is the detail that decides whether the field is the game's.
    use ds_noise::blended::{BlendParameters, BlendedNoise};
    use ds_noise::seed::WorldNoise;

    let parameters = BlendParameters {
        xz_scale: 0.25,
        y_scale: 0.125,
        xz_factor: 80.0,
        y_factor: 160.0,
        smear_scale_multiplier: 8.0,
    };
    let noise = BlendedNoise::new(&WorldNoise::new(430_752_881), parameters);
    for ((x, y, z), expected) in [
        ((0.0, 64.0, 0.0), -0.196_660_1_f32),
        ((0.0, 0.0, 0.0), -0.066_312_67_f32),
        ((16.0, 100.0, -32.0), -0.079_534_76_f32),
        ((-100.0, 40.0, 250.0), 0.102_928_91_f32),
    ] {
        assert_eq!(noise.at(x, y, z), expected, "at {x},{y},{z}");
    }
}
