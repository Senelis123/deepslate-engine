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

The stage is written and runs, and it is behind `DS_ORES=1` in `surface-blocks` while the last of it is brought into
line.

**Current state: nine chunks of `fresh3.mca`, seed -1125427926, the biome filter on (`DS_BIOMES` set to the five
biomes that region holds), every overworld ore compared.** Whole chunk 99.29% of 884736 blocks, class 99.75%, surface
band 99.24% of 18432, rules only 99.47%; with the trial-chamber band skipped, 99.71% of 762624.

| ore | ours | the game's | in the same place |
| --- | --- | --- | --- |
| coal, stone | 773 | 750 | 699 (90.4% of ours) |
| copper, stone | 1174 | 1175 | 1135 (96.7%) |
| copper, deepslate | 228 | 243 | 227 (99.6%) |
| iron, stone | 417 | 424 | 417 (100%) |
| iron, deepslate | 251 | 302 | 251 (100%) |
| gold, stone | 65 | 67 | 65 (100%) |
| gold, deepslate | 180 | 175 | 151 (83.9%) |
| redstone, stone | 34 | 35 | 34 (100%) |
| redstone, deepslate | 256 | 249 | 248 (96.9%) |
| lapis, stone | 93 | 93 | 93 (100%) |
| lapis, deepslate | 132 | 132 | 132 (100%) |
| diamond, stone | 2 | 2 | 2 (100%) |
| diamond, deepslate | 214 | 214 | 214 (100%) |
| dripstone block | 1291 | 968 | 116 (9.0%) |
| pointed dripstone | 315 | 209 | 5 (1.6%) |

So the ore geometry is right and the dripstone features are what is left: five ores land in exactly the game's
positions for every block they place, and the two that do not are dripstone and the two veins whose counts are short
(deepslate iron and deepslate copper), where we place fewer veins than the game rather than placing them wrongly.
Coal is the one ore with a position error of its own, at 90.4%.

**A block that is not on the comparison list is not compared, and that is not the same as missing.** Diamond was
reported as never placed for two nights. It was never looked at: `surface-blocks` counts only the names in its
`watched` list, and that list held coal, copper and iron. Adding the rest of the overworld ores - gold, redstone,
lapis, diamond, emerald, in both stones - showed diamond at 214 of the game's 214, all in the same place. The
numbers in the table above are the first measurement that covers every ore.

Earlier measurements, kept as the record of what each change was worth. Measured on the same four chunks:

| | whole chunk | class | surface band | rules only |
| --- | --- | --- | --- | --- |
| without the ore stage | 94.07% | 99.42% | 86.50% | 100.00% |
| with it, one chunk | 96.21% | 99.42% | 84.33% | 98.64% |
| with it, over the neighbourhood | 97.24% | 99.42% | 84.27% | 98.64% |
| with it, and the floor check | 97.62% | 99.42% | 86.40% | 100.00% |
| the same, over eight chunks | 97.22% | 99.56% | 87.24% | 98.86% |
| with the game's feature order, four chunks | 97.95% | 99.42% | 86.72% | 100.00% |
| with the game's feature order, eight chunks | 97.52% | 99.56% | 87.26% | 98.94% |
| and the top anchor corrected, four chunks | 98.78% | 99.42% | 86.98% | 100.00% |
| and the top anchor corrected, eight chunks | 98.23% | 99.56% | 87.39% | 98.94% |
| no ore stage, over eight chunks | 94.70% | 99.56% | 87.56% | 99.01% |
| and the biome filter, eight chunks | 98.41% | 99.56% | 87.73% | 98.93% |
| and the gate reading the heightmap's own height, eight chunks | **98.80%** | 99.56% | **88.32%** | 99.36% |

So it adds three points of whole-chunk agreement. The per-ore figures in that run - coal 3.3% of its blocks in the
same place - were taken before the vein-above-terrain check, the biome filter and the air-exposure fix, and the
neighbourhood run costs about a second a chunk because it generates nine chunks to place one.

**Tags name other tags, and a missing tag directory is not an empty one.** The ore predicates are tag tests, so a
tag that names another tag has to be expanded or the predicate fails on blocks the outer tag covers. Fixing that
took gravel from 427 blocks a run to 2048 against the game's 1651, though its positions are still wrong. Reading a
tag directory that is not there used to return an empty tag set, which placed nothing and looked like a worldgen
bug; it is an error now.

**A vein above the terrain is never started, and the game checks that before drawing it.** `OreFeature.place` asks
the ocean-floor heightmap whether any column of the vein's box has a floor at or above `originY - 2 - half`; if none
does, it returns without running the vein, which means it also draws nothing. We ran every vein, so every vein
above the terrain shifted the stream for the rest of the chunk. With the check in place, dirt goes from 30% of its
own blocks in the right place to 100%: all 482 of its blocks, exactly where the game has them.

**The biome filter is a filter, and the stage runs it now.**
`BiomeFilter.shouldPlace` asks the biome at the position whether its generation settings hold this placed feature,
and a position it refuses is dropped before `Feature.place` is called at all, so it draws nothing and every later
vein in the chunk shifts. It used to be a pass-through here. Measured against the packs, that was wrong for exactly
one ore in this chunk: `minecraft:dripstone_caves` lists `ore_copper_large` at the index where the overworld biomes
list `ore_copper`, so a copper vein landing in a dripstone cave was refused while ours ran. The filter now asks the
climate sample for the biome at each position, and it is the difference between the union of every biome's features
helping and hurting: with it in place the ore stage goes from 98.23% to **98.41%** of a chunk over eight chunks, the
surface band from 87.39% to **87.73%**, and copper from 13.6% to **79.5%** of its blocks in the same place as the
game's (1002 blocks against the game's 831).

The fixture chunk's biome is `minecraft:snowy_plains`, read from the region file's own biome palette, not the
`minecraft:plains` the example defaults to. Their feature lists differ only in the surface vegetation step, so the
ore numbers are the same either way; the label was still wrong and the example's default is only a stand-in.

**What the probe can and cannot say.** A probe that runs the placement modifiers over the shipped jar reproduces the
positions a feature's stream draws, but it has no vein in it: the moment a vein runs, the real stream moves on by
the vein's own draws and the probe does not. So a divergence between our stream and the probe's after the first
vein says nothing about whether the game ran that vein. Comparing the two that way is circular, and the note here
used to claim it showed the game skipping a vein; it does not. What is actually known is narrower: our veins do not
land where the game's do for copper, iron, coal and gravel, and dirt - the same code path, a wider vein - matches
block for block.

**A chunk runs every biome's features, and that only helps with the filter in place.** The game decorates a chunk
with the features of every biome in it, so a chunk of snowy plains with a dripstone cave under it also runs the
cave's own ores - `ore_copper_large`, which no overworld biome lists. The stage can run that union now (`DS_BIOMES`),
and measured on its own it makes the chunk **worse**: 98.78% down to 98.48%, because `ore_copper_large` then places
365 copper blocks in a chunk where the game has 148. The biome filter is what confines it to the cave, so the two
have to land together and neither is worth having alone.

**`below_top` counts from the top block, not from one past it.** `max_y` is one past the highest block, so
`below_top(0)` is 319 in a world of 320 and not 320. One block is the whole difference between a height range of
384 values and one of 385, and a different bound draws different heights for every vein: gravel was at 0% and is
now 319 blocks against the game's 299, mean y -17.0 against -18.2, **93.7% in the same place**. Whole chunk with the
ore stage goes from 97.95% to **98.78%** over four chunks and from 97.52% to **98.23%** over eight. A test now
pins the game's own answer for that anchor (319), taken from `TrapezoidProbe.java`.

**The heightmap's value is one past the top block, and the gate forgot it.** `OreFeature.place` asks its
`OCEAN_FLOOR_WG` heightmap whether any column of a vein's box reaches the box's bottom, and a heightmap value is the
first free height above the column's top block. Comparing the top block itself dropped every vein that starts
exactly at a column's top, and because a dropped vein draws nothing, each one moved every vein after it in the
chunk: coal goes from 57.7% to **87.8%** of its blocks in the game's places, iron from 97.2% to **99.7%**, dirt from
97.2% to **98.7%**, the whole chunk from 98.71% to **98.80%** and the surface band from 87.76% to **88.32%**.

