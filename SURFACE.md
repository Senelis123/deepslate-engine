# The surface rule

What turns stone into grass, sand, dirt, gravel and water at the top of the world. It is the last piece of the
generator that has not been read out of the jar yet, and this file is the reading.

## Where it lives

In 26.4.1 the rules are their own data pack directory, `worldgen/material_rule/`, with 44 files. Two of them are
the entry points:

- `overworld.json`: a sequence of `bedrock_floor`, the copper and iron ore veins, then
  `condition(above_preliminary_surface) -> overworld/surface`, then the caves, the floating islands and finally a
  stone block for everything left over.
- `overworld_caves.json`: the same for a chunk generated as caves.

Rules refer to each other **by id** (`"minecraft:overworld/surface"`), and a condition can be referred to by id
as well (`"if_true": "minecraft:on_ceiling"`), so the pack is a graph that has to be resolved before it can run.
A rule written in place is the same thing written inline.

## The types the pack uses

Counted from the pack itself, not remembered:

| count | type |
| ----- | ---- |
| 171 | `minecraft:condition` |
| 100 | `minecraft:block` |
| 51 | `minecraft:sequence` |
| 51 | `minecraft:biome` |
| 48 | `minecraft:noise_threshold` |
| 34 | a condition named by id rather than written in place |
| 23 | `minecraft:y_above` |
| 14 | `minecraft:not` |
| 6 | `minecraft:hole` |
| 5 | `minecraft:steep` |
| 3 | `minecraft:vertical_gradient` |
| 2 | `minecraft:ore_vein` (as a rule) |
| 2 | `minecraft:bandlands` (as a rule) |
| 1 | `minecraft:above_preliminary_surface` |

Three things that are easy to get wrong and are visible in the data itself:

- `biome_is` is either one id or a list of them;
- an anchor is an object (`{"absolute": 0}`, `{"above_bottom": 0}`, `{"below_top": 0}`), not a string;
- `ore_vein` and `bandlands` are *rules*, not conditions, even though they also appear as conditions elsewhere.

## What is implemented

`ds_worldgen_vanilla::surface` reads the graph: `Rule` (sequence, condition, block, ore vein, bandlands),
`Test` (biome, noise threshold, y above, not, hole, steep, vertical gradient, above preliminary surface,
bandlands, ore vein, or a named condition), anchors, and named references. `surface-summary` walks a pack
directory and prints the counts above; it fails loudly on a rule or a condition it cannot read, which is how the
table above was checked against an independent count.

Evaluation is in as well, against a `Context` trait that mirrors what the game's context holds. A condition
answers with a `Verdict`, which has three values rather than two: `Holds`, `DoesNotHold`, and `NotRead`. The third
is the point - the banding and the ore vein are rules this code does not run yet, and a caller that gets
`NotRead` knows it is looking at a gap instead of a wrong answer. The stone depth condition is read
(`depth <= 1 + offset + surface depth + Mth.map(surfaceSecondary, -1, 1, 0, range)`) but this pack does not use
it, so it is not wired in. `Rule::apply` returns the block
state the first matching rule places, resolving named rules and named conditions as it goes.

## The context a rule is evaluated in

The game builds one context per column and moves it down the column. In 26.4.1 the classes are named for
materials rather than surfaces - `MaterialSystem`, `MaterialRuleContext`, `MaterialRules`, with the rules in
`material/rule/` and the conditions in `material/condition/` - which is why a search for `SurfaceSystem` finds
nothing. `MaterialRuleContext` holds, per position:

| field | where it comes from |
| ----- | ------------------- |
| `surfaceDepth` | `MaterialSystem.getSurfaceDepth(x, z)` |
| `surfaceSecondary` | `MaterialSystem.getSurfaceSecondary(x, z)` |
| `minSurfaceLevel` | the preliminary surface function, sampled per column |
| `biome` | the biome at the column |
| `blockY`, `waterHeight` | the position, and the sea level |
| `stoneDepthAbove`, `stoneDepthBelow` | how much stone is left above and below, which is what the carvers changed |
| `surfaceGradientX`, `surfaceGradientZ` | the slope of the surface depth across the column, for the steep test |

