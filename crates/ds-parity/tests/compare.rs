//! The comparison instrument, tested on chunks the official server wrote.

use std::io::Read;
use std::path::PathBuf;

use ds_chunk::{BlockState, Section, decode_chunk};
use ds_nbt::{Tag, read_named_root};
use ds_parity::{compare, fingerprint};

fn load(name: &str) -> Tag {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/vanilla-26.4.1")
        .join(name);
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut nbt = Vec::new();
    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut nbt)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (_, root) = read_named_root(&nbt).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    root
}

fn sections(name: &str) -> Vec<Section> {
    decode_chunk(&load(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn state(name: &str) -> BlockState {
    BlockState {
        name: name.to_string(),
        properties: std::collections::BTreeMap::new(),
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_chunk_matches_itself() {
    for name in [
        "chunk_0000.nbt.gz",
        "chunk_0001.nbt.gz",
        "chunk_0002.nbt.gz",
        "chunk_0003.nbt.gz",
    ] {
        let chunk = sections(name);
        let result = compare(&chunk, &chunk);
        assert!(result.matches(), "{name}: a chunk should equal itself");
        assert_eq!(result.differing, 0);
        assert_eq!(result.first, None);
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn one_changed_section_is_found_where_it_was_changed() {
    let original = sections("chunk_0000.nbt.gz");
    let mut changed = original.clone();
    // Replace one whole section with a single different block: 4096 positions change, and the first
    // difference must be that section's lowest corner.
    let target = changed
        .iter_mut()
        .find(|section| section.y == 4)
        .expect("a section at y = 4");
    target.palette = vec![state("minecraft:gold_block")];
    target.blocks = vec![0; 4096];

    let result = compare(&original, &changed);
    assert!(!result.matches());
    assert_eq!(
        result.differing, 4096,
        "one section's worth of blocks changed"
    );
    let first = result.first.expect("a first difference");
    assert_eq!(
        (first.x, first.y, first.z),
        (0, 64, 0),
        "section 4 starts at y = 64"
    );
    assert_eq!(first.right.name, "minecraft:gold_block");
    assert_ne!(first.left.name, "minecraft:gold_block");
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_changed_block_changes_the_fingerprint() {
    let original = sections("chunk_0000.nbt.gz");
    let mut changed = original.clone();
    let section = changed
        .iter_mut()
        .find(|section| section.y == 0)
        .expect("a section at y = 0");
    let index = u16::try_from(section.palette.len()).expect("a small palette");
    section.palette.push(state("minecraft:glass"));
    section.blocks[1000] = index;

    assert_ne!(fingerprint(&original), fingerprint(&changed));
    assert_eq!(
        fingerprint(&original),
        fingerprint(&sections("chunk_0000.nbt.gz"))
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_missing_empty_section_is_not_a_difference() {
    let original = sections("chunk_0000.nbt.gz");
    let mut shorter = original.clone();
    let top = shorter
        .iter()
        .position(|section| section.y == 19)
        .expect("the top section");
    assert!(shorter[top].is_uniform());
    shorter.remove(top);
    assert!(
        compare(&original, &shorter).matches(),
        "dropping a section of air is not a difference"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_missing_solid_section_is_a_difference() {
    let original = sections("chunk_0000.nbt.gz");
    let mut shorter = original.clone();
    let bottom = shorter
        .iter()
        .position(|section| section.y == -4)
        .expect("the bottom section");
    shorter.remove(bottom);
    let result = compare(&original, &shorter);
    assert!(!result.matches(), "dropping bedrock is a difference");
    assert_eq!(
        result.first.expect("a first difference").right.name,
        "minecraft:air"
    );
}