**What the ore stage owns and what the terrain under it owns.** `DS_BIOME_ORACLE` feeds the filter a dump of the
game's own stored biomes, and `DS_ORE_GAME_BLOCKS` runs the stage on the game's chunks instead of on the terrain this
generator produced. With both: gravel 100.0% of ours in the game's places, tuff 99.5%, iron 99.7%, andesite 98.5%,
dirt 98.7%, and the whole chunk 98.80% against 98.50% with our own biome map. So with the game's biome grid and a
perfect world the stage is close to exact, and what is left is the large veins
and coal - which at identical vein starts writes 57 blocks in a chunk on the game's terrain against 14 on ours,
because the earlier features put andesite and tuff where the game leaves plain stone and a coal vein cannot replace
those.

**The biome map matches the game's own resolver cell for cell, and the fixture's stored biomes do not.**
`MultiNoiseBiomeSource.createResolverForChunk` takes a quart origin and quart sizes, not block coordinates: its
bytecode builds `DensityVolume(iload5, iload6, iload7, QuartPos.toBlock(iload2..4), 4, 4, 4)`, so
`createResolverForChunk(sampler, cx*4, -16, cz*4, 4, 96, 4)` resolves a whole chunk, and calling it with block
coordinates throws in `DensityBuffer.get`. `ClimateProbe.java` prints, per quart cell, the sampler's climate, the
parameter list's pick and the biome the resolver returns, and the last two agree on every cell of three chunks. Our
`biome-grid` at the cell-corner convention (`DS_BIOME_MODE bbb`, the climate sampled at the cell's block corner)
matches that answer **100.00%** on chunks (2,2), (3,2) and (4,3), 4608 cells; the other conventions are worse - the
cell's middle 99.67-99.93%, the quart coordinate read as a block coordinate 98.50-99.09%. Against the fixture
region's own stored biomes the same map is 93.7-97.8%: the world in the fixture holds biomes a build with a
different biome parameter list would have written, while its terrain matches this generator at 99.97%. That, and not
the map, is what the cave band's edges were: the dripstone band's top sits one to two quart cells higher in the
fixture than the 26.4.1 parameters put it.

**And the filter does better with our own map than with the fixture's stored biomes.** Over four chunks with every
ore feature on, copper is 586 blocks against the game's 574 with **98.0%** of ours in the game's places when the
filter asks this generator's map, 73.2% when it asks the fixture's stored biomes and 68.3% when it asks the
mislabelled dump; the whole chunk is 99.34% against 99.22% and 99.19%. So the stored biomes in the fixture were written by
a build whose parameter list differs from the jar's while the jar that decorated the world used the current one: the
oracle was answering for the wrong world. `DS_BIOME_ORACLE` stays for what it is good for, showing what the stage
does on the game's own terrain, but the biome the filter asks is the one this generator computes.

**Every ore covers the game's blocks, and what is left is extras.** On the game's own terrain with this generator's
biome map, sixteen interior chunks of the fixture (xPos 2..5, zPos 2..5 - interior because a chunk at the edge of a
generated world loses the veins whose box reaches into chunks that were never written): copper 2749 blocks against
the game's 2358 with **all 2358** in the game's places, coal 2556 against 1817 with all 1817, gravel 8896 against
8102 with all 8102, dirt 14526 against 14413 with all 14413, iron 902 against 883 with all 883, tuff 16808 against
16841 with 16784. The whole chunk is **99.71%**, class 100.00%, and nothing outside a feature block differs
(`rules only 100.00%`), so the ore stage misses none of the game's blocks and its error is entirely over-writing:
each vein starts where the game's does and then writes more blocks than the game's did, which is the border effect
above. The same sixteen chunks with this generator's own terrain instead of the game's are **96.32%** whole, so the
three points that are left are the terrain under the stage, not the stage. The chunks at xPos 7 in that region are
the frontier of the generated world and are decorated only in part, so every feature the game did not reach there
counts as ours; they are not part of any number here.

**What is left in the terrain, by size.** Those sixteen chunks with this generator's own terrain differ in 57,880 of
1,572,864 blocks (3.68%). The largest single cause is the one stage this generator does not have: **17,952 blocks
(1.14 points) are trial-chamber blocks** - `tuff_bricks`, `polished_tuff` and their neighbours, 39,431 of them in the
region - which no ore or surface rule can produce, because structures are not implemented. After that, cave shape in
both directions: 12,356 blocks where this generator has rock and the game has air, 3,624 the other way. Then the snow
layer, 4,015 blocks where the game has snow and we have air (`freeze_top_layer`, about 250 a chunk). Then 859 blocks
of the game's coal that our veins did not write. The surface rules themselves are not in that list: `rules only`
99.41%, and the differences that are left inside the band are the snow layer and the ore blocks.

**With the blocks no stage here can place taken out, the terrain is 97.95%.** `DS_SKIP` names them - `tuff_bricks`,
`polished_tuff` and the waxed copper a trial chamber is made of - and every position where the game has one leaves
the comparison, so the number describes the stages that exist. Those sixteen chunks are then **97.95%** instead of
96.32%, and the same chunks on the game's own terrain stay at 99.71%. What is left in the terrain is cave shape,
the snow layer, and the ores the terrain costs us: coal is 900 blocks with our terrain against the game's 1817 and
2556 against 1817 on the game's, so the veins are right and the rock under them is not.

The differences by height say where that is: `DS_DIFF_Y` prints them per y and per block pair, and 16,402 of the
39,928 sit at **y 0..15**, which is where the trial chambers are - every `tuff_bricks` block in these chunks lies
between y 0 and 15. So the chamber is counted twice, once for the blocks it is made of, which `DS_SKIP` takes out,
and once for the plain air inside it, which no skip can take out without also dropping the sky. After the blocks
that are rock in our world and air in the game's (12,356, mostly that air), what is left of the terrain proper is
the snow layer and the ores the terrain costs us.

A skip can carry a height band, `minecraft:air:0:15`, so the chamber's interior leaves the comparison without the
sky leaving it too: those sixteen chunks are then **98.41%** with our own terrain, against 99.71% for the ore stage
on the game's. What is left is the snow layer (4,015), our own over-carving outside the chamber (3,624 blocks where
we have air and the game has rock), and the ores the terrain costs us.

A wider sample says the same: twenty-eight interior chunks (xPos 2..5, zPos 0..6, the same chamber skip) are
**98.31%** with our own terrain and **99.69%** on the game's, with copper 4970 against the game's 4402 and all 4402
in the game's places, coal 4907 against 3548 with all 3548, and tuff 30570 against 30369 with 30297.

