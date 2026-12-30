//! One carver's carve for one source chunk, the way the driver makes it, dumped block by block.
//!
//! This exists to be compared with the game's own carve for the same source chunk and seed: the comparison the
//! whole-chunk example cannot make, because there every source chunk's blocks land in the same mask.
//!
//! This is a measurement harness, not shipped code: it mirrors the game's own argument names (x, y, z, yaw,
//! pitch) and its modes make one long function, both of which the lints would otherwise rewrite into something
//! that no longer lines up with the bytecode it is compared against.
#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines
)]

//! Usage: carve-single <pack> <seed> <carverIndex> <sourceX> <sourceZ> <targetX> <targetZ> <outFile>

use std::path::PathBuf;

use ds_noise::legacy::LegacyRandom;
use ds_worldgen_vanilla::carver::parse_config;
use ds_worldgen_vanilla::carving::{CarveStats, CarverGeometry, CarvingMask, carve};
use ds_worldgen_vanilla::cave::{Tunnel, TunnelStart, WalkSink, create_tunnel};
use ds_worldgen_vanilla::provider::AnchorContext;

struct RecordingSink<'a> {
    chunk: (i32, i32),
    mask: &'a mut CarvingMask,
}

impl WalkSink for RecordingSink<'_> {
    fn reaches(&mut self, _x: f64, _z: f64, _step: i32, _max_steps: i32, _thickness: f32) -> bool {
        true
    }

    fn carve(&mut self, tunnel: &Tunnel) {
        ds_worldgen_vanilla::carver::carve_ellipsoid(
            self.chunk.0,
            self.chunk.1,
            tunnel.x,
            tunnel.y,
            tunnel.z,
            tunnel.radius_xz,
            tunnel.radius_y,
            self.mask,
            |_, _, _, _| false,
        );
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if std::env::var("DS_ROOM_ONLY").is_ok() {
        // One room, exactly as the carve makes it, so the room can be diffed against the game's own createRoom.
        let x: f64 = arguments[1].parse().expect("x");
        let y: f64 = arguments[2].parse().expect("y");
        let z: f64 = arguments[3].parse().expect("z");
        let thickness: f32 = arguments[4].parse().expect("thickness");
        let vertical: f64 = arguments[5].parse().expect("vertical");
        let floor: f64 = arguments[6].parse().expect("floor");
        let clip_x: i32 = arguments[7].parse().expect("clip x");
        let clip_z: i32 = arguments[8].parse().expect("clip z");
        let size = 1.5 + f64::from(thickness);
        let mut mask = CarvingMask::new(-64, 320);
        ds_worldgen_vanilla::carver::carve_ellipsoid(
            clip_x,
            clip_z,
            x + 1.0,
            y,
            z,
            size,
            size * vertical,
            &mut mask,
            |dx, dy, dz, _| ds_worldgen_vanilla::carver::skip_below_floor(dx, dy, dz, floor),
        );
        let mut blocks: Vec<String> = Vec::new();
        for bx in 0..16 {
            for bz in 0..16 {
                for by in -64..320 {
                    if mask.contains(bx, by, bz) {
                        blocks.push(format!("{bx} {by} {bz}"));
                    }
                }
            }
        }
        blocks.sort();
        println!("blocks {}", blocks.len());
        for block in &blocks {
            println!("block {block}");
        }
        return;
    }
    if std::env::var("DS_WALK").is_ok() {
        // The walk on its own, with the arguments CarverBlocks.java takes, so the two can be diffed directly.
        let seed: i64 = arguments[1].parse().expect("a walk seed");
        let start = (
            arguments[2].parse::<f64>().expect("x"),
            arguments[3].parse::<f64>().expect("y"),
            arguments[4].parse::<f64>().expect("z"),
        );
        let thickness: f32 = arguments[5].parse().expect("thickness");
        let max_steps: i32 = arguments[6].parse().expect("max steps");
        let start_vertical: f32 = arguments
            .get(7)
            .and_then(|value| value.parse().ok())
            .unwrap_or(1.0);
        let number = |index: usize, fallback: f32| -> f32 {
            arguments
                .get(index)
                .and_then(|value| value.parse().ok())
                .unwrap_or(fallback)
        };
        let horizontal = number(8, 1.0);
        let vertical = number(9, 1.0);
        let yaw = number(10, 0.5);
        let pitch = number(11, 0.0);
        let mut mask = CarvingMask::new(-64, 320);
        let clip = (
            arguments
                .get(12)
                .and_then(|value| value.parse().ok())
                .unwrap_or((start.0 / 16.0).floor() as i32),
            arguments
                .get(13)
                .and_then(|value| value.parse().ok())
                .unwrap_or((start.2 / 16.0).floor() as i32),
        );
        let mut sink = RecordingSink {
            chunk: clip,
            mask: &mut mask,
        };
        create_tunnel(
            &TunnelStart {
                seed,
                x: start.0,
                y: start.1,
                z: start.2,
                horizontal,
                vertical,
                start_vertical,
                thickness,
                yaw,
                pitch,
                from_step: 0,
                max_steps,
            },
            &mut sink,
        );
        let mut blocks: Vec<String> = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                for y in -64..320 {
                    if mask.contains(x, y, z) {
                        blocks.push(format!("{x} {y} {z}"));
                    }
                }
            }
        }
        blocks.sort();
        for block in &blocks {
            println!("block {block}");
        }
        return;
    }
    let pack = PathBuf::from(&arguments[0]);
    let world_seed: i64 = arguments[1].parse().expect("a seed");
    let index: usize = arguments[2].parse().expect("a carver index");
    let source: (i32, i32) = (
        arguments[3].parse().expect("a source x"),
        arguments[4].parse().expect("a source z"),
    );
    let target: (i32, i32) = (
        arguments[5].parse().expect("a target x"),
        arguments[6].parse().expect("a target z"),
    );
    let out = PathBuf::from(&arguments[7]);

    let names = ["cave", "cave_extra_underground"];
    let name = names.get(index).copied().unwrap_or("cave");
    let text = std::fs::read_to_string(pack.join("carver").join(format!("{name}.json")))
        .expect("a carver config");
    let value = ds_json::parse(&text).expect("valid json");
    let config = parse_config(&value).expect("a readable carver config");
    let geometry = CarverGeometry::from(&config);

    let anchor = AnchorContext {
        min_y: -64,
        max_y: 320,
    };
    if std::env::var("DS_DRAWS").is_ok() {
        let mut random = LegacyRandom::new(0);
        random.set_large_feature_seed(world_seed + index as i64, source.0, source.1);
        let start_float = random.next_float();
        println!(
            "startFloat {start_float} probability {}",
            config.probability
        );
        let count = geometry.count.sample(&mut random);
        println!("count {count}");
        for i in 0..count {
            let x = source.0 * 16 + random.next_int_bounded(16);
            let y = geometry.height.sample(&mut random, &anchor);
            let z = source.1 * 16 + random.next_int_bounded(16);
            let h = geometry.horizontal.sample(&mut random);
            let v = geometry.vertical.sample(&mut random);
            let sv = geometry.start_vertical.sample(&mut random);
            let floor = geometry.floor.sample(&mut random);
            let room = random.next_int_bounded(4);
            println!("start {i} {x} {y} {z} {h} {v} {sv} {floor} room {room}");
            let tunnels = if room == 0 {
                let rv = geometry.room_vertical.sample(&mut random);
                let rt = 1.0 + random.next_float() * 6.0;
                println!("room numbers {rv} {rt}");
                1 + random.next_int_bounded(4)
            } else {
                1
            };
            for _ in 0..tunnels {
                let yaw = random.next_float() * std::f32::consts::TAU;
                let pitch = (random.next_float() - 0.5) / 4.0;
                // The game's getThickness asks nextInt(10) whenever the weird bias is on, before it maybe
                // draws two more floats; leaving that draw out shifts every value after it.
                let mut thickness = geometry.thickness.sample(&mut random);
                if geometry.weird_thickness_bias && random.next_int_bounded(10) == 0 {
                    thickness *= 1.0 + random.next_float() * random.next_float() * 3.0;
                }
                let steps = 112 - random.next_int_bounded(28);
                let seed = random.next_long();
                println!(
                    "tunnel yaw {yaw} pitch {pitch} thickness {thickness} steps {steps} seed {seed}"
                );
            }
        }
        return;
    }
    let mut mask = CarvingMask::new(-63, 313);
    let mut stats = CarveStats::default();
    let mut random = LegacyRandom::new(0);
    random.set_large_feature_seed(world_seed + index as i64, source.0, source.1);
    let starts = random.next_float() <= config.probability;
    println!("starts {starts}");
    if starts {
        carve(
            &mut random,
            target,
            source,
            &anchor,
            &geometry,
            &mut mask,
            &mut stats,
        );
    }

    let mut blocks: Vec<String> = Vec::new();
    for x in 0..16 {
        for z in 0..16 {
            for y in -64..320 {
                if mask.contains(x, y, z) {
                    blocks.push(format!("{x} {y} {z}"));
                }
            }
        }
    }
    blocks.sort();
    println!("blocks {}", blocks.len());
    println!("rooms {} tunnels {}", stats.rooms, stats.tunnels);
    for block in blocks.iter().take(5) {
        println!("first {block}");
    }
    std::fs::write(out, blocks.join("\n") + "\n").expect("a dump file");
}
