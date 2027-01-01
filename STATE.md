# State

Where worldgen parity actually stands, with the measurement behind each line. Every number here was produced by
`cargo build --release --example surface-blocks` and the command beside it; nothing is a target or an estimate.

## The headline

Nine chunks of `fixtures/fresh3.mca` at seed -1125427926, the ore stage on, the biome filter on, the five biomes
that region holds:

| run | whole chunk | class | surface band |
| --- | --- | --- | --- |
| our terrain and our biomes | 99.30% of 884736 | 99.75% | 99.24% |
| the ore stage over the game's own terrain (`DS_ORE_GAME_BLOCKS=1`) | 99.61% of 884736 | 99.97% | 99.33% |

The gap between the two rows is the terrain: caves we do not carve the way the game does. That is the largest
single number left.

## The known biome gap, and its blast radius

Our biome map differs from the game's in 17 of the 256 comparable quart cells of chunk (0,0), all of them ours
`dripstone_caves` where the game has `snowy_plains`, all at the edges of the dripstone band.

The evidence chain, in the order it was established:

- **The six climate axes are exact.** Our sampler against the game's own `Climate.Sampler`, driven from the jar:
  1536 quart cells, maximum difference 0 on every axis. The depth function is not the problem.
- **The parameter list is the game's own.** `params.json` is byte-exact against `OverworldBiomeBuilder.addBiomes`:
  7595 points, 57 biomes.
- **The search tree is not the difference.** Vanilla searches an RTree whose pruning can stop short of the true
  nearest, so the tree was ported in full - the 19-way bucket, the axis-cost sweep, the composite sorts,
  `bucketize`'s chunk size, the strict-descent pruning and the thread-local incumbent. It reproduces the linear
  scan cell for cell, 239 match and the same 17 differ, and was reverted because it moved no number. Cold, the
  tree visits every child and is exhaustive; with an incumbent the pruning never changes the outcome on this data.
- **The gap is real and it is what the ores see.** Feeding the placement filter the game's own biome dump
  (`DS_BIOME_ORACLE`) changes the ore stage's output completely, which a broken oracle could not do.

Blast radius, chunk (0,0), the ore stage over the game's terrain, our biomes against the game's biomes:

| block | ours / the game's, our biomes | ours / the game's, the game's biomes |
| --- | --- | --- |
| coal | 74 / 43 (58.1% in place) | 43 / 43 (100%) |
| gold | 24 / 18 (75.0%) | 18 / 18 (100%) |
| deepslate gold | 27 / 21 (77.8%) | 21 / 21 (100%) |
| deepslate diamond | 19 / 16 (84.2%) | 16 / 16 (100%) |
| lapis | 15 / 13 (86.7%) | 13 / 13 (100%) |
| dripstone block | 24 / 16 (66.7%) | 16 / 16 (100%) |
| copper, iron, deepslate copper, deepslate redstone, deepslate lapis, pointed dripstone | 100% | 100% |
| iron | 64 / 64 (100%) | 68 / 64 (94.1%) |
| deepslate iron | 21 / 21 (100%) | 27 / 21 (77.8%) |

So the ore placement code is right and the biome map is what puts extra veins in the world: with the game's biomes
the ores land exactly, and the two iron rows are the only ones that move the other way. The world dump used here
covers one chunk, so this is a one-chunk result rather than a nine-chunk one.

What the gap costs beyond that: the dripstone over-write. Our `dripstone_cluster` places roughly twice the game's
dripstone blocks, because the biome filter lets it run at heights where the game's biome is `snowy_plains`.

## Verified against the jar, not assumed

The dripstone features are now checked line by line against `SpeleothemClusterFeature`, `SpeleothemFeature`,
`SpeleothemUtils` and `Column`: the draw order in `place`, the column scan's two predicates and its `range - 1`
bound, the pool rule, `replaceBlocksWithBaseBlocks`, `getAvailableSpeleothemHeight`, the height gate, the distance
biased height mean and its biased draw, `may_replace` versus `is_base`, the six-way patch spread, the horizontal
order, the first pointed block sitting one step past the origin with the growth gate reading the origin, and the
column height not being capped under `floor_and_ceiling`. A seed sweep (index -2..+2, step 0..10) showed the
over-write is not placement order.

## Open

1. The biome gap above, accepted for now: 17 cells, cause unknown, effect measured.
2. Coal and the two iron rows under the game's biomes: the residual once the filter is right.
3. Cave shapes, the 0.3 points between the two headline rows.