**And against a world the 26.4.1 jar generated itself.** The fixture is old, so the answer key that matters is a
world from the current jar: `server-26.4.1.jar` started with `level-seed=-1125427926`, `forceload add -64 -64 64 64`
from its console, `save-all flush`, `stop`, then thirty-six interior chunks of that world (xPos 1..6, zPos 1..6) cut
the same way. On it, with the chamber skipped: our own terrain and ores **98.45%** whole, class 98.95%, rules only
99.39%; the ore stage on the game's own terrain **99.76%**, class 100.00%, rules only 100.00%. Per ore on the game's
terrain: tuff 38858 against 38886 with **38853 in place (100.0%)**, iron 2043 against 2012 with 2006, copper 6683
against 6031 with 6012, coal 6441 against 4761 with 4686. What is left in the terrain is the same shape as before:
12,441 blocks of rock where the game has air (the trial chamber's interior), 9,026 where the game has snow and we
have air, and the ores the terrain costs us.

The snow is placed at generation, not by the weather tick: a second world from the same jar on the same seed,
generated with `doWeatherCycle false`, `weather clear` and `randomTickSpeed 0`, holds the same 9,025 snow blocks in
those chunks. `ServerLevel.tickPrecipitation` is where the bytecode calls `Biome.shouldSnow`, but that is the weather
path; the layer the terrain comparison sees is the one the generation left, and it is sometimes one block above the
ground rather than on it, which is the `MOTION_BLOCKING` heightmap position rather than the top block.

**The pass is written, and it was the whole surface-band deficit.** Each biome's `temperature` is read with the pack,
and a column whose biome above its motion-blocking top is below 0.15 gets a snow layer there. Against the world the
26.4.1 jar generated itself, thirty-six interior chunks: the surface band goes from **86.42% to 98.52%**, the whole
chunk from **98.46% to 98.72%**, the class from 98.95% to 99.21%, and the 9,025 air-to-snow differences are gone.
The surface band was the worst number in every measurement this generator had - 86 to 88% while everything else was
98 to 99% - and it was one missing block on top of the ground.

`DS_SKIP` also takes `*` with a band, which drops every position in that band whatever the game has there, so a
structure's whole volume can leave the comparison instead of just the blocks it is built from. Dropping y -16..15 -
the band the trial chambers occupy - leaves 3,237,557 blocks of which **99.19%** match, against 98.72% over all of
them. Outside the chamber's band this generator's terrain is within half a point of the jar's, and the chamber is
the one stage in that band that does not exist here.

**And the ore stage's parity is bounded by the terrain's, not by the ore code.** The game's placement is a lazy
stream: each position is drawn, placed - which consumes draws for the vein's steps - and only then is the next
position drawn. So a vein whose writes go differently shifts every position after it in that chunk. Running
`ore_coal_lower` alone draws 180 positions on our terrain and 180 on the game's, and the two lists are entirely
different, with the same seed and the same chunk. That is why coal is the ore that suffers most from a terrain that
is 1.3% wrong (1,753 blocks against the game's 3,359 on our terrain, 4,616 against 3,359 on the game's): it is not a
coal bug, it is the cascade. The lever is the terrain - the trial chamber and the 3,431 blocks we over-carve - and
the ore stage follows it to 99.82%.

Dropping the band the chambers actually occupy - their blocks run from y -23 to 20 in that world, so y -24..20 -
leaves 3,124,224 blocks of which **99.51%** match (class 99.86%, surface band 98.52%), and what is left outside the
band is the ore cascade, not the terrain: stone to coal_ore 2,345, stone to air 1,406, stone to dirt 711, deepslate
to cave_air 677, air to deepslate 626, coal_ore to stone 532, stone to copper_ore 501, deepslate to tuff 455. The
terrain stages this generator has are within half a point of the jar's everywhere a structure is not, and the ore
stage is 99.82% when the terrain under it is right.

`DS_STRUCTURE` does that properly instead of guessing a band: it names the blocks a structure is built of, and each
chunk's bounding box around them leaves the comparison whole, walls and interior air and all. With the trial
chambers' boxes dropped, the thirty-six chunks are **99.29%** of 3,416,376 blocks (class 99.68%, surface band
98.52%). What is left is cave shape - 2,671 stone and 2,009 deepslate where the game has air, 1,527 deepslate where
it has cave_air, 1,204 the other way - the ore cascade (stone to coal_ore 2,503), and 619 blocks of dripstone the
cave's own decoration would have placed.

The snow is a pass of its own and the pack has nothing to say about it: the overworld's surface rule tree names no
snow block at all. `Biome.shouldSnow` is the rule - the position's precipitation must be `SNOW`, the position must be
inside build height, its block light must be below 10, the block there must be air or snow, and snow's default state
must be able to survive on what is below - and the snow layer is placed where that holds. In the fixture a snowy
column reads stone 64, dirt 65, dirt 66, **air 67, snow 68**: the snow is not on the ground, it is one above it, in
all 248 snow columns of that chunk. So the height it is placed at is not simply the top block, and that is what has
to be settled before this pass is written - the fixture says the game put it where the density terrain topped out,
before the surface rule took a block off, and that needs confirming against the bytecode before anything is built on
it.

The large veins are supersets of the game's, not near-misses. `ore_andesite_lower` on the game's terrain covers
**all 1525** of the game's andesite blocks in a chunk and writes 137 more (1662 against 1525, 91.8% of ours in the
game's places); on our own terrain it covers 1482 of the 1525 and writes 221 more. So the vein's start, its height
and its seed are right, and what is left is where two veins of different features meet.

**The extra blocks are at the chunk border, and they are another feature's.** Printing the positions of the 137
extra andesite blocks in that chunk: every one of them sits where the game has granite (123) or diorite (14), and 116
of the 137 are within two blocks of a chunk edge. `stone_ore_replaceables` does name granite and diorite, so our
andesite vein replaces the granite a neighbouring chunk's vein wrote there, and in the game the other order won. The
order the nine chunks are decorated in is therefore a lever: decorating the chunk under test last, which is the order
a world generated outward from spawn leaves it in, measures slightly **worse** (98.78% against 98.80% whole chunk,
andesite 98.3% against 98.5%), so the fixed order stays and this is a border effect the comparison cannot remove -
the game's own answer depends on the order its chunks happened to be generated in.

**A feature's seed comes from its place in the step's list across every biome, not within one biome.** The game
sorts every biome's features for a step into one list and numbers that; the ore step's list is 55 entries, not the
29 a single biome's file shows, because the ice caves bring their own ores. The two agree for the first nine
entries and part company at index 9. With the game's own order in place (`data/feature_order_26.4.1.txt`, printed
from its sorter, not reconstructed): coal lower goes from 75 blocks at 0% to 16 at **100%**, iron middle from 30 at
0% to 58 at **100%**, and copper from 0% to 22.5%. Whole chunk with the ore stage: **97.95%** over four chunks and
97.52% over eight, against 97.62% and 97.22% before.

