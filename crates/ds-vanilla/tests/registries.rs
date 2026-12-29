//! The vanilla data, checked against itself.
//!
//! These tests are the link between the tracker's counts and the game: if a registry changes size, or a
//! protocol id stops being dense, or a block loses a state, CI says so instead of the number quietly
//! drifting away from the game it claims to describe.

use std::path::PathBuf;

use ds_vanilla::VanillaData;

fn data() -> VanillaData {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1");
    VanillaData::load(&dir).expect("the vanilla fixtures load")
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_registries_the_tracker_counts_have_the_counts_it_claims() {
    let data = data();
    // These ten are the ones TRACKER.md counts, so this test is what keeps that table honest.
    let expected = [
        ("minecraft:block", 1311),
        ("minecraft:item", 1686),
        ("minecraft:entity_type", 163),
        ("minecraft:block_entity_type", 49),
        ("minecraft:mob_effect", 41),
        ("minecraft:attribute", 40),
        ("minecraft:particle_type", 128),
        ("minecraft:potion", 48),
        ("minecraft:menu", 26),
        ("minecraft:recipe_type", 8),
    ];
    for (name, count) in expected {
        assert_eq!(
            data.registry_len(name),
            count,
            "registry {name} changed size"
        );
    }
    assert!(
        data.registries.len() > 90,
        "the report should hold every registry, not a subset"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn protocol_ids_are_dense_from_zero_in_every_registry() {
    let data = data();
    for (name, entries) in &data.registries {
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(
                entry.protocol_id as usize, index,
                "{name} is not dense at {}: expected id {index}, found {}",
                entry.name, entry.protocol_id
            );
        }
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn entry_names_are_unique_within_each_registry() {
    let data = data();
    for (name, entries) in &data.registries {
        let mut names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "registry {name} has a duplicate name");
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn air_and_stone_have_the_ids_the_protocol_expects() {
    let data = data();
    assert_eq!(
        data.protocol_id("minecraft:block", "minecraft:air"),
        Some(0)
    );
    assert_eq!(
        data.protocol_id("minecraft:block", "minecraft:stone"),
        Some(1)
    );
    assert_eq!(data.protocol_id("minecraft:item", "minecraft:air"), Some(0));
    assert_eq!(
        data.protocol_id("minecraft:block", "minecraft:not_a_block"),
        None
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_block_index_covers_every_block_and_state() {
    let data = data();
    assert_eq!(
        data.blocks.len(),
        1311,
        "the block index and the block registry must agree"
    );
    assert_eq!(
        data.total_block_states(),
        37_840,
        "the total block state count changed"
    );
    let sum: usize = data.blocks.iter().map(|block| block.states).sum();
    assert_eq!(
        sum,
        data.total_block_states(),
        "the per-block counts do not add up to the total"
    );
    assert!(
        data.blocks.iter().all(|block| block.states > 0),
        "a block with no states"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn simple_and_multi_state_blocks_look_right() {
    let data = data();
    let stone = data.block("minecraft:stone").expect("stone exists");
    assert_eq!(stone.states, 1, "stone has no properties in this version");
    assert_eq!(stone.properties.len(), 0);
    let water = data.block("minecraft:water").expect("water exists");
    assert!(water.states > 1, "water has a level property");
    assert!(
        water.properties.iter().any(|p| p == "level"),
        "water should have a level property"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_connection_state_has_packets_in_both_directions() {
    let data = data();
    for state in ["status", "login", "configuration", "play"] {
        let directions = data
            .packets
            .get(state)
            .unwrap_or_else(|| panic!("no packets for {state}"));
        assert!(
            directions.contains_key("clientbound"),
            "{state} has no clientbound packets"
        );
        assert!(
            directions.contains_key("serverbound"),
            "{state} has no serverbound packets"
        );
        for (direction, map) in directions {
            assert!(!map.is_empty(), "{state}/{direction} is empty");
            let mut ids: Vec<i32> = map.values().copied().collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(
                ids.len(),
                map.len(),
                "{state}/{direction} reuses a packet id"
            );
        }
    }
    // Handshake is the one state with a single direction: the client says hello and nothing comes back.
    let handshake = &data.packets["handshake"];
    assert_eq!(
        handshake.len(),
        1,
        "handshake should only have serverbound packets"
    );
    assert!(handshake.contains_key("serverbound"));
    let play = &data.packets["play"]["clientbound"];
    assert!(
        play.len() > 100,
        "the play state should have well over a hundred clientbound packets"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn loading_a_directory_without_the_reports_is_an_error_not_a_panic() {
    let empty = std::env::temp_dir().join("ds-vanilla-empty");
    std::fs::create_dir_all(&empty).expect("temp dir");
    let result = VanillaData::load(&empty);
    assert!(result.is_err());
    let message = format!("{}", result.expect_err("should fail"));
    assert!(
        message.contains("registries.json"),
        "the error should name the missing file: {message}"
    );
}
