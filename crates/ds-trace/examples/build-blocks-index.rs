//! Build the compact block index the loader reads from the game's own blocks report.
//!
//! The game's data generator writes `blocks.json`, which lists every block with its full state table. The
//! loader only needs two facts per block, how many states it has and which properties they are keyed on, so
//! this turns one into the other. Generated data stays generated: nothing here is committed.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(
        args.len(),
        2,
        "usage: build-blocks-index <blocks.json> <blocks-index.json>"
    );
    let text = std::fs::read_to_string(&args[0]).expect("the game's blocks report is readable");
    let report: serde_json::Value =
        serde_json::from_str(&text).expect("the game's blocks report is JSON");
    let blocks_in = report
        .as_object()
        .expect("the blocks report is an object of blocks");
    let mut blocks = serde_json::Map::new();
    let mut total = 0_u64;
    for (name, body) in blocks_in {
        let states = body
            .get("states")
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len) as u64;
        total += states;
        let mut properties: Vec<String> = body
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .map_or_else(Vec::new, |map| map.keys().cloned().collect());
        properties.sort();
        let mut entry = serde_json::Map::new();
        entry.insert("states".to_owned(), serde_json::json!(states));
        entry.insert("properties".to_owned(), serde_json::json!(properties));
        blocks.insert(name.clone(), serde_json::Value::Object(entry));
    }
    let mut out = serde_json::Map::new();
    out.insert("total_states".to_owned(), serde_json::json!(total));
    out.insert("blocks".to_owned(), serde_json::Value::Object(blocks));
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(out))
        .expect("the index serialises");
    std::fs::write(PathBuf::from(&args[1]), text).expect("the index is writable");
    let blocks_written = blocks_in.len();
    println!("wrote {blocks_written} blocks and {total} states");
}