**Which ores agree, one feature at a time** (one chunk, the game's blocks on the right, except where a chunk is too small a sample): andesite lower 95.7% of
ours in the same place, tuff 99.0%, dirt 100%, coal lower 100%, iron middle 100%, gravel 93.7%, iron small 79.2%
over eight chunks (one chunk gives it seven blocks, which is not enough to read), copper 22.5%. Andesite's two attempts land where the game's do, so the seed, the height draw and the vein shape are
right for it; the ores with ten or more attempts a chunk drift, which points at the draws inside a single vein
rather than at the placement stream.

**A vein does not stop at a chunk edge.** Running the stage over one chunk put andesite at 94.5% in the same place;
running it over the three-by-three neighbourhood the chunk belongs to put it at 95.8%, and coal went from nothing to
3.3%. The game lets a feature started in one chunk write into its neighbours, so a chunk's ores are partly veins
started next door - and every one of the game's coal blocks in the chunk measured was within five blocks of an edge,
which is what pointed at it.

Three things measuring fixed, each of which made the stage look plausible and place nothing:

- **the draws are interleaved, not batched.** The game's placement is a lazy stream: a position is drawn, the
  feature places at it, and only then is the next position drawn. Expanding every position first and placing
  afterwards draws the same numbers in a different order, which put every vein somewhere else. This one change
  took andesite from 4% to 94.5% in the same place.
- **the feature random is the game's `WorldgenRandom`, not the source.** Every draw goes through `next(bits)`,
  which takes one whole Xoroshiro output and keeps its **top** bits, so a `nextLong` consumes two outputs and a
  `nextFloat` consumes one. `seed-probe` now prints the same numbers as a Java probe against the jar's own classes,
  digit for digit: the first two longs, the decoration seed for a chunk, and a feature's first draws.
- the decoration seed takes **block** coordinates, and a feature starts from the chunk origin at the bottom of the
  world.

Two more that the pack needed and that fail loudly if unread: `height_match`, `any_of` and `block_match`
predicates, a count that is a provider rather than a number, and a configured feature read lazily so an unreadable
one stops a run only if it would have run.

## What measures it

`surface-blocks` already counts every block by name, and it already prints the biggest differences with where under
the terrain top they sit, so an ore stage shows up as the `ours stone game copper_ore` line shrinking and the
whole-chunk number rising. Nothing about the measurement has to change to add a stage; the comparison is the same
one.

## What the answer key says now, and what a whole-chunk number is allowed to mean

Measured on a world the 26.4.1 jar generated itself on seed -1125427926, cut to the chunks whose whole
neighbourhood is inside the file, with the trial-chamber band dropped (`DS_SKIP="*:-24:20"`) and the ore stage on:
**99.25%** of the blocks match, surface band 98.51%. The same nine chunks with the ore stage fed the game's own
terrain instead of ours read **99.57%** and **class 100.00%**: every ore and blob block the game placed is placed
here, in the game's position, and nothing extra.

Those two numbers together are the honest statement of where this generator stands. The ore stage is not the
remaining difference; the terrain under it is. A chunk whose cave shape is off by a few hundred blocks reads two
points worse than it should, because the placement stream is lazy: a vein's start is gated on a heightmap, so one
block of cave difference moves every vein after it in that chunk. `DS_ORE_GAME_BLOCKS=1` is what separates the two
causes, and it should be run before any ore difference is called an ore bug - it was run here, and it says the ore
stage is exact.

The same cascade is why a structure this generator does not build costs more than its own blocks. A trial chamber
is air where this generator has rock, the ore stream diverges at the first vein inside it, and the chunk then shows
thousands of displaced blob blocks. Chunks that contain one are not a measurement of the ore stage, whatever the
flags; measure on chunks without one, or feed the stage the game's terrain.

The carver itself is exact, which is worth recording because it is the part that used to be suspected. For chunk
(3,2), the game's own carver reports two source chunks reaching it - (3,2) with 1440 positions and (4,1) with 9 -
and this generator produces the same two sets, block for block, no difference. Of those 1440 positions the finished
game world has air at 1439 and one pointed dripstone; this generator matches 1439 and misses the dripstone. So the
cave gap is not the carver's geometry, its start test, or its neighbourhood radius, all of which are the game's.

What is left after that, in order: cave shape in the dripstone-cave chunks, the dripstone features themselves (both
now implemented; the cluster places about 1.6 times the game's count in the compared region and almost none of it
in the same place), and a small snow over-fire - 2299 positions with snow where the game has air, 94 where it has
grass.

## Block states: the world-model change the dripstone features need

Every block this engine writes is a name. `ds_chunk::Section::name_at` returns a `&str`, the vanilla generator's
buffers are `Option<String>`, and a feature stage writes a name into them. That is enough for every stage built so
far, because stone, deepslate, tuff and the ores have no properties worth carrying.

It is not enough for the dripstone features, and it will not be enough for vines, stairs, logs with an axis, or
anything else that hangs off a block state. In 26.x the features that place dripstone are data-driven
(`minecraft:speleothem` and `minecraft:speleothem_cluster`, wrapped by `minecraft:simple_random_selector`), and
every block they write carries `tip_direction`, `thickness` and `waterlogged`. The comparison reads names only, so
a port that wrote plain `minecraft:pointed_dripstone` would report a match while placing the wrong block in every
cave it touched.

**The shape of the change.** One value type, `BlockState { name, properties }`, where `properties` is empty for
almost every block and costs nothing when it is: a `Box<[(&str, &str)]>` sorted by key, or an interned index into a
per-pack table. `Section::name_at` keeps working for the callers that only want a name; a new `state_at` returns the
whole state. The generator's buffers become `Vec<Option<BlockState>>`, and `World::state` in the feature stage
returns `Option<BlockState>` instead of `Option<String>`.

**The comparison rule, which matters more than the type.** Names are compared always; properties are compared only
for a block whose stage claims to model them. Today no stage models a property, so every property the game carries
would be ignored exactly as it is ignored now, and the numbers must not move: the 99.25% / 99.57% pair is the
regression test for step one. When the speleothem stage lands, `pointed_dripstone` joins the modelled set and its
properties are compared; anything else stays name-only until its stage exists.

**The migration, in four steps, each of which ends green.**

1. Add `BlockState` and make the world model, the generator, the feature stage, the comparison and the dump tools
   carry it, with no behaviour change and properties always empty. The compiler drives this; the only judgement is
   where to keep a name-only convenience so the diff does not spread into every call site.
2. Read `Properties` from the game's chunk palettes into the same type, and count property mismatches separately in
   the comparison. That count must be zero while nothing models a property, and it becomes the measurement the
   dripstone work is judged by.
3. Let a stage write a full state, and add the three feature types and two placement modifiers the dripstone
   configs use (`simple_random_selector`, `environment_scan`, `offset`). The decompiled sources and a written spec
   of `SpeleothemFeature.place` are in `/workspace/parity-cache/reference/` with `NOTES.md`.
4. Teach the dumps (`DS_DUMP_CHUNK`, `DS_DUMP_ROCK_AIR`) to print `name[properties]` so a wrong state is visible
   where a wrong name was visible before.

**What it costs.** Touching the block plumbing of `ds-chunk`, `ds-worldgen-vanilla` and the measurement examples: a
day of mechanical, compiler-guided work, with one real design choice (how a state is stored) and one real risk (the
comparison quietly starting to compare properties early and reporting a worse number that is not a regression). The
dripstone features are not the reason to do it; they are the first thing that cannot be done without it.

## The numbers with every biome a chunk holds, and the dripstone state

The comparison harness runs one biome's feature list unless `DS_BIOMES` names a list, and `DS_BIOMES=1` is a biome
called "1", so a run that looks like it covers everything may cover almost nothing. The honest run names the biomes
and keeps the game's own filter:

    DS_ORES=1 DS_BIOMES="dripstone_caves,snowy_plains" DS_BIOME_FILTER=1 DS_SKIP="*:-32:20"

On the nine inner chunks that reads **99.32%** whole and **98.91%** surface band (class 99.87%) before the speleothem
placement was tightened, and **99.39%** whole with the same band after it. The single-biome plains run that produced
the earlier 99.29% / 98.51% is still a fair number, but the multi-biome run is the one that describes the generator:
the surface band is where the biome-dependent passes work, and it moves by four tenths of a point when the chunk's
real biomes are used.

The dripstone features place now. They are `minecraft:speleothem` behind `minecraft:simple_random_selector`, and the
one thing that stopped them for hours was a leading `#`: the pack writes the tag as
`#minecraft:dripstone_replaceable_blocks` and the tag map is keyed without the hash, so every speleothem looked for
a base, found none, and placed nothing. With the hash stripped and the scan required to start in the open, chunk
(2,2) writes 6 `pointed_dripstone` against the game's 17 and 30 `dripstone_block` against 65.

They are written as states, not names - `pointed_dripstone[thickness=tip,vertical_direction=up,waterlogged=false]` -
which is the first block this generator places that is more than a name, and the reason the block-state change came
first.

`minecraft:speleothem_cluster`, the feature that builds the columns, is implemented: a scan down and up for a floor
and a ceiling, a pool roll, a coin for the stalactite and another for the stalagmite with the layer thickness
sampled inside each branch, each height clamped by the room actually free in front of it, one boolean for whether
the two tips met, and the column builder the single speleothem already had. It was read from the jar's bytecode,
not from a decompiler: the 26.4.1 class does not match the 26.3 source that is published, in the height deviation's
type, in where the height comes from, and in how a merged tip is decided.

It was also not running at all until late in the night: the stage loads a placed feature only when its configured
feature is one it can place, and this type was missing from that list, so every measurement of it was really a
measurement of the single-speleothem feature. With the type let through, and with the reader taking
`replaceable_blocks` as a tag or a list (the ice version of the feature writes an empty list), it places.

What it measures today, over the 25 compared chunks with the trial-chamber boxes included: 1134 `dripstone_block`
against the game's 575 and 241 `pointed_dripstone` against 123 - about twice each - but only 60 and 2 of those in
the same place. On the nine chunks where the caves are the game's to a block, the base blocks are 251 against 115
and the pointed blocks 37 against 31.

The counters are what moved those numbers: a column needs two blocks between its floor and its ceiling to be a
column at all, which is the game's own rule and which this code was missing, and before it 65% of the branches that
wrote a base patch were a one-block crack. With that in place the counts are within a factor of two and the
positions are still not the game's - a different problem, and the next one.

The comparison counts dripstone at all only since the two names went into its watched list; before that a cluster
could place nothing, or twice what the game places, and the report read the same.

## What the micro benchmarks say (2027-01-01 04:58)

`cargo run --release -p ds-bench` on the development machine, median of the runs it reports. These are
microbenchmarks over a synthetic world, not a full server tick, and they are quoted so a change can be compared
with the run before it rather than as a claim about a running server:

| case | median | unit |
| --- | --- | --- |
| worldgen, arena, both workers | 5.76 us | chunk |
| worldgen, arena, one worker | 10.93 us | chunk |
| worldgen, no arena, both workers | 62.36 us | chunk |
| worldgen, no arena, one worker | 104.47 us | chunk |
| full relight of one chunk | 239.00 us | relight |
| incremental light for one block | 3.50 us | change |
| tick, 1024 regions, both workers | 10.64 ms | tick |
| nine noise octaves | 190.62 ns | sample |

The arena is worth about a factor of ten on its own, which is the largest single number in this table and the reason
it is the default path.

## The gap, split by stage (2027-01-01 07:10)

`DS_ORE_GAME_BLOCKS=1` runs the ore stage on the game's own blocks instead of on the terrain this generator
produced. A vein's start gate reads the ocean-floor heightmap and its targets read the blocks under it, so the
difference between that run and the ordinary one is what the ore stage does when the world beneath it is slightly
wrong. Over the same 25 chunks:

| run | whole chunk | surface band |
| --- | --- | --- |
| our terrain feeding the ore stage | 97.99% | 96.82% |
| the game's terrain feeding it | 98.23% | 97.44% |

That reading does not survive a second sample, and it is withdrawn. The flag does not only feed the ore stage the
game's blocks: it also answers every neighbouring chunk from the game's sections as a bare block name, with the
properties dropped. On the newer answer key the same flag over the same kind of sample reads 96.32% whole and
84.57% of the surface band against 99.71% and 99.03% without it - a flag that moves the surface band by fifteen
points is not measuring the ore stage's share of anything. What the two runs do say is narrower: with the game's
own blocks under it the ore stage still leaves the stone-variant blobs in the wrong places, so the stage is close
rather than exact, and a chunk's blobs can be missing altogether where the stream diverges earlier in the chunk.

**Which chunks of the answer key are fair to compare.** A finished chunk stores its final heightmaps; an unfinished one
stores only the worldgen set. By that test the key holds finished chunks at x 1..5, z 1..5, and every chunk at x 6 or
more or z 6 or more is empty terrain with only the worldgen heightmaps. A chunk can only be compared when its whole
three-by-three neighbourhood is finished, which leaves x 2..4 by z 2..4 - nine chunks - and those are the ones that
measure 99.39% of the whole chunk and 98.91% of the surface band. The wider twenty-five-chunk window includes sixteen
chunks the game generated against an empty world edge, and it is that edge, not the generator, that the 97.99% figure
is measuring. `examples/hm.rs` prints the test.

**The comparison's biome list was too short, and that was costing whole-chunk agreement.** `DS_BIOMES` names the
biomes whose surface rules and feature lists the run loads. The second answer key also holds `snowy_taiga`,
`frozen_river` and `deep_dark`, and leaving them out dropped whole-chunk agreement where they occur: chunk (8,4)
reads 96.57% with `DS_BIOMES="dripstone_caves,snowy_plains"` and 99.01% once the three are added, with its surface
band unchanged at 64%. `examples/biomedump.rs` writes the stored biomes in the form the oracle reads, and the names
it finds in a key are the list a measurement needs.

Over 83 chunks of that key with the full list, the run reads **99.57% of the whole chunk and 97.66% of the surface
band**. What is left is concentrated: five chunks around (7,4), (8,4) and (6..8,5) hold the surface band at 64-87%
while their whole chunk is 99.0-99.3%, and their differences are snow against grass in both directions, which is a
snow line in the wrong place rather than a terrain shape that is wrong.

**Trees are the surface band's missing points, and they are missing on purpose.** The comparison counts the game's
spruce leaves and logs, and this generator has no tree feature, so a tree column's top sits two to eleven blocks
below the game's and the band measured under it is measured in the wrong place. Dropping the spruce blocks from the
comparison moves the 83-chunk sample from 99.57% whole and 97.66% surface to **99.60% and 98.42%**, and it moves the
worst chunks - the ones around (7,4) to (8,5) - from a 64-87% band to 81-99%. `DS_TOPS` prints our column top against
the key's own for every column, which is how the tree was found: 165 of chunk (8,4)'s 256 columns have the game's top
higher by 2 to 11. `DS_BIOME_DIFF` with `DS_BIOME_ORACLE` says the surface biome matches the key 256 of 256 there, so
the boundary is not what is wrong.

**The snow was moved into the feature stage, measured, and put back.** Column 132,64 of chunk (8,4) has the game's
snow at y=75 on a spruce canopy and this generator's at y=68 on the grass under it, which reads like the ordering:
vanilla leaves snow to `minecraft:freeze_top_layer`, the last feature a biome runs, and this generator places it in
the terrain pass before any feature exists. So the pass was made a feature and the terrain pass removed - and it
lost. Chunk (8,4)'s band went from 64.26% to 66.26% and its whole chunk from 99.01% to 99.09%, but chunk (0,0), a
snowy plains chunk with no trees, fell from 99.85% to 87.50% and from 99.79% to 99.49%: a layer that waits for the
features lands above the grass and flowers that grow on a snowy plain, where the game has it on the ground.

The reading that fits both measurements: for a column without a tree, the terrain pass is right, and the difference
in a tree column is a consequence of the trees this generator does not place - the game's layer sits on a canopy we
never built. Nothing was kept; the tree is clean and the numbers are the ones above.

**The trees need the placement layer to run a placed feature from inside another, and it now can.** In 26.4.1 the
taiga's tree selector is a `random_selector` whose entries name placed features: `feature/trees_taiga.json` defaults
to `minecraft:spruce_checked`, which exists only as `placed_feature/spruce_checked.json`, and that placed feature's
whole placement is a `block_predicate_filter` with a `would_survive` check for a spruce sapling. So a configured
feature has to hand a position back to the placement layer on the same random stream. `Feature::RandomSelector`
names those placed ids, `apply_placed` walks their modifiers from the position the outer feature reached, and the
walk's sink carries an optional `BlockPredicate` that the caller answers against the world. `Modifier::BlockPredicateFilter`
reads `would_survive` and `matching_blocks`; `would_survive` is read for saplings, which need the `minecraft:dirt`
tag, farmland, mud or moss under them and an empty position above.

None of this places a tree yet: the tree itself (`minecraft:tree` with a straight trunk placer and a spruce foliage
placer) is not written, and the load gate reads only the configured features it can place, so the selector is never
reached from a biome. That is deliberate, and it is measured rather than assumed. On nine chunks of the second
answer key (interior x -2..0 by z -2..0, the full `DS_BIOMES` list, `DS_ORES=1`, `DS_SKIP="*:-32:20"`) the run
before and after this change is identical block for block: **99.64% of the whole chunk and 98.93% of the surface
band**, 18432 band blocks, the same class shares, and the same per-chunk lines. Two tests read the pack's own
`trees_taiga.json` and `spruce_checked.json` and check what they parse into.

**The rest of the taiga's placement reads too.** A count can be a `weighted_list` (ten trees nine times in ten, eleven
once), and the two modifiers that need the world are in: `heightmap` (`OCEAN_FLOOR` or `WORLD_SURFACE`, read through
the walk's sink, which now carries a step rather than a bare position) and `surface_water_depth_filter` (the gap
between a column's surface and its floor, which is how the game decides a column is under water). Measured the same
way as the selector: the same nine chunks before and after are identical block for block, 99.64% of the whole chunk
and 98.93% of the surface band. What is left before a tree can appear is the tree itself: the trunk placer, the
spruce foliage placer, the two-layer size check and the leaf-distance fill.

**The tree was built, placed, and measured worse, so the gate stays shut.** The spruce grows end to end now: the
height is `5 + nextInt(3) + nextInt(2)`, the crown is `max(4, height - trunk_height)` rows starting at the drawn
offset, the rows widen to the drawn radius and narrow again with the far corners skipped, the trunk carries `axis=y`,
dirt goes under it, and the leaves carry the pack's own properties. `DS_TREE_DEBUG=1` prints every tree and every
`would_survive` answer, and trees do place. They made the key worse: chunk (8,4) read 99.01% of the whole chunk and
64.26% of the surface band before, and 98.78% and 63.48% after. A control chunk with no trees, (0,0), was unchanged
at 99.79% and 99.85%, so nothing else moved. The trees land in different columns from the game's, which leaves the
tops wrong and adds logs and leaves the game does not have. `is_ore()` therefore still refuses `minecraft:tree` and
`minecraft:random_selector`, and the code stays, tested and documented, for the next attempt.

What that attempt settled, and it is worth more than the tree was:

- This version splits the ground a sapling stands on across two tags: `minecraft:dirt` holds dirt, coarse dirt and
  rooted dirt, and `minecraft:grass_blocks` holds grass, podzol and mycelium. A `would_survive` check that reads only
  `dirt` fails on every taiga column, which is exactly what the first run did: it placed no tree at all and printed
  `below Some("minecraft:grass_block") dirt false` for every position.
- A `random_selector` may write its default, or an entry, inline as a placed-feature object instead of naming one
  (`dark_forest_vegetation`, `bamboo_vegetation`). The named form is read; the inline form is refused with a message
  rather than guessed at, and a refused configured feature is skipped rather than fatal.
- A tree whose shape this does not read (acacia's `forking_trunk_placer`, pine's own foliage placer) is skipped, not
  fatal: `minecraft:pine_checked` resolves to no configured feature and places nothing, which costs the pines and
  nothing else.
- Still missing for a tree that lands where the game's does: the `two_layers_feature_size` space check, and the
  mapping `createFoliage` uses between its radius and offset and the placer's three reads, which the notes leave as
  the open question.

The next thing to try on the tree is not the crown, it is the heightmap. Our `top()` counts a leaf as a floor, and the
game's `OCEAN_FLOOR` does not: the pack has a `blocks_motion_no_leaves` tag for exactly that distinction. If that is
right, then the first tree in a chunk lands correctly and every tree after it reads the previous tree's leaves as
ground and starts on top of the canopy, which would put a handful of trees in the wrong place and explain why the
measurement got worse instead of better. The test is one line of instrumentation: print the tree origins with
`DS_TREE_DEBUG=1` beside the key's own log columns for the same chunk, and see whether the wrong ones sit above a
canopy.

**The heightmap was not the tree's problem: the draws are.** The leaf-free floor is in (`World::floor`, which is
`top` less the leaves, the pack's own `blocks_motion_no_leaves` distinction) and the heightmap step reads it now, and
with the tree enabled again the measurement is exactly the one before it: chunk (8,4) 98.78% of the whole chunk and
63.48% of the surface band. So the tree lands in the wrong columns for another reason, and the dump says which:

    our trees in chunk (8,4):  (137,71) (130,73) (139,73) (132,73) (133,77) (134,74) (133,73)
    the game's logs there:     (132,66) (139,70) (136,71)

Different columns, not a different height. The placement modifiers and the feature share one random stream in
vanilla, so any feature that draws a different number of values than the game moves every later position in the same
chunk. There are two known places ours draws differently, and they are the next two things to fix, in this order:
`minecraft:pine_checked` resolves to a configured `minecraft:pine` this does not read, so a pine's height and crown
draws are never taken where the game takes them; and our crown draws its corner coin in a loop whose count depends on
the row rule, which is the mapping the notes leave open. Until both match the game's draw for draw, the positions
cannot line up however right the geometry is.

**The draw order was wrong, the corner coin was wrong, and the trees are still in the wrong columns.** With the
spruce's own corner rule in (both offsets at the radius, only when the radius is positive, and no random draw at
all), the offset sampled where the game samples it (after the radius, not before), and the soil under the trunk
written where the block there is not air or a tree-replaceable block, chunk (8,4) reads 98.75% of the whole chunk
and **64.65% of the surface band**: the band is 0.39 points better than without the tree, and the whole chunk is
0.26 worse. Both numbers are recorded here and the gate in `is_ore()` is shut, so the default measurement is the
99.01% / 64.26% one.

