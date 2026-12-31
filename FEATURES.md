# Features: what the generator still has to place

The surface pass now matches the game on every block the material rules own. What is left in a chunk is the
features: 94.07% of a chunk's blocks are the same block by name, and the missing six per cent is nearly all
something a feature wrote - an ore blob, a snow layer, a patch of grass, a monster room, a lake.

This file is the scope of that work, read from the pack and from the game's own classes, so that the next stage
starts from facts rather than from a guess.

## What the pack holds

The overworld pack carries 68 biomes, 256 configured features in `feature/`, 299 placed features in
`placed_feature/`, and the biome files list them in steps:

```json
"features": [[], ["minecraft:lake_lava_underground", "minecraft:lake_lava_surface"],
             ["minecraft:amethyst_geode"], ["minecraft:monster_room", "minecraft:monster_room_deep"],
             [], [], ["minecraft:ore_dirt", "minecraft:ore_gravel", "minecraft:ore_granite_upper", ...]]
```

Each inner list is a step, and the steps are applied in order, so a later step sees the blocks an earlier one wrote.
A placed feature is a configured feature plus a list of placement modifiers:

```json
{"feature": "minecraft:ice_cave_ore_coal_buried",
 "placement": [{"type": "minecraft:count", "count": 20},
               {"type": "minecraft:in_square"},
               {"type": "minecraft:height_range", "height": {"type": "minecraft:trapezoid", ...}},
               {"type": "minecraft:biome"}]}
```

and a configured ore is a size, a discard chance on air exposure, and a list of targets, each a block-state
predicate over a block tag and the state to write:

```json
{"type": "minecraft:ore", "discard_chance_on_air_exposure": 0.0, "size": 20,
 "targets": [{"state": "minecraft:stone",
              "target": {"predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables"}}, ...]}
```

## The classes that decide it

Read from the shipped jar, in the order the pipeline runs:

- `net.minecraft.world.level.levelgen.feature.FeaturePlacer` - walks the steps for a chunk and asks each placed
  feature for positions;
- `PlacedFeature` - applies the placement modifiers to a position stream;
- `placement.CountPlacement`, `InSquarePlacement`, `HeightRangePlacement`, `BiomeFilter`,
  `BlockPredicateFilter`, `RandomOffsetPlacement`, `CountOnEveryLayerPlacement`, `NoiseBasedCountPlacement`,
  `NoiseThresholdCountPlacement`, `EnvironmentScanPlacement` - one class per modifier the pack names;
- `feature.OreFeature` - the blob itself: a random walk of `size` steps from the origin, each step choosing a
  direction and writing the target state where the predicate holds;
- `PlacementContext` and `WorldGenLevel` - what a feature writes through.

The chunk's feature seed is its own draw, not the chunk's noise seed, and the biome at the chunk's centre chooses
which steps run at all, which is why the biome source has to be exact before any of this is measurable.

## The order to build it in

1. **Ores.** They are the largest single group in the band - 20 copper, 19 andesite, 11 diorite, 21 gravel and 5
   coal in four chunks - and the simplest feature: a count, a square offset, a height, and a blob. They also need
   only `stone`/`deepslate` tags, which the pack holds.
2. **Surface decorations.** Snow layers and short grass are one-block features placed by heightmap, and they are
   the other large group (1,003 and 21 in the same four chunks).
3. **Everything else.** Monster rooms, lakes, geodes and structures are step four and beyond; they are worth
   leaving until the first two are measured.

## The ore blob, as the bytecode runs it

`OreFeature.place` and `OreFeature.doPlace` are read now, in full. The names are ours; the order, the comparisons
and every draw are the game's.

```
place(level, random, pos):
    angle  = random.nextFloat() * PI
    spread = (float)size / 8.0
    half   = ceil(((float)size / 16.0 * 2.0 + 1.0) / 2.0)
    minX = pos.x + sin(angle) * spread        maxX = pos.x - sin(angle) * spread
    minZ = pos.z + cos(angle) * spread        maxZ = pos.z - cos(angle) * spread
    minY = pos.y + random.nextInt(3) - 2      maxY = pos.y + random.nextInt(3) - 2
    x = pos.x - ceil(spread) - half           y = pos.y - half          z = pos.z - ceil(spread) - half
    return doPlace(level, random, minX, maxX, minZ, maxZ, minY, maxY, x, y, z)
```

