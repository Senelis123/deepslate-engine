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

## What measures it

`surface-blocks` already counts every block by name, and it already prints the biggest differences with where under
the terrain top they sit, so an ore stage shows up as the `ours stone game copper_ore` line shrinking and the
whole-chunk number rising. Nothing about the measurement has to change to add a stage; the comparison is the same
one.