The bytecode is now read exactly rather than remembered, and the reading is in the parity notes: `javap` is
reachable with `java --add-modules jdk.jdeps com.sun.tools.javap.Main`, and it settles the draw order in
`TreeFeature.doPlace`, the spruce's corner rule, `placeLeavesRow`'s bounds, `tryPlaceLeaf`'s air-or-replaceable test,
and `StraightTrunkPlacer`'s soil rule. Our trees in chunk (8,4) sit at (137,71) (135,74) (143,65) (139,72) (142,65)
(128,68) (128,65) (138,73) (142,75) where the game's log columns are (129,76) (132,66) (135,75) (136,71) (139,70)
(141,75): close, never equal. What is left to match is the pine (its configured feature is not read, so its draws are
never taken), the `getMaxFreeTreeHeight` space check, and the attachment's offset values.

**The pine is in too, and the band gains 0.63 points while the whole chunk loses 0.19.** The pine's crown rule was
read from the jar the same way (radius starts at nothing, widens towards the cap, and loses one row one above the
bottom), its height is a uniform draw, and its radius and offset are constants, so it costs three draws and none in
the rows. With both trees in, chunk (8,4) reads 98.82% of the whole chunk and **64.89% of the surface band**, against
99.01% and 64.26% without them. The gate is still shut, so the default measurement is unchanged, and the reason is
narrow: our trunks stand in columns the game has none in, so the extra logs and leaves cost more than the right
canopy earns. The two suspects left are the `getMaxFreeTreeHeight` space check, which truncates a trunk when
something is above it and so changes the crown with it, and the attachment's `foliageHeightOffset` and
`radiusOffsetXZ` values.

