//! The fixtures are chunks the vanilla server wrote, so these tests are the first place where our codec
//! meets data it did not produce. What they pin:
//!
//! - every fixture decodes, and re-encoding it produces a tree that decodes to the same value;
//! - re-encoding preserves the byte length, which means no field was dropped or duplicated;
//! - re-encoding does *not* reproduce the original bytes, because vanilla writes compound keys in hash
//!   order and our compound sorts them. That is a real difference, and the test states it instead of
//!   hiding it: the day it stops being true, this test fails and the design note gets updated.
//! - the fixture's own shape (data version, section count) is pinned, so a fixture swapped for another
//!   version cannot pass silently.

use std::io::Read;
use std::path::PathBuf;

use ds_nbt::{Tag, read_named_root, write_named_root};
use ds_trace::observations;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1")
}

fn load(name: &str) -> Vec<u8> {
    let path = fixture_dir().join(name);
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut nbt = Vec::new();
    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut nbt)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    nbt
}

fn fixtures() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fixture_dir())
        .expect("fixture directory")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".nbt.gz"))
        .collect();
    names.sort();
    names
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_fixture_set_is_present() {
    let names = fixtures();
    assert_eq!(
        names.len(),
        4,
        "expected four vanilla chunks, found {names:?}"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_vanilla_chunk_decodes_and_round_trips_semantically() {
    for name in fixtures() {
        let nbt = load(&name);
        let (root_name, root) = read_named_root(&nbt).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            matches!(root, Tag::Compound(_)),
            "{name} is not a compound root"
        );
        let mut reencoded = Vec::new();
        write_named_root(&mut reencoded, &root_name, &root).expect("re-encoding a decoded chunk");
        let (_, again) = read_named_root(&reencoded).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            again, root,
            "{name} changed value through a decode and re-encode"
        );
        assert_eq!(
            reencoded.len(),
            nbt.len(),
            "{name} changed length through a decode and re-encode, which means a field moved"
        );
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn re_encoding_does_not_reproduce_the_vanilla_bytes_and_that_is_documented() {
    for name in fixtures() {
        let nbt = load(&name);
        let (root_name, root) = read_named_root(&nbt).expect("decoding");
        let mut reencoded = Vec::new();
        write_named_root(&mut reencoded, &root_name, &root).expect("re-encoding");
        assert_ne!(
            reencoded, nbt,
            "{name} now round-trips byte for byte: the codec became order-preserving, so the note in \
             ARCHITECTURE.md section 10 and this test both need updating"
        );
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_fixture_anchors_the_game_version_and_chunk_shape() {
    let nbt = load("chunk_0000.nbt.gz");
    let (_, root) = read_named_root(&nbt).expect("decoding");
    assert_eq!(
        root.get("DataVersion"),
        Some(&Tag::Int(5141)),
        "unexpected data version"
    );
    assert_eq!(root.get("xPos"), Some(&Tag::Int(0)));
    assert_eq!(root.get("zPos"), Some(&Tag::Int(0)));
    match root.get("sections") {
        Some(Tag::List(sections)) => assert_eq!(sections.len(), 24, "unexpected section count"),
        other => panic!("sections is {other:?}"),
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn observations_describe_the_chunk_in_a_stable_order() {
    let nbt = load("chunk_0000.nbt.gz");
    let (_, root) = read_named_root(&nbt).expect("decoding");
    let observed = observations(0, 0, &root);
    let first: Vec<&str> = observed
        .iter()
        .take(4)
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(
        first,
        vec![
            "chunk/0/0/data_version",
            "chunk/0/0/x_pos",
            "chunk/0/0/z_pos",
            "chunk/0/0/inhabited_time"
        ]
    );
    assert!(
        observed
            .iter()
            .any(|(path, value)| path == "chunk/0/0/sections" && value == "24")
    );
}
