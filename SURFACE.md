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

`ChunkTerrainBuilder.fillColumn` is the pass, and it runs top down, once per column:

```
updateXZ(x, z, surfaceGradientX, surfaceGradientZ)      // once per column
stoneDepthAbove = 0; minSurfaceLevel = MIN; waterHeight = MAX; carved = false
for index from topIndexY down:
    blockY = column.blockY(index)
    if carved(index): carved = true                       // a carver removed this block
    if index <= waterHeight: waterHeight = column.ceilingBelow(index)
    stoneDepthAbove += 1
    if not carved: continue
    stoneDepthBelow = topIndexY - waterHeight + 1
    updateY(stoneDepthAbove, stoneDepthBelow, minSurfaceLevel, blockY)
    state = ruleEvaluator.tryApply(x, blockY, z)
    if carved and (state is null or state is not UNCARVABLE):
        state = aquifer.computeSubstance(x, blockY, z, 0)   // carved blocks get water or air
    place state
```

Two things there are worth knowing before implementing it: the rule is asked only for positions the carvers
touched or that the pass has already decided are below the surface, and the aquifer has the last word over any
block a carver removed, which is why a cave under the sea floor is water rather than air. `stoneDepthAbove`
counts solid blocks above, `stoneDepthBelow` counts from the water ceiling, and `minSurfaceLevel` is what
`above_preliminary_surface` compares against.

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

## What is not

Running it on a real chunk. The column loop lives in `NoiseBasedChunkGenerator.buildTerrain`, the same method that builds the
terrain and applies the carving mask, so the surface pass is not a separate stage with its own class - which is
the first thing to know before looking for one. What is still unread: in what order `buildTerrain` visits
positions, how
`stoneDepthAbove` and `stoneDepthBelow` are counted, how `minSurfaceLevel` is sampled, and the evaluator's own
details for the steep, hole, vertical-gradient and banding tests. The context above and the compile-then-evaluate
shape are the half that had to be understood first.

The check when it is done is the same as everywhere else in this repository: a chunk the game generated, block
by block, against ours. Four such chunks are already produced by `scripts/fetch-vanilla-fixtures.sh --world`,
which is what makes the surface rule checkable at all.
