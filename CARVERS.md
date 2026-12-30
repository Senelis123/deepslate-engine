# Carvers

The last stage between this engine and a block-for-block copy of the game's terrain. Everything below was read
out of the 26.4.1 server jar, not remembered: the class names, the order of the loops and the seed mixing are all
things that version's bytecode says.

## What a carver is

A carver is a random walk through a chunk that removes blocks. The pack defines four of them
(`worldgen/carver/`): `cave` with probability 0.15, `canyon` with 0.01, `cave_extra_underground`, and
`nether_cave`. A biome lists the carvers it uses (`carvers` in its biome file), and the overworld's biomes list
cave, cave_extra_underground and canyon.

The carve happens *before* the aquifer decides what fills the space. That is why a carved cave under the sea
floor is water and the same cave above it is air: the carver makes the hole, the aquifer fills it.

## The driver

`NoiseBasedChunkGenerator.generateCarvingMask` is the whole of it, and this is its bytecode in prose:

```
mask = new CarvingMask(minY = max(anchor.minY, level.minY) + 1,
                       maxY = min(anchor.maxY, level.maxY) - 7)
for dx in -8..=8, dz in -8..=8:
    source = chunk + (dx, dz)
    biome = the biome at quart(source.minBlockX, 0, source.minBlockZ)
    index = 0
    for carver in that biome's carvers:
        random.setLargeFeatureSeed(worldSeed + index, source.x, source.z)
        if carver.isStartChunk(random):
            carver.carve(anchorContext, random, thisChunk.getPos(), source, mask)
        index += 1
mask = blender.getCarvingFilter()(mask)
```

The mask is a column-major bit set: a block at local `x, y, z` sits at
`(y - minY) + (z + (x << 4)) * height`, with `height` the mask's own span. That layout is the reason a carved
column is contiguous in memory, and it is worth copying rather than inventing.

Three things there are easy to get wrong and all three are decided:

- the seed is the world seed **plus the carver's index in its chunk's list**, not the carver's name;
- `isStartChunk` is `nextFloat() <= probability`, on a legacy random source;
- the carvers are the *source* chunk's biomes, and they carve into *this* chunk;
- the biome is resolved at the source chunk's **minimum** corner in quart coordinates and at quart height 0, not
  at its middle, which is the one detail a plausible guess gets wrong;
- the mask's own vertical span is the anchor's, shrunk by one at the bottom and by seven at the top.

`setLargeFeatureSeed(seed, x, z)` sets the seed, draws two longs, and mixes `(x * first) ^ (z * second) ^ seed`
before setting it again. The floats this produces are compared against the game's own in
`ds_worldgen_vanilla::carver` and `ds_noise::legacy`, exactly, on four chunks and three indices.

## What is left

1. **The configuration model.** Done for the distributions: `FloatProvider` (uniform, trapezoid),
   `IntProvider` (uniform, very biased to bottom), `HeightProvider` with the three anchors. All of them draw the
   game's own values. What is left is reading the carver files into them.
2. **`WorldCarver.carveEllipsoid`**, the shared ellipsoid walk. Done, and it carves the game's own blocks in the
   game's own order: the vertical loop runs downwards, and the vertical centre sits half a block below the height
   where the horizontal ones sit half a block above.
3. **`CaveWorldCarver.carve`**: the tunnel walk. Ported and **not yet matching**, and the port is out of the tree
   until it does. Asked to walk one tunnel with fixed parameters, the game carves 142 blocks and the port carves
   89; the first ellipsoid is identical, block for block, and the two diverge at the second. So the loop bounds,
   the geometry and the ellipsoid are right and something in the per-step arithmetic is not: the yaw and pitch
   wander is where to look, not the walk's structure.

   Narrowing it further: with the walk limited to two steps the port carves the game's 64 blocks, block for block
   and in order. At three steps the game carves 106 and the port 58, and the game's extra blocks sit back near the
   walk's start rather than ahead of it, so its third step turned sharply where the port's went straight on. The
   wander is therefore the thing to instrument: print the yaw and pitch per step on both sides and compare.

   What is in the tree is the pieces that are verified: the distributions, the ellipsoid walk, the thickness, the
   trig, and the start draw. It picks a starting point from `y`, a thickness from
   `thickness` and `weird_thickness_bias`, a count from `count`, then walks each tunnel in steps of 0.7 blocks
   with a horizontal and vertical radius that wander, occasionally opening a room (`createRoom`) and occasionally
   splitting. `shouldSkip` decides which ellipsoid blocks are left alone.
