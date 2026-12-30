//! The blended noise the old terrain generator is built from: three octave stacks, a limit and a main.
//!
//! This is the noise `minecraft:old_blended_noise` names, and it is not a `NormalNoise`: its stacks are
//! smeared Perlin fields whose y is snapped to a coarse grid so the terrain does not shimmer between layers,
//! and its value is a blend between two of the stacks chosen by the third. Getting any of the three wrong
//! gives terrain that looks right and is not the game's.

use crate::seed::WorldNoise;
use crate::vanilla::VanillaField;

/// The octave counts the stacks are built with, which the game fixes rather than reads from the data.
const LIMIT_FIRST_OCTAVE: i32 = -15;
const MAIN_FIRST_OCTAVE: i32 = -7;
/// The scale the whole field is multiplied by before the data's own scales apply.
const BASE_SCALE: f64 = 684.412;
/// The limit stacks' amplitude factor, which the game fixes.
const LIMIT_FACTOR: f64 = 0.999_984_741_210_937_5;
/// The main stack's amplitude factor, which the game fixes.
const MAIN_FACTOR: f64 = 12.75;

/// One layer of a stack: a smeared field, the frequency its input is scaled by, and its amplitude.
#[derive(Debug, Clone)]
struct Layer {
    field: VanillaField,
    frequency: f64,
    amplitude: f32,
}

/// A stack of smeared fields summed in single precision, which is what the game's noise stacks are.
#[derive(Debug, Clone, Default)]
struct Stack {
    layers: Vec<Layer>,
}

impl Stack {
    /// Build a stack of `n = -first_octave + 1` octaves, each half the frequency and twice the amplitude of the
    /// one before it. The amplitudes are scaled so the stack as a whole lands in the range the game expects.
    fn new(
        source: &mut crate::xoroshiro::Xoroshiro,
        first_octave: i32,
        y_scale: f64,
        factor: f64,
    ) -> Self {
        let count = -first_octave + 1;
        let mut frequency = 1.0_f64;
        let mut amplitude = factor / (2.0_f64.powi(count) - 1.0);
        let mut layers = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let fudge_y_scale = y_scale * frequency;
            layers.push(Layer {
                field: VanillaField::new_smeared(source, fudge_y_scale),
                frequency,
                amplitude: amplitude as f32,
            });
            frequency /= 2.0;
            amplitude *= 2.0;
        }
        Stack { layers }
    }

    fn at(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut sum = 0.0_f32;
        for layer in &self.layers {
            sum += layer.field.get(
                x * layer.frequency,
                y * layer.frequency,
                z * layer.frequency,
            ) * layer.amplitude;
        }
        sum
    }
}

/// The parameters of a blended noise, as the data file gives them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendParameters {
    /// The horizontal scale the world's coordinates are multiplied by.
    pub xz_scale: f64,
    /// The vertical scale the world's coordinates are multiplied by.
    pub y_scale: f64,
    /// How much coarser the main stack is than the limit stacks, horizontally.
    pub xz_factor: f64,
    /// How much coarser the main stack is than the limit stacks, vertically.
    pub y_factor: f64,
    /// How far the vertical smear reaches.
    pub smear_scale_multiplier: f64,
}

/// The blended noise itself: two limit stacks and the main stack that chooses between them.
#[derive(Debug, Clone)]
pub struct BlendedNoise {
    min_limit: Stack,
    max_limit: Stack,
    main: Stack,
    xz_multiplier: f64,
    y_multiplier: f64,
    xz_factor: f64,
    y_factor: f64,
}

impl BlendedNoise {
    /// Build a blended noise from a world and a definition.
    ///
    /// The three stacks are drawn from one stream in order, so the order is part of the definition: minimum
    /// limit, maximum limit, then main.
    #[must_use]
    pub fn new(world: &WorldNoise, parameters: BlendParameters) -> Self {
        let mut source = world.stream("minecraft:terrain");
        let xz_multiplier = BASE_SCALE * parameters.xz_scale;
        let y_multiplier = BASE_SCALE * parameters.y_scale;
        let smear = y_multiplier * parameters.smear_scale_multiplier;
        let main_y_scale = smear / parameters.y_factor;
        let min_limit = Stack::new(&mut source, LIMIT_FIRST_OCTAVE, smear, LIMIT_FACTOR);
        let max_limit = Stack::new(&mut source, LIMIT_FIRST_OCTAVE, smear, LIMIT_FACTOR);
        let main = Stack::new(&mut source, MAIN_FIRST_OCTAVE, main_y_scale, MAIN_FACTOR);
        BlendedNoise {
            min_limit,
            max_limit,
            main,
            xz_multiplier,
            y_multiplier,
            xz_factor: parameters.xz_factor,
            y_factor: parameters.y_factor,
        }
    }

    /// The value at a point: the main stack picks where between the two limit stacks the answer sits.
    #[must_use]
    pub fn at(&self, x: f64, y: f64, z: f64) -> f32 {
        let horizontal = x * self.xz_multiplier;
        let vertical = y * self.y_multiplier;
        let depth = z * self.xz_multiplier;
        let lowest = self.min_limit.at(horizontal, vertical, depth);
        let highest = self.max_limit.at(horizontal, vertical, depth);
        let chooser = self.main.at(
            horizontal / self.xz_factor,
            vertical / self.y_factor,
            depth / self.xz_factor,
        );
        let alpha = (chooser + 0.5).clamp(0.0, 1.0);
        lowest + alpha * (highest - lowest)
    }
}
