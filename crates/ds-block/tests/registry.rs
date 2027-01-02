//! The registry's own rules, on a report small enough to check by hand.
//!
//! Every case here is a way the numbering can go wrong: a state list that is not the product of the
//! properties, an id that does not follow the numbering, a gap between two blocks, a second default. The
//! game's report does none of them, and the point of the tests is that a report that did would be refused
//! at load instead of producing an id that reads back as a different block.

use ds_block::{BlockRegistry, PropertyKind, StateError, StateId};

const REGISTRIES: &str = r#"{
  "minecraft:block": {
    "default": "minecraft:air",
    "entries": {
      "minecraft:stone": {"protocol_id": 0},
      "minecraft:oak_log": {"protocol_id": 1},
      "minecraft:oak_slab": {"protocol_id": 2}
    }
  }
}"#;

fn blocks_report() -> String {
    r#"{
      "minecraft:stone": {"states": [{"default": true, "id": 0}]},
      "minecraft:oak_log": {
        "properties": {"axis": ["x", "y", "z"]},
        "states": [
          {"id": 1, "properties": {"axis": "x"}},
          {"default": true, "id": 2, "properties": {"axis": "y"}},
          {"id": 3, "properties": {"axis": "z"}}
        ]
      },
      "minecraft:oak_slab": {
        "properties": {"type": ["top", "bottom", "double"], "waterlogged": ["true", "false"]},
        "states": [
          {"id": 4, "properties": {"type": "top", "waterlogged": "true"}},
          {"id": 5, "properties": {"type": "top", "waterlogged": "false"}},
          {"id": 6, "properties": {"type": "bottom", "waterlogged": "true"}},
          {"default": true, "id": 7, "properties": {"type": "bottom", "waterlogged": "false"}},
          {"id": 8, "properties": {"type": "double", "waterlogged": "true"}},
          {"id": 9, "properties": {"type": "double", "waterlogged": "false"}}
        ]
      }
    }"#
    .to_owned()
}

fn registry() -> BlockRegistry {
    BlockRegistry::from_reports(&blocks_report(), REGISTRIES).expect("the report loads")
}

#[test]
fn every_block_and_state_is_addressable() {
    let registry = registry();
    assert_eq!(registry.len(), 3);
    assert_eq!(registry.state_count(), 10);
    assert_eq!(
        registry
            .block("minecraft:stone")
            .expect("stone")
            .state_count(),
        1
    );
    assert_eq!(
        registry
            .block("minecraft:oak_log")
            .expect("a log")
            .state_count(),
        3
    );
    assert_eq!(
        registry
            .block("minecraft:oak_slab")
            .expect("a slab")
            .state_count(),
        6
    );
}

#[test]
fn blocks_are_ordered_by_protocol_id_and_carry_it() {
    let registry = registry();
    let names: Vec<&str> = registry.blocks().map(ds_block::Block::name).collect();
    assert_eq!(
        names,
        ["minecraft:stone", "minecraft:oak_log", "minecraft:oak_slab"]
    );
    assert_eq!(
        registry
            .block("minecraft:oak_log")
            .expect("a log")
            .protocol_id(),
        1
    );
    assert_eq!(
        registry.block_by_protocol_id(2).map(ds_block::Block::name),
        Some("minecraft:oak_slab")
    );
    assert!(registry.block_by_protocol_id(3).is_none());
}

#[test]
fn the_default_state_is_the_one_the_report_marks() {
    let registry = registry();
    assert_eq!(registry.default_state("stone"), Some(StateId::new(0)));
    assert_eq!(registry.default_state("oak_log"), Some(StateId::new(2)));
    assert_eq!(registry.default_state("oak_slab"), Some(StateId::new(7)));
    assert!(
        registry
            .state(StateId::new(7))
            .expect("a state")
            .is_default()
    );
    assert!(
        !registry
            .state(StateId::new(6))
            .expect("a state")
            .is_default()
    );
}

