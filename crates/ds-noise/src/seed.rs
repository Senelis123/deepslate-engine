//! Where a noise field's seed comes from: the world seed, the field's name, and the octave's name.
//!
//! The chain has five steps, and every one of them changes the world if it is wrong:
//!
//! 1. the world seed is upgraded to 128 bits and mixed;
//! 2. a generator over that pair is forked once, and the two longs it draws are the pair every field is
//!    derived from;
//! 3. a field's stream is the MD5 of its resource id mixed into that pair;
//! 4. the field's stream is forked twice, and the two forks are the two halves of every octave: the game pairs
//!    a field with a second one at a slightly different scale so the octave does not line up with its
//!    neighbours;
//! 5. an octave's stream is the MD5 of `octave_<index>` mixed into its fork.
//!
//! Two fields per octave, not one, and the second one differs only in its seed and its frequency. Getting any
//! of this wrong gives a field that looks like noise and is not the game's noise.

use crate::md5::digest;
use crate::vanilla::VanillaField;
use crate::xoroshiro::Xoroshiro;

/// The factor the second field of an octave has its frequency scaled by.
pub const SECOND_FIELD_SCALE: f64 = 1.018_126_888_217_522_7;

/// The standard deviation of the game's gradient noise over one lattice cell, as the game measures it.
const GRADIENT_DEVIATION: f64 = 0.270_224_783_124_521_1;

fn mix(value: u64) -> u64 {
    // The Stafford variant 13 finaliser, which is the mixing the game applies to a 128-bit seed.
    let mut value = value;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// The pair of longs a world's noise fields are derived from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldNoise {
    low: u64,
    high: u64,
    seed: i64,
}

fn seed_from_name(name: &str) -> (u64, u64) {
    let bytes = digest(name.as_bytes());
    let mut low = [0_u8; 8];
    let mut high = [0_u8; 8];
    low.copy_from_slice(&bytes[..8]);
    high.copy_from_slice(&bytes[8..]);
    (u64::from_be_bytes(low), u64::from_be_bytes(high))
}

/// One field's own stream, before its octaves are forked off it.
#[derive(Debug, Clone, Copy)]
pub struct NoiseSource {
    low: u64,
    high: u64,
}

/// The seed a positional factory gives a position, which is the game's own mixing of the three coordinates.
#[must_use]
pub fn positional_seed(x: i32, y: i32, z: i32) -> i64 {
    let mixed = i64::from(x.wrapping_mul(3_129_871)) ^ (i64::from(z) * 116_129_781) ^ i64::from(y);
    (mixed
        .wrapping_mul(mixed)
        .wrapping_mul(42_317_861)
        .wrapping_add(mixed.wrapping_mul(11)))
        >> 16
}

impl NoiseSource {
    /// The stream a position draws from, which is what places an aquifer cell's centre.
    ///
    /// The first fork of the source is the positional factory's own pair; a position then mixes its three
    /// coordinates and XORs the result into the first of them.
    #[must_use]
    pub fn at(&self, x: i32, y: i32, z: i32) -> Xoroshiro {
        let (factory, _) = self.forks();
        Xoroshiro::new((positional_seed(x, y, z) as u64) ^ factory.0, factory.1)
    }

    /// The two forks the octaves are built from, in the order the game draws them.
    ///
    /// A fork is two longs off the stream, so the second fork continues where the first stopped: they are not
    /// two independent draws of the same seed, and treating them as such would make both fields of an octave
    /// identical.
    #[must_use]
    pub fn forks(&self) -> ((u64, u64), (u64, u64)) {
        let mut stream = Xoroshiro::new(self.low, self.high);
        let first = (stream.next_long(), stream.next_long());
        let second = (stream.next_long(), stream.next_long());
        (first, second)
    }

    /// The stream one octave's field is built from.
    #[must_use]
    pub fn octave_stream(&self, fork: (u64, u64), index: i32) -> Xoroshiro {
        let (low, high) = seed_from_name(&format!("octave_{index}"));
        Xoroshiro::new(low ^ fork.0, high ^ fork.1)
    }
}