The two noise formulas, read from the bytecode rather than remembered:

```
surfaceDepth(x, z)     = (int) (surfaceNoise.get(x, 0, z) * 2.75 + 3.0
                                + noiseRandom.at(x, 0, z).nextDouble() * 0.25)
surfaceSecondary(x, z) = surfaceSecondaryNoise.get(x, 0, z)
```

Both are sampled at height zero and scaled by the noise settings' own scales, and the depth carries a per-column
random jitter of up to a quarter block that only matters because it is truncated to an int.

## How a rule is run

A rule is not interpreted per block. It **compiles** once against the context into a `RuleEvaluator`, whose whole
interface is `tryApply(x, y, z)` returning a block state or nothing, and the generator walks the column asking
that evaluator at each position until it answers. The rule classes are one per type in the table above:
`SequenceRule`, `ConditionRule`, `BlockRule`, `BandlandsRule`, `OreVeinRule`.

That shape is why the pack can be a graph: the compilation step is where a named reference is resolved, and it
happens once per chunk rather than once per block.

## The column pass, as the bytecode runs it

`ChunkTerrainBuilder.fillColumn` is the pass, read from its bytecode, and it runs top down once per column. The
names are ours; the order and the comparisons are the game's:

```
updateXZ(x, z, surfaceGradientX, surfaceGradientZ)          // once per column
stoneAbove = 0; waterHeight = MIN; ceiling = MAX; carvedFirst = false
for index from topIndexY down to 0:
    y = blockY(index); carved = mask.isCarved(y)
    switch column.getBlockForIndex(index):
      AIR:   stoneAbove = 0; waterHeight = MIN; carvedFirst &= carved
      fluid: if waterHeight == MIN { waterHeight = y + 1 }
             place(state); carvedFirst &= carved
      SOLID: if index <= ceiling { ceiling = column.getCeilingBelowIndex(index) }
             stoneAbove += 1
             stoneBelow = index - ceiling + 1
             updateY(stoneAbove, stoneBelow, waterHeight, y)
             placed = rule.tryApply(x, y, z)
             if carved and (placed == null or not placed.is(UNCARVABLE)):
                 substance = aquifer.computeSubstance(x, y, z, 0.0)
                 if substance == AIR:   carvedFirst |= stoneAbove == 1; continue
                 if substance != SOLID: carvedFirst |= stoneAbove == 1; place(substance); continue
             if carvedFirst:
                 if placed != null and placed.is(DIRT):
                     updateY(1, stoneBelow, waterHeight, y)
                     placed = rule.tryApply(x, y, z)
                 carvedFirst = false
             if placed != null: place(placed)
```

Five details there are the whole difference between a pass that matches and one that looks like it should:

- **the stone above is reset by air but not by a fluid**, so a block under water still counts the stone above it;
- **the water height is the first fluid below the last air**, as `y + 1`, and it is what the pack's water
  conditions compare against - not a block probe;
- **the stone below counts from the top of the solid run**: `getCeilingBelowIndex` walks down while the blocks are
  solid and returns the first non-solid index plus one, so a position one block under the ceiling of a cave has
  `stoneBelow = 1`;
- **a carved position takes the aquifer's answer** unless the rule placed a block the game's `uncarved` tag
  protects; a carved position the aquifer calls rock falls through to the rule like any other;
- **after a carve removed the first stone under a surface, a placed dirt block is asked about again** with the
  stone above set to one, which is what puts grass back under a cave mouth.

`surface::build_column` is that pass in code, against a `Column` trait shaped like the game's own column: indices
from the bottom, a three-way air/solid/fluid block, the ceiling index, the carve mask and the aquifer's answer.

## The inputs a column needs

The context answers these, and the game's own sources are worth writing down because none of them is obvious:

- **surface depth**: `(int)(surfaceNoise.get(x, 0, z) * 2.75 + 3.0 + noiseRandom.at(x, 0, z).nextDouble() * 0.25)`,
  from the pack's `noise/minecraft/surface.json` and the world's positional random factory;
