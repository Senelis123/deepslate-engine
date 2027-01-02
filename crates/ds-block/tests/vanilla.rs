//! The registry against the game's own report.
//!
//! These tests need the generated fixtures (`bash scripts/fetch-vanilla-fixtures.sh`), so they are ignored
//! unless the data is there. What they check is the whole state space rather than a sample: every one of the
//! 37,840 states must read back as the name and values the game wrote for it, and the numbering must be the
//! cartesian product of the properties, because a single off-by-one would make a palette read back wrong.

use std::path::PathBuf;

use ds_block::{BlockRegistry, PropertyKind, StateId};

fn reports() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1")
}

fn registry() -> BlockRegistry {
    BlockRegistry::load(&reports()).expect("the vanilla block report loads")
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_block_and_state_counts_are_the_games() {
    let registry = registry();
    assert_eq!(registry.len(), 1311, "the block registry changed size");
    assert_eq!(
        registry.state_count(),
        37_840,
        "the state space changed size"
    );
    let sum: u32 = registry.blocks().map(ds_block::Block::state_count).sum();
    assert_eq!(
        sum as usize,
        registry.state_count(),
        "the blocks do not tile the state space"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn protocol_ids_are_dense_from_zero_and_in_order() {
    let registry = registry();
    for (index, block) in registry.blocks().enumerate() {
        assert_eq!(
            block.protocol_id() as usize,
            index,
            "{} is out of order",
            block.name()
        );
    }
    assert_eq!(
        registry.block_by_protocol_id(0).map(ds_block::Block::name),
        Some("minecraft:air")
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_state_reads_back_as_the_game_wrote_it() {
    let registry = registry();
    let text = std::fs::read_to_string(reports().join("blocks.json")).expect("blocks.json");
    let report: serde_json::Value = serde_json::from_str(&text).expect("blocks.json is json");
    let mut checked = 0;
    for (name, body) in report.as_object().expect("an object of blocks") {
        let block = registry
            .block(name)
            .unwrap_or_else(|| panic!("{name} is not in the registry"));
        for state in body["states"].as_array().expect("states") {
            let id = StateId::new(state["id"].as_u64().expect("an id") as u32);
            let view = registry.state(id).expect("the state exists");
            assert_eq!(view.name(), name);
            assert!(block.index_of_state(id).is_some());
            if let Some(properties) = state.get("properties").and_then(|v| v.as_object()) {
                assert_eq!(properties.len(), block.properties().len(), "{name} {id}");
                for (key, value) in properties {
                    assert_eq!(
                        view.value(key),
                        value.as_str(),
                        "{name} state {id} property {key}"
                    );
                }
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 37_840);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_state_round_trips_through_the_text_form() {
    let registry = registry();
    let mut properties_written = 0;
    for raw in 0..registry.state_count() as u32 {
        let id = StateId::new(raw);
        let text = registry.format_state(id).expect("a state formats");
        assert_eq!(registry.parse_state(&text), Ok(id), "{text}");
        if text.contains('[') {
            properties_written += 1;
        }
    }
    assert_eq!(
        properties_written,
        37_840 - 408,
        "the 408 blocks with no properties write their name alone"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_property_kinds_are_the_games() {
    let registry = registry();
    let mut counts = (0usize, 0usize, 0usize);
    for block in registry.blocks() {
        for property in block.properties() {
            match property.kind() {
                PropertyKind::Bool => counts.0 += 1,
                PropertyKind::Int { .. } => counts.1 += 1,
                PropertyKind::Enum => counts.2 += 1,
            }
        }
    }
    assert_eq!(
        counts,
        (1144, 147, 1091),
        "the number of boolean, integer and enumerated properties changed"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn integer_properties_are_contiguous_from_their_minimum() {
    let registry = registry();
    for block in registry.blocks() {
        for property in block.properties() {
            if let PropertyKind::Int { min, max } = property.kind() {
                assert_eq!(
                    property.len(),
                    (max - min + 1) as usize,
                    "{}{} is not contiguous",
                    block.name(),
                    property.name()
                );
                for index in 0..property.len() as u8 {
                    assert_eq!(property.int_at(index), Some(min + i32::from(index)));
                }
            }
        }
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_blocks_that_carry_the_most_states_are_the_ones_the_game_names() {
    let registry = registry();
    let mut by_states: Vec<(u32, &str)> = registry
        .blocks()
        .map(|block| (block.state_count(), block.name()))
        .collect();
    by_states.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(by_states[0], (1350, "minecraft:note_block"));
    assert_eq!(by_states[1], (1296, "minecraft:redstone_wire"));
    assert_eq!(by_states[2], (512, "minecraft:fire"));
    let singles = by_states.iter().filter(|(count, _)| *count == 1).count();
    assert_eq!(singles, 408, "408 blocks have no properties");
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_states_the_world_starts_in_are_the_games_defaults() {
    let registry = registry();
    assert_eq!(
        registry.format_state(registry.default_state("minecraft:oak_log").expect("a log")),
        Ok("minecraft:oak_log[axis=y]".to_owned())
    );
    assert_eq!(
        registry.format_state(
            registry
                .default_state("minecraft:grass_block")
                .expect("grass")
        ),
        Ok("minecraft:grass_block[snowy=false]".to_owned())
    );
    assert_eq!(
        registry.format_state(registry.default_state("minecraft:water").expect("water")),
        Ok("minecraft:water[level=0]".to_owned())
    );
    assert_eq!(
        registry.default_state("minecraft:air"),
        Some(StateId::new(0)),
        "air is state zero"
    );
}
