//! Light tests. The important one is not "does it look right" but "does an incremental relight equal a
//! full recompute after arbitrary changes", because that is the property a server depends on and the one
//! that silently breaks.

use ds_light::{AIR, GLASS, HEIGHT, LAMP, LightWorld, STONE};

fn flat_world() -> LightWorld {
    let mut world = LightWorld::new(1, 1);
    world.fill((0, 0, 0), (15, 8, 15), STONE);
    world.full_relight();
    world
}

#[test]
fn open_sky_is_full_light_and_the_ground_is_dark_under_it() {
    let world = flat_world();
    assert_eq!(world.sky(3, HEIGHT - 1, 3), 15);
    assert_eq!(
        world.sky(3, 9, 3),
        15,
        "the block above the floor sees the sky"
    );
    assert_eq!(
        world.sky(3, 8, 3),
        0,
        "the floor block itself holds no light"
    );
    assert_eq!(world.sky(3, 0, 3), 0, "below the floor is dark");
}

#[test]
fn a_roof_casts_a_shadow_that_fades_sideways() {
    let mut world = flat_world();
    world.fill((2, 20, 2), (6, 20, 6), STONE);
    world.full_relight();
    assert_eq!(world.sky(1, 19, 4), 15, "outside the roof is open sky");
    // Under a small roof the light comes in from the open sides, one level per block: a five-wide roof
    // leaves the centre at 12. That is the correct answer, and it is why a wide roof is what actually
    // makes a room dark.
    assert_eq!(
        world.sky(2, 19, 4),
        14,
        "one block in from the edge loses one level"
    );
    assert_eq!(world.sky(3, 19, 4), 13);
    assert_eq!(world.sky(4, 19, 4), 12);
    assert!(world.sky(4, 19, 4) < 15);
}

#[test]
fn a_lamp_lights_its_neighbourhood_and_stone_stops_it() {
    let mut world = flat_world();
    // A sealed stone room from 6..10, with a lamp inside at 8,11,8.
    world.fill((6, 9, 6), (10, 13, 10), STONE);
    world.fill((7, 10, 7), (9, 12, 9), AIR);
    world.set_block_silently(8, 11, 8, LAMP);
    world.full_relight();

    assert_eq!(world.block_light(8, 11, 8), 15, "the lamp itself");
    assert_eq!(world.block_light(7, 11, 8), 14, "one step from the lamp");
    assert_eq!(world.sky(8, 11, 8), 0, "a sealed room has no sky light");
    assert_eq!(
        world.block_light(5, 11, 8),
        0,
        "light must not pass through the wall"
    );
    assert_eq!(world.block_light(11, 11, 8), 0);
    assert_eq!(world.block_light(8, 14, 8), 0);
}

#[test]
fn glass_passes_light_and_stone_does_not() {
    let mut world = flat_world();
    world.set_block_silently(4, 9, 4, GLASS);
    world.set_block_silently(6, 9, 4, LAMP);
    world.full_relight();
    assert!(world.block_light(5, 9, 4) > 0);
    assert!(world.sky(4, 9, 4) > 0, "glass is transparent");
}

#[test]
fn an_incremental_relight_equals_a_full_one_after_random_changes() {
    let mut incremental = flat_world();
    let mut state: u64 = 0x1234_5678_9abc_def0;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as i32
    };
    for step in 0..400 {
        let x = next().rem_euclid(16);
        let z = next().rem_euclid(16);
        let y = next().rem_euclid(HEIGHT);
        let block = match next().rem_euclid(4) {
            0 => AIR,
            1 => STONE,
            2 => GLASS,
            _ => LAMP,
        };
        incremental.set_block(x, y, z, block);
        if step % 40 == 39 {
            let mut full = incremental.clone();
            full.full_relight();
            assert_eq!(
                incremental.light_hash(),
                full.light_hash(),
                "incremental and full relight diverged at step {step} after placing {block} at {x},{y},{z}"
            );
        }
    }
}

#[test]
fn opening_and_closing_a_hole_returns_to_the_same_light() {
    let mut world = flat_world();
    world.fill((2, 20, 2), (6, 20, 6), STONE);
    world.full_relight();
    let roofed = world.light_hash();
    world.set_block(4, 20, 4, AIR);
    assert_eq!(
        world.sky(4, 19, 4),
        15,
        "a shaft straight down stays at full sky light"
    );
    assert_eq!(world.sky(4, 9, 4), 15);
    world.set_block(4, 20, 4, STONE);
    assert_eq!(
        world.light_hash(),
        roofed,
        "closing the hole did not restore the original light"
    );
}

#[test]
fn removing_a_lamp_darkens_everything_it_lit() {
    let mut world = flat_world();
    world.set_block(8, 10, 8, LAMP);
    assert!(world.block_light(9, 10, 8) > 0);
    world.set_block(8, 10, 8, AIR);
    for x in 0..16 {
        for z in 0..16 {
            assert_eq!(world.block_light(x, 10, z), 0, "leftover light at {x},{z}");
        }
    }
}

#[test]
fn placing_outside_the_world_is_a_no_op() {
    let mut world = flat_world();
    let before = world.light_hash();
    world.set_block(-1, 10, 0, LAMP);
    world.set_block(16, 10, 0, LAMP);
    world.set_block(0, HEIGHT, 0, LAMP);
    assert_eq!(
        world.light_hash(),
        before,
        "a block outside the world changed the light"
    );
    assert_eq!(world.block_light(0, 10, 0), 0);
}