**The space check is in, read from the jar, and it takes the trees back out again.** `getMaxFreeTreeHeight` walks
every row the trunk could occupy, asks `TwoLayersFeatureSize.getSizeAtHeight` for the square at that row (the lower
size below the limit, the upper size at and above it), and stops at the first block a tree cannot stand in, returning
that row less two. A tree that comes back shorter than its drawn height is not placed at all, and its draws are
already spent. With the check in, chunk (8,4) reads 98.97% of the whole chunk and 64.21% of the surface band, which
is worse than the 98.82% / 64.89% without it and worse than the 99.01% / 64.26% without any tree. The likely reason
is that our `replaceable_by_tree` is not the game's `TrunkPlacer.isFree`, so the check rejects trees the game keeps;
that is the next thing to read from the jar. The gate stays shut.

**The space check's log rule, read from the jar.** `TrunkPlacer.isFree` is `validTreePos` or a block in
`minecraft:logs`: a tree may grow through another tree's trunk. Treating a log as an obstacle was the first
suspicion for what the space check was rejecting, and with the rule in the measurement did not move at all - chunk
(8,4) still 98.97% whole and 64.21% surface - so in this chunk the check is rejecting trees for another reason and
the log rule is not it. The gate stays shut.

**Where the trees actually diverge: in the feature's own draws, not in the placement modifiers.** `DS_TREE_POS=1` prints every position a selector
reaches. In chunk (8,4) ours are (129,76) (133,73) (133,79) (135,74) (136,69) (137,71) (137,71) (137,74) (138,66)
(140,67) and the game's trunk columns there are (129,76) (132,66) (135,75) (136,71) (139,70) (141,75). One of the ten
matches exactly, and the game has trunks at (132,66), (139,70) and (141,75), which this stream never produces at all:
a position inside a chunk can only come from that chunk's own feature stream, so the streams really do differ. That
also rules out the placement modifiers as the cause - the count, the square, the water depth filter, the heightmap and
the biome filter were all read from the jar and draw exactly what this draws - which leaves the feature's own draws:
`getTreeHeight` (two), the spruce's `foliageHeight` (one), `foliageRadius` (one), the crown's `offset` (one), and
nothing in the trunk or the rows. The next step is to count the draws the jar makes for one tree against the draws
this makes, value by value, rather than comparing the blocks a tree leaves behind. A `minecraft:pine` entry that this
now grows is the other candidate: a selector entry that resolves to nothing still has to consume its feature's draws.

**Snow is not there when a tree asks.** The water depth filter reads `WORLD_SURFACE` and `OCEAN_FLOOR`, and this
generator's snow is placed in the terrain pass while the game's is `freeze_top_layer`, the last feature a biome runs.
So at the moment a tree asks, the game's snowy column has no snow on it and ours did, which made every such column
look a block under water and dropped it. The surface read now skips snow. It moved no number - chunk (8,4) is still
98.97% whole and 64.21% surface with trees on - so it was not the blocker, but it is right and it stays.

**The draw counts are right.** With the whole chain in, `DS_TREE_COUNT=1` prints six draws per spruce, and six is what
the jar takes: `getTreeHeight` (two), the spruce's `foliageHeight` (one), `foliageRadius` (one), the crown's `offset`
(one) and the coin `createFoliage` starts its radius with (one). So the tree spends exactly the values the game spends
and the stream is not shifted by it. `DS_TREE_INDEX` lets the step's index be tried against its neighbours (41 to 44
were tried for `trees_taiga`, whose file index is 42): no index puts the trunks on the game's columns, so the index is
not it either. The water depth filter and the biome filter drop nothing in the chunk, which was the other way a
position could go missing. What is left is the value of a draw rather than its count - a provider sampled with a
different distribution - and that is where the next attempt starts.