#[test]
fn a_state_reads_back_as_its_name_and_values() {
    let registry = registry();
    let state = registry.state(StateId::new(6)).expect("a state");
    assert_eq!(state.name(), "minecraft:oak_slab");
    let values: Vec<(&str, &str)> = state.values().collect();
    assert_eq!(values, [("type", "bottom"), ("waterlogged", "true")]);
    assert_eq!(state.value("type"), Some("bottom"));
    assert_eq!(state.value("axis"), None);
    assert!(registry.state(StateId::new(10)).is_none());
}

#[test]
fn a_name_and_some_properties_find_the_state() {
    let registry = registry();
    assert_eq!(
        registry.id_of(
            "minecraft:oak_slab",
            &[("type", "double"), ("waterlogged", "false")]
        ),
        Ok(StateId::new(9))
    );
    // The properties left out come from the default state.
    assert_eq!(
        registry.id_of("minecraft:oak_slab", &[("type", "top")]),
        Ok(StateId::new(5))
    );
    assert_eq!(registry.id_of("oak_log", &[]), Ok(StateId::new(2)));
    assert_eq!(registry.id_of("stone", &[]), Ok(StateId::new(0)));
}

#[test]
fn a_name_the_registry_does_not_have_is_an_error_not_a_default() {
    let registry = registry();
    assert_eq!(
        registry.id_of("minecraft:bedrock", &[]),
        Err(StateError::UnknownBlock("minecraft:bedrock".to_owned()))
    );
    assert_eq!(
        registry.id_of("oak_log", &[("axis", "w")]),
        Err(StateError::UnknownValue {
            block: "minecraft:oak_log".to_owned(),
            property: "axis".to_owned(),
            value: "w".to_owned(),
        })
    );
    assert_eq!(
        registry.id_of("oak_log", &[("facing", "north")]),
        Err(StateError::UnknownProperty {
            block: "minecraft:oak_log".to_owned(),
            property: "facing".to_owned(),
        })
    );
    assert_eq!(
        registry.id_of("oak_log", &[("axis", "x"), ("axis", "y")]),
        Err(StateError::DuplicateProperty {
            property: "axis".to_owned(),
        })
    );
}

#[test]
fn the_text_form_round_trips() {
    let registry = registry();
    for id in 0..registry.state_count() as u32 {
        let id = StateId::new(id);
        let text = registry.format_state(id).expect("a state formats");
        assert_eq!(registry.parse_state(&text), Ok(id), "{text}");
    }
    assert_eq!(
        registry.format_state(StateId::new(7)).expect("formats"),
        "minecraft:oak_slab[type=bottom,waterlogged=false]"
    );
    assert_eq!(
        registry.format_state(StateId::new(0)).expect("formats"),
        "minecraft:stone"
    );
}

#[test]
fn the_text_form_takes_the_name_without_a_namespace_and_in_any_order() {
    let registry = registry();
    assert_eq!(registry.parse_state("stone"), Ok(StateId::new(0)));
    assert_eq!(
        registry.parse_state("minecraft:oak_slab[waterlogged=true,type=top]"),
        Ok(StateId::new(4))
    );
    assert_eq!(
        registry.parse_state("  minecraft:oak_log[ axis = z ] "),
        Ok(StateId::new(3))
    );
}

#[test]
fn a_text_form_that_is_not_a_state_is_an_error() {
    let registry = registry();
    for text in [
        "",
        "minecraft:oak_log[",
        "minecraft:oak_log[axis]",
        "minecraft:oak_log[axis=y",
        "minecraft:nonexistent",
        "minecraft:oak_log[axis=w]",
    ] {
        assert!(
            registry.parse_state(text).is_err(),
            "{text} should not parse"
        );
    }
    assert_eq!(
        registry.format_state(StateId::new(99)),
        Err(StateError::UnknownState(99))
    );
}

