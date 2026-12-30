//! Compare the fluid our aquifer picks against the fluid in a generated world.
//!
//! Usage: cargo run --release -p ds-worldgen-vanilla --example aquifer-parity -- \
//!            <pack>/data/minecraft/worldgen <region file> <world seed> [chunks]
//!
//! The density decides where rock is; the aquifer decides what fills the space the density leaves. This walks a
//! generated chunk block by block and asks our aquifer the same question the game asked its own: given the
//! density here, is this block rock, water, lava or air.
//!
//! The comparison is per class, because the three classes fail differently. A block we call solid where the game
//! has water is a cave the carvers dug and we have not; a block we call water where the game has rock is an
//! aquifer cell that reaches further than the game's. Neither is a density error, and reporting one number over
//! all of them would hide both.
//!
//! The aquifer is rebuilt per chunk, as the game builds one per chunk, so its cell cache starts empty each time.

use std::path::PathBuf;
use std::time::Instant;

use ds_chunk::decode_chunk as decode_sections;
use ds_nbt::Tag;
use ds_worldgen_vanilla::aquifer::{
    Aquifer, Fluid, GlobalFluid, Substance, SurfaceLevels, skip_sampling_above_y,
};
use ds_worldgen_vanilla::carver::parse_config;
use ds_worldgen_vanilla::climate::{TargetPoint, load_parameter_list, nearest_biome, quantize};
use ds_worldgen_vanilla::carving::{
    CarveStats, CarverGeometry, CarvingMask, carve, generate_carving_mask,
};
use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::provider::AnchorContext;
use ds_worldgen_vanilla::{
    DensityFunctions, NoiseSet, load_noise_definitions, load_noise_settings,
};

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