**The index and the step are ruled out by search, and the tree's divergence is unexplained.** `DS_TREE_INDEX` and
`DS_TREE_STEP` let the two numbers in a feature's seed be moved without touching anything else. Scored against the six
columns the game has trunks at in chunk (8,4): indices 0 to 10 and 30 to 60 (even) each put at most one of the six
where the game has one, and step 9, which is the file's own, is the only step that puts any there at all. So the seed
is as right as the order file can make it, the draws are right, and the placement modifiers are right, and the trunks
still are not on the game's columns. Something in this chain is wrong in a way none of those checks can see, and the
next attempt needs a different method - comparing a whole chunk's feature stream against the game's, not a set of
columns - rather than another guess. Everything else about the tree is in and gated off at `is_ore()`.

**The biome at the tree's height is not the difference either.** The key's own stored biomes at all six of the game's
trunk columns in chunk (8,4) - (129,76) (132,66) (135,75) (136,71) (139,70) (141,75), read at quart y 17 - are
`minecraft:snowy_taiga`, which is the biome that holds the feature, so nothing there is dropped by the biome filter.
One position of the ten our count draws does go missing in that chunk and it is not the water depth filter (nothing
prints a drop) and not the biome filter, so it is the heightmap step returning nothing; that is the next thing to
print.

**The position count is exact, and the tree is parked.** `DS_TREE_POS` now prints the count a weighted list draws and
a per-chunk tally of the positions the walk delivers: chunk (8,4) draws ten and delivers ten, and all ten reach the
selector, so nothing is lost between the modifiers and the feature. Scoring the whole chunk over every index from 30
to 45 puts none of them above the baseline either (98.80 to 98.99 against 99.01 without any tree). So the count, the
index, the step, the modifiers, the biome at the tree's height, the heightmap and the draws are each checked and each
is right, and the trees still do not stand where the game's do. That is where this stops for now: the tree is
complete, tested, gated off at `is_ore()`, and the next attempt should start from a whole-chunk stream comparison
rather than from another single hypothesis.

**The dripstone excess is in how often the base patch is laid, not in how wide it is.** The cluster's own tally for
chunk (8,4): 78 clusters, 369 columns, 203 floors, 204 ceilings, 45 speleothems between the stalactites and the
stalagmites, and **483 base blocks written in 167 patches** - about 2.9 blocks a patch, which is the pack's
`speleothem_block_layer_thickness` (uniform 2 to 4) and right. The count that is wrong is the 167: the jar calls
`replaceBlocksWithBaseBlocks` once for each speleothem it places, which is 45 here, so this writes the patch nearly
four times as often as the game does. The game's own dripstone in the same chunk is 128 base blocks, and 45 patches of
2.9 is 130. So the fix is to call the patch where the game calls it - per placed speleothem, from the floor's own
`atY` and the ceiling's, in the direction the jar passes - and the pointed blocks follow from the same place.

**Laying the base patch only where a speleothem grows: measured, and not kept.** The jar lays the patch when the
column's coin passes and a ceiling or floor is there, before the height is drawn, so a column that rolls a
speleothem and then grows none still gets its base blocks. This generator does the same, and it writes 483 base
blocks a chunk where the game writes about 128. Gating the patch on the speleothem actually growing brings the count
down to 135, which is the game's 128, and it moves the dripstone chunks from 99.72% to 99.74% of the whole chunk. But
it also drops the blocks that land in the same place as the game's from 93 to 33, and it leaves the published
nine-chunk sample exactly where it was at 99.64% / 98.93%. A count that matches by writing in the wrong places is not
a fix, so it was reverted: the over-count is the branch being entered too often, not the patch being laid too eagerly,
and the branch is entered when the coin passes at `chance_of_speleothem`, which is already the jar's own
`getChanceOfStalagmiteOrStalactite` (a clamped map from the distance to the cluster's edge up to one). The next thing
to check is the column count: 369 columns for 78 clusters is 4.7 a cluster, and a cluster with a radius of up to eight
should cover far more than that.

**Where the dripstone really comes from: three clusters a chunk, and their columns are not the game's.** The tally for
chunk (8,4) reads 78 clusters and 75 of them refused at the origin, which is the jar's own first check
(`SpeleothemUtils.isEmptyOrWater`) and is right: a cluster whose origin is not air or water does nothing. So three
clusters do all the work, they cover 369 columns between them (123 a cluster, which is what a radius of two to eight
should give), and 167 of those columns roll a speleothem. The game's dripstone in the same four chunks is 514 blocks,
about 128 a chunk, which is 45 patches of 2.9. So either the game's columns are far fewer, or its coin passes far less
often, and neither is visible from here: `chance_of_speleothem` is already the jar's `getChanceOfStalagmiteOrStalactite`
clamped map, and it returns one for every column three or more blocks from the cluster's edge, which is most of them.
That, together with only 93 of our 913 base blocks landing where the game has one, says the clusters themselves are
standing in the wrong places rather than writing too much, which is the same shape of problem the trees have.

**The ores are placed perfectly and the dripstone is not, and the difference is the biome at its own height.** Chunk
(0,0), one run: copper ore 54 against the game's 54 with **100% of ours in the same place**, iron 21 against 21 with
100%, coal 21 against 43 with 100% of ours where the game has one (so the coal count is a separate, countable bug: half
the veins are missing). Dripstone: ours 6 against the game's 16, **none of them in the same place**. So the feature
stream, the seeds, the modifiers and the world are all right for step 6, and the dripstone cluster is wrong in the one
thing the ores never ask: the biome filter at the position's own height. The cluster's placement is a count, a square,
a height range from the bottom of the world to 256, and the biome filter, so its positions are spread over the whole
column and only the ones inside `dripstone_caves` survive. Our biome map is only ever verified at the surface
(`DS_BIOME_DIFF`), and the key stores its biomes at every quart height: `examples/biomedump` writes them, one line per
quart, `cx cz quartX quartY quartZ name`. Comparing those two at a cluster's y is the next measurement, and it is the
same measurement the trees need.

**The cave biomes are missing from the biome map, and that is the dripstone cluster's whole problem.** `DS_BIOME_DIFF`
with the new `DS_BIOME_DIFF_Y` compares our biome against the key's stored biomes at any height rather than only at the
surface. Chunk (0,0), 256 columns: at y = -20, 0 and 50 every column agrees; at **y = 30, 160 of 208 columns differ**,
and the difference is always the same one - the key says `minecraft:dripstone_caves` and this generator says
`minecraft:snowy_plains`. So the 3D cave biomes are not in this generator's biome map at all: it answers the surface
biome at every height. That is why the dripstone cluster places six blocks where the game places sixteen and none of
them in the same place - its only biome-dependent step is the biome filter at its own height, and every position is
being dropped because the biome there is not `dripstone_caves`. The ores never ask that question, which is why they are
100% in the same place.

The fix is the 3D biome selection: the cave biomes are chosen from the same noise router the terrain uses, and until
this generator answers them, every cave feature will keep placing nothing.

**Correction to the section above, and the first real number for the cave biomes.** Measured over the whole column set
of chunk (0,0) - 1513 cells where our biome map and the key both answer - this generator is right on 1431 of them,
94.6%, and wrong on 82. So the biome map is not missing the cave biomes everywhere: it is wrong in the cave band
(y = 30, 160 of 208 columns, key `dripstone_caves` against our `snowy_plains`) and right at y = -20, 0 and 50.

Recomputing the choice offline from the six axes this generator prints (`biome-grid` with `DS_CLIMATE=1`) says which
axis is wrong. Adding a constant to one axis and re-picking the nearest point over those 1513 cells:

| axis | best constant | cells right |
| --- | --- | --- |
| none | 0 | 1431 / 1513 |
| **depth** | **+1000** | **1499 / 1513** |
| continentalness | +400 | 1441 / 1513 |
| temperature, humidity, weirdness, erosion | any | 1431 / 1513 |

So one constant on the depth axis fixes 68 of the 82 wrong cells, and the other five axes are right as they stand. The
depth axis is `minecraft:overworld/depth`, the y gradient plus the offset spline, and the offset spline is pinned by the
surface, which matches the game on 99.79% of this chunk's blocks. That leaves the gradient term, or the depth ranges in
the parameter list, as the thing to check.

In 26.4.1 the climate is sampled through `Climate$Sampler.sample(quartX, quartY, quartZ)`, which converts each quart
coordinate with `QuartPos.toBlock` - so the sample point is the cell corner, which is what this generator does - and each
of the six axes is a `DensitySampler$Bound`. This version compiles density functions through a new
`DensitySampler`/`ContextBoundSampler`/`DomainWarpFunction`/`GradientFunction` layer, so a `minecraft:noise` with shifts
and a `minecraft:gradient` may no longer mean what they meant in 1.21. `GradientFunction` and
`DomainWarpFunction$FlatXzSampler` are the next two classes to read.

**The parameter list is not stale, so the error is in an axis.** `OverworldBiomeBuilder.addUndergroundBiomes` builds
the cave points in code; its bytecode for `dripstone_caves` passes full temperature, humidity `span(-1.0, 0.7)`,
continentalness `span(0.8, 1.0)`, full erosion and full weirdness, and `addUndergroundBiome` fixes the depth span
itself. That is exactly the entry `params.json` holds, and the list carries 57 biomes including this version's
`minecraft:sulfur_caves` and `minecraft:ice_caves`. So the nearest-point search is over the right candidates.

That leaves the axes, and one more fact constrains them: `minecraft:overworld/sloped_cheese` - the terrain - references
`minecraft:overworld/depth` by id, the same function the climate uses, and the terrain matches the game on 99.79% of
this chunk's blocks. A depth axis that was off by the constant the biome fit prefers would move the surface by about
thirteen blocks. So the +1000 is a proxy for a small error concentrated in the cave band rather than a plain constant,
and the honest next step is ground truth for the six axes instead of fitting them.

Ground truth is reachable: the 26.4.1 jar is unobfuscated, so a small Java harness can bootstrap the registries, load
this pack's noise settings, and print `Climate$Sampler.sample` for a list of quart cells - the game's own six numbers
for the same cells this generator prints. That turns every future climate question into a diff, and it is the only way
to tell a wrong axis from a wrong sample position.

**The axes and the parameter list are exact; the answer key's cave biomes are not.** With a working probe for the
game's own climate (`tools/parity/ClimateProbe.java`, which boots the 26.4.1 registries and asks
`Climate$Sampler`), the six axes this generator computes match the game on **all 1536 quart cells** of chunk (0,0) -
temperature, humidity, continentalness, erosion, depth and weirdness, zero differences. The parameter list is exact
too: `OverworldBiomeBuilder.addBiomes` dumped 7595 points in this version, the same count `params.json` holds, with the
same 57 biomes and byte-identical ranges for `dripstone_caves` and the other cave biomes. So the earlier "the cave
biomes are missing from the biome map" note was wrong twice over - the map is right, and the selection from it is
right.

