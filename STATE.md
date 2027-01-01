# State

Where worldgen parity actually stands, with the measurement behind each line. Every number here was produced by
`cargo build --release --example surface-blocks` and the command beside it; nothing is a target or an estimate.

## The headline

Nine chunks of `fixtures/fresh3.mca` at seed -1125427926, the ore stage on, the biome filter on, and each chunk
decorated with the biomes its own cells hold (`DS_BIOMES_DERIVED=1`, which samples the chunk's quart cells over the
full height instead of taking a typed list):

| run | whole chunk | class | surface band |
| --- | --- | --- | --- |
| our terrain and our biomes | 99.30% of 884736 | 99.75% | 99.24% |
| the ore stage over the game's own terrain (`DS_ORE_GAME_BLOCKS=1`) | 99.61% of 884736 | 99.97% | 99.33% |

The same two runs with a hand-written five-biome list produce the same numbers to the digit, and take eight times
as long: three of those five biomes never appear anywhere in the nine chunks, so their features ran over the whole
region only to be filtered out. Deriving the set is both cheaper and no longer an assumption.

The gap between the two rows is the terrain: caves we do not carve the way the game does. That is the largest
single number left.

## The known biome gap, and its blast radius

Our biome map differs from the game's in 17 of the 256 comparable quart cells of chunk (0,0), all of them ours
`dripstone_caves` where the game has `snowy_plains`, all at the edges of the dripstone band.

Over the nine chunks the gap is 159 of 1728 comparable quart cells, 9.2%, and it is not one-sided: 82 cells are
ours `snowy_plains` where the game has `dripstone_caves` and 77 are the reverse. Per chunk it runs from 6.6% to
11.5%. So it is scattered disagreement along the boundary between the two biomes, not a shift of the whole band.

Which biomes those chunks hold is now measured rather than assumed. Sampling our own quart cells over the full
height gives `snowy_plains` and `dripstone_caves` for all nine, and the game's own dump over the same nine chunks
holds exactly those two (825 and 903 dumped cells) and nothing else. A hand list that leaves a biome out would drop
that biome's features from every chunk it appears in, which is why the harness now derives the set per chunk.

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

## The error budget, chunk (0,0)

Every differing position in one chunk, our terrain against the game's, grouped by the pair of blocks:

| blocks | what it is |
| --- | --- |
| 511 | 333 ours deepslate against the game's cave air and 178 against its air: a cave the game carved and we did not. The largest single item. |
| 126 | ours air against the game's water, levels 1 and 8: aquifer water we do not place. |
| 113 | ours air against the game's cave air: both empty, a name difference only. |
| 100 | ours deepslate against the game's smooth basalt or calcite: the geode feature, which we do not place at all. |
| 64 | ours air against the game's oak planks, every one at y -27 in a strip from x 10 to 14: a mineshaft's deck. Confirmed from the structure starts rather than guessed from the block: 11 oak fences and 2 rails sit in the same pocket, and the mineshaft that starts at (-1,3) and the one at (1,-3) both reach into chunk (0,0). A structure we do not generate, so it is a missing feature and not a terrain error. |
| rest | small swaps of diorite, dripstone and tuff. |

The 511 missing cave blocks are not spread evenly: by height they pile up at y -25 to -20 (49, 84, 69, 64 and 53 blocks at those five levels, 319 of the 511), with a tail down to y -15 and a handful at y 24 and 25. A band at that height is where the large noise caves sit, so the cave work starts there.

They are tunnels we never walk. The 520 split by what the game wrote there: 342 `cave_air`, which only a carver
writes, and 178 `air`, which is the density function's own cave volume. For the 342, no ellipsoid our carving writes
into chunk (0,0) - 3000 of them, dumped with `DS_CARVE_DUMP` - comes within 8.9 blocks of the nearest one and the
median distance is 26.5. That is not a radius that is slightly too small or a shape that is slightly misplaced: those
tunnels are absent from our carving altogether, and the question is why we do not start or do not walk them.

The density side-by-side says the same thing from the other end. `DensityDump` in the jar harness prints the game's
own `final_density` at any list of positions, and at those 520 the game's field is positive and within a hair of
ours. The game does not carve them because its field says open; its field says rock, exactly as ours does, and the
carver is what removes the block afterwards.

What the field says at those positions: with `DS_DENSITY_FILE` the density is printed at a list of positions, and
every one of the 520 has ours positive but tiny - 0.0004 to 0.134, median 0.118 - while positions both sides agree
are open sit at or below -0.0017. So the field is right about which side of zero the world is on except in a narrow
band above zero, and a whole cavern's worth of blocks sits in that band because the field is flat there: a small
spatial difference in the noise is a large difference in density. A uniform threshold shift is ruled out: of the
3201 positions in the same box with density between 0 and 0.2, only 511 are blocks we get wrong, so the game is not
simply carving at 0.13 instead of 0. The next question is where a difference of about a tenth in density comes from.

What 26.4.1 does, read from the jar rather than assumed: the whole density graph is evaluated in **f32**. A noise
leaf's sampler is `NoiseFunction$Sampler.sampleValue(context, x, y, z)` returning a float, computed as
`noise.get(x * xzScale, y * yScale, z * xzScale)` on integer block coordinates with no offset, and every operator's
sampler returns a float into a `DensityBuffer` holding a `float[]`. The grid is a `DensityVolume` built per chunk as
size 16 x height x 16 from the chunk's minimum block coordinates and the settings' minimum y, which is the same
corner alignment ours uses. Ours evaluates in f64, so the arithmetic is not the game's even where the shape is; that
alone cannot explain a tenth of a density, but it is a real difference and worth closing for speed as much as for
parity.

The carver side is still worth having ruled out, because it was the standing suspect. `create_tunnel` was read
against the jar instruction by instruction and matches on every line - the size `1.5 + sin(step*PI/maxSteps) *
thickness`, the walk, the momentum decay before the wobble draws, the six draws in the game's order, the fork, the
per-step `nextInt(4) == 0` skip that advances without carving, `canReach` returning out of the whole walk, and the
radii `size*horizontal` across and `size*yScale*vertical` down, where the third radius sample defaults to a constant
1.0 both in our parser and in the jar's codec. `can_reach` and `carve_ellipsoid`'s clipping (including the
asymmetric low-side minus one and the loop that stops one above the bottom) match as well.

Over nine chunks the ten largest difference pairs are dominated by dripstone, about 1793 blocks in both directions - 594, 273 and 233 where we write dripstone the game does not, and 491 and 202 where the game has it and we do not. That is the accepted biome gap above, not the dripstone code.

## Open

1. The biome gap above, accepted for now: 17 cells in chunk (0,0), 159 of 1728 across the nine, cause unknown, effect measured.
2. The 511 missing cave blocks a chunk: noise-cave volume our density function does not carve, one 462-block cavern plus two pockets, nothing to do with the carvers.
3. The 126 blocks of aquifer water a chunk, and the geode feature we do not place.
4. Mineshafts and trial chambers are structures we do not generate at all; they are not terrain errors.
5. The two iron rows that move the wrong way under the game's biomes: a note, not work yet.
