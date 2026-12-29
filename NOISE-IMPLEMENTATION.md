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

- Wrap each coordinate into the field's period, then add the corresponding offset. The wrap leaves `x` alone
  while `|x| < 16 777 216` and otherwise subtracts `floor(x / 33 554 432 + 0.5) * 33 554 432`.
- Take the floor to get the lattice corner, and the fractional part **as a 32-bit float**: the game interpolates
  in single precision, so an implementation in `f64` throughout will disagree in the last bits and then in the
  terrain. This is the detail most likely to cost a night.
- The corner hash folds three steps: the x corner through the table, plus the y corner, through the table
  again, plus the z corner, through it once more, and the low four bits of the result pick a gradient.
- The sixteen gradients are the cube-edge set with four repeats: (1,1,0), (-1,1,0), (1,-1,0), (-1,-1,0),
  (1,0,1), (-1,0,1), (1,0,-1), (-1,0,-1), (0,1,1), (0,-1,1), (0,1,-1), (0,-1,-1), then (1,1,0), (0,-1,1),
  (-1,1,0), (0,-1,-1).
- The fade is `smoothstep`, 3t^2 - 2t^3, not the quintic the original Perlin noise uses, and the eight corner
  values are combined by a three-axis lerp in x, then y, then z.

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

- The exact order of the three-axis lerp, and whether the corner arguments carry the -1 offsets or the
  routine adds them.
- How `NormalNoise` composes octaves, precisely, including the order of scaling and summing.
