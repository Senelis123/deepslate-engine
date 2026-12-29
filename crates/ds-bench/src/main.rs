//! Micro benchmarks for the two hot primitives every other stage depends on.
//!
//! No external benchmark framework: a framework that reports a mean and a standard error invites
//! claims the numbers cannot support. Here every case runs a fixed number of iterations, the
//! per-iteration time is measured `runs` times, and the report carries the median and the worst
//! run, so a change is only called an improvement when the medians separate by more than the
//! spread. The report is written to `bench.json` and also printed, because a CI run should leave
//! something a person can read.

use std::fmt::Write as _;
use std::time::Instant;

use ds_light::{AIR, LightWorld, STONE};
use ds_nbt::{Tag, read_named_root, write_named_root};
use ds_proto::{pack_position, read_varint, unpack_position, write_varint};
use ds_world::World;
use ds_worldgen::{ChunkPos, ChunkStore, Generator};

const RUNS: usize = 7;

/// A measured case.
#[derive(Debug)]
struct Case {
    name: &'static str,
    unit: &'static str,
    iters: u64,
    runs: Vec<u64>,
}

impl Case {
    fn median(&self) -> u64 {
        let mut sorted = self.runs.clone();
        sorted.sort_unstable();
        sorted[sorted.len() / 2]
    }

    fn worst(&self) -> u64 {
        *self.runs.iter().max().expect("at least one run")
    }

    /// Nanoseconds per iteration.
    fn per_iter(&self) -> f64 {
        self.median() as f64 / self.iters as f64
    }
}

fn measure(name: &'static str, unit: &'static str, iters: u64, mut body: impl FnMut()) -> Case {
    // warm up: the first pass pays for page faults and branch predictor training
    body();
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let start = Instant::now();
        body();
        runs.push(u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX));
    }
    Case {
        name,
        unit,
        iters,
        runs,
    }
}

fn fixture(entries: usize) -> Tag {
    let mut compound = std::collections::BTreeMap::new();
    for i in 0..entries {
        compound.insert(format!("key_{i}"), Tag::Int(i as i32));
    }
    Tag::Compound(compound)
}

/// Everything the report needs: the measured cases, the fixture size and the worker count.
struct Report {
    cases: Vec<Case>,
    nbt_bytes: usize,
    workers: usize,
}

/// Build and run every case. Kept out of `main` so the printing and the JSON stay readable.
fn build_cases() -> Report {
    let nbt_tag = fixture(1000);
    let mut encoded = Vec::new();
    write_named_root(&mut encoded, "root", &nbt_tag).expect("encoding the fixture");
    let nbt_bytes = encoded.len();

    let varints: Vec<i32> = (0..10_000).map(|i| (i * 37) - 5_000).collect();
    let mut varint_bytes = Vec::new();
    for value in &varints {
        write_varint(*value, &mut varint_bytes);
    }

    let mut cases = Vec::new();

    cases.push(measure("nbt_encode_1000_entries", "compound", 200, || {
        let mut out = Vec::new();
        for _ in 0..200 {
            out.clear();
            write_named_root(&mut out, "root", &nbt_tag).expect("encoding");
        }
    }));

    cases.push(measure("nbt_decode_1000_entries", "compound", 200, || {
        for _ in 0..200 {
            let (_, tag) = read_named_root(&encoded).expect("decoding");
            std::hint::black_box(&tag);
        }
    }));

    cases.push(measure("varint_encode_10000", "value", 10_000, || {
        let mut out = Vec::with_capacity(64 * 1024);
        for _ in 0..10 {
            out.clear();
            for value in &varints {
                write_varint(*value, &mut out);
            }
        }
        std::hint::black_box(&out);
    }));

    cases.push(measure("varint_decode_10000", "value", 10_000, || {
        for _ in 0..10 {
            let mut pos = 0;
            while pos < varint_bytes.len() {
                let value = read_varint(&varint_bytes, &mut pos).expect("decoding");
                std::hint::black_box(value);
            }
        }
    }));

    cases.push(measure(
        "position_pack_unpack_100000",
        "position",
        100_000,
        || {
            for i in 0..10_000 {
                let packed = pack_position(i, i % 384 - 64, -i);
                std::hint::black_box(unpack_position(packed));
            }
        },
    ));

    let (world_cases_built, workers) = world_cases();
    cases.extend(world_cases_built);
    cases.extend(worldgen_cases(workers));
    cases.extend(light_cases());

    Report {
        cases,
        nbt_bytes,
        workers,
    }
}

