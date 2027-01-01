//! Print each chunk's stored `OCEAN_FLOOR_WG` heightmap range from a region file.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example hm -- <region file>

use ds_chunk::lowest_section_y;
use ds_nbt::Tag;

fn main() {
    let path = std::env::args().nth(1).expect("a region file");
    let bytes = std::fs::read(&path).expect("the region file");
    let chunks = ds_trace::read_region(&bytes).expect("a readable region");
    for chunk in &chunks {
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let x = match root.get("xPos") {
            Some(Tag::Int(value)) => *value,
            _ => 0,
        };
        let z = match root.get("zPos") {
            Some(Tag::Int(value)) => *value,
            _ => 0,
        };
        let status = match root.get("Status") {
            Some(Tag::String(value)) => value.clone(),
            _ => "?".to_owned(),
        };
        let floor = i32::from(lowest_section_y(&root).unwrap_or(0)) * 16;
        let heightmap = root
            .get("Heightmaps")
            .and_then(|maps| maps.get("OCEAN_FLOOR_WG"));
        match heightmap {
            Some(Tag::LongArray(values)) => {
                let mut low = i32::MAX;
                let mut high = i32::MIN;
                for position in 0..256_usize {
                    let Some(word) = values.get(position / 7) else {
                        break;
                    };
                    let value = ((*word as u64) >> ((position % 7) as u32 * 9)) & 0x1ff;
                    let y = value as i32 + floor;
                    low = low.min(y);
                    high = high.max(y);
                }
                println!("({x},{z}) {status} floor {floor} OCEAN_FLOOR_WG {low}..{high}");
            }
            _ => println!("({x},{z}) {status} floor {floor} no OCEAN_FLOOR_WG"),
        }
    }
}
