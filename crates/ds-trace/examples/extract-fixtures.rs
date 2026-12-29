//! Copy the first few chunks out of a region file into the fixture set.
//!
//! Usage: cargo run -q -p ds-trace --example extract-fixtures -- <region file> <fixtures dir>
//!
//! The bytes are re-compressed with gzip for size and are otherwise untouched: the point of a fixture is to
//! be the game's own output, not a rewriting of it.

use std::io::Write;
use std::path::PathBuf;

use ds_trace::read_region_file;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(region), Some(directory)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: extract-fixtures <region file> <fixtures dir>");
        return;
    };
    let directory = PathBuf::from(directory);
    let chunks = read_region_file(&PathBuf::from(&region)).expect("a readable region");
    let mut written = 0;
    for chunk in chunks.iter().filter(|chunk| !chunk.nbt.is_empty()).take(4) {
        let path = directory.join(format!("chunk_{written:04}.nbt.gz"));
        let file = std::fs::File::create(&path).expect("a writable fixture");
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::best());
        encoder.write_all(&chunk.nbt).expect("gzip write");
        encoder.finish().expect("gzip finish");
        println!("{}: {} bytes of NBT", path.display(), chunk.nbt.len());
        written += 1;
    }
    println!("wrote {written} chunk fixtures");
}
