//! Time the vanilla generator: how long one chunk takes, mask and blocks together.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example generate-bench -- \
//!            <pack>/data/minecraft/worldgen <seed> [chunks] [carver ids]
//!
//! The number this prints is the baseline every later optimisation has to beat, and it is measured on the same
//! code the comparison verifies, so a speed win that changes the blocks cannot hide behind a separate path.

use std::path::PathBuf;
use std::time::Instant;

use ds_worldgen_vanilla::carver::parse_config;
use ds_worldgen_vanilla::carving::CarverGeometry;
use ds_worldgen_vanilla::generate::VanillaStages;

fn run(
    stages: &VanillaStages,
    carvers: &[(f32, CarverGeometry)],
    chunks: i32,
    side: i32,
) -> (f64, f64, usize) {
    let mut mask_seconds = 0.0_f64;
    let mut block_seconds = 0.0_f64;
    let mut blocks = 0_usize;
    for index in 0..chunks {
        let chunk = (index % side, index / side);
        let started = Instant::now();
        let (mask, _stats) = stages.mask(chunk, carvers);
        mask_seconds += started.elapsed().as_secs_f64();
        let started = Instant::now();
        let substances = stages.substances(chunk, Some(&mask));
        block_seconds += started.elapsed().as_secs_f64();
        blocks += substances.len();
    }
    (mask_seconds, block_seconds, blocks)
}

// One run of one benchmark, kept in one place so the timings it prints are read next to the work they measured.
#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(seed)) = (arguments.next(), arguments.next()) else {
        eprintln!(
            "usage: generate-bench <pack>/data/minecraft/worldgen <seed> [chunks] [carver ids]"
        );
        return;
    };
    let world_seed: i64 = seed.parse().expect("a world seed");
    let chunks: i32 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(64);
    let carver_ids: Vec<String> = arguments.next().map_or_else(Vec::new, |value| {
        value.split(',').map(str::to_owned).collect()
    });
    let pack = PathBuf::from(pack);

    let started = Instant::now();
    let stages = VanillaStages::load(&pack, world_seed).expect("the vanilla stages");
    println!(
        "compile: {:.1} ms, {} material rules and {} conditions loaded, root rule {}",
        started.elapsed().as_secs_f64() * 1000.0,
        stages.rules().len(),
        stages.conditions().len(),
        match stages.root_rule() {
            ds_worldgen_vanilla::surface::Rule::Sequence(items) =>
                format!("sequence of {}", items.len()),
            other => format!("{other:?}").chars().take(40).collect(),
        }
    );

    let carvers: Vec<(f32, CarverGeometry)> = carver_ids
        .iter()
        .map(|id| {
            let name = id.rsplit(':').next().unwrap_or(id);
            let text = std::fs::read_to_string(pack.join("carver").join(format!("{name}.json")))
                .expect("a carver config");
            let value = ds_json::parse(&text).expect("valid json");
            let config = parse_config(&value).expect("a readable carver config");
            (config.probability, CarverGeometry::from(&config))
        })
        .collect();

    // A thread count, because the stages are per worker: the noise set caches inside itself, so it is Send but not
    // Sync, and each worker owning its own copy is the same ownership pattern the engine uses everywhere else.
    let threads: usize = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1)
        .max(1);
    let side = (f64::from(chunks).sqrt().ceil()) as i32;
    let started_all = Instant::now();
    let per_worker = if threads == 1 {
        let (mask_seconds, block_seconds, blocks) = run(&stages, &carvers, chunks, side);
        (mask_seconds, block_seconds, blocks)
    } else {
        let mut results = Vec::new();
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for worker in 0..threads {
                let carvers = &carvers;
                let pack = &pack;
                handles.push(scope.spawn(move || {
                    let own = VanillaStages::load(pack, world_seed).expect("the vanilla stages");
                    let mut mask_seconds = 0.0_f64;
                    let mut block_seconds = 0.0_f64;
                    let mut blocks = 0_usize;
                    let mut index = worker as i32;
                    while index < chunks {
                        let chunk = (index % side, index / side);
                        let started = Instant::now();
                        let (mask, _stats) = own.mask(chunk, carvers);
                        mask_seconds += started.elapsed().as_secs_f64();
                        let started = Instant::now();
                        let substances = own.substances(chunk, Some(&mask));
                        block_seconds += started.elapsed().as_secs_f64();
                        blocks += substances.len();
                        index += threads as i32;
                    }
                    (mask_seconds, block_seconds, blocks)
                }));
            }
            for handle in handles {
                results.push(handle.join().expect("a worker"));
            }
        });
        let mut mask_seconds = 0.0;
        let mut block_seconds = 0.0;
        let mut blocks = 0;
        for (mask, block, count) in results {
            mask_seconds += mask;
            block_seconds += block;
            blocks += count;
        }
        (mask_seconds, block_seconds, blocks)
    };
    let (mask_seconds, block_seconds, blocks) = per_worker;
    let _ = started_all;
    let elapsed = mask_seconds + block_seconds;
    println!(
        "mask: {:.2} ms a chunk, blocks: {:.2} ms a chunk",
        mask_seconds * 1000.0 / f64::from(chunks),
        block_seconds * 1000.0 / f64::from(chunks)
    );
    println!(
        "{chunks} chunks in {elapsed:.3} s: {:.2} ms a chunk, {} blocks each",
        elapsed * 1000.0 / f64::from(chunks),
        blocks / chunks as usize
    );
}
