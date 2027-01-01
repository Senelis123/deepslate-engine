//! Dump a region file's stored biomes in the form the oracle reads: `cx cz quartX quartY quartZ name`.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example biomedump -- <region file>

use ds_nbt::Tag;

fn main() {
    let path = std::env::args().nth(1).expect("a region file");
    let bytes = std::fs::read(&path).expect("the region file");
    let chunks = ds_trace::read_region(&bytes).expect("a readable region");
    for chunk in &chunks {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let cx = match root.get("xPos") {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        };
        let cz = match root.get("zPos") {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        };
        let Some(Tag::List(sections)) = root.get("sections") else {
            continue;
        };
        for section in sections {
            let Some(Tag::Byte(sy)) = section.get("Y") else {
                continue;
            };
            let Some(Tag::Compound(biomes)) = section.get("biomes") else {
                continue;
            };
            let palette: Vec<String> = match biomes.get("palette") {
                Some(Tag::List(entries)) => entries
                    .iter()
                    .map(|entry| match entry {
                        Tag::String(name) => name.clone(),
                        Tag::Compound(fields) => match fields.get("biome") {
                            Some(Tag::String(name)) => name.clone(),
                            _ => "?".to_owned(),
                        },
                        _ => "?".to_owned(),
                    })
                    .collect(),
                _ => continue,
            };
            let data = match biomes.get("data") {
                Some(Tag::LongArray(values)) => Some(values.clone()),
                _ => None,
            };
            // 26.4.1 stores a biome per block: a section's container holds 4096 entries, one per block, packed
            // at the palette's own width - one bit for a two-entry palette, two for three or four, and so on.
            // The order is the block order, `x + z*16 + y*256`. The quart cell's own biome is the one at the
            // cell's corner block, which is where the game samples the climate for that cell.
            let bits = match palette.len() {
                0 | 1 => continue,
                size => 32 - (size as u32 - 1).leading_zeros(),
            };
            let Some(values) = &data else {
                continue;
            };
            let mask = (1_u64 << bits) - 1;
            let per_word = 64 / bits;
            for qy in 0..4_usize {
                for qz in 0..4_usize {
                    for qx in 0..4_usize {
                        let index = qx * 4 + qz * 4 * 16 + qy * 4 * 256;
                        let Some(word) = values.get(index / per_word as usize) else {
                            continue;
                        };
                        let shift = (index % per_word as usize) as u32 * bits;
                        let picked = (((*word as u64) >> shift) & mask) as usize;
                        let Some(name) = palette.get(picked) else {
                            continue;
                        };
                        println!(
                            "{cx} {cz} {} {} {} {name}",
                            cx * 4 + qx as i32,
                            i32::from(*sy) * 4 + qy as i32,
                            cz * 4 + qz as i32
                        );
                    }
                }
            }
        }
    }
}
