//! The entity model, checked: the registry against the game's own dump, the arena against stale handles,
//! the physics against a measurement taken from a running server, and the damage against the game's formulas.

use std::path::PathBuf;

use ds_entity::{
    Aabb, BlockWorld, DamageSource, DamageType, EntityRegistry, EntityStore, FlatWorld, Health,
    Movement, PhysicsProfile, SolidBlocks, Vec3, after_armor, apply_damage, entity_from_nbt,
    entity_to_nbt, fall_damage, tick_store,
};

/// A small registry written in the probe's own format, so the tests that do not need the game's data do not
/// need the game's data.
fn test_registry() -> EntityRegistry {
    EntityRegistry::parse(
        "category\tmonster\tmax_per_chunk=70\tno_despawn_distance=32\tdespawn_distance=128\tis_friendly=false\tis_persistent=false\n\
         category\tcreature\tmax_per_chunk=10\tno_despawn_distance=32\tdespawn_distance=128\tis_friendly=true\tis_persistent=false\n\
         category\tmisc\tmax_per_chunk=-1\tno_despawn_distance=32\tdespawn_distance=128\tis_friendly=true\tis_persistent=true\n\
         entity\tminecraft:armor_stand\tid=0\tcategory=misc\twidth=0.5\theight=1.975\tfire_immune=false\tsummonable=true\tserializable=true\ttracking_range=10\tattributes=4\tminecraft:max_health=20.0\tminecraft:gravity=0.08\tminecraft:movement_speed=0.7\tminecraft:jump_strength=0.41999998688697815\n\
         entity\tminecraft:cow\tid=1\tcategory=creature\twidth=0.9\theight=1.4\tfire_immune=false\tsummonable=true\tserializable=true\ttracking_range=10\tattributes=3\tminecraft:max_health=10.0\tminecraft:gravity=0.08\tminecraft:safe_fall_distance=3.0\n\
         entity\tminecraft:zombie\tid=2\tcategory=monster\twidth=0.6\theight=1.95\tfire_immune=false\tsummonable=true\tserializable=true\ttracking_range=8\tattributes=3\tminecraft:max_health=20.0\tminecraft:gravity=0.08\tminecraft:armor=2.0",
    )
    .expect("the test registry parses")
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1")
}

#[test]
fn the_registry_parses_the_probe_format() {
    let registry = test_registry();
    assert_eq!(registry.len(), 3);
    let zombie = registry.kind("minecraft:zombie").expect("zombie");
    let entity = registry.get(zombie).expect("the type");
    assert!((entity.width - 0.6).abs() < 1e-6);
    assert!((entity.height - 1.95).abs() < 1e-6);
    assert_eq!(registry.kind_lenient("zombie"), Some(zombie));
    assert_eq!(registry.max_health(zombie), Some(20.0));
    let category = registry.category_of(zombie).expect("a category");
    assert_eq!(category.name, "monster");
    assert_eq!(category.max_per_chunk, 70);
}

#[test]
fn a_type_with_no_category_is_rejected() {
    let text = "entity\tminecraft:zombie\tid=0\tcategory=monster\twidth=0.6\theight=1.95\tfire_immune=false\tsummonable=true\tserializable=true\ttracking_range=8\tattributes=0";
    assert!(EntityRegistry::parse(text).is_err());
}