- **secondary surface noise**: `surfaceSecondaryNoise.get(x, 0, z)`, from `noise/minecraft/surface_secondary.json`;
- **the gradients**: `getColumnMaxY(x + 1, z) - getColumnMaxY(x - 1, z)` on the neighbouring columns, clamped to the
  chunk, which is the difference in the top of the terrain rather than anything sampled per block;
- **the minimum surface level**: the pack's `preliminary_surface_level` density function, sampled per column;
- **the biome**: the biome at the position, resolved lazily per position rather than per column;
- **a named noise**: sampled at `(x, y, z)` for a 3D noise and `(x, 0, z)` for a 2D one;
- **a named random**: the positional factory's `nextFloat` at `(x, y, z)`.

## The conditions that are not simple comparisons

Read from the condition classes themselves, because these are the four that a plausible guess gets wrong:

- **vertical gradient**: true at or below `true_at_and_below`, false at or above `false_at_and_above`, and in
  between a coin flip: `random(x, 0, z).nextDouble() > Mth.map(blockY, trueAt, falseAt, 1.0, 0.0)`.
- **hole**: `surfaceDepth <= 0`, a test on the column rather than on the block at the position.
- **steep**: `surfaceGradientX <= -4 || surfaceGradientZ >= 4`. Not the symmetric test it looks like, and the
  reason the gradient is computed once per column in `updateXZ` rather than per position.
- **above preliminary surface**: `blockY >= minSurfaceLevel`, which is why the minimum surface level is tracked
  through the column pass rather than sampled per block.

The conditions are also evaluated lazily, in two flavours the context exposes: an XZ condition, which is
answered once per column, and a Y condition, which is answered per position. A condition that only looks at the
column is therefore free after the first position.

`surface::build_column` is that pass in code, against a `Column` trait that owns the counting and the placing,
with the rule asked only below the first solid block from the top and the aquifer's answer winning over the rule
wherever a carver removed a block.

## What it measures

`surface-blocks` runs the generator and then the pass over the chunks of a world the game generated, and compares
the block states by name. Four chunks of the fixture region, seed -1125427926:

- **every block the material rules own is the same block the game placed**: 100.00% of 7,086 blocks, where a block
  is "the rules' own" when neither side put a feature block there (snow, grass, an ore, gravel, andesite, diorite,
  tuff, cave air);
- **86.50% of the surface band is the same block** over 8,192 blocks, the band being the eight under each column's
  own terrain top;
- **94.07% of every block in the chunk is the same block**, over 393,216 blocks;
- the pass costs about 23 ms a chunk on top of the generator's 59.8 ms, and the generator's class parity is
  unchanged, because the pass is a separate stage and not yet part of the default path.

Everything left in the band is a block no stage here builds: 1,003 snow layers, 21 short grass, 21 gravel, 20 copper
ore, 19 andesite, 11 diorite, 5 coal ore, and 6 blocks a carver should have removed.

The last thing that number needed was the surface depth's quarter-block jitter. The world's positional factory is
**not** forked off the world's stream the way a named factory is: a position mixes its coordinates into the world's
own seed pair and the stream starts there. Forking it, which is what the named factories do, put the dirt layer one
block out in 54 of 1,024 columns - five per cent - and the rules' own number at 99.24% instead of 100%.

## What is not

- **The biome is per column, not per position.** The game resolves it per block position, so a column whose biome
  changes with height answers here with the biome at its surface. The fixture world is plains throughout, so this
  does not show up in the numbers above, and it will in another world.
- **The gradients are clamped to the chunk.** The game reads the neighbouring columns of its density volume, which
  reaches past the chunk edge; here the edge column stands in for the neighbour, so the steep condition is asked
  with a smaller slope along the four edge columns.
- **The pass is not in the generator's default path.** `VanillaStages::blocks` is where it runs, and the class
  comparison still measures the substances. Wiring it in means the generator's own output gains the surface layer,
  and that is a change to make with the class parity in front of it.
- **The blocks no stage builds are still missing**, which is what the 94.07% whole-chunk number is made of: features,
  structures, and the ore blobs a density-driven ore stage would place. `FEATURES.md` scopes that work: what the
  pack holds, which classes decide it, and the order to build it in.