4. **`CanyonWorldCarver.carve`**: a single long walk with a much larger vertical radius, its own shape provider.
5. **The replaceable predicate**: what a carver may remove. The pack's carver files do not name it, so it is the
   game's default, and it has to be read from the class rather than guessed.

## What the port needed that nothing else did

`Mth.sin` and `Mth.cos` are not the library's. The game looks the angle up in a table of 65 536 floats, scaled by
10430.378350470453 and rounded, and the difference from a real sine is up to a millionth - which accumulates along
a hundred-step walk and moves the last ellipsoid by a block. `ds_worldgen_vanilla::trig` is that table, and it
returns the game's own values.

`ds_worldgen_vanilla::carver::parse_config` reads a carver's configuration file, including the distribution
types above and the start vertical multiplier the pack leaves out.

`ds_worldgen_vanilla::cave` is that description in code: the walk, the fork, the reach test and the four draws
a carve makes before its walk starts. It is checked against the game rather than argued, and the check is
`tools/parity/CarverBlocks.java`: the walk does not touch the carver instance except to recurse, so a recording
`CarverOutput` and a skip checker that never skips are enough to make the game print every block it removes,
with no level or chunk generator needed. Five parameter sets, one of them thick enough to fork, and the two
lists are identical to the block - 235, 309, 204, and two walks that remove nothing at all, which the game and
this code both agree on. Those counts are in `cave`'s tests, so a change that breaks the walk fails there
rather than in a comparison someone has to remember to run.

A forked walk used to carve three blocks more than the game at the far `x` edge of the chunk, and the cause was
the fork's own draw: the game takes `nextInt(max_steps / 2) + max_steps / 4` and this code had the two the other
way round, so every walk long enough to fork branched at the wrong step. With that fixed, a whole real carve
matches block for block - `343` of `343` blocks for the tunnel the fixture seed makes from source chunk `(4, 0)`,
and `654` of `654` for another - compared through `tools/parity/CarveOracle.java` (mode `walk`) against
`examples/carve-single.rs` with `DS_WALK=1`.

Two things decide how much a shape removes, and both were wrong for most of a day:

- **The skip test is two questions in one call.** The game's `shouldSkip(dx, dy, dz, floor)` answers *below the
  floor* and *outside the ellipsoid* together. Testing only the floor carves the full column inside the
  ellipsoid's footprint, which is a cylinder: our room was 1,440 blocks against the game's 964, and its layers
  were 144 blocks each instead of 80, 112, 124, 144, 144, 124, 112, 80, 44. The checker is passed in, not built
  in, because a walk compared against the game's `createTunnel` passes one that never skips.
- **A tunnel's step budget is 112, not 64.** The game doubles the carver's range, takes one off and only then
  converts to blocks (`SectionPos.sectionToBlockCoord(getRange() * 2 - 1)`). With 64 every tunnel stopped about
  half way, which looked like a shape error in the neighbouring chunks and was a length error.

With both fixed, one source chunk's carve matches the game block for block in every chunk it reaches: source
`(3, 2)` gives `1440`, `509`, `552`, `589`, `691` and `743` blocks in the six chunks around it, and the game gives
the same six numbers, with no block different in any of them.

`ds_worldgen_vanilla::carving` is the driver and the mask: `CarvingMask` with the game's column-major layout and
the rule that a shape reaching outside the chunk or the span is dropped rather than clamped, `carve` with the
per-carve draws in the game's order, and `generate_carving_mask` with the neighbourhood loop.

The one thing about `carve` that reads wrong at first: a room is not an alternative to a tunnel. One start in
four opens with a room - an ellipsoid of `1.5 + thickness` centred one block along `x`, with a thickness drawn as
`1 + nextFloat * 6` and its own vertical multiplier - and then that carve branches into one to four tunnels
instead of the single tunnel a start without a room makes. A port that treats the room draw as "skip this one"
loses both the room and the tunnels that follow it, which is a quarter of every carver's starts.

What is not yet done: the driver is not compared against the game's own carving mask, because that needs a
generator to ask. Its parts are compared (the start draw, the walk, the ellipsoid, the room's ellipsoid, the mask
layout); the loop around them is not.

## The cave carver's own configuration

`worldgen/carver/cave.json` in 26.4.1, read as it is written:

| key | value |
| --- | ----- |
| `probability` | 0.15 |
| `count` | `very_biased_to_bottom` 0..14 |
| `y` | uniform, `above_bottom` 8 to `absolute` 180 |
| `thickness` | trapezoid 0..3, plateau 1 |
| `weird_thickness_bias` | true |
| `horizontal_radius_multiplier` | uniform 0.7..1.4 |
| `vertical_radius_multiplier` | uniform 0.8..1.3 |
| `room_vertical_radius_multiplier` | uniform 0.1..0.9 |
| `floor_level` | uniform -1.0..-0.4 |

