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

use ds_worldgen_vanilla::block_state::BlockState;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use ds_chunk::decode_chunk as decode_sections;
use ds_nbt::Tag;
use ds_worldgen_vanilla::carver::{parse_canyon_config, parse_config};
use ds_worldgen_vanilla::carving::CarverGeometry;
use ds_worldgen_vanilla::climate::load_parameter_list;
use ds_worldgen_vanilla::feature_stage::{FeatureStage, World};
use ds_worldgen_vanilla::generate::VanillaStages;

/// The three classes the aquifer comparison reports, so the pass can be checked against the same baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Solid,
    Fluid,
    Air,
}

fn kind_of(name: &str) -> Kind {
    if matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    ) {
        Kind::Air
    } else if matches!(name, "minecraft:water" | "minecraft:lava") {
        Kind::Fluid
    } else {
        Kind::Solid
    }
}

/// How far under a column's terrain top the surface band reaches.
const BAND: i32 = 8;

/// Blocks the world generator's features put in a band, which no stage here builds: the snow and grass a biome
/// decorates the surface with, the ore blobs and the gravel and stone variants a blob or a spring leaves behind.
///
/// A pair of blocks with one of these on the game's side is counted as a feature difference rather than as the
/// material rules disagreeing, so the rules' own number is not diluted by stages that do not exist yet.
fn is_feature(name: &str) -> bool {
    name.ends_with("_ore")
        || matches!(
            name,
            "minecraft:snow"
                | "minecraft:short_grass"
                | "minecraft:tall_grass"
                | "minecraft:gravel"
                | "minecraft:andesite"
                | "minecraft:diorite"
                | "minecraft:granite"
                | "minecraft:tuff"
                | "minecraft:cave_air"
                | "minecraft:dirt_path"
                | "minecraft:podzol"
        )
}

/// The span the generated neighbourhood covers, for the floor search.
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 320;

/// A neighbourhood of generated chunks, so a feature started in one chunk can write into its neighbours.
struct Area {
    blocks: std::collections::BTreeMap<(i32, i32, i32), Option<BlockState>>,
    tops: std::cell::RefCell<std::collections::BTreeMap<(i32, i32), Option<i32>>>,
}

/// A block state written the way the game names it: `name` when it has no properties, `name[k=v]` when it has.
fn label(name: &str, properties: &std::collections::BTreeMap<String, String>) -> String {
    if properties.is_empty() {
        return name.to_owned();
    }
    let rendered: Vec<String> = properties
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{name}[{}]", rendered.join(","))
}

impl World for Area {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        self.blocks.get(&(x, y, z)).cloned().flatten()
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: &BlockState) {
        self.blocks.insert((x, y, z), Some(state.clone()));
    }

    fn top(&self, x: i32, z: i32) -> Option<i32> {
        // A vein replaces one solid block with another, so a column's floor is worked out once and kept.
        if let Some(found) = self.tops.borrow().get(&(x, z)) {
            return *found;
        }
        let found = (MIN_Y..MAX_Y).rev().find(|y| {
            self.blocks
                .get(&(x, *y, z))
                .and_then(Option::as_ref)
                .is_some_and(|state| ds_worldgen_vanilla::feature_stage::stops_motion(state.name()))
        });
        self.tops.borrow_mut().insert((x, z), found);
        found
    }
}

/// Whether a block is something a feature put on top of the terrain rather than part of it.
///
/// A world the game has finished holds its trees, grass and snow; the ore stage ran before any of those existed, so
/// a terrain for it to be measured on has to be the world with them taken away again.
fn is_feature_block(name: &str) -> bool {
    name.ends_with("_leaves")
        || name.ends_with("_log")
        || name.ends_with("_wood")
        || matches!(
            name,
            "minecraft:snow"
                | "minecraft:ice"
                | "minecraft:short_grass"
                | "minecraft:tall_grass"
                | "minecraft:fern"
                | "minecraft:large_fern"
                | "minecraft:dead_bush"
                | "minecraft:poppy"
                | "minecraft:dandelion"
                | "minecraft:cornflower"
                | "minecraft:oxeye_daisy"
                | "minecraft:azure_bluet"
                | "minecraft:allium"
                | "minecraft:sugar_cane"
                | "minecraft:sweet_berry_bush"
        )
}

