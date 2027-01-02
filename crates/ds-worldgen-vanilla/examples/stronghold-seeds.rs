//! A stronghold's piece list, to compare against the answer key's own.
//!
//! Usage: stronghold-seeds `<seed>` `<chunkX>` `<chunkZ>` `[sea_level]`

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(seed) = arguments.next().and_then(|value| value.parse::<i64>().ok()) else {
        eprintln!("usage: stronghold-seeds <seed> <chunkX> <chunkZ> [sea_level]");
        return;
    };
    let chunk_x: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(109);
    let chunk_z: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(46);
    let sea_level: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(63);
    match ds_worldgen_vanilla::structure::stronghold::start_for(
        seed,
        (chunk_x, chunk_z),
        sea_level,
        -64,
    ) {
        Some(stronghold) => {
            println!(
                "stronghold at ({chunk_x},{chunk_z}): {} pieces",
                stronghold.pieces.len()
            );
            for piece in &stronghold.pieces {
                let bbox = &piece.bbox;
                println!(
                    "{:?} [{}, {}, {}, {}, {}, {}] GD {} O {:?} EntryDoor {:?} L {} R {}",
                    piece.kind,
                    bbox.min_x,
                    bbox.min_y,
                    bbox.min_z,
                    bbox.max_x,
                    bbox.max_y,
                    bbox.max_z,
                    piece.depth,
                    piece.orientation,
                    piece.door,
                    piece.left_child,
                    piece.right_child
                );
            }
        }
        None => println!("no stronghold at ({chunk_x},{chunk_z})"),
    }
}
