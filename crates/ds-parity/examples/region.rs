//! Decode a vanilla region file and report what it cost.
//!
//! Usage: cargo run --release -p ds-parity --example region -- <path to r.x.z.mca> [repeats]
//!
//! Repeats decode the same chunks again, which measures steady-state throughput on a region that is
//! smaller than the measurement wants.

use std::time::Instant;

use ds_parity::{decode_region, fingerprint};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: region <path to r.x.z.mca>");
        return;
    };
    let repeats: usize = std::env::args()
        .nth(2)
        .map_or(1, |value| value.parse().unwrap_or(1));
    let bytes = std::fs::read(&path).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let started = Instant::now();
    let mut chunks = decode_region(&raw).expect("decodable chunks");
    for _ in 1..repeats {
        chunks.extend(decode_region(&raw).expect("decodable chunks"));
    }
    let elapsed = started.elapsed();
    let sections: usize = chunks.iter().map(|chunk| chunk.sections.len()).sum();
    let blocks = sections * 4096;
    let seconds = elapsed.as_secs_f64();
    println!("chunks: {}", chunks.len());
    println!("sections: {sections}");
    println!("blocks: {blocks}");
    println!("compressed bytes: {}", bytes.len());
    println!("seconds: {seconds:.4}");
    println!("chunks/s: {:.1}", chunks.len() as f64 / seconds);
    let blocks_per_second = blocks as f64 / seconds;
    println!("blocks/s: {blocks_per_second:.0}");
    println!(
        "MiB/s of compressed input: {:.1}",
        bytes.len() as f64 / seconds / (1024.0 * 1024.0)
    );
    let mut prints: Vec<u64> = chunks
        .iter()
        .map(|chunk| fingerprint(&chunk.sections))
        .collect();
    prints.sort_unstable();
    prints.dedup();
    println!("distinct chunk fingerprints: {}", prints.len());
    // Most chunks in a fresh region are empty proto-chunks, and decoding air is much cheaper than
    // decoding terrain, so the headline number is measured again over the populated chunks alone.
    let mut populated_raw: Vec<ds_trace::RawChunk> = Vec::new();
    for (index, chunk) in raw.iter().enumerate() {
        let (_, root) = ds_trace::decode_chunk(chunk).expect("chunk nbt");
        let decoded = ds_chunk::decode_chunk(&root).expect("sections");
        let is_air = decoded
            .iter()
            .all(|section| section.is_uniform() && section.palette[0].name == "minecraft:air");
        if !is_air {
            populated_raw.push(raw[index].clone());
        }
    }
    let populated_started = Instant::now();
    let populated = decode_region(&populated_raw).expect("decodable chunks");
    let populated_seconds = populated_started.elapsed().as_secs_f64();
    println!("populated chunks: {}", populated.len());
    println!("populated seconds: {populated_seconds:.4}");
    if !populated.is_empty() && populated_seconds > 0.0 {
        println!(
            "populated chunks/s: {:.1}",
            populated.len() as f64 / populated_seconds
        );
        println!(
            "populated ms/chunk: {:.3}",
            populated_seconds * 1000.0 / populated.len() as f64
        );
    }
    let empty = chunks
        .iter()
        .filter(|chunk| {
            chunk
                .sections
                .iter()
                .all(|s| s.is_uniform() && s.palette[0].name == "minecraft:air")
        })
        .count();
    println!("chunks that are entirely air: {empty}");
    if let Some(first) = chunks.first() {
        println!("first chunk at {}, {}", first.x, first.z);
    }
}
