//! Turn a vanilla region file into fixtures, and check that our codec reproduces them.
//!
//!   ds-trace extract <region.mca> <out-dir> [max-chunks]
//!   ds-trace verify  <fixture-dir>

use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use ds_nbt::{read_named_root, write_named_root};
use ds_trace::{decode_chunk, observations, read_region_file};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("extract") => {
            let region = PathBuf::from(args.get(1).expect("extract needs a region file"));
            let out = PathBuf::from(args.get(2).expect("extract needs an output directory"));
            let max: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(4);
            match extract(&region, &out, max) {
                Ok(count) => println!("wrote {count} chunks to {}", out.display()),
                Err(error) => {
                    eprintln!("extract failed: {error}");
                    std::process::exit(1);
                }
            }
        }
        Some("verify") => {
            let dir = PathBuf::from(args.get(1).expect("verify needs a fixture directory"));
            match verify(&dir) {
                Ok((chunks, identical)) => {
                    println!("{chunks} chunks decoded and re-encoded, {identical} byte-identical");
                }
                Err(error) => {
                    eprintln!("verify failed: {error}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("usage: ds-trace extract <region.mca> <out-dir> [max-chunks]");
            eprintln!("       ds-trace verify <fixture-dir>");
            std::process::exit(2);
        }
    }
}

fn extract(region: &Path, out: &Path, max: usize) -> Result<usize, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let chunks = read_region_file(region).map_err(|e| e.to_string())?;
    let mut written = 0;
    let mut index = String::new();
    for chunk in chunks.iter().take(max) {
        let (_, root) = decode_chunk(chunk).map_err(|e| e.to_string())?;
        let name = format!("chunk_{:04}.nbt.gz", chunk.index);
        let path = out.join(&name);
        let file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::best());
        encoder.write_all(&chunk.nbt).map_err(|e| e.to_string())?;
        encoder.finish().map_err(|e| e.to_string())?;
        for (path, value) in observations(0, 0, &root) {
            let _ = writeln!(index, "{name}\t{path}\t{value}");
        }
        written += 1;
    }
    let index_path = out.join("observations.tsv");
    std::fs::write(&index_path, index).map_err(|e| format!("{}: {e}", index_path.display()))?;
    Ok(written)
}

fn verify(dir: &Path) -> Result<(usize, usize), String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "gz"))
        .collect();
    files.sort();
    let mut identical = 0;
    for path in &files {
        let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut nbt = Vec::new();
        flate2::read::GzDecoder::new(raw.as_slice())
            .read_to_end(&mut nbt)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let (name, root) = read_named_root(&nbt).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut reencoded = Vec::new();
        write_named_root(&mut reencoded, &name, &root)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let (_, again) =
            read_named_root(&reencoded).map_err(|e| format!("{}: {e}", path.display()))?;
        if again != root {
            return Err(format!(
                "re-encoding changed the tree in {}",
                path.display()
            ));
        }
        if reencoded == nbt {
            identical += 1;
        } else {
            let first = reencoded
                .iter()
                .zip(nbt.iter())
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| reencoded.len().min(nbt.len()));
            println!(
                "{}: {} bytes in, {} out, first difference at byte {first}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                nbt.len(),
                reencoded.len()
            );
        }
    }
    Ok((files.len(), identical))
}
