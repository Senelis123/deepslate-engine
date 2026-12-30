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