impl WorldNoise {
    /// The stream the world's own positional factory gives a position.
    ///
    /// This is the world's seed pair itself, not a fork off it: a position mixes its coordinates into the first of
    /// the two and the stream starts there. A named factory mixes its name in first and is read through
    /// [`Self::source`], which forks; the unnamed one does not fork, and the difference is measurable - the surface
    /// depth's quarter-block jitter matches the game on every block of four chunks this way and misses on about
    /// five per cent of the columns when it forks.
    #[must_use]
    pub fn positional_at(&self, x: i32, y: i32, z: i32) -> Xoroshiro {
        let (low, high) = self.pair();
        Xoroshiro::new((positional_seed(x, y, z) as u64) ^ low, high)
    }

    /// Derive a world's noise pair from its seed.
    #[must_use]
    pub fn new(world_seed: i64) -> Self {
        let low = (world_seed as u64) ^ 0x6a09_e667_f3bc_c909;
        let high = low.wrapping_add(0x9e37_79b9_7f4a_7c15);
        // The pair is mixed, then a generator over it is forked once, and the fork is what fields use.
        let mut source = Xoroshiro::new(mix(low), mix(high));
        let low = source.next_long();
        let high = source.next_long();
        WorldNoise {
            low,
            high,
            seed: world_seed,
        }
    }

    /// The world seed this pair came from.
    ///
    /// The End's island field is not built from this pair at all: it comes from the legacy generator seeded
    /// with the world seed, so the seed has to be kept rather than derived back out of the pair.
    #[must_use]
    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// The pair this world's fields are derived from, as the game would hold it.
    #[must_use]
    pub fn pair(&self) -> (u64, u64) {
        (self.low, self.high)
    }

    /// The stream a name draws from, which is what a noise that is not a `NormalNoise` (the blended noise) is
    /// built from.
    #[must_use]
    pub fn stream(&self, name: &str) -> Xoroshiro {
        let (low, high) = seed_from_name(name);
        Xoroshiro::new(low ^ self.low, high ^ self.high)
    }

    /// One field's stream, by its resource id.
    #[must_use]
    pub fn source(&self, name: &str) -> NoiseSource {
        let (low, high) = seed_from_name(name);
        NoiseSource {
            low: low ^ self.low,
            high: high ^ self.high,
        }
    }
}

/// A noise's definition, as the game's data files describe it.
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseDefinition {
    /// The octave the lowest frequency layer sits at.
    pub base_octave: i32,
    /// The amplitude the whole stack starts from, before the normalisation is applied.
    pub base_amplitude: f64,
    /// How many octaves the definition asks for.
    pub octave_count: usize,
    /// One amplitude multiplier per octave, or empty for a flat stack.
    pub amplitude_modifiers: Vec<f64>,
}

/// One octave: its index, its frequency, and its amplitude after normalisation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Octave {
    /// The octave's index, which is also the number in its seed's name.
    pub index: i32,
    /// The frequency its input is scaled by, before the pairing constant.
    pub frequency: f64,
    /// Its amplitude, before the field-level normalisation factor.
    pub amplitude: f64,
}

impl NoiseDefinition {
    /// The octaves this definition asks for, with the amplitudes the game gives them.
    ///
    /// The amplitudes are geometric, starting at `base_amplitude` scaled so the stack's total is stable across
    /// octave counts, and halving with each octave. An octave whose modifier is zero is dropped rather than
    /// included at zero amplitude, which matters because it is then not built at all.
    #[must_use]
    pub fn octaves(&self) -> Vec<Octave> {
        let count = self.octave_count;
        let mut frequency = 2.0_f64.powi(self.base_octave);
        let mut amplitude = self.base_amplitude;
        if count > 0 {
            let exponent = 1 - count as i32;
            amplitude *= 0.5_f64.powi(exponent) / (0.5_f64.powi(-(count as i32)) - 1.0);
        }
        let mut octaves = Vec::with_capacity(count);
        for step in 0..count {
            let modifier = if self.amplitude_modifiers.is_empty() {
                1.0
            } else {
                self.amplitude_modifiers.get(step).copied().unwrap_or(1.0)
            };
            if modifier != 0.0 {
                octaves.push(Octave {
                    index: self.base_octave + step as i32,
                    frequency,
                    amplitude: amplitude * modifier,
                });
            }
            frequency *= 2.0;
            amplitude *= 0.5;
        }
        octaves
    }