`doPlace` first lays `size` steps along the vein, then decides, for every column the vein reaches, the vertical
span it fills, then writes.

```
steps[j] for j in 0..size:
    f      = (float)j / (float)size
    x      = lerp(f, minX, maxX)
    y      = lerp(f, minY, maxY)
    z      = lerp(f, minZ, maxZ)
    radius = ((double)(sin(PI * f) + 1.0f) * (random.nextDouble() * size / 16.0) + 1.0) / 2.0
    widest = max(widest, radius)
```

then the steps are pruned so a later, larger step swallows an earlier one:

```
stepLength = length(maxX - minX, maxZ - minZ, maxY - minY) / (double)size
for k in 0..size-1 where steps[k].radius > 0:
    for l in k+1..size where steps[l].radius > 0:
        apart = (l - k) * stepLength
        if (steps[k].radius - steps[l].radius)^2 > apart^2:
            if steps[k].radius > steps[l].radius: steps[l].radius = -1     // swallowed
            else: steps[k].radius = -1; break                               // swallows, and stop
        if apart > widest: break
```

and the vertical span per column is the union of the steps' ellipsoid slices:

```
half = ceil(...)                      // the same `half` as in place
lower[columns] = MAX; upper[columns] = MIN
for each step with radius > 0:
    radiusSq = radius * radius
    minX = max(floor(step.x - radius), boxX);  maxX = clamp(floor(step.x + radius), minX, boxX + half - 1)
    minZ = max(floor(step.z - radius), boxZ);  maxZ = clamp(floor(step.z + radius), minZ, boxZ + half - 1)
    for x in minX..=maxX:
        dx = x + 0.5 - step.x;  remX = radiusSq - dx * dx
        if remX <= 0: continue
        for z in minZ..=maxZ:
            dz = z + 0.5 - step.z;  remZ = remX - dz * dz
            if remZ <= 0: continue
            root = sqrt(remZ)
            lo = max(floor(step.y - 0.5 - root) + 1, minY)
            hi = min(ceil(step.y - 0.5 + root) - 1, maxY)
            if lo > hi: continue
            lower[column] = min(lower[column], lo);  upper[column] = max(upper[column], hi)
```

and finally every block in a column's span is a candidate:

```
for x, z in the tracked bounds:
    lo = lower[column];  if lo == MAX: continue
    for y in lo..=upper[column]:
        state = level.getBlockState(x, y, z)
        for target in targets:
            if target.test(state, pos, random) and checkAirExposure(level, random, pos):
                setBlock(x, y, z, target.state);  placed += 1;  break
    return placed > 0
```

Two details there decide a chunk: the span is the **union** of the steps' slices, not the ellipsoid itself, so the
vein is solid across the span rather than hollow between steps; and there is **no random check on the shell** in this
version - the shape is entirely the arithmetic above, and the only random inside the write loop is the air-exposure
discard.

## The seeds and the driver

Two draws decide which features run where, and both are read:

```
setDecorationSeed(levelSeed, chunkX, chunkZ):
    setSeed(levelSeed)
    i = nextLong() | 1
    j = nextLong() | 1
    seed = (chunkX * i + chunkZ * j) ^ levelSeed
    setSeed(seed); return seed

setFeatureSeed(decorationSeed, indexInStep, step):
    setSeed(decorationSeed + indexInStep + 10000 * step)
```

so a chunk's features are driven by one seed per chunk, and each feature in a step takes its own stream off it by
index and step - which is why the order of a biome's feature list is part of the world.

The driver is `net.minecraft.world.level.levelgen.placement.FeaturePlacer`: `place(placedFeature, random, origin,
checkBiome)` builds a `PlacementContext` and walks the placement modifiers, expanding each position through the
next modifier, and calls `Feature.place(level, generator, random, pos)` for each position that survives them.
`placeWithBiomeCheck` is the same call with the biome filter enforced, and the biome's own `features` list is what
decides which placed features are offered at all.

