# The aquifer, and what it takes to generate a chunk

The density functions now match the game's own registry, every one of them, so the terrain's shape is the
game's shape. What is missing before a chunk can be generated and diffed block for block is the three stages
that run on top of that shape: the aquifer, which decides what fills the space the density leaves empty; the
surface rule, which decides which block each solid position becomes; and the carvers, which remove blocks the
density made solid.

This file records what is known about the first of them, so the work is a matter of writing it down rather than
of finding it out again. Everything here was established by reading the game's own classes and by measuring
against a generated world; none of it is copied code.

## What the measurement says

Classifying every block of a generated chunk as solid, fluid or air, and comparing with the simplest possible
aquifer (solid where the density is positive, water below sea level where it is not, air above it), gives on a
pair of ocean-and-land chunks:

| class | agreement |
| --- | --- |
| solid | 99.78% |
| fluid | 92.29% |
| air | 98.80% |

The fluid gap is the aquifer. The air and solid gaps are the carvers. So the aquifer is worth about eight
points of a chunk's fluid blocks and nothing at all in the air above sea level, which is why it comes before
the carvers in value only where caves meet water.

## The shape of it

The aquifer is not a density function. It is a grid of cells, each holding a fluid level and a fluid type,
placed at random from the world seed, and a block takes the fluid of the cells near it, weighted by a pressure
that falls off with distance. The details that matter:

- Cells sit on a grid 16 blocks apart horizontally and 12 vertically. A position looks at the eight cells
  around it and keeps the four nearest.
- Each cell's fluid is drawn from a random source forked from the world seed under the name `minecraft:aquifer`.
- A cell's fluid level comes from the surface: the preliminary surface level at the cell's column, adjusted,
  then moved by a noise-driven offset. Cells also have a type: lava deep down, water above it.
- Two cells that are nearly the same distance away and hold the same fluid collapse into one answer; that is
  the case that decides whether a cave is flooded or dry, and it is the one that has to be right.
- Above a certain height the aquifer stops sampling and answers with the global fluid, which is water up to sea
  level and air above it.

The constants, read from the game rather than guessed: grid 16 x 12 x 16, four nearest cells, a similarity
threshold of -0.76 for the "these are the same" case, a surface adjustment of +8 blocks, and a sampling cutoff
above which nothing is computed. The surface level is sampled on a four-block grid and cached per column.

## How to verify it

The same way everything else here was verified: against the game. A small oracle can build the game's own
aquifer for a seed and ask it what it puts at a position, given a density, and our implementation can be asked
the same question. That comparison is worth more than any amount of reading, because the aquifer's behaviour
is a product of several constants that all look plausible when they are wrong.

The end state to aim for is a chunk generated block for block and diffed against the game's own, which is the
only claim worth making about world generation parity.

## Order of work

1. The global fluid picker and the fluid status type, with tests. Small, and everything else uses it.
2. The surface level sampling and its cache.
3. The cell grid, the four nearest cells, and the pressure weighting.
4. The surface rule, which needs the biome source for its biome conditions and is therefore the largest of the
   three.
5. The carvers.

Steps one to three are what the fluid measurement is missing. Steps four and five are what the solid and air
measurements are missing.

## Measured, 2026-12-30

`cargo run --release -p ds-worldgen-vanilla --example aquifer-parity -- <pack> <region> 430752881 <chunks>`
walks a generated chunk and asks our aquifer the game's own question at every block, and
`--example aquifer-dump` prints what our cells decide at a list of positions so that those can be compared with
the game's own `computeFluid` at the same coordinates.

Both comparisons are now exact. Four land chunks over two regions of the parity world (`r.-1.-1.mca` and
`r.-1.0.mca`, two each) match the game on **every block**: 58 627 of 58 627 solid, 6 975 of 6 975 fluid,
131 006 of 131 006 air in the first pair, and 7 105 of 7 105 fluid and 131 584 of 131 584 air in the second.
Where our density agrees there is no rock, our fluid-or-air decision agrees on all 138 689 and 138 689 blocks.

Across twelve chunks - four each in `r.-1.-1.mca`, `r.-1.0.mca` and `r.0.0.mca` - the blocks where our density
agrees there is no rock number 832 648, and our aquifer matches the game's decision on every one of them.

The whole-chunk numbers are what the rest of generation does and this engine does not:

| region    | chunks | solid    | fluid   | air     |
|-----------|--------|----------|---------|---------|
| `r.-1.-1` | 4      | 100.00%  | 100.00% | 100.00% |
| `r.-1.0`  | 4      | 99.96%   | 98.47%  | 99.88%  |
| `r.0.0`   | 4      | 99.65%   | 92.10%  | 98.87%  |

Every difference in the bottom two rows is a block the game has as air or water and we have as rock: a carved
cave. Carvers are the one stage of generation standing between this engine and a block-for-block match on those
chunks, and they are the next piece of work.

### What the comparison found, which reading the code did not

Three mistakes, all of them invisible in a code review and all of them found within an hour of measuring:

1. **The spread noise was sampled per block, not on its own grid.** The game samples
   `fluidLevelSpreadNoise` at `(x/16, y/40, z/16)`, the same coarse grid the level it moves sits on. Sampling it
   at the block put every randomised level within a few blocks of the wrong place.
2. **The cell centres were keyed on the wrong thing.** A cell's centre is drawn from a stream keyed on the cell's
   *index* (`at(cellX, cellY, cellZ)`), not on its corner block coordinate. Keying it on the corner block gave
   every cell the wrong centre, which moved every distance the pressure rule weighs. This one alone turned
   99.38% into 100.00% on the land chunks.
3. **The "no fluid" sentinel is -32 512.** Not a value far below the world: the game's own
   `DimensionType.WAY_BELOW_MIN_Y`, and it is compared by equality in the lava rule.

The earlier reading of the land-chunk differences, that they were the carvers, was wrong: not one of the 696
blocks the game flooded and we called rock had an air neighbour in the game's own chunk. They were enclosed water
pockets, which is what an aquifer cell makes, and they were our bug.
