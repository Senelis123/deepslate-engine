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
            for index in 0..64_usize {
                let picked = match &data {
                    Some(values) => {
                        let Some(word) = values.get(index / 16) else {
                            continue;
                        };
                        (((*word as u64) >> ((index % 16) as u32 * 4)) & 0xf) as usize
                    }
                    None => 0,
                };
                let Some(name) = palette.get(picked) else {
                    continue;
                };
                let qx = index % 4;
                let qz = (index / 4) % 4;
                let qy = index / 16;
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
