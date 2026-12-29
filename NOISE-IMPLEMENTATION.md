# Implementing the game's noise, from behaviour

This file is the working spec for making `ds-noise` produce the fields the game produces. Everything here was
established by reading the shipped server jar's bytecode, and it is written as a description of behaviour: the
implementation is ours, and no code is copied. The jar itself is never committed; it is supplied locally.

The point of writing it down is that the difference between "nearly right" and "right" is invisible until the
surface comparison says so, and a spec that can be checked step by step is the only way to find which step is
wrong.

## The chain from world seed to a noise field

1. **The world seed becomes 128 bits.** A mixing function (`mixStafford13`, the SplitMix64 finaliser: shift 30,
   multiply by `0xBF58476D1CE4E5B9`, shift 27, multiply by `0x94D049BB133111EB`, shift 31) upgrades a long into a
   pair. The first long is `seed XOR 0x6A09E667F3BCC909`, then plus `0x9E3779B97F4A7C15`, then mixed.
2. **Each noise is seeded from its name.** The resource id as a UTF-8 string is hashed with MD5; the sixteen
   bytes become two longs, which are XORed into the world's pair. So the seed is a function of (world seed,
   noise id) and nothing else.
3. **That pair drives a xoroshiro stream.** Same generator family the game uses for everything positional.
4. **Each octave builds its own lattice** from that stream, as below.

## One lattice, exactly

From the noise constructor, in this order:

- Draw `offsetX = nextDouble() * 256.0`, then `offsetY`, then `offsetZ`, in that order. These are fixed
  per-field offsets and are added to the coordinates on every sample; leaving them out produces a field that
  looks plausible and is wrong.
- Fill `perms[0..256]` with 0, 1, ... 255.
- For `i` in 0..256: draw `j = nextInt(256 - i)` and swap `perms[i]` with `perms[i + j]`. The bound shrinks as
  `i` grows, which is the standard inside-out shuffle and is not the same as shuffling with a fixed bound.

## Sampling a field

- Wrap each coordinate into the field's period, then add the corresponding offset.
- Take the floor to get the lattice corner, and the fractional part **as a 32-bit float**: the game interpolates
  in single precision, so an implementation in `f64` throughout will disagree in the last bits and then in the
  terrain. This is the detail most likely to cost a night.
- Interpolate the eight corner gradients with the quintic fade, in the game's order.

## Octave stacking

`NormalNoise` sums the octaves with the amplitudes the pack declares, scaling each octave's input by a power of
two from the declared starting octave. The normalisation is the sum of the absolute amplitudes. The exact
ordering of the sum and the scale application has to match too, for the same reason as the float detail above.

## How each step gets checked

The corpus is the oracle, and the check is one number: the mean absolute difference between our surface and the
game's over the same columns, which is 15.1 blocks today. Each step above is changed on its own and the number
either falls or it does not. When the seeds are right and the arithmetic is wrong the number stays high, and the
next suspect is the lattice or the float width - which is why they are listed here separately.

## Still to read before the implementation is complete

- The wrap function's period and how it is applied.
- The corner interpolation routine, including which fade polynomial it uses and in what order it combines.
- The gradient table: which sixteen (or twelve) vectors, and how the hash selects one.
- How `NormalNoise` composes octaves, precisely, including the order of scaling and summing.
