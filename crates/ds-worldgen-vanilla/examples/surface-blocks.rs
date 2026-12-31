//! Compare the block states the surface pass decides against the ones in a world the game generated.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example surface-blocks -- \
//!            <pack>/data/minecraft/worldgen <region file> <world seed> [parameters json] [chunks]
//!
//! The density, the aquifer and the carvers decide solid, fluid and air, and the pack's material rules decide what
//! the solid blocks near the surface actually are. This compares the result block by block, by name, so a rule
//! that places the wrong block or places it one block too high shows up as a difference rather than as a class
//! that still matches.
//!
//! Two numbers are reported, because they fail differently. The whole chunk includes everything the features add -
//! a mineshaft's planks, a tree's leaves - which no stage here builds, so it can never reach a hundred per cent.
//! The surface band is the eight blocks under each column's own terrain top, which is the only place a material
//! rule acts, and it is the number this comparison exists for.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use ds_chunk::decode_chunk as decode_sections;
use ds_nbt::Tag;
use ds_worldgen_vanilla::carver::parse_config;
use ds_worldgen_vanilla::carving::CarverGeometry;
use ds_worldgen_vanilla::climate::load_parameter_list;
use ds_worldgen_vanilla::generate::VanillaStages;

/// How far under a column's terrain top the surface band reaches.
const BAND: i32 = 8;

fn coordinate(root: &Tag, key: &str) -> i32 {
    match root.get(key) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(region), Some(seed)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        eprintln!(
            "usage: surface-blocks <pack>/data/minecraft/worldgen <region file> <world seed> \
             [parameters json] [chunks]"
        );
        return;
    };
    let world_seed: i64 = seed.parse().expect("a world seed");
    let pack = PathBuf::from(pack);
    let parameters = arguments.next().map(PathBuf::from);
    let limit: Option<usize> = arguments.next().and_then(|value| value.parse().ok());

    let started = Instant::now();
    let mut stages = VanillaStages::load(&pack, world_seed).expect("the vanilla stages");
    if let Some(path) = &parameters {
        stages.with_parameters(load_parameter_list(path).expect("the parameter list"));
    }
    println!(
        "load: {:.1} ms, {} rules and {} conditions",
        started.elapsed().as_secs_f64() * 1000.0,
        stages.rules().len(),
        stages.conditions().len()
    );

    // The two cave carvers the overworld's biomes list, in the order the game draws them.
    let carvers: Vec<(f32, CarverGeometry)> = ["cave", "cave_extra_underground"]
        .iter()
        .map(|name| {
            let text = std::fs::read_to_string(pack.join("carver").join(format!("{name}.json")))
                .expect("a carver config");
            let value = ds_json::parse(&text).expect("valid json");
            let config = parse_config(&value).expect("a readable carver config");
            (config.probability, CarverGeometry::from(&config))
        })
        .collect();

    let bytes = std::fs::read(&region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut whole = (0_usize, 0_usize);
    let mut band = (0_usize, 0_usize);
    let mut differences: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut chunks = 0_usize;
    let mut generation = 0.0_f64;
    for chunk in &raw {
        if limit.is_some_and(|limit| chunks >= limit) {
            break;
        }
        let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
            continue;
        };
        let Ok(sections) = decode_sections(&root) else {
            continue;
        };
        if sections
            .iter()
            .all(|section| section.is_uniform() && section.palette[0].name == "minecraft:air")
        {
            continue;
        }
        let chunk_x = coordinate(&root, "xPos");
        let chunk_z = coordinate(&root, "zPos");
        let started = Instant::now();
        let (mask, _) = stages.mask((chunk_x, chunk_z), &carvers);
        let blocks = stages.blocks((chunk_x, chunk_z), Some(&mask));
        generation += started.elapsed().as_secs_f64() * 1000.0;
        let height = usize::try_from(stages.max_y() - stages.min_y()).expect("inside the span");
        let mut chunk_whole = (0_usize, 0_usize);
        let mut chunk_band = (0_usize, 0_usize);
        let mut chunk_differences: BTreeMap<(String, String), usize> = BTreeMap::new();
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                // The game's own terrain top in this column, which is where its surface pass started.
                let mut top = None;
                for y in (stages.min_y()..stages.max_y()).rev() {
                    let Some(section) = sections
                        .iter()
                        .find(|section| i32::from(section.y) == y >> 4)
                    else {
                        continue;
                    };
                    let name = section.name_at(x, y & 15, z);
                    if !matches!(
                        name,
                        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                    ) {
                        top = Some(y);
                        break;
                    }
                }
                let Some(top) = top else {
                    continue;
                };
                for y in stages.min_y()..stages.max_y() {
                    let Some(section) = sections.iter().find(|section| i32::from(section.y) == y >> 4) else {
                        continue;
                    };
                    let game = section.name_at(x, y & 15, z);
                    let column = ((z as usize) * 16 + x as usize) * height;
                    let index = column + usize::try_from(y - stages.min_y()).expect("inside the span");
                    let ours = blocks[index].as_deref().unwrap_or("minecraft:air");
                    let same = ours == game;
                    whole.0 += 1;
                    chunk_whole.0 += 1;
                    if same {
                        whole.1 += 1;
                        chunk_whole.1 += 1;
                    }
                    if y <= top && y > top - BAND {
                        band.0 += 1;
                        chunk_band.0 += 1;
                        if same {
                            band.1 += 1;
                            chunk_band.1 += 1;
                        }
                        if !same {
                            *differences
                                .entry((ours.to_owned(), game.to_owned()))
                                .or_default() += 1;
                            *chunk_differences
                                .entry((ours.to_owned(), game.to_owned()))
                                .or_default() += 1;
                        }
                    }
                }
            }
        }
        chunks += 1;
        let percent = |pair: (usize, usize)| {
            if pair.0 == 0 {
                0.0
            } else {
                100.0 * pair.1 as f64 / pair.0 as f64
            }
        };
        println!(
            "chunk ({chunk_x}, {chunk_z}): whole {:.2}% of {} blocks, surface band {:.2}% of {} blocks",
            percent(chunk_whole),
            chunk_whole.0,
            percent(chunk_band),
            chunk_band.0
        );
        let mut worst: Vec<((String, String), usize)> = chunk_differences.into_iter().collect();
        worst.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        for ((ours, game), count) in worst.iter().take(6) {
            println!("  {count} ours {ours} game {game}");
        }
    }
    let percent = |pair: (usize, usize)| {
        if pair.0 == 0 {
            0.0
        } else {
            100.0 * pair.1 as f64 / pair.0 as f64
        }
    };
    println!(
        "{chunks} chunks, {:.1} ms a chunk: whole {:.2}% of {} blocks, surface band {:.2}% of {} blocks",
        generation / chunks.max(1) as f64,
        percent(whole),
        whole.0,
        percent(band),
        band.0
    );
    let mut worst: Vec<((String, String), usize)> = differences.into_iter().collect();
    worst.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for ((ours, game), count) in worst.iter().take(10) {
        println!("  {count} ours {ours} game {game}");
    }
}
