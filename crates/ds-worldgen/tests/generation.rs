//! Generation must be a pure function of seed and position. These tests pin the two consequences that
//! matter: a chunk is the same whether it was generated alone or inside a batch at any worker count,
//! and the terrain is continuous across a chunk seam even though no stage reads a neighbour.

use ds_world::WorkerPool;
use ds_worldgen::{Chunk, ChunkPos, ChunkStore, Generator, HEIGHT, SIDE};

fn positions(count: i32) -> Vec<ChunkPos> {
    let mut out = Vec::new();
    for z in 0..count {
        for x in 0..count {
            out.push(ChunkPos::new(x, z));
        }
    }
    out
}

#[test]
fn a_chunk_generated_alone_equals_the_same_chunk_inside_a_batch() {
    let generator = Generator::new(42);
    let pool = WorkerPool::new(4);
    let all = positions(4);
    let batch = generator.generate_parallel(&all, &pool, 4);
    for chunk in batch.iter().take(6) {
        let alone = generator.generate(chunk.pos);
        assert_eq!(
            alone, *chunk,
            "chunk {:?} depended on what else was generated",
            chunk.pos
        );
    }
}

#[test]
fn parallel_generation_matches_serial_at_every_worker_count() {
    let generator = Generator::new(7);
    let all = positions(4);
    let serial: Vec<u64> = generator
        .generate_serial(&all)
        .iter()
        .map(Chunk::hash)
        .collect();
    for workers in [1, 2, 3, 4, 8] {
        let pool = WorkerPool::new(workers);
        let parallel: Vec<u64> = generator
            .generate_parallel(&all, &pool, workers)
            .iter()
            .map(Chunk::hash)
            .collect();
        assert_eq!(
            parallel, serial,
            "{workers} workers produced a different world"
        );
    }
}

#[test]
fn the_same_seed_gives_the_same_world_twice() {
    let a = Generator::new(1234).generate(ChunkPos::new(3, -2));
    let b = Generator::new(1234).generate(ChunkPos::new(3, -2));
    assert_eq!(a.hash(), b.hash());
}

#[test]
fn a_different_seed_gives_a_different_world() {
    let a = Generator::new(1).generate(ChunkPos::new(0, 0));
    let b = Generator::new(2).generate(ChunkPos::new(0, 0));
    assert_ne!(a.hash(), b.hash());
}

#[test]
fn terrain_is_continuous_across_a_chunk_seam() {
    // Every stage declares radius 0, so the seam is where a bug would show: if the noise were evaluated
    // in chunk-local coordinates the two sides would not meet.
    let generator = Generator::new(99);
    let left = generator.generate(ChunkPos::new(0, 0));
    let right = generator.generate(ChunkPos::new(1, 0));
    let mut worst = 0_i32;
    for z in 0..SIDE {
        let l = i32::from(left.heightmap[(z * SIDE + (SIDE - 1)) as usize]);
        let r = i32::from(right.heightmap[(z * SIDE) as usize]);
        worst = worst.max((l - r).abs());
    }
    assert!(worst <= 4, "heights jump by {worst} blocks at the seam");
}

#[test]
fn light_is_full_above_the_surface_and_dark_deep_down() {
    let chunk = Generator::new(5).generate(ChunkPos::new(0, 0));
    for z in 0..SIDE {
        for x in 0..SIDE {
            let top = i32::from(chunk.heightmap[(z * SIDE + x) as usize]);
            assert_eq!(
                chunk.light_at(x, HEIGHT - 1, z),
                15,
                "open sky should be full light"
            );
            assert_eq!(chunk.light_at(x, 0, z), 0, "bedrock should be unlit");
            assert!(top < HEIGHT);
            if top + 1 < HEIGHT {
                assert_eq!(
                    chunk.light_at(x, top + 1, z),
                    15,
                    "just above the surface is open sky"
                );
            }
        }
    }
}

#[test]
fn a_generated_chunk_has_a_bedrock_floor_and_no_holes_at_the_surface() {
    let chunk = Generator::new(11).generate(ChunkPos::new(-2, 5));
    for z in 0..SIDE {
        for x in 0..SIDE {
            assert_eq!(chunk.block_at(x, 0, z), ds_worldgen::block::BEDROCK);
            let top = i32::from(chunk.heightmap[(z * SIDE + x) as usize]);
            assert_ne!(chunk.block_at(x, top, z), ds_worldgen::block::AIR);
        }
    }
}

#[test]
fn a_store_holds_exactly_what_the_per_chunk_generator_produces() {
    let generator = Generator::new(2024);
    let mut store = ChunkStore::new(2, 2);
    store.generate_all(generator);
    assert_eq!(store.len(), 4);
    assert!(!store.is_empty());
    for z in 0..2 {
        for x in 0..2 {
            let chunk = generator.generate(ChunkPos::new(x, z));
            for ly in 0..HEIGHT {
                for lz in 0..SIDE {
                    for lx in 0..SIDE {
                        let (wx, wz) = (x * SIDE + lx, z * SIDE + lz);
                        assert_eq!(
                            store.block_at(wx, ly, wz),
                            chunk.block_at(lx, ly, lz),
                            "block mismatch at {wx},{ly},{wz}"
                        );
                        assert_eq!(
                            store.light_at(wx, ly, wz),
                            chunk.light_at(lx, ly, lz),
                            "light mismatch at {wx},{ly},{wz}"
                        );
                    }
                }
            }
            for lz in 0..SIDE {
                for lx in 0..SIDE {
                    let (wx, wz) = (x * SIDE + lx, z * SIDE + lz);
                    assert_eq!(
                        store.height_at(wx, wz),
                        chunk.heightmap[(lz * SIDE + lx) as usize],
                        "height mismatch at {wx},{wz}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_store_reports_the_memory_it_uses_and_is_deterministic() {
    let generator = Generator::new(77);
    let mut a = ChunkStore::new(2, 2);
    let mut b = ChunkStore::new(2, 2);
    a.generate_all(generator);
    b.generate_all(generator);
    assert_eq!(
        a.hash(),
        b.hash(),
        "the same seed produced different stores"
    );
    let expected = 4 * (16 * 16 * 64 * 3 + 16 * 16 * 2);
    assert_eq!(a.bytes(), expected);
    assert_eq!(ChunkStore::new(0, 0).bytes(), 0);
    assert!(ChunkStore::new(0, 0).is_empty());
}