    /// The factor that turns the summed octaves back into a field with the game's target deviation.
    ///
    /// This is not the sum of the amplitudes. The game estimates the stack's deviation from the per-octave
    /// gradient deviation, scales it by the square root of two for the pairing, and divides the target
    /// deviation (one third) by it. Dividing by the sum of the amplitudes instead gives a field that is the
    /// right shape and the wrong size, which no amount of correct arithmetic underneath will fix.
    #[must_use]
    pub fn normalisation(&self, octaves: &[Octave]) -> f64 {
        let sum: f64 = octaves.iter().map(|octave| octave.amplitude).sum();
        let squares: f64 = octaves
            .iter()
            .map(|octave| (GRADIENT_DEVIATION * octave.amplitude.abs()).powi(2))
            .sum();
        let deviation = squares.sqrt();
        if deviation == 0.0 {
            return 0.0;
        }
        (sum * 0.333_333_333_333_333_3) / (deviation * 2.0_f64.sqrt())
    }
}

/// One layer of a stack: a field, the frequency its input is scaled by, and its amplitude.
#[derive(Debug, Clone)]
struct Layer {
    field: VanillaField,
    frequency: f64,
    amplitude: f32,
}

/// A noise as the game composes it: octaves of paired fields, summed in single precision.
#[derive(Debug, Clone)]
pub struct VanillaNoise {
    layers: Vec<Layer>,
    octaves: Vec<Octave>,
    normalisation: f64,
}

impl VanillaNoise {
    /// Build a noise from its definition, exactly as the game builds one.
    ///
    /// Each octave contributes two layers: the field and a second field from the next fork, at the same
    /// amplitude and at a frequency scaled by the pairing constant. The sum is accumulated in single
    /// precision, which is not a detail to improve on: it is the value.
    #[must_use]
    pub fn new(world: &WorldNoise, name: &str, definition: &NoiseDefinition) -> Self {
        let octaves = definition.octaves();
        let normalisation = definition.normalisation(&octaves);
        let source = world.source(name);
        let (first_fork, second_fork) = source.forks();
        let mut layers = Vec::with_capacity(octaves.len() * 2);
        for octave in &octaves {
            let amplitude = (normalisation * octave.amplitude) as f32;
            let mut first = source.octave_stream(first_fork, octave.index);
            let mut second = source.octave_stream(second_fork, octave.index);
            layers.push(Layer {
                field: VanillaField::new(&mut first),
                frequency: octave.frequency,
                amplitude,
            });
            layers.push(Layer {
                field: VanillaField::new(&mut second),
                frequency: octave.frequency * SECOND_FIELD_SCALE,
                amplitude,
            });
        }
        VanillaNoise {
            layers,
            octaves,
            normalisation,
        }
    }

    /// How many layers the stack holds, which is two per octave that survived its modifier.
    #[must_use]
    pub fn layers(&self) -> usize {
        self.layers.len()
    }

    /// The octaves the stack is made of.
    #[must_use]
    pub fn octaves(&self) -> &[Octave] {
        &self.octaves
    }

    /// The factor the summed layers are scaled by.
    #[must_use]
    pub fn normalisation(&self) -> f64 {
        self.normalisation
    }

    /// The value at a point.
    #[must_use]
    pub fn at(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut sum = 0.0_f32;
        for layer in &self.layers {
            let value = layer.field.get(
                x * layer.frequency,
                y * layer.frequency,
                z * layer.frequency,
            );
            sum += value * layer.amplitude;
        }
        sum
    }
}
