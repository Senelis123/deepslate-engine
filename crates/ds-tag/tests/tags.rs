//! Tags: the closure a tag stands for, and the ways a data pack can be wrong about it.

use ds_tag::{TagError, TagSet};

fn set(files: &[(&str, &str)]) -> TagSet {
    TagSet::from_files(files.iter().copied()).expect("the tags resolve")
}

#[test]
fn a_tag_holds_what_its_file_lists() {
    let tags = set(&[(
        "minecraft:planks",
        r#"{"values": ["minecraft:oak_planks", "minecraft:birch_planks"]}"#,
    )]);
    let members = tags.members("minecraft:planks").expect("the tag exists");
    assert_eq!(members.len(), 2);
    assert!(tags.contains("minecraft:planks", "minecraft:oak_planks"));
    assert!(!tags.contains("minecraft:planks", "minecraft:stone"));
    assert!(!tags.contains("minecraft:absent", "minecraft:stone"));
}

#[test]
fn a_tag_that_names_a_tag_holds_that_tag_too() {
    let tags = set(&[
        (
            "minecraft:planks",
            r##"{"values": ["#minecraft:wooden", "minecraft:oak_planks"]}"##,
        ),
        (
            "minecraft:wooden",
            r#"{"values": ["minecraft:birch_planks", "minecraft:spruce_planks"]}"#,
        ),
    ]);
    let members = tags.members("minecraft:planks").expect("the tag exists");
    assert_eq!(
        members.len(),
        3,
        "the nested tag is expanded, not carried as a name"
    );
    assert!(tags.contains("minecraft:planks", "minecraft:spruce_planks"));
}

#[test]
fn nesting_is_followed_all_the_way_down() {
    let tags = set(&[
        ("minecraft:a", r##"{"values": ["#minecraft:b"]}"##),
        ("minecraft:b", r##"{"values": ["#minecraft:c"]}"##),
        ("minecraft:c", r#"{"values": ["minecraft:stone"]}"#),
    ]);
    assert!(tags.contains("minecraft:a", "minecraft:stone"));
    assert!(tags.contains("minecraft:b", "minecraft:stone"));
}

#[test]
fn a_cycle_is_refused_rather_than_followed() {
    let result = TagSet::from_files([
        ("minecraft:a", r##"{"values": ["#minecraft:b"]}"##),
        ("minecraft:b", r##"{"values": ["#minecraft:a"]}"##),
    ]);
    match result {
        Err(TagError::Cycle { cycle }) => {
            assert_eq!(cycle.first(), cycle.last(), "the cycle closes on itself");
            assert_eq!(cycle.len(), 3, "a -> b -> a");
        }
        other => panic!("expected a cycle, got {other:?}"),
    }
}

#[test]
fn a_missing_tag_is_reported_and_holds_nothing() {
    let tags = set(&[(
        "minecraft:planks",
        r##"{"values": ["#minecraft:absent", "minecraft:oak_planks"]}"##,
    )]);
    assert_eq!(tags.members("minecraft:planks").expect("exists").len(), 1);
    assert!(tags.missing().contains("minecraft:absent"));
}

#[test]
fn an_optional_entry_that_is_missing_is_not_reported() {
    let tags = set(&[(
        "minecraft:planks",
        r##"{"values": [{"id": "#minecraft:absent", "required": false}, "minecraft:oak_planks"]}"##,
    )]);
    assert!(
        tags.missing().is_empty(),
        "required false means it may be absent"
    );
    assert_eq!(tags.members("minecraft:planks").expect("exists").len(), 1);
}

#[test]
fn an_entry_without_a_namespace_is_a_shape_error() {
    let result = TagSet::from_files([("minecraft:planks", r#"{"values": ["oak_planks"]}"#)]);
    assert!(matches!(result, Err(TagError::Shape { .. })));
}

#[test]
fn a_file_without_values_is_a_shape_error() {
    let result = TagSet::from_files([("minecraft:planks", r#"{"replace": true}"#)]);
    assert!(matches!(result, Err(TagError::Shape { .. })));
}

#[test]
fn a_file_that_is_not_json_is_a_json_error() {
    let result = TagSet::from_files([("minecraft:planks", "not json")]);
    assert!(matches!(result, Err(TagError::Json { .. })));
}

#[test]
fn a_tag_is_answered_once_however_many_others_name_it() {
    let tags = set(&[
        ("minecraft:a", r##"{"values": ["#minecraft:c"]}"##),
        ("minecraft:b", r##"{"values": ["#minecraft:c"]}"##),
        ("minecraft:c", r#"{"values": ["minecraft:stone"]}"#),
    ]);
    assert_eq!(tags.len(), 3);
    assert_eq!(
        tags.total_members(),
        3,
        "one membership each, c holding one name"
    );
}