#[test]
fn a_declared_attribute_that_is_missing_is_rejected() {
    let text = "category\tmisc\tmax_per_chunk=1\tno_despawn_distance=32\tdespawn_distance=128\tis_friendly=true\tis_persistent=true\n\
                entity\tminecraft:item\tid=0\tcategory=misc\twidth=0.25\theight=0.25\tfire_immune=false\tsummonable=true\tserializable=true\ttracking_range=6\tattributes=2\tminecraft:max_health=5.0";
    assert!(EntityRegistry::parse(text).is_err());
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-entity-data.sh"]
fn the_registry_matches_the_games_own_entity_types() {
    let registry = EntityRegistry::load(&fixture_dir().join("entity-types.txt"))
        .expect("the entity data is generated");
    assert_eq!(registry.len(), 163, "the game has 163 entity types");
    let zombie = registry.kind("minecraft:zombie").expect("zombie exists");
    let entity = registry.get(zombie).expect("the type");
    assert_eq!(entity.protocol_id, 156);
    assert!((entity.width - 0.6).abs() < 1e-6, "zombie width");
    assert!((entity.height - 1.95).abs() < 1e-6, "zombie height");
    assert_eq!(registry.max_health(zombie), Some(20.0));
    assert_eq!(
        registry.attribute(zombie, "minecraft:armor"),
        Some(2.0),
        "zombies have two armor points in this version"
    );
    // Every protocol id is dense from zero, which is what a network id has to be.
    for (index, entity) in registry.types().iter().enumerate() {
        assert_eq!(
            usize::try_from(entity.protocol_id).expect("a positive id"),
            index,
            "{} is out of order",
            entity.name
        );
    }
}

#[test]
fn a_stale_handle_is_not_a_live_entity() {
    let mut store = EntityStore::new(test_registry());
    let zombie = store
        .spawn_named("zombie", Vec3::new(0.5, 64.0, 0.5))
        .expect("zombie");
    assert!(store.is_alive(zombie));
    assert!(store.despawn(zombie));
    assert!(!store.is_alive(zombie));
    assert_eq!(store.position(zombie), None);
    // The slot is reused, and the old handle must not resolve to the new entity.
    let cow = store
        .spawn_named("cow", Vec3::new(1.5, 64.0, 0.5))
        .expect("cow");
    assert_eq!(cow.index(), zombie.index(), "the slot is reused");
    assert_ne!(
        cow.generation(),
        zombie.generation(),
        "the generation is not"
    );
    assert!(!store.is_alive(zombie), "the old handle stays dead");
    assert!(store.is_alive(cow));
    store.assert_consistent();
}

#[test]
fn the_bounding_box_is_centred_on_the_feet() {
    let mut store = EntityStore::new(test_registry());
    let zombie = store
        .spawn_named("zombie", Vec3::new(0.5, 64.0, 0.5))
        .expect("zombie");
    let bounds = store.bounds(zombie).expect("bounds");
    // The width is the game's `float`, widened, so the halves are not exact decimals.
    assert!((bounds.min.x - 0.2).abs() < 1e-6);
    assert!((bounds.max.x - 0.8).abs() < 1e-6);
    assert!((bounds.min.y - 64.0).abs() < 1e-9);
    assert!((bounds.max.y - 65.95).abs() < 1e-6);
}

#[test]
fn one_tick_of_falling_matches_the_game() {
    // Measured from a frozen 26.4.1 server: an armor stand at rest, one tick later, has Motion.y exactly
    // -0.0784000015258789. That is the gravity attribute (0.08) with the vertical drag (0.98) applied, and
    // it pins both constants at once.
    let registry = test_registry();
    let kind = registry.kind("minecraft:armor_stand").expect("armor stand");
    let profile = PhysicsProfile::from_registry(&registry, kind);
    assert!(
        (profile.gravity - 0.08).abs() < 1e-12,
        "gravity comes from the registry"
    );
    let world = FlatWorld::new(0);
    let body = ds_entity::Body {
        feet: Vec3::new(0.5, 100.5, 0.5),
        velocity: Vec3::ZERO,
        width: 0.5,
        height: 1.975,
        on_ground: false,
        no_gravity: false,
    };
    let result = ds_entity::travel(&body, &Movement::NONE, &profile, &world);
    let expected = -0.078_400_001_525_878_9_f64;
    assert!(
        (result.velocity.y - expected).abs() < 1e-18,
        "vertical velocity {} should be {expected}",
        result.velocity.y
    );
    assert!(
        (result.feet.y - 100.5).abs() < 1e-12,
        "the move happens before gravity"
    );
}

#[test]
fn falling_reaches_the_games_terminal_velocity() {
    let registry = test_registry();
    let kind = registry.kind("minecraft:armor_stand").expect("armor stand");
    let profile = PhysicsProfile::from_registry(&registry, kind);
    // No floor at all: this measures the fall itself, not the landing.
    let world = FlatWorld::new(i32::MIN);
    let mut body = ds_entity::Body {
        feet: Vec3::new(0.5, 300.0, 0.5),
        velocity: Vec3::ZERO,
        width: 0.5,
        height: 1.975,
        on_ground: false,
        no_gravity: false,
    };
    for _ in 0..4000 {
        body = {
            let result = ds_entity::travel(&body, &Movement::NONE, &profile, &world);
            ds_entity::Body {
                feet: result.feet,
                velocity: result.velocity,
                on_ground: result.on_ground,
                ..body
            }
        };
    }
    // v = (v - 0.08) * 0.98 has the fixed point 0.08 * 0.98 / (1 - 0.98) = 3.92.
    assert!(
        (body.velocity.y + 3.92).abs() < 1e-3,
        "terminal velocity {} should be -3.92",
        body.velocity.y
    );
}

#[test]
fn a_falling_body_lands_on_the_floor_and_stops_there() {
    let registry = test_registry();
    let kind = registry.kind("minecraft:armor_stand").expect("armor stand");
    let profile = PhysicsProfile::from_registry(&registry, kind);
    let world = FlatWorld::new(0);
    let mut body = ds_entity::Body {
        feet: Vec3::new(0.5, 10.0, 0.5),
        velocity: Vec3::ZERO,
        width: 0.5,
        height: 1.975,
        on_ground: false,
        no_gravity: false,
    };
    let mut landed = false;
    for _ in 0..4000 {
        let result = ds_entity::travel(&body, &Movement::NONE, &profile, &world);
        body = ds_entity::Body {
            feet: result.feet,
            velocity: result.velocity,
            on_ground: result.on_ground,
            ..body
        };
        if result.on_ground {
            landed = true;
        }
    }
    assert!(landed, "the body reports landing");
    assert!(
        body.feet.y.abs() < 1e-9,
        "it rests on the surface at y = 0, not at {}",
        body.feet.y
    );
    assert!(
        body.velocity.y > -0.08,
        "the resting body is not accelerating"
    );
}

#[test]
fn a_wall_stops_horizontal_movement() {
    let registry = test_registry();
    let kind = registry.kind("minecraft:zombie").expect("zombie");
    let profile = PhysicsProfile::from_registry(&registry, kind);
    let mut world = SolidBlocks::new();
    // A wall at x = 3, from the floor up.
    world.fill((3, 0, -2), (3, 4, 2));
    let mut body = ds_entity::Body {
        feet: Vec3::new(0.5, 0.0, 0.5),
        velocity: Vec3::new(0.5, 0.0, 0.0),
        width: 0.6,
        height: 1.95,
        on_ground: true,
        no_gravity: false,
    };
    let mut hit = false;
    for _ in 0..20 {
        let result = ds_entity::travel(&body, &Movement::NONE, &profile, &world);
        if result.horizontal_collision {
            hit = true;
        }
        body = ds_entity::Body {
            feet: result.feet,
            velocity: result.velocity,
            on_ground: result.on_ground,
            ..body
        };
    }
    assert!(hit, "the wall is hit");
    assert!(
        body.feet.x <= 3.0 - 0.3 + 1e-9,
        "the body stops at the wall, at x = {}",
        body.feet.x
    );
}

#[test]
fn walking_input_moves_the_body_the_way_the_yaw_says() {
    let movement = Movement {
        forward: 1.0,
        strafe: 0.0,
        yaw_degrees: 0.0,
        jumping: false,
        sprinting: false,
    };
    let input = ds_entity::physics::input_vector(&movement, 1.0);
    assert!(input.z > 0.999, "yaw 0 walks towards positive z");
    let turned = Movement {
        yaw_degrees: 90.0,
        ..movement
    };
    let input = ds_entity::physics::input_vector(&turned, 1.0);
    assert!(input.x < -0.999, "yaw 90 walks towards negative x");
}

#[test]
fn armor_reduces_damage_the_way_the_game_does() {
    // CombatRules.getDamageAfterAbsorb: 20 armor and no toughness against 10 damage leaves 4, because the
    // absorbed part is clamp(20 - 10/2, 20*0.2, 20) = 15 and 10 * (1 - 15/25) = 4.
    assert!((after_armor(10.0, 20.0, 0.0) - 4.0).abs() < 1e-5);
    // No armor at all leaves the damage alone.
    assert!((after_armor(10.0, 0.0, 0.0) - 10.0).abs() < 1e-5);
    // The minimum ratio means a big hit still meets 20% of the armor.
    let reduced = after_armor(100.0, 20.0, 0.0);
    assert!(reduced > 0.0 && reduced < 100.0);
}

#[test]
fn fall_damage_is_whole_points_beyond_the_safe_distance() {
    assert!((fall_damage(3.0, 3.0, 1.0)).abs() < 1e-6);
    assert!((fall_damage(4.9, 3.0, 1.0) - 1.0).abs() < 1e-6);
    assert!((fall_damage(20.0, 3.0, 1.0) - 17.0).abs() < 1e-6);
}

#[test]
fn absorption_takes_damage_before_health_does() {
    let mut health = Health::new(20.0);
    health.set_absorption(4.0);
    let outcome = health.apply(DamageSource::new(DamageType::Fall, 10.0));
    assert!((outcome.absorbed - 4.0).abs() < 1e-6);
    assert!((outcome.applied - 6.0).abs() < 1e-6);
    assert!((health.current() - 14.0).abs() < 1e-6);
    assert!((health.absorption()).abs() < 1e-6);
    assert!(!outcome.died);
}

#[test]
fn a_hit_that_empties_health_kills() {
    let mut health = Health::new(10.0);
    let outcome = health.apply(DamageSource::new(DamageType::Void, 12.0));
    assert!(outcome.died);
    assert!(health.is_dead());
}

#[test]
fn a_saved_entity_reads_back_the_same() {
    let registry = test_registry();
    let kind = registry.kind("minecraft:zombie").expect("zombie");
    let saved = ds_entity::SavedEntity {
        kind,
        feet: Vec3::new(12.5, 64.0, -3.5),
        velocity: Vec3::new(0.0, -0.078_400_001_525_878_9, 0.25),
        yaw: 90.0,
        pitch: 12.5,
        health: Some(17.5),
        absorption: 2.0,
        fall_distance: 4.25,
        hurt_time: 3,
        fire_ticks: 0,
        air: 300,
        on_ground: false,
        no_gravity: false,
    };
    let tag = entity_to_nbt(&registry, &saved);
    let back = entity_from_nbt(&registry, &tag).expect("the tag reads back");
    assert_eq!(back, saved);
}

#[test]
fn a_tag_naming_an_unknown_type_is_an_error() {
    let registry = test_registry();
    let mut compound = std::collections::BTreeMap::new();
    compound.insert(
        "id".to_string(),
        ds_nbt::Tag::String("minecraft:endermite".to_string()),
    );
    compound.insert(
        "Pos".to_string(),
        ds_nbt::Tag::List(vec![
            ds_nbt::Tag::Double(0.0),
            ds_nbt::Tag::Double(0.0),
            ds_nbt::Tag::Double(0.0),
        ]),
    );
    let tag = ds_nbt::Tag::Compound(compound);
    assert!(entity_from_nbt(&registry, &tag).is_err());
}

#[test]
fn a_tick_falls_lands_and_takes_fall_damage() {
    let registry = test_registry();
    let cow_kind = registry.kind("minecraft:cow").expect("cow");
    let mut store = EntityStore::new(registry);
    // Ten blocks up: seven points of fall damage against a cow's ten, so it survives and can be read.
    let cow = store.spawn(cow_kind, Vec3::new(0.5, 10.0, 0.5));
    let world = FlatWorld::new(0);
    let mut total = ds_entity::TickStats::default();
    for _ in 0..120 {
        let stats = tick_store(&mut store, &world, &|_| Movement::NONE);
        total.ticked += stats.ticked;
        total.landed += stats.landed;
        total.fall_damage_tenths += stats.fall_damage_tenths;
        if stats.landed > 0 {
            break;
        }
    }
    assert!(total.landed > 0, "the cow lands");
    assert_eq!(
        total.fall_damage_tenths, 70,
        "ten blocks of fall is seven points"
    );
    let health = store
        .state(cow)
        .and_then(|state| state.health)
        .expect("health");
    assert!(
        (health.current() - 3.0).abs() < 1e-4,
        "10 - 7 = 3 health left"
    );
    assert!(store.on_ground(cow));
}

#[test]
fn a_tick_is_deterministic() {
    let registry = test_registry();
    let kind = registry.kind("minecraft:armor_stand").expect("armor stand");
    let world = FlatWorld::new(0);
    let run = || {
        let mut store = EntityStore::new(test_registry());
        for i in 0..8 {
            store.spawn(kind, Vec3::new(f64::from(i), 20.0, 0.5));
        }
        for _ in 0..40 {
            tick_store(&mut store, &world, &|_| Movement::NONE);
        }
        store
            .ids()
            .into_iter()
            .map(|id| store.position(id).expect("a live position"))
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run(), "the same world ticks to the same numbers");
}

#[test]
fn the_invulnerability_window_stops_a_second_hit() {
    let mut store = EntityStore::new(test_registry());
    let kind = store.registry().kind("minecraft:cow").expect("cow");
    let cow = store.spawn(kind, Vec3::new(0.5, 64.0, 0.5));
    let mut stats = ds_entity::TickStats::default();
    apply_damage(
        &mut store,
        cow,
        DamageSource::new(DamageType::Generic, 4.0),
        &mut stats,
    );
    let after_first = store
        .state(cow)
        .and_then(|s| s.health)
        .expect("health")
        .current();
    apply_damage(
        &mut store,
        cow,
        DamageSource::new(DamageType::Generic, 4.0),
        &mut stats,
    );
    let after_second = store
        .state(cow)
        .and_then(|s| s.health)
        .expect("health")
        .current();
    assert!((after_first - 6.0).abs() < 1e-5);
    assert!(
        (after_second - after_first).abs() < 1e-5,
        "the second hit is absorbed by immunity"
    );
}

#[test]
fn an_empty_world_has_no_entities_and_is_consistent() {
    let store = EntityStore::new(test_registry());
    assert!(store.is_empty());
    assert_eq!(store.len(), 0);
    store.assert_consistent();
    let world = FlatWorld::new(0);
    let mut store = store;
    let stats = tick_store(&mut store, &world, &|_| Movement::NONE);
    assert_eq!(stats, ds_entity::TickStats::default());
    let _ = Aabb::from_feet(Vec3::ZERO, 1.0, 1.0);
    let _: &dyn BlockWorld = &world;
}
