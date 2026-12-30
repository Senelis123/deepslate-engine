use ds_noise::legacy::LegacyRandom;
use ds_worldgen_vanilla::carver::CarveOutput;
use ds_worldgen_vanilla::cave::CaveCarver;
use ds_worldgen_vanilla::provider::{
    AnchorContext, FloatProvider, HeightProvider, IntProvider, VerticalAnchor,
};

struct Recorder {
    positions: Vec<String>,
}

impl CarveOutput for Recorder {
    fn carve(&mut self, x: i32, y: i32, z: i32) {
        self.positions.push(format!("{x} {y} {z}"));
    }
    fn min_y(&self) -> i32 {
        -64
    }
    fn max_y(&self) -> i32 {
        319
    }
}

fn main() {
    let carver = CaveCarver {
        probability: 1.0,
        y: HeightProvider {
            min: VerticalAnchor::Absolute(20),
            max: VerticalAnchor::Absolute(40),
        },
        count: IntProvider::BiasedToBottom { min: 1, max: 1 },
        thickness: FloatProvider::Uniform { min: 1.0, max: 1.0 },
        weird_thickness_bias: false,
        room_vertical_radius_multiplier: FloatProvider::Uniform { min: 1.0, max: 1.0 },
        horizontal_radius_multiplier: FloatProvider::Uniform { min: 1.0, max: 1.0 },
        vertical_radius_multiplier: FloatProvider::Uniform { min: 1.0, max: 1.0 },
        start_vertical_radius_multiplier: FloatProvider::Uniform { min: 1.0, max: 1.0 },
        floor_level: FloatProvider::Uniform { min: -0.5, max: -0.5 },
    };
    let anchors = AnchorContext { min_y: -64, max_y: 320 };
    for seed in [1_i64, 430_752_881] {
        let mut random = LegacyRandom::new(seed);
        let mut out = Recorder { positions: Vec::new() };
        carver.carve(&anchors, &mut random, 0, 0, &mut out);
        println!("seed {seed} count {}", out.positions.len());
        for position in &out.positions {
            println!("  {position}");
        }
    }
}