/// Lighting: a full relight of a chunk against a single incremental block change.
///
/// The ratio is the reason the incremental path exists. A full relight after every block change would
/// be the simple, obviously correct implementation, and this number says whether it is affordable.
fn light_cases() -> Vec<Case> {
    let mut world = LightWorld::new(1, 1);
    world.fill((0, 0, 0), (15, 8, 15), STONE);
    world.fill((2, 20, 2), (6, 20, 6), STONE);
    world.full_relight();

    let mut cases = Vec::new();
    cases.push(measure("light_full_relight_1_chunk", "relight", 50, || {
        let mut scratch = world.clone();
        for _ in 0..50 {
            scratch.full_relight();
        }
        std::hint::black_box(&scratch);
    }));

    let mut incremental = world.clone();
    let mut step = 0_i32;
    cases.push(measure(
        "light_incremental_one_block",
        "change",
        200,
        || {
            for _ in 0..200 {
                // flip a block in the roof back and forth: the worst case, because it opens and closes a
                // shaft of sky light every time
                let block = if step % 2 == 0 { AIR } else { STONE };
                incremental.set_block(4, 20, 4, block);
                step += 1;
            }
            std::hint::black_box(&incremental);
        },
    ));
    cases
}

/// World generation, serial against parallel on the same set of chunks.
///
/// This is the case that matters for the claim: a chunk here costs hundreds of microseconds, which is
/// the regime where handing work out is worth more than it costs.
fn worldgen_cases(workers: usize) -> Vec<Case> {
    let generator = Generator::new(0x5eed);
    let mut positions = Vec::new();
    for z in 0..32 {
        for x in 0..32 {
            positions.push(ChunkPos::new(x, z));
        }
    }
    let mut cases = Vec::new();
    cases.push(measure(
        "worldgen_1024_chunks_1_worker",
        "chunk",
        256,
        || {
            let chunks = generator.generate_serial(&positions);
            std::hint::black_box(&chunks);
        },
    ));
    let mut store = ChunkStore::new(32, 32, 8);
    cases.push(measure("worldgen_1024_chunks_arena", "chunk", 1024, || {
        store.generate_all(generator);
        std::hint::black_box(&store);
    }));
    let pool = ds_world::WorkerPool::new(workers);
    let mut arena_parallel = ChunkStore::new(32, 32, 8);
    cases.push(measure(
        "worldgen_1024_chunks_arena_parallel",
        "chunk",
        1024,
        || {
            arena_parallel.generate_parallel(generator, &pool);
            std::hint::black_box(&arena_parallel);
        },
    ));
    cases.push(measure(
        "worldgen_1024_chunks_all_workers",
        "chunk",
        256,
        || {
            let chunks = generator.generate_parallel(&positions, &pool, workers);
            std::hint::black_box(&chunks);
        },
    ));
    cases
}