## Reading it again

The bytecode is the source of truth and it is one command away:

```
export PATH="/workspace/jdk25/bin:$PATH"
javap -c -p -cp /tmp/mcdata/versions/26.4.1/server-26.4.1.jar \
    net.minecraft.world.level.levelgen.feature.OreFeature
javap -c -p -cp /tmp/mcdata/versions/26.4.1/server-26.4.1.jar \
    net.minecraft.world.level.levelgen.feature.AbstractOreFeature
```

`OreFeature.place` is already read and is the shape the pack's numbers imply: one `nextFloat` for the angle, the
size divided by eight for the spread, `sin` on the angle across x and `cos` across z for the two ends of the vein,
two `nextInt(3) - 2` draws for the y of each end, and a box built from the spread plus `ceil(size/16*2+1)/2`.
`doPlace` is the walk inside that box: a lerp along the vein for each of `size` steps, a radius from a
`nextDouble`, and then the ellipsoid it sweeps.

## Where the ore stage stands

The stage is written and runs: `feature.rs` reads the pack and `feature_stage.rs` places, and `surface-blocks` puts
it behind `DS_ORES=1` because it is not matching yet. Measured on the same four chunks:

| | whole chunk | class | surface band | rules only |
| --- | --- | --- | --- | --- |
| without the ore stage | 94.07% | 99.42% | 86.50% | 100.00% |
| with it | 91.14% | 99.42% | 84.00% | 99.39% |

So it is net negative: it writes about 4,400 blocks a chunk and gets more of them wrong than right. The volumes are
close - andesite 829 against the game's 1,317, diorite 729 against 600, granite 960 against 794, coal 50 against 43,
iron 59 against 64 - so the blobs are the right size and in the wrong places, or the right places with the wrong
shape. The class agreement does not move, which says nothing here is spilling into air or water.

Three things were fixed by measuring and are worth keeping:

- the feature random is a **Xoroshiro** source, not the legacy one the carvers use, and it is seeded with
  `mixStafford13` and the two-half derivation `upgradeSeedTo128bit` makes;
- the decoration seed takes **block** coordinates, `chunkX * 16` and `chunkZ * 16`, not the chunk's;
- the position a feature starts from is the chunk origin **at the bottom of the world**, `(minBlockX, minY, minBlockZ)`.

What the measurements say about where it goes wrong, over one chunk of the fixture region:

- the volumes are in the right band but the placements are not: iron 59 against the game's 64, coal 50 against 43,
  andesite 829 against 1,317, tuff 981 against 701;
- **the overlap is near zero**: of our iron blocks, none sits where the game has iron; coal 0%, copper 0%, gravel 0%,
  andesite 0.1%, granite 9.7%. So it is not a vein that is a block out - the veins are somewhere else;
- the mean heights are close for some names (andesite 26 against 30, iron 16 against 21) and far for others (tuff
  -10 against -41, diorite 3 against 27), so the height providers are not the single cause either;
- the nearest-neighbour distance between our blocks and the game's is a median of 10 for iron and 12 for tuff in a
  16-wide chunk, which for a distribution this dense is close to what a random position would give.

Everything that was measured and fixed along the way - the Xoroshiro source, the block-coordinate decoration seed,
the chunk origin at the bottom of the world, `height_match`, `any_of`, `block_match`, a provider count - is in the
code and tested. What is left is the vein itself: its steps, its radii, or the pruning between them, all of which
shift a vein's centre rather than its blocks one at a time.

What is still open: whether the per-column span should be the union of the steps' slices or each step's own slice
(the bytecode reads as a union, and the bytecode is what was written), whether the vein's pruning pass runs before
the span as it does here, and whether the game's veins that cross a chunk edge matter more than they look - a vein
started in the neighbouring chunk writes into this one, and this stage does not.

## What measures it

`surface-blocks` already counts every block by name, and it already prints the biggest differences with where under
the terrain top they sit, so an ore stage shows up as the `ours stone game copper_ore` line shrinking and the
whole-chunk number rising. Nothing about the measurement has to change to add a stage; the comparison is the same
one.
