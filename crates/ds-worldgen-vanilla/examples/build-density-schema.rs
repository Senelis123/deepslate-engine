//! List every node type the game's own worldgen data uses, for the schema test.
//!
//! Walks the data pack's worldgen files, collects the `type` of every object in them, and writes one line per
//! type with the file it came from. The test in `tests/density.rs` then has to account for each of them, so a
//! node type cannot be quietly forgotten when the game adds one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut BTreeMap<String, String>, root: &Path) {
    let entries = std::fs::read_dir(dir).expect("the data pack directory is readable");
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            walk(&path, out, root);
            continue;
        }
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("a worldgen file is readable");
        let value: serde_json::Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        collect(&value, &relative, out);
    }
}

fn collect(value: &serde_json::Value, file: &str, out: &mut BTreeMap<String, String>) {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(kind) = map.get("type").and_then(serde_json::Value::as_str) {
                out.entry(kind.to_owned())
                    .or_insert_with(|| file.to_owned());
            }
            for inner in map.values() {
                collect(inner, file, out);
            }
        }
        serde_json::Value::Array(items) => {
            for inner in items {
                collect(inner, file, out);
            }
        }
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(
        args.len(),
        2,
        "usage: build-density-schema <data pack worldgen dir> <out.txt>"
    );
    let root = PathBuf::from(&args[0]);
    let mut types = BTreeMap::new();
    for part in ["density_function", "noise_settings"] {
        let dir = root.join(part);
        if dir.is_dir() {
            walk(&dir, &mut types, &root);
        }
    }
    let mut text = String::new();
    for (kind, file) in &types {
        text.push_str(kind);
        text.push_str(": ");
        text.push_str(file);
        text.push('\n');
    }
    std::fs::write(&args[1], text).expect("the schema is writable");
    let count = types.len();
    println!("wrote {count} node types");
}