fn coordinate(root: &Tag, key: &str) -> i32 {
    match root.get(key) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

/// One node of the aquifer's configuration, which the settings file keeps beside the router.
fn node(aquifers: &ds_json::Value, key: &str) -> ds_json::Value {
    aquifers
        .get(key)
        .unwrap_or_else(|| panic!("the settings name the aquifer's {key}"))
        .clone()
}

fn index(kind: Kind) -> usize {
    match kind {
        Kind::Solid => 0,
        Kind::Fluid => 1,
        Kind::Air => 2,
    }
}

#[allow(clippy::too_many_lines)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(pack), Some(region)) = (arguments.next(), arguments.next()) else {
        eprintln!(
            "usage: aquifer-parity <pack>/data/minecraft/worldgen <region file> <seed> [chunks]"
        );
        return;
    };
    let world_seed: i64 = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let limit: usize = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1);
    // An optional list of carver ids, which is what makes the comparison a carving one as well as a density
    // one. The same list is used for every source chunk, which is exact where the chunks' biomes agree on their
    // carvers and an approximation where they do not.
    let carver_ids: Vec<String> = arguments
        .next()
        .map_or_default(|value| value.split(',').map(str::to_owned).collect());
    // A dumped overworld parameter list. With it, each source chunk's carvers come from that chunk's own biome,
    // which is what the game does; without it every source chunk gets the list above, which is an approximation.
    let parameters_path: Option<PathBuf> = arguments.next().map(PathBuf::from);
    let pack = PathBuf::from(pack);
    let definitions = load_noise_definitions(&pack.join("noise")).expect("noise definitions");
    let noises = NoiseSet::from_definitions(world_seed, &definitions);
    let functions = DensityFunctions::load(&pack.join("density_function")).expect("functions");
    let settings =
        load_noise_settings(&pack.join("noise_settings/overworld.json")).expect("settings");
    let density =
        compile(&settings.router["final_density"], &functions, &noises).expect("final density");
    let aquifers = &settings
        .document
        .get("aquifers")
        .expect("the settings name the aquifer's noises");
    let barrier = compile(&node(aquifers, "barrier"), &functions, &noises).expect("barrier noise");
    let floodedness = compile(
        &node(aquifers, "fluid_level_floodedness"),
        &functions,
        &noises,
    )
    .expect("floodedness noise");
    let spread =
        compile(&node(aquifers, "fluid_level_spread"), &functions, &noises).expect("spread noise");
    let lava = compile(&node(aquifers, "lava"), &functions, &noises).expect("lava noise");
    let exclusion =
        compile(&node(aquifers, "exclusion"), &functions, &noises).expect("exclusion function");
    let surface =
        compile(&node(aquifers, "surface_level"), &functions, &noises).expect("surface level");

    let floodedness = |x: i32, y: i32, z: i32| {
        eval(
            &floodedness,
            f64::from(x),
            f64::from(y),
            f64::from(z),
            &noises,
        )
    };
    let spread =
        |x: i32, y: i32, z: i32| eval(&spread, f64::from(x), f64::from(y), f64::from(z), &noises);
    let barrier =
        |x: i32, y: i32, z: i32| eval(&barrier, f64::from(x), f64::from(y), f64::from(z), &noises);
    let lava =
        |x: i32, y: i32, z: i32| eval(&lava, f64::from(x), f64::from(y), f64::from(z), &noises);
    let exclusion = |x: i32, y: i32, z: i32| {
        eval(
            &exclusion,
            f64::from(x),
            f64::from(y),
            f64::from(z),
            &noises,
        )
    };
    let factory = noises
        .world()
        .expect("a world seed")
        .source("minecraft:aquifer");
    let at = |x: i32, y: i32, z: i32| factory.at(x, y, z);

    let carvers: Vec<(f32, CarverGeometry)> = carver_ids
        .iter()
        .map(|id| {
            let name = id.rsplit(':').next().unwrap_or(id);
            let path = pack.join("carver").join(format!("{name}.json"));
            let text = std::fs::read_to_string(&path).expect("a carver config");
            let value = ds_json::parse(&text).expect("valid json");
            let config = parse_config(&value).expect("a readable carver config");
            (config.probability, CarverGeometry::from(&config))
        })
        .collect();
    let anchor = AnchorContext {
        min_y: -64,
        max_y: 320,
    };
    // The carvers a source chunk starts come from the biome at that chunk's corner, sampled in quart coordinates
    // (the game asks for quart x, zero, quart z, which is the chunk's minimum block column at height zero), and
    // the order of that biome's carver list is part of the seed.
    let parameters = parameters_path.as_ref().map(|path| {
        load_parameter_list(path).expect("the parameter list")
    });
    let axes = [
        "temperature",
        "vegetation",
        "continents",
        "erosion",
        "depth",
        "ridges",
    ]
    .map(|name| {
        compile(&settings.router[name], &functions, &noises)
            .unwrap_or_else(|error| panic!("{name} does not compile: {error:?}"))
    });
    let mut biome_carvers: std::collections::BTreeMap<String, Vec<(f32, CarverGeometry)>> =
        std::collections::BTreeMap::new();
    if parameters.is_some() {
        for entry in std::fs::read_dir(pack.join("biome")).expect("a biome directory") {
            let path = entry.expect("a biome file").path();
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_owned();
            let text = std::fs::read_to_string(&path).expect("a biome file");
            let value = ds_json::parse(&text).expect("valid json");
            let Some(list) = value.get("carvers").and_then(ds_json::Value::as_array) else {
                continue;
            };
            let mut carvers_here = Vec::new();
            for id in list {
                let Some(id) = id.as_str() else { continue };
                let carver_name = id.rsplit(':').next().unwrap_or(id);
                let carver_path = pack.join("carver").join(format!("{carver_name}.json"));
                let Ok(carver_text) = std::fs::read_to_string(&carver_path) else {
                    continue;
                };
                let carver_value = ds_json::parse(&carver_text).expect("valid json");
                // A canyon does not parse as a cave and is not carved here. It still takes its slot in the list,
                // because the index in the biome's carver list is part of the seed, so it goes in with a
                // probability of zero: the draw happens and nothing is carved.
                match parse_config(&carver_value) {
                    Ok(config) => carvers_here.push((config.probability, CarverGeometry::from(&config))),
                    Err(_) => {
                        let placeholder = parse_config(
                            &ds_json::parse(
                                &std::fs::read_to_string(pack.join("carver/cave.json"))
                                    .expect("a carver config"),
                            )
                            .expect("valid json"),
                        )
                        .expect("a readable carver config");
                        carvers_here.push((0.0, CarverGeometry::from(&placeholder)));
                    }
                }
            }
            biome_carvers.insert(name, carvers_here);
        }
    }
    let dump_dir: Option<PathBuf> = arguments.next().map(PathBuf::from);
    for (probability, geometry) in &carvers {
        println!(
            "carver probability {probability} height {}..={}",
            geometry.height.min.resolve(&anchor),
            geometry.height.max.resolve(&anchor)
        );
    }

    let mut levels = SurfaceLevels::new(|x: i32, z: i32| {
        eval(&surface, f64::from(x), 0.0, f64::from(z), &noises).floor() as i32
    });

    let bytes = std::fs::read(&region).expect("the region file");
    let raw = ds_trace::read_region(&bytes).expect("a readable region");
    let started = Instant::now();
    let mut chunks = 0_usize;
    let mut totals = [0_usize; 3];
    let mut agreeing = [0_usize; 3];
    let mut matrix = [[0_usize; 3]; 3];
    let mut open_total = 0_usize;
    let mut open_agree = 0_usize;
    let mut open_fluid_total = 0_usize;
    let mut open_fluid_agree = 0_usize;
    let mut open_air_total = 0_usize;
    let mut open_air_agree = 0_usize;
    let mut wall_total = 0_usize;
    let mut wall_open = 0_usize;
    let mut lava_right = 0_usize;
    let mut lava_wrong = 0_usize;
    let mut fluid_right = 0_usize;
    let mut fluid_wrong = 0_usize;
    let mut printed = 0_usize;
    // How many blocks our mask carves, and how many of those still disagree with the game: a mask that carves
    // the right places shows up as agreements, and one that carves the wrong places as disagreements here.
    let mut mask_total = 0_usize;
    let mut mask_agree = 0_usize;
    let mut mask_disagree = 0_usize;
    let mut mask_y_min = i32::MAX;
    let mut mask_y_max = i32::MIN;
    let mut missed_y_min = i32::MAX;
    let mut missed_y_max = i32::MIN;
    let mut missed_total = 0_usize;
    let mut missed_in_mask = 0_usize;
    // A slab histogram of where our carving lands against where the game's caves are.
    let mut carved_slabs = [0_usize; 25];
    let mut missed_slabs = [0_usize; 25];
    // The shape of the blocks the game has open and we call rock: a ravine covers a whole chunk and a narrow
    // height band, a cave cluster does not.
    let mut missed_x = (i32::MAX, i32::MIN);
    let mut missed_z = (i32::MAX, i32::MIN);
    let mut missed_columns = std::collections::BTreeSet::new();
    for chunk in &raw {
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
        let chunk_z_for_mask = coordinate(&root, "zPos");
        let (mask, stats): (CarvingMask, CarveStats) = if carvers.is_empty() {
            (CarvingMask::new(0, 0), CarveStats::default())
        } else {
            generate_carving_mask(
                world_seed,
                (chunk_x, chunk_z_for_mask),
                -64,
                320,
                &anchor,
                |source_x, source_z| match parameters.as_ref() {
                    None => carvers.clone(),
                    Some(entries) => {
                        let x = f64::from(source_x * 16);
                        let z = f64::from(source_z * 16);
                        let mut values = [0_i64; 6];
                        for (index, axis) in axes.iter().enumerate() {
                            values[index] = quantize(eval(axis, x, 0.0, z, &noises) as f32);
                        }
                        let target = TargetPoint::new(
                            values[0], values[1], values[2], values[3], values[4], values[5],
                        );
                        nearest_biome(entries, &target)
                            .and_then(|entry| {
                                biome_carvers
                                    .get(entry.biome.rsplit(':').next().unwrap_or(&entry.biome))
                                    .cloned()
                            })
                            .unwrap_or_default()
                    }
                },
            )
        };
        if std::env::var("DS_MASK_SOURCES").is_ok() && !carvers.is_empty() {
            // Which source chunks actually put blocks in this chunk, so a missing block can be traced to the
            // source and carver that should have carved it.
            let mut random = ds_noise::legacy::LegacyRandom::new(0);
            for dx in -8..=8_i32 {
                for dz in -8..=8_i32 {
                    let source = (chunk_x + dx, chunk_z_for_mask + dz);
                    let list = match parameters.as_ref() {
                        None => carvers.clone(),
                        Some(entries) => {
                            let x = f64::from(source.0 * 16);
                            let z = f64::from(source.1 * 16);
                            let mut values = [0_i64; 6];
                            for (index, axis) in axes.iter().enumerate() {
                                values[index] = quantize(eval(axis, x, 0.0, z, &noises) as f32);
                            }
                            let target = TargetPoint::new(
                                values[0], values[1], values[2], values[3], values[4], values[5],
                            );
                            nearest_biome(entries, &target)
                                .and_then(|entry| {
                                    biome_carvers
                                        .get(entry.biome.rsplit(':').next().unwrap_or(&entry.biome))
                                        .cloned()
                                })
                                .unwrap_or_default()
                        }
                    };
                    for (index, (probability, geometry)) in list.iter().enumerate() {
                        random.set_large_feature_seed(world_seed + index as i64, source.0, source.1);
                        if random.next_float() > *probability {
                            continue;
                        }
                        let mut solo = CarvingMask::new(-64, 320);
                        let mut solo_stats = CarveStats::default();
                        carve(
                            &mut random,
                            (chunk_x, chunk_z_for_mask),
                            source,
                            &anchor,
                            geometry,
                            &mut solo,
                            &mut solo_stats,
                        );
                        if solo.count() > 0 {
                            println!(
                                "  source ({}, {}) carver {index} -> {} blocks",
                                source.0,
                                source.1,
                                solo.count()
                            );
                        }
                    }
                }
            }
        }
        mask_total += mask.count();
        if let Some(directory) = dump_dir.as_ref() {
            let mut blocks: Vec<String> = Vec::new();
            for x in 0..16_i32 {
                for z in 0..16_i32 {
                    for y in -64..320 {
                        if mask.contains(x, y, z) {
                            blocks.push(format!("{x} {y} {z}"));
                        }
                    }
                }
            }
            blocks.sort();
            let path = directory.join(format!("ours_{chunk_x}_{chunk_z_for_mask}.txt"));
            std::fs::write(&path, blocks.join("\n") + "\n").expect("a dump file");
        }
        if !carvers.is_empty() {
            println!(
                "chunk {chunk_x} {chunk_z_for_mask} mask blocks {} from {} tunnels and {} rooms",
                mask.count(),
                stats.tunnels,
                stats.rooms
            );
        }
        let chunk_z = coordinate(&root, "zPos");
        // The game takes the highest surface over the box its own cells cover, which reaches one cell past the
        // chunk on the west and south and a cell and a half past on the east and north.
        let highest = levels.max_in(
            chunk_x * 16 - 16,
            chunk_z * 16 - 16,
            chunk_x * 16 + 25,
            chunk_z * 16 + 25,
        );
        let skip = skip_sampling_above_y(highest);
        let mut aquifer = Aquifer::new(
            &mut levels,
            GlobalFluid::overworld(settings.sea_level),
            skip,
            &floodedness,
            &spread,
            &barrier,
            &lava,
            &exclusion,
            &at,
        );
        for section in &sections {
            for local_y in 0..16 {
                let y = i32::from(section.y) * 16 + local_y;
                for z in 0..16_i32 {
                    for x in 0..16_i32 {
                        let block_x = chunk_x * 16 + x;
                        let block_z = chunk_z * 16 + z;
                        let value = eval(
                            &density,
                            f64::from(block_x),
                            f64::from(y),
                            f64::from(block_z),
                            &noises,
                        );
                        let carved = !carvers.is_empty() && mask.contains(x, y, z);
                        if carved {
                            mask_y_min = mask_y_min.min(y);
                            carved_slabs[((y + 64) / 16).clamp(0, 24) as usize] += 1;
                            mask_y_max = mask_y_max.max(y);
                            if kind_of(section.name_at(x, local_y, z)) == Kind::Air {
                                mask_agree += 1;
                            } else {
                                mask_disagree += 1;
                            }
                        }
                        let density_here = if carved { 0.0 } else { value };
                        let substance = aquifer.substance(block_x, y, block_z, density_here);
                        let ours = match substance {
                            Substance::Solid => Kind::Solid,
                            Substance::Water | Substance::Lava => Kind::Fluid,
                            Substance::Air => Kind::Air,
                        };
                        let name = section.name_at(x, local_y, z);
                        let expected = kind_of(name);
                        if expected == Kind::Air && ours == Kind::Solid {
                            missed_total += 1;
                            missed_slabs[((y + 64) / 16).clamp(0, 24) as usize] += 1;
                            missed_x = (missed_x.0.min(x), missed_x.1.max(x));
                            missed_z = (missed_z.0.min(z), missed_z.1.max(z));
                            missed_columns.insert((x, z));
                            missed_y_min = missed_y_min.min(y);
                            missed_y_max = missed_y_max.max(y);
                            if carved {
                                missed_in_mask += 1;
                            }
                        }
                        totals[index(expected)] += 1;
                        matrix[index(expected)][index(ours)] += 1;
                        if ours == expected {
                            agreeing[index(expected)] += 1;
                        } else if printed < 8 {
                            printed += 1;
                            println!(
                                "difference {block_x} {y} {block_z} game {name} ours {substance:?}"
                            );
                        }
                        // The aquifer's own decisions, separated from everything the carvers do: only blocks
                        // where the density already agrees that there is no rock, so a difference here is the
                        // aquifer's and not a cave we have not dug.
                        if value <= 0.0 && expected != Kind::Solid {
                            open_total += 1;
                            if ours == expected {
                                open_agree += 1;
                            }
                            // A block the game flooded and we call rock: is it inside a cave, or a wall? If it has
                            // an air neighbour the carvers opened it and the aquifer filled it, which is what the
                            // pressure rule should have done had it seen the carved density.
                            if expected == Kind::Fluid
                                && substance == Substance::Solid
                                && local_y > 0
                                && local_y < 15
                            {
                                wall_total += 1;
                                let mut open = false;
                                for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                                    let nx = x + dx;
                                    let nz = z + dz;
                                    if (0..16).contains(&nx) && (0..16).contains(&nz) {
                                        let neighbour = section.name_at(nx, local_y, nz);
                                        if kind_of(neighbour) == Kind::Air {
                                            open = true;
                                        }
                                    }
                                }
                                if kind_of(section.name_at(x, local_y + 1, z)) == Kind::Air {
                                    open = true;
                                }
                                if open {
                                    wall_open += 1;
                                }
                            }
                            if expected == Kind::Fluid {
                                open_fluid_total += 1;
                                if ours == Kind::Fluid {
                                    open_fluid_agree += 1;
                                }
                            } else {
                                open_air_total += 1;
                                if ours == Kind::Air {
                                    open_air_agree += 1;
                                }
                            }
                        }
                        // A block the game flooded and we call rock: is it inside a cave, or a wall? If it has
                        // an air neighbour the carvers opened it and the aquifer filled it, which is what the
                        // pressure rule should have done had it seen the carved density.
                        if expected == Kind::Fluid
                            && substance == Substance::Solid
                            && local_y > 0
                            && local_y < 15
                        {
                            wall_total += 1;
                            let mut open = false;
                            for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                                let nx = x + dx;
                                let nz = z + dz;
                                if (0..16).contains(&nx) && (0..16).contains(&nz) {
                                    let neighbour = section.name_at(nx, local_y, nz);
                                    if kind_of(neighbour) == Kind::Air {
                                        open = true;
                                    }
                                }
                            }
                            if kind_of(section.name_at(x, local_y + 1, z)) == Kind::Air {
                                open = true;
                            }
                            if open {
                                wall_open += 1;
                            }
                        }
                        if expected == Kind::Fluid {
                            if name == "minecraft:lava" {
                                if substance == Substance::Lava {
                                    lava_right += 1;
                                } else {
                                    lava_wrong += 1;
                                }
                            } else if substance == Substance::Water {
                                fluid_right += 1;
                            } else {
                                fluid_wrong += 1;
                            }
                        }
                    }
                }
            }
        }
        chunks += 1;
        if chunks >= limit {
            break;
        }
    }
    println!("chunks compared: {chunks}");
    for (row, label) in ["solid", "fluid", "air"].iter().enumerate() {
        let total = totals[row];
        if total > 0 {
            println!(
                "game {label}: {} of {total} blocks agree ({:.2}%)",
                agreeing[row],
                agreeing[row] as f64 * 100.0 / total as f64
            );
            println!(
                "  we said solid {} fluid {} air {}",
                matrix[row][0], matrix[row][1], matrix[row][2]
            );
        }
    }
    if open_total > 0 {
        println!(
            "where the density already agrees there is no rock: {open_agree} of {open_total} match ({:.2}%)",
            open_agree as f64 * 100.0 / open_total as f64
        );
        if open_fluid_total > 0 {
            println!(
                "  of those, the game has fluid: {open_fluid_agree} of {open_fluid_total} we agree ({:.2}%)",
                open_fluid_agree as f64 * 100.0 / open_fluid_total as f64
            );
        }
        if open_air_total > 0 {
            println!(
                "  of those, the game has air: {open_air_agree} of {open_air_total} we agree ({:.2}%)",
                open_air_agree as f64 * 100.0 / open_air_total as f64
            );
        }
    }
    if wall_total > 0 {
        println!(
            "of the {wall_total} blocks the game flooded and we call rock, {wall_open} touch air in the game's chunk ({:.1}%)",
            wall_open as f64 * 100.0 / wall_total as f64
        );
    }
    let fluid_total = fluid_right + fluid_wrong;
    if fluid_total > 0 {
        println!(
            "game water: {fluid_right} of {fluid_total} we call water ({:.2}%)",
            fluid_right as f64 * 100.0 / fluid_total as f64
        );
    }
    let lava_total = lava_right + lava_wrong;
    if lava_total > 0 {
        println!(
            "game lava: {lava_right} of {lava_total} we call lava ({:.2}%)",
            lava_right as f64 * 100.0 / lava_total as f64
        );
    }
    let _ = Fluid::Water;
    let total: usize = totals.iter().sum();
    let agree: usize = agreeing.iter().sum();
    if total > 0 {
        println!(
            "every block: {agree} of {total} have the game's class, solid, fluid or air ({:.2}%)",
            agree as f64 * 100.0 / total as f64
        );
    }
    println!("carved by us: {mask_total} blocks");
    println!("  the game also has these open: {mask_agree}");
    println!("  the game has these solid: {mask_disagree}");
    println!("our carved blocks span y {mask_y_min}..={mask_y_max}");
    println!("caves we call rock: {missed_total}, y {missed_y_min}..={missed_y_max}");
    println!("  of those, inside our mask: {missed_in_mask}");
    println!(
        "  their x span {}..={} z span {}..={}",
        missed_x.0, missed_x.1, missed_z.0, missed_z.1
    );
    println!("  distinct columns they cover: {}", missed_columns.len());
    for slab in 0..25 {
        if carved_slabs[slab] > 0 || missed_slabs[slab] > 0 {
            let y = slab as i32 * 16 - 64;
            println!(
                "slab y {y}: ours {} game {}",
                carved_slabs[slab], missed_slabs[slab]
            );
        }
    }
    println!("time: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
}
