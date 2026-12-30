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

`NoiseBasedChunkGenerator.generateCarvingMask` is the whole of it:

```
for dx in -8..=8, dz in -8..=8:
    source = chunk + (dx, dz)
    carvers = the carvers of the biomes of `source`
    for index, carver in carvers:
        random.setLargeFeatureSeed(worldSeed + index, source.x, source.z)
        if carver.isStartChunk(random):
            carver.carve(anchors, random, thisChunk, source, mask)
```

Three things there are easy to get wrong and all three are decided:

- the seed is the world seed **plus the carver's index in its chunk's list**, not the carver's name;
- `isStartChunk` is `nextFloat() <= probability`, on a legacy random source;
- the carvers are the *source* chunk's biomes, and they carve into *this* chunk.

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

## How it will be checked

The same way as everything else: `CarverOutput` can be a recorder instead of a chunk, so the game's own carver
can be asked to carve a chunk and print every position it removes, and ours can be asked the same question. Two
lists of positions, diffed. A mask that differs by one block is a float that differs by one ulp, and that is the
kind of bug this stage will have.

Only after that does the terrain comparison mean anything on a chunk with caves: today the aquifer matches on
every block where the density agrees, and the chunks that still differ are exactly the ones the carvers dug.