/// The region-parallel tick at one worker and at all of them, on a small world and on a large one.
///
/// The small world measures the machinery around the work; the large one measures the design. Both
/// are recorded, because a ratio without the size it was measured at means nothing.
fn world_cases() -> (Vec<Case>, usize) {
    let workers = std::thread::available_parallelism().map_or(2, std::num::NonZeroUsize::get);
    let mut cases = Vec::new();
    // The region-parallel tick at one worker and at several, on the same world. The ratio is the
    // parallel efficiency the architecture claims; it is recorded rather than asserted, because a
    // shared runner has noisy cores and a claim needs a distribution, not one number.
    let mut world_serial = World::new(0x5eed, 4);
    cases.push(measure(
        "world_tick_16_regions_1_worker",
        "tick",
        20,
        || {
            for _ in 0..20 {
                world_serial.tick_with(1);
            }
        },
    ));
    let mut world_parallel = World::new(0x5eed, 4);
    cases.push(measure(
        "world_tick_16_regions_all_workers",
        "tick",
        20,
        || {
            for _ in 0..20 {
                world_parallel.tick_with(workers);
            }
        },
    ));

    // The same comparison on a world 64 times larger, to find where parallel work starts to pay for
    // the machinery around it. A real server ticks thousands of regions; a prototype with sixteen is
    // mostly measuring its own fixed costs.
    let mut big_serial = World::new(0x5eed, 32);
    cases.push(measure(
        "world_tick_1024_regions_1_worker",
        "tick",
        5,
        || {
            for _ in 0..5 {
                big_serial.tick_with(1);
            }
        },
    ));
    let mut big_parallel = World::new(0x5eed, 32);
    cases.push(measure(
        "world_tick_1024_regions_all_workers",
        "tick",
        5,
        || {
            for _ in 0..5 {
                big_parallel.tick_with(workers);
            }
        },
    ));

    (cases, workers)
}

/// Noise sampling: what one octave-stacked field costs per sample.
///
/// The generator evaluates these per block, so the number that matters is nanoseconds per sample, and the
/// interesting comparison is how it grows with the octave count: nine octaves cost nine fields.
fn noise_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let single = ds_noise::NormalNoise::new(1, -9, &[1.0]);
    let mut position = 0.0_f64;
    cases.push(measure("noise_one_octave", "sample", 20_000, || {
        for _ in 0..20_000 {
            position += 0.01;
            std::hint::black_box(single.at(position, position * 0.5, position * 0.25));
        }
    }));

    let nine = ds_noise::NormalNoise::new(1, -9, &[1.0; 9]);
    let mut position = 0.0_f64;
    cases.push(measure("noise_nine_octaves", "sample", 20_000, || {
        for _ in 0..20_000 {
            position += 0.01;
            std::hint::black_box(nine.at(position, position * 0.5, position * 0.25));
        }
    }));
    cases
}

fn main() {
    let Report {
        mut cases,
        nbt_bytes,
        workers,
    } = build_cases();
    cases.extend(noise_cases());

    println!(
        "{:<32} {:>12} {:>12} {:>10}",
        "case", "median ns/op", "worst ns/op", "unit"
    );
    println!("{}", "-".repeat(70));
    for case in &cases {
        println!(
            "{:<32} {:>12.2} {:>12.2} {:>10}",
            case.name,
            case.per_iter(),
            case.worst() as f64 / case.iters as f64,
            case.unit
        );
    }
    println!();
    println!("nbt fixture: {nbt_bytes} bytes, 1000 entries");
    println!(
        "tick cases use 16 cells a side, 8 entities a region, {workers} workers available; the two world sizes are 4x4 and 32x32 regions"
    );

    let mut json = String::from("{\n");
    let _ = writeln!(json, "  \"fixture_bytes\": {nbt_bytes},");
    json.push_str("  \"cases\": [\n");
    for (index, case) in cases.iter().enumerate() {
        let _ = writeln!(
            json,
            "    {{\"name\": \"{}\", \"iters\": {}, \"runs_ns\": {:?}, \"median_ns_per_op\": {:.2}, \"worst_ns_per_op\": {:.2}}}{}",
            case.name,
            case.iters,
            case.runs,
            case.per_iter(),
            case.worst() as f64 / case.iters as f64,
            if index + 1 == cases.len() { "" } else { "," }
        );
    }
    json.push_str("  ]\n}\n");
    std::fs::write("bench.json", json).expect("writing bench.json");
}
