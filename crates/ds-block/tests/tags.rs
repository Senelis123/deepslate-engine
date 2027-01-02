//! The block tags against the game's own files.
//!
//! A tag is a closure, so the number that matters is not how many entries a file lists but how many blocks
//! the tag finally holds. Each figure below was computed independently from the same files with a throwaway
//! script, so this test is a comparison of two implementations rather than a record of what ours produced.

use std::path::PathBuf;

use ds_block::{BlockRegistry, BlockTags};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1")
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_block_tag_resolves_with_no_missing_reference() {
    let tags = BlockTags::load(&fixtures().join("tags/block")).expect("the block tags load");
    assert_eq!(tags.set().len(), 318, "the number of block tags changed");
    assert!(
        tags.set().missing().is_empty(),
        "the data pack references tags it does not define: {:?}",
        tags.set().missing()
    );
    assert_eq!(
        tags.set().total_members(),
        15_203,
        "the total memberships changed"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_tags_a_behaviour_asks_about_hold_the_blocks_the_game_puts_in_them() {
    let tags = BlockTags::load(&fixtures().join("tags/block")).expect("the block tags load");
    for (tag, count) in [
        ("minecraft:replaceable", 30),
        ("minecraft:mineable/pickaxe", 563),
        ("minecraft:mineable/axe", 304),
        ("minecraft:planks", 13),
        ("minecraft:impermeable", 19),
        ("minecraft:needs_iron_tool", 12),
    ] {
        let members = tags
            .set()
            .members(tag)
            .unwrap_or_else(|| panic!("{tag} exists"));
        assert_eq!(members.len(), count, "{tag}");
    }
    assert!(tags.is_replaceable("minecraft:air"));
    assert!(tags.is_replaceable("minecraft:short_grass"));
    assert!(!tags.is_replaceable("minecraft:stone"));
    assert!(tags.is_mineable_with("minecraft:mineable/pickaxe", "minecraft:stone"));
    assert!(!tags.is_mineable_with("minecraft:mineable/pickaxe", "minecraft:dirt"));
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_block_a_tag_names_is_a_block_the_registry_has() {
    let tags = BlockTags::load(&fixtures().join("tags/block")).expect("the block tags load");
    let registry = BlockRegistry::load(&fixtures()).expect("the block report loads");
    let mut unknown = Vec::new();
    for tag in tags.set().names() {
        for member in tags.set().members(tag).expect("the tag exists") {
            if registry.block(member).is_none() {
                unknown.push(member.clone());
            }
        }
    }
    unknown.sort_unstable();
    unknown.dedup();
    assert!(
        unknown.is_empty(),
        "tags name blocks that do not exist: {unknown:?}"
    );
}