fn coordinate(root: &Tag, key: &str) -> i32 {
    match root.get(key) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

// One run of the whole comparison, kept in one place because every number it prints is read against another.
#[allow(clippy::too_many_lines)]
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

    // The features: only the ores, and only for the biome the fixture world is in.
    let tags = pack.parent().map_or_else(
        || PathBuf::from("/tmp/packx/data/minecraft/tags/block"),
        |data| data.join("tags/block"),
    );
    let mut features = FeatureStage::load(&pack, &tags, world_seed, stages.min_y(), stages.max_y())
        .expect("the feature stage");
    // The game numbers a step's features across every biome, not within one, so a caller that has that order can
    // hand it over. Without it the stage falls back to the biome's own list order, which agrees only at the start.
    let order_path = std::env::var("DS_FEATURE_ORDER").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/data/feature_order_26.4.1.txt").to_owned()
    });
    let text = std::fs::read_to_string(&order_path).expect("the feature order");
    let order = ds_worldgen_vanilla::feature_stage::parse_feature_order(&text);
    println!("  feature order: {} entries", order.len());
    features.with_feature_order(order);
    let biome = std::env::var("DS_BIOME").unwrap_or_else(|_| "minecraft:plains".to_owned());
    // Every biome the chunk holds, for the runs that want the game's whole decoration rather than one biome's.
    let biome_list = std::env::var("DS_BIOMES").unwrap_or_else(|_| biome.clone());
    let biomes: Vec<String> = biome_list
        .split(',')
        .map(|name| format!("minecraft:{}", name.trim().trim_start_matches("minecraft:")))
        .collect();
    // The game decorates a chunk with the biomes that chunk's own cells hold, sampled at quart resolution over the
    // full height. A hand-written list standing in for that silently drops a biome's features from every chunk it
    // appears in, which is the same class of error as a filter asking the wrong position.
    let derived = std::env::var("DS_BIOMES_DERIVED").is_ok();
    let biomes_of = |chunk: (i32, i32)| -> Vec<String> {
        let mut found: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for qz in 0..4 {
            for qx in 0..4 {
                for y in (stages.min_y()..stages.max_y()).step_by(4) {
                    found.insert(stages.biome_at(chunk.0 * 16 + qx * 4, y, chunk.1 * 16 + qz * 4));
                }
            }
        }
        found.into_iter().collect()
    };
    println!(
        "features: min_y {} max_y {}, {} placed ore features, {} biomes, {biome} asks for {}",
        stages.min_y(),
        stages.max_y(),
        features.placed_count(),
        features.biome_count(),
        features.biome_features(&biome)
    );

    // Every carver the overworld's biomes list, in the order the game draws them. The canyon is the third slot:
    // leaving it out keeps the two caves right - the index is part of their seed - and loses the ravines.
    let carvers: Vec<ds_worldgen_vanilla::carving::CarverEntry> =
        ["cave", "cave_extra_underground", "canyon"]
            .iter()
            .map(|name| {
                let text =
                    std::fs::read_to_string(pack.join("carver").join(format!("{name}.json")))
                        .expect("a carver config");
                let value = ds_json::parse(&text).expect("valid json");
                if *name == "canyon" {
                    let config = parse_canyon_config(&value).expect("a readable canyon config");
                    let probability = value
                        .get("probability")
                        .and_then(ds_json::Value::as_f64)
                        .expect("a canyon probability")
                        as f32;
                    return ds_worldgen_vanilla::carving::CarverEntry {
                        probability,
                        kind: ds_worldgen_vanilla::carving::CarverKind::Canyon(config),
                    };
                }
                let config = parse_config(&value).expect("a readable carver config");
                ds_worldgen_vanilla::carving::CarverEntry {
                    probability: config.probability,
                    kind: ds_worldgen_vanilla::carving::CarverKind::Cave(CarverGeometry::from(
                        &config,
                    )),
                }
            })
            .collect();

    // The engine's own decoration path, when asked for: terrain with the structures' beards, the pieces, the
    // features over the neighbourhood and the carvers, all in the game's order.
    // The engine's own decoration path is the measured one: it is the code both lanes ship, and with the game's
    // parameter list applied it reads better than the harness's own wiring did on every figure that matters.
    // DS_OWN_PATH keeps the old path for a cross-check.
    let decorator = std::env::var("DS_OWN_PATH").err().map(|_| {
        let order = std::env::var("DS_FEATURE_ORDER").unwrap_or_else(|_| order_path.clone());
        let mut decorator = ds_worldgen_vanilla::structure::generate::Decorator::load(
            &pack,
            world_seed,
            carvers.clone(),
            Some(std::path::Path::new(&order)),
            ds_worldgen_vanilla::structure::generate::trial_chamber_biomes(&pack),
        )
        .expect("the decorator");
        decorator.place_structure(std::env::var("DS_NO_STRUCTURE").is_err());
        // The parameter list is the game's own and is not in the pack: without it every climate resolves to one
        // biome, which costs the snow on every cold column and every biome its own features.
        if let Some(path) = &parameters {
            decorator.with_parameters(path).expect("the parameter list");
        }
        decorator
    });
    let bytes = std::fs::read(&region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let mut whole = (0_usize, 0_usize);
    let mut band = (0_usize, 0_usize);
    // The band without the blocks features leave, which is the number the rules own.
    let mut rules_only = (0_usize, 0_usize);
    // The class of every block, which is the baseline the aquifer comparison reports and must not move.
    let mut classes = (0_usize, 0_usize);
    let mut differences: BTreeMap<(String, String), usize> = BTreeMap::new();
    // Every difference in the chunk, not only the band, which is where the ore stage's mistakes show.
    let mut whole_differences: BTreeMap<(String, String), usize> = BTreeMap::new();
    // Positions whose game state carries properties, and of those how many are a name this generator places
    // without them: the count the block-state change has to drive to zero for the blocks a stage models.
    let mut property_positions = 0_usize;
    let mut property_mismatches = 0_usize;
    let mut property_names: BTreeMap<String, usize> = BTreeMap::new();
    // Where the differences sit in height: a pair that is one stage's shape shows a band, a pair that is one
    // stage's edge shows a line.
    let mut differences_by_y: BTreeMap<(i32, String, String), usize> = BTreeMap::new();
    // How many blocks of each ore-ish name each side has, which tells a volume error from a position error.
    // Ours, the game's, and how many positions hold that name on both sides: the overlap is what says whether a
    // stage puts its blocks where the game puts its own.
    let mut counts: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    // The same tally for the dripstone, taken before the trial-chamber region is skipped.
    let mut dripstone_all: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    // The mean height of each name on each side, because a height provider read wrong shows up as the right count
    // at the wrong depth.
    let mut heights: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    // One feature's writes, and how many of them the game agrees with.
    let mut one_ours = 0_usize;
    let mut one_landed = 0_usize;
    let only = std::env::var("DS_ORES_ONE").ok();
    // The game's own biome grid, when a dump of it is supplied: a filter fed the game's biomes instead of ours says
    // how much of the ore stage's remaining error is the biome map and how much is the ore stage itself.
    let oracle: Option<BTreeMap<(i32, i32, i32), String>> =
        std::env::var("DS_BIOME_ORACLE").ok().map(|path| {
            let text = std::fs::read_to_string(path).expect("a biome dump");
            text.lines()
                .filter_map(|line| {
                    let mut parts = line.split_whitespace();
                    let _chunk_x = parts.next()?.parse::<i32>().ok()?;
                    let _chunk_z = parts.next()?.parse::<i32>().ok()?;
                    let x = parts.next()?.parse::<i32>().ok()?;
                    let y = parts.next()?.parse::<i32>().ok()?;
                    let z = parts.next()?.parse::<i32>().ok()?;
                    let name = parts.next()?.to_owned();
                    Some(((x, y, z), name))
                })
                .collect()
        });
    let watched = [
        "minecraft:andesite",
        "minecraft:diorite",
        "minecraft:granite",
        "minecraft:tuff",
        "minecraft:deepslate",
        "minecraft:gravel",
        "minecraft:coal_ore",
        "minecraft:copper_ore",
        "minecraft:iron_ore",
        // Every ore the overworld pack places, in both of the two stones it replaces. A block missing from this list
        // is not compared at all, which once hid a missing ore entirely.
        "minecraft:gold_ore",
        "minecraft:redstone_ore",
        "minecraft:lapis_ore",
        "minecraft:diamond_ore",
        "minecraft:emerald_ore",
        "minecraft:deepslate_coal_ore",
        "minecraft:deepslate_copper_ore",
        "minecraft:deepslate_iron_ore",
        "minecraft:deepslate_gold_ore",
        "minecraft:deepslate_redstone_ore",
        "minecraft:deepslate_lapis_ore",
        "minecraft:deepslate_diamond_ore",
        "minecraft:deepslate_emerald_ore",
        "minecraft:dirt",
        // The dripstone features, which sit in the caves rather than in the stone around them.
        "minecraft:dripstone_block",
        "minecraft:pointed_dripstone",
    ];
    // How far under the column's own terrain top a disagreement sits, per pair, because a dirt layer that is one
    // block too thick or too thin shows up as a spike at one offset rather than as a scatter.
    let mut offsets: BTreeMap<(String, String), [usize; 12]> = BTreeMap::new();
    // How thick the dirt under a column's surface is on each side, which is the number a surface depth that is off
    // by one changes. Only printed when DS_SURFACE_DETAIL is set.
    let mut thickness: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let detail = std::env::var("DS_SURFACE_DETAIL").is_ok();
    let mut printed_details = 0_usize;
    let mut chunks = 0_usize;
    let mut generation = 0.0_f64;
    // The game's own blocks for every chunk in the region, when the ore stage is asked to run on them instead of on
    // the terrain this generator produced: a vein's start gate and its targets both read the world, so this is what
    // says whether a difference in the ore stage is the stage or the terrain under it.
    let game_blocks = std::env::var("DS_ORE_GAME_BLOCKS").is_ok();
    let strip_features = std::env::var("DS_ORE_STRIP_FEATURES").is_ok();
    // Blocks the game placed that no stage here can: a structure, say. Their positions leave every comparison, so
    // the number describes the stages that exist instead of the ones that do not.
    // A name can carry a height band - `minecraft:air:0:15` - so a structure's interior can leave the comparison
    // without the sky leaving it too.
    // Blocks a structure is built from. Their bounding box in a chunk leaves the comparison whole, walls and air
    // and all, because a structure this generator does not build cannot be measured block by block.
    let structure_blocks: Vec<String> = std::env::var("DS_STRUCTURE")
        .map_or_default(|list| list.split(',').map(|name| name.trim().to_owned()).collect());
    let skipped: Vec<(String, Option<(i32, i32)>)> =
        std::env::var("DS_SKIP").map_or_default(|list| {
            list.split(',')
                .map(|entry| {
                    let entry = entry.trim();
                    let mut parts = entry.rsplitn(3, ':');
                    let high = parts.next().and_then(|value| value.parse::<i32>().ok());
                    let low = parts.next().and_then(|value| value.parse::<i32>().ok());
                    let name = parts.next();
                    match (name, low, high) {
                        (Some(name), Some(low), Some(high)) => (name.to_owned(), Some((low, high))),
                        _ => (entry.to_owned(), None),
                    }
                })
                .collect()
        });
    let mut game_sections: BTreeMap<(i32, i32), Vec<ds_chunk::Section>> = BTreeMap::new();
    if game_blocks {
        // Every region beside the one under test, so a vein whose box reaches into a neighbouring region is answered
        // from the game's own blocks there instead of from a guess.
        let directory = std::path::Path::new(&region)
            .parent()
            .map_or_default(std::path::Path::to_path_buf);
        let mut files = vec![std::path::PathBuf::from(&region)];
        if let Ok(entries) = std::fs::read_dir(&directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(std::ffi::OsStr::to_str) == Some("mca")
                    && path != std::path::Path::new(&region)
                {
                    files.push(path);
                }
            }
        }
        for file in files {
            let Ok(bytes) = std::fs::read(&file) else {
                continue;
            };
            let Ok(regions) = ds_trace::read_region(&bytes) else {
                continue;
            };
            for chunk in &regions {
                let Ok((_, root)) = ds_trace::decode_chunk(chunk) else {
                    continue;
                };
                let Ok(sections) = decode_sections(&root) else {
                    continue;
                };
                let at = (coordinate(&root, "xPos"), coordinate(&root, "zPos"));
                game_sections.insert(at, sections);
            }
        }
    }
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
        if derived {
            let mut around: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let held = biomes_of((chunk_x + dx, chunk_z + dz));
                    println!(
                        "biomes of chunk ({}, {}): {} [{}]",
                        chunk_x + dx,
                        chunk_z + dz,
                        held.len(),
                        held.join(" ")
                    );
                    around.extend(held);
                }
            }
            println!(
                "biomes around chunk ({chunk_x}, {chunk_z}): {} [{}]",
                around.len(),
                around.into_iter().collect::<Vec<String>>().join(" ")
            );
        }
        // A measurement that needs a chunk's whole three-by-three neighbourhood covered (a biome dump that only
        // holds part of the world, say) can start the comparison at a chunk away from the edge.
        // The game's own cave air in this chunk, so a position the game carved can be compared with one it did
        // not, at the same density, rather than by block counts.
        if std::env::var("DS_GAME_DUMP").is_ok() {
            for section in &sections {
                for y in 0..16_i32 {
                    for z in 0..16_i32 {
                        for x in 0..16_i32 {
                            let name = section.name_at(x, y, z);
                            if true {
                                println!(
                                    "GAME {} {} {} {name}",
                                    chunk_x * 16 + x,
                                    i32::from(section.y) * 16 + y,
                                    chunk_z * 16 + z
                                );
                            }
                        }
                    }
                }
            }
        }
        if let Ok(bounds) = std::env::var("DS_CHUNK_MIN") {
            let mut parts = bounds.split(',').map(|value| value.trim().parse::<i32>());
            if let (Some(Ok(min_x)), Some(Ok(min_z))) = (parts.next(), parts.next())
                && (chunk_x < min_x || chunk_z < min_z)
            {
                continue;
            }
        }
        let started = Instant::now();
        let (mask, _) = stages.mask_with((chunk_x, chunk_z), &carvers);
        // Every block our carvers remove in this chunk, so the game's own carve can be compared block for block.
        if std::env::var("DS_MASK_DUMP").is_ok() {
            for x in 0..16_i32 {
                for z in 0..16_i32 {
                    for y in stages.min_y()..stages.max_y() {
                        if mask.contains(x, y, z) {
                            println!("MASK {} {} {}", chunk_x * 16 + x, y, chunk_z * 16 + z);
                        }
                    }
                }
            }
        }
        let mut blocks = stages.blocks((chunk_x, chunk_z), Some(&mask));
        // The ore stage is off unless asked for: it is not matching the game yet, and a comparison that quietly
        // includes it would report a worse number than the stages under test deserve.
        let before = blocks.clone();
        // A sweep over the seed chain: for one placed feature, try every (index, step) around the chunk's
        // decoration seed and report which reproduces the game's blocks, if any does.
        if let (Ok(sweep), Ok(name)) = (std::env::var("DS_SWEEP"), std::env::var("DS_SWEEP_NAME")) {
            let span = usize::try_from(stages.max_y() - stages.min_y()).expect("inside the span");
            let mut game: Vec<(i32, i32, i32)> = Vec::new();
            for z in 0..16_i32 {
                for x in 0..16_i32 {
                    for y in stages.min_y()..stages.max_y() {
                        let Some(section) = sections
                            .iter()
                            .find(|section| i32::from(section.y) == y >> 4)
                        else {
                            continue;
                        };
                        if section.name_at(x, y & 15, z) == name {
                            game.push((x, y, z));
                        }
                    }
                }
            }
            let decoration = features.decoration_seed_of((chunk_x, chunk_z));
            let mut best: Option<(usize, i64, i64)> = None;
            for step in 0..14_i64 {
                for index in 0..64_i64 {
                    let seed = decoration + index + 10_000 * step;
                    let mut trial = before.clone();
                    features.apply_seed((chunk_x, chunk_z), &biome, &mut trial, &sweep, seed);
                    let mut overlap = 0_usize;
                    for z in 0..16_i32 {
                        for x in 0..16_i32 {
                            for y in stages.min_y()..stages.max_y() {
                                let column = ((z as usize) * 16 + x as usize) * span;
                                let at = column
                                    + usize::try_from(y - stages.min_y()).expect("inside the span");
                                if trial[at].as_ref().map(BlockState::name) == Some(name.as_str())
                                    && game.contains(&(x, y, z))
                                {
                                    overlap += 1;
                                }
                            }
                        }
                    }
                    if best.is_none_or(|(count, ..)| overlap > count) {
                        best = Some((overlap, index, step));
                    }
                }
            }
            println!(
                "sweep {sweep} for {name}: the game has {} blocks; best overlap {best:?}",
                game.len()
            );
            return;
        }
        if std::env::var("DS_ORES").is_ok() || only.is_some() {
            let height = usize::try_from(stages.max_y() - stages.min_y()).expect("inside the span");
            // A vein does not stop at a chunk edge, so the stage runs over the three-by-three neighbourhood and the
            // centre chunk keeps what the nine chunks wrote into it.
            let mut area: std::collections::BTreeMap<(i32, i32, i32), Option<BlockState>> =
                std::collections::BTreeMap::new();
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let neighbour = (chunk_x + dx, chunk_z + dz);
                    let neighbour_blocks = if game_blocks {
                        Vec::new()
                    } else {
                        let (neighbour_mask, _) = stages.mask_with(neighbour, &carvers);
                        stages.blocks(neighbour, Some(&neighbour_mask))
                    };
                    for z in 0..16_i32 {
                        for x in 0..16_i32 {
                            for y in stages.min_y()..stages.max_y() {
                                let column = ((z as usize) * 16 + x as usize) * height;
                                let at = column
                                    + usize::try_from(y - stages.min_y()).expect("inside the span");
                                let state = if game_blocks {
                                    game_sections.get(&neighbour).and_then(|sections| {
                                        sections
                                            .iter()
                                            .find(|section| i32::from(section.y) == y >> 4)
                                            .map(|section| section.state_at(x, y & 15, z).clone())
                                            .map(|state| BlockState::new(state.name))
                                            .filter(|state| {
                                                !(strip_features && is_feature_block(state.name()))
                                            })
                                            // The engine says air by holding nothing, and the heightmap's own
                                            // test does not name air, so air has to be dropped here.
                                            .filter(|state| {
                                                !matches!(
                                                    state.name(),
                                                    "minecraft:air"
                                                        | "minecraft:cave_air"
                                                        | "minecraft:void_air"
                                                )
                                            })
                                    })
                                } else {
                                    neighbour_blocks[at].clone()
                                };
                                area.insert((neighbour.0 * 16 + x, y, neighbour.1 * 16 + z), state);
                            }
                        }
                    }
                }
            }
            let mut area = Area {
                blocks: area,
                tops: std::cell::RefCell::new(std::collections::BTreeMap::new()),
            };
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if std::env::var("DS_BIOMES").is_ok() || derived {
                        // Each chunk is decorated with the biomes its own cells hold, which is what the game does;
                        // DS_BIOMES_DERIVED derives that set instead of taking one typed list for the region.
                        let neighbour_biomes = if derived {
                            biomes_of((chunk_x + dx, chunk_z + dz))
                        } else {
                            biomes.clone()
                        };
                        // DS_BIOME_FILTER keeps a position only where the biome that holds the feature is the one
                        // actually there, which is the game's own filter. Without it every biome's features run
                        // everywhere, which over-places.
                        if std::env::var("DS_BIOME_FILTER").is_ok() {
                            // The dump is per block, so it is looked up per block: shifting the position first
                            // read a key the map never holds, which quietly made every oracle run a no-op.
                            let biome_at = |x: i32, y: i32, z: i32| match &oracle {
                                Some(grid) => grid.get(&(x, y, z)).cloned(),
                                None => Some(stages.biome_at(x, y, z)),
                            };
                            features.apply_world_biomes_with(
                                (chunk_x + dx, chunk_z + dz),
                                &neighbour_biomes,
                                &mut area,
                                only.as_deref(),
                                &biome_at,
                            );
                        } else {
                            features.apply_world_biomes(
                                (chunk_x + dx, chunk_z + dz),
                                &neighbour_biomes,
                                &mut area,
                                only.as_deref(),
                            );
                        }
                    } else {
                        features.apply_world(
                            (chunk_x + dx, chunk_z + dz),
                            &biome,
                            &mut area,
                            only.as_deref(),
                        );
                    }
                }
            }
            for z in 0..16_i32 {
                for x in 0..16_i32 {
                    for y in stages.min_y()..stages.max_y() {
                        let column = ((z as usize) * 16 + x as usize) * height;
                        let at =
                            column + usize::try_from(y - stages.min_y()).expect("inside the span");
                        blocks[at] = area.state(chunk_x * 16 + x, y, chunk_z * 16 + z);
                    }
                }
            }
        }
        if let Some(decorator) = &decorator {
            decorator.blocks_into((chunk_x, chunk_z), &mut blocks);
        }
        if std::env::var("DS_DRIPSTONE_CHUNK")
            .is_ok_and(|wanted| wanted == format!("{chunk_x},{chunk_z}"))
        {
            let height = usize::try_from(stages.max_y() - stages.min_y()).expect("inside the span");
            let mut ours_at: Vec<(i32, i32, i32)> = Vec::new();
            let mut game_at: Vec<(i32, i32, i32)> = Vec::new();
            for z in 0..16_i32 {
                for x in 0..16_i32 {
                    for y in stages.min_y()..stages.max_y() {
                        let column = ((z as usize) * 16 + x as usize) * height;
                        let at =
                            column + usize::try_from(y - stages.min_y()).expect("inside the span");
                        let is_dripstone = |name: &str| {
                            name == "minecraft:dripstone_block"
                                || name == "minecraft:pointed_dripstone"
                        };
                        if blocks[at]
                            .as_ref()
                            .is_some_and(|state| is_dripstone(state.name()))
                        {
                            ours_at.push((x, y, z));
                        }
                        let theirs = sections
                            .iter()
                            .find(|section| i32::from(section.y) == y >> 4)
                            .map_or("?", |section| section.name_at(x, y & 15, z));
                        if is_dripstone(theirs) {
                            game_at.push((x, y, z));
                        }
                    }
                }
            }
            println!("  ours {ours_at:?}");
            println!("  game {game_at:?}");
        }
        if std::env::var("DS_CLUSTER_STATS").is_ok() {
            let count_in_game = |wanted: &str| {
                sections
                    .iter()
                    .map(|section| {
                        let mut found = 0;
                        for y in 0..16 {
                            for z in 0..16 {
                                for x in 0..16 {
                                    if section.name_at(x, y, z) == wanted {
                                        found += 1;
                                    }
                                }
                            }
                        }
                        found
                    })
                    .sum::<usize>()
            };
            let game_pointed = count_in_game("minecraft:pointed_dripstone");
            let game_base = count_in_game("minecraft:dripstone_block");
            let count_ours = |wanted: &str| {
                blocks
                    .iter()
                    .filter(|state| state.as_ref().is_some_and(|state| state.name() == wanted))
                    .count()
            };
            let ours_pointed = count_ours("minecraft:pointed_dripstone");
            let ours_base = count_ours("minecraft:dripstone_block");
            println!(
                "  chunk ({chunk_x}, {chunk_z}): pointed ours {ours_pointed} game {game_pointed}, \
                 base ours {ours_base} game {game_base}"
            );
        }
        let changed = before
            .iter()
            .zip(blocks.iter())
            .filter(|(was, now)| was != now)
            .count();
        println!("  the feature stage changed {changed} blocks");
        generation += started.elapsed().as_secs_f64() * 1000.0;
        let height = usize::try_from(stages.max_y() - stages.min_y()).expect("inside the span");
        // The blocks a single feature wrote where the game has something else, position by position: a shell
        // around the game's own vein and a cluster somewhere else are different faults.
        if let Ok(wanted) = std::env::var("DS_ORE_EXTRA") {
            let mut extra = 0_usize;
            for z in 0..16_i32 {
                for x in 0..16_i32 {
                    for y in stages.min_y()..stages.max_y() {
                        let column = ((z as usize) * 16 + x as usize) * height;
                        let at =
                            column + usize::try_from(y - stages.min_y()).expect("inside the span");
                        if blocks[at].as_ref().map(BlockState::name) != Some(wanted.as_str()) {
                            continue;
                        }
                        let theirs = sections
                            .iter()
                            .find(|section| i32::from(section.y) == y >> 4)
                            .map_or("?", |section| section.name_at(x, y & 15, z));
                        if theirs != wanted {
                            extra += 1;
                            println!("extra {x} {y} {z} {theirs}");
                        }
                    }
                }
            }
            println!("  {extra} extra blocks of {wanted}");
        }
        let mut chunk_whole = (0_usize, 0_usize);
        // Every position of one name on each side, for the nearest-neighbour check below.
        // The box a structure occupies in this chunk, from the blocks it is built of, grown by a block so its
        // walls and the air just inside them are inside the box too.
        let mut structure_box: Option<(i32, i32, i32, i32, i32, i32)> = None;
        if !structure_blocks.is_empty() {
            for z in 0..16_i32 {
                for x in 0..16_i32 {
                    for y in stages.min_y()..stages.max_y() {
                        let Some(section) = sections
                            .iter()
                            .find(|section| i32::from(section.y) == y >> 4)
                        else {
                            continue;
                        };
                        if !structure_blocks
                            .iter()
                            .any(|name| name == section.name_at(x, y & 15, z))
                        {
                            continue;
                        }
                        structure_box = Some(match structure_box {
                            None => (x, y, z, x, y, z),
                            Some((low_x, low_y, low_z, high_x, high_y, high_z)) => (
                                low_x.min(x),
                                low_y.min(y),
                                low_z.min(z),
                                high_x.max(x),
                                high_y.max(y),
                                high_z.max(z),
                            ),
                        });
                    }
                }
            }
        }
        let dump = std::env::var("DS_DUMP").ok();
        // One chunk's differences, position by position: a count says how much is wrong, this says where and
        // which stage's block stands in the game's place.
        // Every position where the game has open space and this generator has rock: the cave gap, chunk by chunk.
        let dump_rock_air = std::env::var("DS_DUMP_ROCK_AIR").is_ok();
        let dump_chunk: Option<(i32, i32)> =
            std::env::var("DS_DUMP_CHUNK").ok().and_then(|value| {
                let mut parts = value.split(',').map(|part| part.trim().parse::<i32>().ok());
                match (parts.next(), parts.next()) {
                    (Some(Some(x)), Some(Some(z))) => Some((x, z)),
                    _ => None,
                }
            });
        let mut our_positions: Vec<(i32, i32, i32)> = Vec::new();
        let mut game_positions: Vec<(i32, i32, i32)> = Vec::new();
        let mut chunk_band = (0_usize, 0_usize);
        let mut chunk_differences: BTreeMap<(String, String), usize> = BTreeMap::new();
        for z in 0..16_i32 {
            for x in 0..16_i32 {
                let mut game_column: Vec<&str> = Vec::new();
                let mut our_column: Vec<&str> = Vec::new();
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
                // Our own top in the same column, from the blocks this generator produced: the surface band is
                // measured under each column's own top, so a top that is one block out moves the whole band.
                if std::env::var("DS_BIOME_DIFF").is_ok() {
                    let world_x = chunk_x * 16 + x;
                    let world_z = chunk_z * 16 + z;
                    // A height of the caller's choosing, because the biomes that matter to a cave feature are the
                    // ones at its own height and the surface check never looks down there.
                    let top = std::env::var("DS_BIOME_DIFF_Y")
                        .ok()
                        .and_then(|text| text.parse().ok())
                        .unwrap_or(top);
                    let ours = stages.biome_at(world_x, top, world_z);
                    let theirs = oracle
                        .as_ref()
                        .and_then(|grid| grid.get(&(world_x >> 2, top >> 2, world_z >> 2)))
                        .cloned();
                    println!("biome {world_x} {world_z}: ours {ours} game {theirs:?}");
                }
                if std::env::var("DS_TOPS").is_ok() {
                    let column = ((z as usize) * 16 + x as usize) * height;
                    let our_top = (stages.min_y()..stages.max_y()).rev().find(|y| {
                        let index =
                            column + usize::try_from(*y - stages.min_y()).expect("inside the span");
                        blocks[index]
                            .as_ref()
                            .is_some_and(|state| state.name() != "minecraft:air")
                    });
                    println!(
                        "top {} {}: ours {our_top:?} game {top}",
                        chunk_x * 16 + x,
                        chunk_z * 16 + z
                    );
                }
                let _ = &game_column;
                if std::env::var("DS_OURS_DUMP").is_ok() {
                    for y in stages.min_y()..stages.max_y() {
                        let column = ((z as usize) * 16 + x as usize) * height;
                        let index =
                            column + usize::try_from(y - stages.min_y()).expect("inside the span");
                        if let Some(state) = blocks[index].as_ref() {
                            println!(
                                "OURS {} {} {} {}",
                                chunk_x * 16 + x,
                                y,
                                chunk_z * 16 + z,
                                state.name()
                            );
                        }
                    }
                }
                for y in stages.min_y()..stages.max_y() {
                    let Some(section) = sections
                        .iter()
                        .find(|section| i32::from(section.y) == y >> 4)
                    else {
                        continue;
                    };
                    let game_state = section.state_at(x, y & 15, z);
                    let game = game_state.name.as_str();
                    let has_properties = !game_state.properties.is_empty();
                    if has_properties {
                        property_positions += 1;
                        *property_names.entry(game.to_owned()).or_default() += 1;
                    }
                    let column = ((z as usize) * 16 + x as usize) * height;
                    let index =
                        column + usize::try_from(y - stages.min_y()).expect("inside the span");
                    let ours = blocks[index]
                        .as_ref()
                        .map_or("minecraft:air", BlockState::name);
                    // The dripstone is counted everywhere, including inside the trial chambers the comparison
                    // skips: it is the one feature whose sample is small enough that the skipped region would
                    // otherwise be most of it.
                    // The ring of chunks around the sample has neighbours outside the file, so a carver that
                    // would have reached it never ran and its caves are not the game's. The dripstone is
                    // counted over every compared chunk and the inner nine can be read off the per-chunk lines.
                    if matches!(
                        ours,
                        "minecraft:dripstone_block" | "minecraft:pointed_dripstone"
                    ) {
                        dripstone_all.entry(ours.to_owned()).or_default().0 += 1;
                    }
                    if matches!(
                        game,
                        "minecraft:dripstone_block" | "minecraft:pointed_dripstone"
                    ) {
                        dripstone_all.entry(game.to_owned()).or_default().1 += 1;
                        if ours == game {
                            dripstone_all.entry(game.to_owned()).or_default().2 += 1;
                        }
                    }
                    // A stage this generator does not have cannot be measured against: `DS_SKIP` names the blocks
                    // the game placed that nothing here could place, and the position leaves the comparison.
                    if structure_box.is_some_and(|(low_x, low_y, low_z, high_x, high_y, high_z)| {
                        x >= low_x - 1
                            && x <= high_x + 1
                            && y >= low_y - 1
                            && y <= high_y + 1
                            && z >= low_z - 1
                            && z <= high_z + 1
                    }) {
                        continue;
                    }
                    if skipped.iter().any(|(name, band)| {
                        (name == game || name == "*")
                            && band.is_none_or(|(low, high)| y >= low && y <= high)
                    }) {
                        continue;
                    }
                    let same = ours == game;
                    if same
                        && has_properties
                        && blocks[index]
                            .as_ref()
                            .is_none_or(|state| state.properties() != &game_state.properties)
                    {
                        property_mismatches += 1;
                    }
                    let open = |name: &str| {
                        matches!(
                            name,
                            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                        )
                    };
                    if dump_rock_air && open(game) && !open(ours) {
                        println!("rockair {chunk_x} {chunk_z} {x} {y} {z}");
                    }
                    if dump_chunk.is_some_and(|(x0, z0)| (chunk_x, chunk_z) == (x0, z0)) && !same {
                        let world_x = chunk_x * 16 + x;
                        let world_z = chunk_z * 16 + z;
                        let our_label = blocks[index].as_ref().map_or_else(
                            || "minecraft:air".to_owned(),
                            |state| label(state.name(), state.properties()),
                        );
                        let game_label = label(&game_state.name, &game_state.properties);
                        println!("diff {world_x} {y} {world_z} ours {our_label} game {game_label}");
                    }
                    if y <= top && (top - y) < 12 {
                        game_column.push(game);
                        our_column.push(ours);
                    }
                    classes.0 += 1;
                    if kind_of(ours) == kind_of(game) {
                        classes.1 += 1;
                    }
                    whole.0 += 1;
                    chunk_whole.0 += 1;
                    if same {
                        whole.1 += 1;
                        chunk_whole.1 += 1;
                    } else {
                        *whole_differences
                            .entry((ours.to_owned(), game.to_owned()))
                            .or_default() += 1;
                        *differences_by_y
                            .entry((y, ours.to_owned(), game.to_owned()))
                            .or_default() += 1;
                    }
                    if only.is_some() {
                        // Did this feature's writes land where the game's own did? A write on a block the game left
                        // alone is a position error; a write where the game wrote something else is a shape error.
                        let was = before[index]
                            .as_ref()
                            .map_or("minecraft:air", BlockState::name);
                        if was != ours {
                            one_ours += 1;
                            if game != was {
                                one_landed += 1;
                            }
                        }
                    }
                    if let Some(dump) = &dump {
                        if ours == dump {
                            our_positions.push((x, y, z));
                        }
                        if game == dump {
                            game_positions.push((x, y, z));
                        }
                    }
                    // The game's count of a block includes what its other features place, and a disk or a patch on
                    // the surface is not this stage's work. DS_DEEP counts only blocks under the surface band, so a
                    // comparison of one ore is not measuring the other features' blocks.
                    let deep = std::env::var("DS_DEEP").is_err() || y <= top - BAND;
                    if deep && (watched.contains(&ours) || watched.contains(&game)) {
                        if watched.contains(&ours) {
                            counts.entry(ours.to_owned()).or_default().0 += 1;
                            heights.entry(ours.to_owned()).or_default().0 += i64::from(y);
                        }
                        if watched.contains(&game) {
                            counts.entry(game.to_owned()).or_default().1 += 1;
                            heights.entry(game.to_owned()).or_default().1 += i64::from(y);
                        }
                        if ours == game && watched.contains(&game) {
                            counts.entry(game.to_owned()).or_default().2 += 1;
                        }
                    }
                    if y <= top && y > top - BAND {
                        band.0 += 1;
                        chunk_band.0 += 1;
                        if same {
                            band.1 += 1;
                            chunk_band.1 += 1;
                        }
                        if !is_feature(game) && !is_feature(ours) {
                            rules_only.0 += 1;
                            if same {
                                rules_only.1 += 1;
                            }
                        }
                        if !same {
                            let offset = (top - y).clamp(0, 11) as usize;
                            offsets
                                .entry((ours.to_owned(), game.to_owned()))
                                .or_insert([0; 12])[offset] += 1;
                            *differences
                                .entry((ours.to_owned(), game.to_owned()))
                                .or_default() += 1;
                            *chunk_differences
                                .entry((ours.to_owned(), game.to_owned()))
                                .or_default() += 1;
                        }
                    }
                }
                if detail {
                    // Where the dirt starts and how deep it goes, counted down from the column's top.
                    let run_of = |column: &[&str]| -> (i32, usize) {
                        let mut depth = 0_usize;
                        let mut start = -1_i32;
                        for (offset, name) in column.iter().rev().enumerate() {
                            if *name == "minecraft:dirt" {
                                if start < 0 {
                                    start = offset as i32;
                                }
                                depth += 1;
                            } else if start >= 0 {
                                break;
                            }
                        }
                        (start, depth)
                    };
                    let pair = (run_of(&game_column).1, run_of(&our_column).1);
                    if pair.0 != pair.1 {
                        *thickness.entry(pair).or_default() += 1;
                        if printed_details < 12 {
                            printed_details += 1;
                            let game_run = run_of(&game_column);
                            let our_run = run_of(&our_column);
                            println!(
                                "  column ({x}, {z}) top {top} game {} at -{} for {} / ours {} at -{} for {}",
                                game_column.last().copied().unwrap_or("none"),
                                game_run.0,
                                game_run.1,
                                our_column.last().copied().unwrap_or("none"),
                                our_run.0,
                                our_run.1
                            );
                        }
                    }
                }
            }
        }
        if let Some(dump) = &dump {
            // The offset to the nearest block of the same name on the game's side: a stage whose veins are in the
            // right place shows a spike at zero, and one placed a chunk out shows a spike at sixteen.
            let mut offsets: BTreeMap<(i32, i32, i32), usize> = BTreeMap::new();
            for (x, y, z) in &our_positions {
                let nearest = game_positions
                    .iter()
                    .min_by_key(|(gx, gy, gz)| (gx - x).abs() + (gy - y).abs() + (gz - z).abs());
                if let Some((gx, gy, gz)) = nearest {
                    *offsets.entry((gx - x, gy - y, gz - z)).or_default() += 1;
                }
            }
            let mut ranked: Vec<((i32, i32, i32), usize)> = offsets.into_iter().collect();
            ranked.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            // The blobs themselves: how many, and how big. A stage whose blobs are the wrong shape shows it here
            // even when the positions are wrong, and one whose blobs are the right shape does not.
            let veins = |positions: &Vec<(i32, i32, i32)>| -> (usize, f64, i32) {
                let mut remaining: std::collections::BTreeSet<(i32, i32, i32)> =
                    positions.iter().copied().collect();
                let mut sizes = Vec::new();
                while let Some(start) = remaining.iter().next().copied() {
                    let mut stack = vec![start];
                    remaining.remove(&start);
                    let mut size = 0;
                    while let Some((x, y, z)) = stack.pop() {
                        size += 1;
                        for (dx, dy, dz) in [
                            (1, 0, 0),
                            (-1, 0, 0),
                            (0, 1, 0),
                            (0, -1, 0),
                            (0, 0, 1),
                            (0, 0, -1),
                        ] {
                            let next = (x + dx, y + dy, z + dz);
                            if remaining.remove(&next) {
                                stack.push(next);
                            }
                        }
                    }
                    sizes.push(size);
                }
                let total: i32 = sizes.iter().sum();
                let mean = if sizes.is_empty() {
                    0.0
                } else {
                    f64::from(total) / sizes.len() as f64
                };
                (sizes.len(), mean, sizes.iter().copied().max().unwrap_or(0))
            };
            let (our_blobs, our_mean, our_max) = veins(&our_positions);
            let (game_blobs, game_mean, game_max) = veins(&game_positions);
            println!(
                "  {dump}: ours at {:?}",
                our_positions.iter().take(700).collect::<Vec<_>>()
            );
            println!(
                "  {dump}: game at {:?}",
                game_positions.iter().take(70).collect::<Vec<_>>()
            );
            let near_edge = |positions: &Vec<(i32, i32, i32)>| {
                positions
                    .iter()
                    .filter(|(x, _, z)| *x < 5 || *x > 10 || *z < 5 || *z > 10)
                    .count()
            };
            println!(
                "  {dump}: near an edge, ours {} of {}, the game's {} of {}",
                near_edge(&our_positions),
                our_positions.len(),
                near_edge(&game_positions),
                game_positions.len()
            );
            println!(
                "  {dump}: blobs ours {our_blobs} (mean {our_mean:.1}, largest {our_max}) \
                 game {game_blobs} (mean {game_mean:.1}, largest {game_max})"
            );
            println!(
                "  {dump}: offsets to the nearest of the game's blocks: {}",
                ranked
                    .iter()
                    .take(6)
                    .map(|(offset, count)| format!("{offset:?} x{count}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            let mut distances: Vec<i32> = our_positions
                .iter()
                .map(|(x, y, z)| {
                    game_positions
                        .iter()
                        .map(|(gx, gy, gz)| (gx - x).abs() + (gy - y).abs() + (gz - z).abs())
                        .min()
                        .unwrap_or(999)
                })
                .collect();
            distances.sort_unstable();
            println!(
                "  {dump}: {} of ours, {} of the game's; nearest-neighbour distance median {}, closest {}",
                our_positions.len(),
                game_positions.len(),
                distances.get(distances.len() / 2).copied().unwrap_or(999),
                distances.first().copied().unwrap_or(999)
            );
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
        "{chunks} chunks, {:.1} ms a chunk: class {:.2}% of {} blocks, whole {:.2}% of {} blocks, \
         surface band {:.2}% of {} blocks, rules only {:.2}% of {} blocks",
        generation / chunks.max(1) as f64,
        percent(classes),
        classes.0,
        percent(whole),
        whole.0,
        percent(band),
        band.0,
        percent(rules_only),
        rules_only.0
    );
    let mut worst_whole: Vec<((String, String), usize)> = whole_differences.into_iter().collect();
    worst_whole.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    if only.is_some() {
        println!(
            "one feature: {one_ours} blocks written, {one_landed} of them where the game also changed the block"
        );
    }
    if std::env::var("DS_ORE_DEBUG").is_ok() {
        for (tag, block) in [
            ("minecraft:base_stone_overworld", "minecraft:deepslate"),
            ("minecraft:base_stone_overworld", "minecraft:stone"),
            ("minecraft:stone_ore_replaceables", "minecraft:andesite"),
            (
                "minecraft:deepslate_ore_replaceables",
                "minecraft:deepslate",
            ),
        ] {
            println!(
                "  tag {tag} holds {block}: {}",
                features.tag_contains(tag, block)
            );
        }
    }
    println!(
        "properties: {property_positions} positions carry them in the game's world, \
         {property_mismatches} of those are a name this generator places without them"
    );
    for (name, count) in property_names.iter().take(8) {
        println!("  {name}: {count}");
    }
    if !dripstone_all.is_empty() {
        println!("dripstone over every compared chunk, the trial-chamber boxes included:");
        for (name, (ours, game, both)) in &dripstone_all {
            println!("  {name}: ours {ours}, game {game}, in the same place {both}");
        }
    }
    if std::env::var("DS_CLUSTER_STATS").is_ok() {
        let [
            clusters,
            columns,
            floors,
            ceilings,
            stalactites,
            stalagmites,
            written,
            refused,
            base_written,
            patches,
            gate_zero,
            room_zero,
            tight,
        ] = ds_worldgen_vanilla::feature_stage::cluster_stats::read();
        println!(
            "cluster work: {clusters} clusters, {columns} columns, {floors} floors, {ceilings} ceilings, \
             {stalactites} stalactites, {stalagmites} stalagmites, {written} blocks written, {refused} refused at the origin, {base_written} base blocks written in {patches} patches, {gate_zero} heights gated to zero, {room_zero} clamped to zero, {tight} with no room to grow"
        );
    }
    println!("counts by name, ours and the game's:");
    for (name, (ours, game, both)) in &counts {
        let percent = if *ours == 0 {
            0.0
        } else {
            100.0 * *both as f64 / *ours as f64
        };
        let (ours_y, game_y) = heights.get(name).copied().unwrap_or((0, 0));
        let mean = |total: i64, count: usize| {
            if count == 0 {
                0.0
            } else {
                total as f64 / count as f64
            }
        };
        println!(
            "  {name}: ours {ours} (mean y {:.1}) game {game} (mean y {:.1}), in the same place {both} ({percent:.1}% of ours)",
            mean(ours_y, *ours),
            mean(game_y, *game)
        );
    }
    if std::env::var("DS_DIFF_Y").is_ok() {
        println!("differences by y:");
        for ((y, ours, game), count) in &differences_by_y {
            println!("  {y} {ours} {game} {count}");
        }
    }
    println!("whole chunk, biggest differences:");
    for ((ours, game), count) in worst_whole.iter().take(10) {
        println!("  {count} ours {ours} game {game}");
    }
    if detail {
        println!("dirt thickness, game and ours, for the columns that differ:");
        for ((game, ours), count) in &thickness {
            println!("  game {game} ours {ours}: {count} columns");
        }
    }
    let mut worst: Vec<((String, String), usize)> = differences.into_iter().collect();
    worst.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for ((ours, game), count) in worst.iter().take(10) {
        let spread =
            offsets
                .get(&(ours.clone(), game.clone()))
                .map_or_else(String::new, |counts| {
                    counts
                        .iter()
                        .enumerate()
                        .filter(|(_, count)| **count > 0)
                        .map(|(offset, count)| format!("-{offset}:{count}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                });
        println!("  {count} ours {ours} game {game}  at {spread}");
    }
}