What is left is the answer key. For the same six numbers the game's own parameter list picks `dripstone_caves` for
y = -12..16 in every column of chunk (0,0), and the key stores `dripstone_caves` for y = 0..28 - a uniform three quart
cells (twelve blocks) higher. The key's section 0 (y 0..15) is 64 of 64 cells dripstone, and section 1 is 58 of 64,
which is that same band. Either the region reader's vertical mapping is off by three cells, or the biome filler samples
the climate above the cell corner; either way the key cannot be used as a cave-biome oracle until that is settled, and
the dripstone cluster's "wrong positions" conclusion rests on it.


**The biome reader was wrong, and with it every cave-biome conclusion of the night.** 26.4.1 stores a biome per
*block*: a section's container holds 4096 entries packed at the palette's own width - one bit for a two-entry palette,
two for three or four - in block order (`x + z*16 + y*256`). `biomedump` was reading 64 entries at four bits from the
first four longs, which silently dropped every cell whose nibble fell outside a two-entry palette. Rebuilt to read the
real format, and re-measured:

- the game's own parameter list, given this generator's six axes, picks the same biome as this generator on **1536 of
  1536** cells of chunk (0,0), and the same biome as the corrected key on 239 of 256;
- the seventeen cells where the key and the game's code disagree are all at the cave band's edge, in both directions;
- `dripstone_caves` in chunk (0,0) runs y = -12..16 in both the game's selection and this generator's, so the "cave
  biomes are missing" and "the dripstone clusters are in the wrong place because of the biome filter" notes above are
  both withdrawn. The cave band was an artifact of the reader.

What remains is a real but small difference: 17 of 256 stored cells disagree with what this version's own code picks for
the same seed and axes, all of them on the band's boundary. That is the only biome question left, and it does not
explain a 6-versus-16 dripstone block count.


**What the dripstone difference actually looks like, now that the biome map is trustworthy.** Chunk (0,0), no band
skipped: `dripstone_block` 6 here against the game's 16, `pointed_dripstone` 2 against 5, and none of ours in the same
place. The positions say why: the game's dripstone sits at y = -25..-12 in the deepslate, with one small group at
y = 10..14, and every one of ours sits at y = 17..21. So this is not a count problem, it is a height problem of about
twenty-eight blocks.

The cluster stage itself barely runs: 61 origins, 60 of them refused because the origin block is not air, one cluster
placed at (6, -8, -4) which writes 52 base blocks in 18 patches. The six blocks that reach the comparison come from the
`pointed_dripstone` feature, not from the cluster. `pointed_dripstone`'s placement is the longest chain in the ore
step - count 192..256, in_square, height_range, a second count 1..5, then an offset whose three axes are clamped
normals - so the next thing to check is whether the second count and the three normal draws come out of the stream in
the game's order; a desynchronised stream there would scatter positions rather than move them by a constant.

**The dripstone's shape: we place more than the game, not fewer.** Over the nine-chunk sample with the band skipped off,
`dripstone_block` is 1297 here against the game's 968 and `pointed_dripstone` 315 against 209 - both about a third more
- while only 116 and 5 of ours stand where the game has one. So this is not a feature that fails to run: it runs and
lands somewhere else, and lands too often.

Checked against the jar this session, and matching our code: `Column.scan` refuses a column whose own position is not
air or water before drawing anything; `SpeleothemClusterFeature.placeColumn` draws the wetness coin unconditionally,
then the density gate inside `getSpeleothemHeight` as `nextFloat() > density` returning zero, then the biased height
through `clampedMap(distance, 0, biasDistance, maxHeight/2, 0)` and a clamped normal; the two chance coins are
`nextDouble() < chance` and both are drawn whether or not there is anything to grow. The remaining suspects are the
order in which the base-block thickness is drawn relative to the height, and the pool branch, which is the largest
piece of `placeColumn` not yet read line by line.


**The step is not the problem.** `DS_FEATURE_STEP` with `DS_FEATURE_STEP_ID` moves one feature's seed to another step, so
the suspicion that the underground-decoration step's numbering is off could be tested instead of argued. Four chunks,
`dripstone_block`, the game's 514 in the same sample: step 5 gives 706 blocks at 11.5% in the game's places, step 6
764 at 3.9%, step 7 (the real one) 913 at 10.2%, step 8 1116 at 15.0%, step 9 1275 at 7.5%, step 10 979 at 18.2%,
step 11 694 at 5.2%, step 12 1079 at 5.6%. No candidate stands out, so the seed and the step are right and the
divergence is in the cluster's own geometry after the origin.


**A real one: the discard chance was applied to every block, not only to blocks next to air.** `ore_coal_buried` and
the other ores that carry `discard_chance_on_air_exposure` were losing about half their blocks: this stage rolled the
chance on every position, where the game's `checkAirExposure` draws first and then refuses a block only when it is
actually adjacent to air. Fixed, and the sample is the same nine chunks with the same flags both times:

| | before | after | game |
| --- | --- | --- | --- |
| `coal_ore` | 360 | 691 | 686 |
| of ours in the game's places | 321 | 637 | - |
| whole chunk | 99.64% | **99.71%** | - |
| surface band | 98.93% | **99.24%** | - |

The whole-chunk number moved for the first time in this stretch of work, and it moved because a countable thing was
wrong rather than because a number was chased. The remaining 49 coal blocks are the same kind of stream question the
dripstone is: the vein's geometry is right, the blocks it writes are right, and what differs is a draw this stage makes
where the game does not, or the other way round.