Two things follow from reading it rather than assuming it:

- **there is no `start_vertical_radius_multiplier`**, so it is a constant of 1 - and a constant costs no draw. A
  port that reads the missing field as a uniform range of one still returns 1, but it spends a random number on
  it, which shifts every value after it: the floor level, the room roll, the angles and the walk's seed all belong
  to a different tunnel. That one draw was worth more than every other carving bug put together.
- **there is no `start_vertical_radius_multiplier`**, so it takes the default of 1 and the three-block fork
  difference written down above cannot happen on real data. It is still worth fixing, because a pack may set it.
- `count` uses `very_biased_to_bottom`, which is a different distribution from `biased_to_bottom`: the codec
  registers `VeryBiasedToBottomInt` separately, and it draws a draw of a draw of a draw
  (`min + nextInt(nextInt(nextInt(width) + 1) + 1)`), which is why a cave starts one or two carves far more often
  than the plain biased draw would. The game's own values for seed 42 are in `provider`'s tests.

## How it will be checked

The same way as everything else: `CarverOutput` can be a recorder instead of a chunk, so the game's own carver
can be asked to carve a chunk and print every position it removes, and ours can be asked the same question. Two
lists of positions, diffed. A mask that differs by one block is a float that differs by one ulp, and that is the
kind of bug this stage will have.

Only after that does the terrain comparison mean anything on a chunk with caves: today the aquifer matches on
every block where the density agrees, and the chunks that still differ are exactly the ones the carvers dug.

## The cave walk, exactly

Read out of `CaveWorldCarver`'s bytecode in 26.4.1. It is written here because the port was wrong twice by
assuming it, and each assumption cost a night.

`carve` draws from the carver's own random source, in this order, once per tunnel:

1. `yaw = nextFloat * 2pi`
2. `pitch = (nextFloat - 0.5) / 4`
3. `thickness` from the config's thickness provider, and if `weird_thickness_bias` is set and
   `nextInt(10) == 0`, multiplied by `1 + nextFloat * nextFloat * 3`
4. `steps = max_steps - nextInt(max_steps / 4)`
5. the tunnel's own seed = `nextLong()`

`createTunnel` then runs on a random source seeded from that long, and for each step from zero to `steps`:

- `size = 1.5 + sin(step * pi / max_steps) * thickness`
- move: `x += cos(yaw) * cos(pitch)`, `y += sin(pitch)`, `z += sin(yaw) * cos(pitch)`
- `pitch *= steep ? 0.92 : 0.7` where `steep` is `nextInt(6) == 0`, then `pitch += wiggle_y * 0.1`,
  `yaw += wiggle_x * 0.1`, then `wiggle_y = wiggle_y * 0.9 + (f - f) * f * 2` and
  `wiggle_x = wiggle_x * 0.75 + (f - f) * f * 4` with six fresh floats
- at `split = nextInt(max_steps / 2) + max_steps / 4`, if the thickness is above 1, the walk **forks**: two
  child tunnels start at the current position, each with a fresh `nextLong` seed, a thickness of
  `nextFloat * 0.5 + 0.5`, a yaw of `yaw - pi/2` and `yaw + pi/2`, and `pitch / 3`. The parent stops there.
- otherwise, if `nextInt(4) == 0` the step carves nothing and the walk continues
- otherwise, if `canReach` fails the walk stops
- otherwise it carves an ellipsoid at the current position with radii `size * horizontal_radius_multiplier`
  and `size * vertical_radius_multiplier`, both of which are per-carve draws from the config

Three things the earlier notes got wrong:

- the split point does not thicken the tunnel into a room. It forks it into two thinner child tunnels, and the
  parent returns. A port that makes a room there carves the wrong shape at every walk long enough to split.
- the ellipsoid's radii carry the config's horizontal and vertical radius multipliers, which are per-carve draws
  from the carver's file. A port that uses the size alone carves a smaller hole than the game does, and because
  the path is still right, the difference reads as a wander rather than a size.
- the thickness is sampled once per tunnel before the walk, never inside it, and reaches the shape only
  through `size`.

The order of the first two draws inside `createTunnel` matters as much as the arithmetic: the split point is
drawn (`maxSteps / 2 + nextInt(maxSteps / 4)`) **before** the steep draw (`nextInt(6) == 0`), so any comparison
that reads the stream in the other order is off by one draw from the first step onwards. A walk also cannot have
fewer than four steps: `nextInt(maxSteps / 4)` has no values in it below that, in the game as here.