#[test]
fn the_property_kinds_are_read_off_the_values() {
    let registry = registry();
    let slab = registry.block("minecraft:oak_slab").expect("a slab");
    assert_eq!(
        slab.property("waterlogged").expect("a property").kind(),
        PropertyKind::Bool
    );
    assert_eq!(
        slab.property("type").expect("a property").kind(),
        PropertyKind::Enum
    );
}

#[test]
fn a_state_list_that_is_not_the_product_of_its_properties_is_refused() {
    let report = r#"{
      "minecraft:stone": {"states": [{"default": true, "id": 0}]},
      "minecraft:oak_log": {
        "properties": {"axis": ["x", "y", "z"]},
        "states": [{"default": true, "id": 1, "properties": {"axis": "y"}}]
      }
    }"#;
    let error = BlockRegistry::from_reports(report, REGISTRIES).expect_err("should refuse");
    assert!(
        format!("{error}").contains("properties describe 3"),
        "{error}"
    );
}

#[test]
fn a_state_id_that_does_not_follow_the_numbering_is_refused() {
    let report = r#"{
      "minecraft:stone": {"states": [{"default": true, "id": 0}]},
      "minecraft:oak_log": {
        "properties": {"axis": ["x", "y", "z"]},
        "states": [
          {"default": true, "id": 1, "properties": {"axis": "x"}},
          {"id": 2, "properties": {"axis": "z"}},
          {"id": 3, "properties": {"axis": "y"}}
        ]
      }
    }"#;
    let error = BlockRegistry::from_reports(report, REGISTRIES).expect_err("should refuse");
    assert!(format!("{error}").contains("property numbering"), "{error}");
}

#[test]
fn a_gap_between_two_blocks_is_refused() {
    let report = r#"{
      "minecraft:stone": {"states": [{"default": true, "id": 0}]},
      "minecraft:oak_log": {
        "properties": {"axis": ["x", "y", "z"]},
        "states": [
          {"id": 5, "properties": {"axis": "x"}},
          {"default": true, "id": 6, "properties": {"axis": "y"}},
          {"id": 7, "properties": {"axis": "z"}}
        ]
      }
    }"#;
    let error = BlockRegistry::from_reports(report, REGISTRIES).expect_err("should refuse");
    assert!(format!("{error}").contains("end at 1"), "{error}");
}

#[test]
fn a_block_with_no_default_state_is_refused() {
    let report = r#"{"minecraft:stone": {"states": [{"id": 0}]}}"#;
    let error = BlockRegistry::from_reports(report, REGISTRIES).expect_err("should refuse");
    assert!(format!("{error}").contains("0 default states"), "{error}");
}

#[test]
fn a_block_with_two_default_states_is_refused() {
    let report = r#"{
      "minecraft:oak_log": {
        "properties": {"axis": ["x", "y"]},
        "states": [{"default": true, "id": 0, "properties": {"axis": "x"}},
                   {"default": true, "id": 1, "properties": {"axis": "y"}}]
      }
    }"#;
    let error = BlockRegistry::from_reports(report, REGISTRIES).expect_err("should refuse");
    assert!(format!("{error}").contains("2 default states"), "{error}");
}

#[test]
fn a_block_without_a_protocol_id_is_refused() {
    let report = r#"{"minecraft:bedrock": {"states": [{"default": true, "id": 0}]}}"#;
    let error = BlockRegistry::from_reports(report, REGISTRIES).expect_err("should refuse");
    assert!(format!("{error}").contains("no protocol id"), "{error}");
}

#[test]
fn a_missing_report_is_an_error_that_names_the_file() {
    let empty = std::env::temp_dir().join("ds-block-empty-reports");
    std::fs::create_dir_all(&empty).expect("temp dir");
    let error = BlockRegistry::load(&empty).expect_err("should fail");
    assert!(format!("{error}").contains("blocks.json"), "{error}");
}
