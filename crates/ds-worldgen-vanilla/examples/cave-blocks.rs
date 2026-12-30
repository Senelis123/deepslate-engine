//! The blocks our cave walk removes, printed the way the game's own carver prints them.
//!
//! Compare with `tools/parity/CarverBlocks.java`: same parameters, same lines, and a diff that is either empty
//! or a list of the blocks the two disagree about.

use ds_worldgen_vanilla::carver::{CarveOutput, carve_ellipsoid};
use ds_worldgen_vanilla::cave::{Tunnel, TunnelStart, WalkSink, can_reach, create_tunnel};

struct Printer {
    blocks: Vec<(i32, i32, i32)>,
}

impl CarveOutput for Printer {
    fn carve(&mut self, x: i32, y: i32, z: i32) {
        self.blocks.push((x, y, z));
    }

    fn min_y(&self) -> i32 {
        -64
    }

    fn max_y(&self) -> i32 {
        320
    }
}

impl WalkSink for Printer {
    fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool {
        can_reach(0, 0, x, z, step, max_steps, thickness)
    }

    fn carve(&mut self, tunnel: &Tunnel) {
        if std::env::var("TUNNELS").is_ok() {
            eprintln!(
                "tunnel {} {} {} {} {}",
                tunnel.x, tunnel.y, tunnel.z, tunnel.radius_xz, tunnel.radius_y
            );
        }
        carve_ellipsoid(
            0,
            0,
            tunnel.x,
            tunnel.y,
            tunnel.z,
            tunnel.radius_xz,
            tunnel.radius_y,
            self,
            |_, _, _, _| false,
        );
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("one") {
        args.remove(0);
        let x: f64 = args[0].parse().expect("x");
        let y: f64 = args[1].parse().expect("y");
        let z: f64 = args[2].parse().expect("z");
        let radius_xz: f64 = args[3].parse().expect("radius xz");
        let radius_y: f64 = args[4].parse().expect("radius y");
        let mut printer = Printer { blocks: Vec::new() };
        carve_ellipsoid(
            0,
            0,
            x,
            y,
            z,
            radius_xz,
            radius_y,
            &mut printer,
            |_, _, _, _| false,
        );
        printer.blocks.sort_unstable();
        printer.blocks.dedup();
        for (bx, by, bz) in &printer.blocks {
            println!("block {bx} {by} {bz}");
        }
        return;
    }
    assert!(
        args.len() >= 6,
        "usage: cave-blocks <seed> <x> <y> <z> <thickness> <maxSteps> [startVertical]"
    );
    let seed: i64 = args[0].parse().expect("seed");
    let x: f64 = args[1].parse().expect("x");
    let y: f64 = args[2].parse().expect("y");
    let z: f64 = args[3].parse().expect("z");
    let thickness: f32 = args[4].parse().expect("thickness");
    let max_steps: i32 = args[5].parse().expect("max steps");
    let start_vertical: f32 = match args.get(6) {
        Some(value) => value.parse().expect("start vertical"),
        None => 1.0,
    };
    let start = TunnelStart {
        seed,
        x,
        y,
        z,
        horizontal: 1.0,
        vertical: 1.0,
        start_vertical,
        thickness,
        yaw: 0.5,
        pitch: 0.0,
        from_step: 0,
        max_steps,
    };
    let mut printer = Printer { blocks: Vec::new() };
    create_tunnel(&start, &mut printer);
    printer.blocks.sort_unstable();
    printer.blocks.dedup();
    for (bx, by, bz) in &printer.blocks {
        println!("block {bx} {by} {bz}");
    }
}
