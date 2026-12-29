//! The section decoder against chunks the official server wrote.
//!
//! These tests are the first place where our understanding of the chunk format meets real data. The
//! strongest one is the heightmap cross-check: the chunk carries its own `WORLD_SURFACE` heightmap, and
//! the block our decoder finds at that height must not be air. If the bit packing, the long straddling or
//! the palette indices were wrong, that check fails.

use std::io::Read;
use std::path::PathBuf;

use ds_chunk::{
    bits_for_palette, decode_chunk, entries_per_long, section_at, world_surface_heightmap,
};
use ds_nbt::{Tag, read_named_root};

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

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_index_width_rules_match_the_format() {
    // At least four bits, and one more bit for every doubling of the palette.
    assert_eq!(bits_for_palette(1), 4);
    assert_eq!(bits_for_palette(2), 4);
    assert_eq!(bits_for_palette(16), 4);
    assert_eq!(bits_for_palette(17), 5);
    assert_eq!(bits_for_palette(32), 5);
    assert_eq!(bits_for_palette(33), 6);
    assert_eq!(entries_per_long(4), 16);
    assert_eq!(entries_per_long(5), 12);
    assert_eq!(entries_per_long(6), 10);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_fixture_chunk_decodes_into_twenty_four_sections() {
    for name in [
        "chunk_0000.nbt.gz",
        "chunk_0001.nbt.gz",
        "chunk_0002.nbt.gz",
        "chunk_0003.nbt.gz",
    ] {
        let root = load(name);
        let sections = decode_chunk(&root).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(sections.len(), 24, "{name} should hold 24 sections");
        assert_eq!(sections[0].y, -4, "{name} should start at section y = -4");
        assert_eq!(sections[23].y, 19);
        for section in &sections {
            assert_eq!(section.blocks.len(), 4096);
            assert!(
                !section.palette.is_empty(),
                "{}: section {} has an empty palette",
                name,
                section.y
            );
        }
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_highest_section_is_air_and_the_lowest_is_not() {
    let root = load("chunk_0000.nbt.gz");
    let sections = decode_chunk(&root).expect("decodes");
    let top = section_at(&sections, 19).expect("the top section");
    assert!(
        top.is_uniform(),
        "the top section should be one repeated block"
    );
    assert_eq!(top.palette[0].name, "minecraft:air");
    let bottom = section_at(&sections, -4).expect("the bottom section");
    assert!(
        !bottom.is_uniform(),
        "the bottom section should hold more than bedrock"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_decoder_agrees_with_the_chunk_s_own_heightmap() {
    // This is the cross-check that matters: the heightmap says where the surface is, the sections say
    // what is there, and both came from the game. A bit-packing mistake shows up here.
    for name in [
        "chunk_0000.nbt.gz",
        "chunk_0001.nbt.gz",
        "chunk_0002.nbt.gz",
    ] {
        let root = load(name);
        let sections = decode_chunk(&root).unwrap_or_else(|e| panic!("{name}: {e}"));
        let heights =
            world_surface_heightmap(&root).unwrap_or_else(|| panic!("{name}: no heightmap"));
        assert_eq!(heights.len(), 256);
        for z in 0..16 {
            for x in 0..16 {
                let height = i32::from(heights[(z * 16 + x) as usize]);
                if height <= 0 {
                    continue; // a column with nothing above the world floor
                }
                // A vanilla heightmap entry is the y of the first air block above the column's top block,
                // so the block it points at is air and the one below it is the surface.
                let surface = height - 1;
                let section_y = surface.div_euclid(16);
                let local_y = surface.rem_euclid(16);
                let Some(section) = section_at(&sections, section_y as i8) else {
                    panic!("{name}: no section at y {section_y} for surface {surface}");
                };
                let block = section.name_at(x, local_y, z);
                assert_ne!(
                    block, "minecraft:air",
                    "{name}: heightmap says the surface at {x},{z} is {surface}, but the section says air"
                );
            }
        }
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn block_states_carry_their_properties() {
    let root = load("chunk_0000.nbt.gz");
    let sections = decode_chunk(&root).expect("decodes");
    let with_properties = sections
        .iter()
        .flat_map(|section| section.palette.iter())
        .find(|state| !state.properties.is_empty());
    let state =
        with_properties.expect("a vanilla chunk should contain at least one block with properties");
    assert!(
        state.name.starts_with("minecraft:"),
        "unexpected block name {}",
        state.name
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_chunk_without_sections_is_an_error_not_a_panic() {
    let root = Tag::compound([("DataVersion", Tag::Int(5141))]);
    let error = decode_chunk(&root).expect_err("a chunk without sections should fail");
    assert_eq!(format!("{error}"), "the chunk has no sections");
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_short_packed_array_is_rejected() {
    // A section whose palette needs five bits but whose data is one long: 4096 indices need 342 longs.
    let palette = Tag::List(vec![
        Tag::compound([("Name", Tag::String("minecraft:air".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:stone".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:dirt".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:grass_block".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:sand".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:water".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:gravel".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:clay".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:bedrock".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:coal_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:iron_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:gold_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:diamond_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:redstone_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:lapis_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:emerald_ore".to_owned()))]),
        Tag::compound([("Name", Tag::String("minecraft:copper_ore".to_owned()))]),
    ]);
    let section = Tag::compound([
        ("Y", Tag::Byte(0)),
        (
            "block_states",
            Tag::compound([("palette", palette), ("data", Tag::LongArray(vec![0]))]),
        ),
    ]);
    let root = Tag::compound([("sections", Tag::List(vec![section]))]);
    let error = decode_chunk(&root).expect_err("a short array should be rejected");
    assert!(
        format!("{error}").contains("needs 342"),
        "unexpected error: {error}"
    );
}
