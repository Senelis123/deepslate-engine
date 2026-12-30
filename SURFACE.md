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

## What is not

Running it. A rule needs a context the game builds per position: the surface depth of the column, the secondary
noise, the minimum surface level, the biome, and the stone depth the carvers left. That context is what the
conditions above are tests of, and it is the next piece - together with the order the game applies the rule in
(one pass over the column, top down, with the first rule that places a block winning).

The check when it is done is the same as everywhere else in this repository: a chunk the game generated, block
by block, against ours. Four such chunks are already produced by `scripts/fetch-vanilla-fixtures.sh --world`,
which is what makes the surface rule checkable at all.
