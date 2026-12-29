# Vanilla 26.4.1 fixtures

The game's own output, used to test the codec and to anchor the differential harness to data our own code
did not produce.

## What is committed here, and what is not

Committed: files this project wrote. `observations.tsv` is our own measurements of the chunks, `worldgen-
summary.txt` and `density-function-schema.txt` are our own summaries of the worldgen data (ids, counts,
node types and their keys, no values, no game file).

Not committed, because it is the game's output rather than ours: `registries.json`, `packets.json`,
`blocks.json`, `blocks-index.json` and `chunk_*.nbt.gz`. Git ignores them, and `scripts/fetch-vanilla-
fixtures.sh` generates them from an official server jar you supply. The tests that need them are marked
ignored, and the test guard reports how many ran and how many were gated rather than letting a quiet skip
look like a pass.

## How to generate them

```sh
# the data generator's reports: a data dump, no server run, no EULA involved
MC_SERVER_JAR=/path/to/server-26.4.1.jar bash scripts/fetch-vanilla-fixtures.sh --reports

# real chunks: this starts the server, so it needs the EULA accepted. The script will not accept it for you;
# pass --accept-eula only if you accept Mojang's EULA for this version.
MC_SERVER_JAR=/path/to/server-26.4.1.jar bash scripts/fetch-vanilla-fixtures.sh --world --accept-eula
```

The world stage runs a fresh server with a fixed seed for about a minute, then copies the first four chunks
of one region into this directory with `cargo run -p ds-trace --example extract-fixtures`. The chunk bytes
are the server's own, re-compressed with gzip for size only.

## The data reports

- `registries.json`: every registry the game has, with each entry's protocol id, straight from the data
  generator (`--reports`). 96 registries, 1311 blocks, 1686 items, 2049 sound events.
- `packets.json`: the packet id table for every connection state and both directions.
- `blocks-index.json`: a compact derivative of `blocks.json`, which is 7.8 MB and too large to commit.
  It keeps, for each block, how many states it has and the names of its properties, plus the totals:
  1311 blocks, 37,840 states. It is rebuilt by a short Python snippet over `reports/blocks.json` that
  keeps `len(states)` and `sorted(properties.keys())` per block.

The code that reads them is `crates/ds-vanilla`, and its tests are what keep the tracker's counts
honest: they assert the ten registry counts the tracker quotes, that protocol ids are dense from zero in
every registry, that the block state counts add up, and that no connection state reuses a packet id.

## What is in here

- `chunk_0000.nbt.gz` .. `chunk_0003.nbt.gz`: chunk NBT as the server stored it, recompressed with gzip
  for size only. The bytes inside are untouched.
- `observations.tsv`: data version, chunk coordinates, section count, section heights, biome palette
  sizes and block-state presence, one line per fact.

Data version is 5141 (Minecraft 26.4.1). A different game version means new fixtures and a new
directory; never overwrite these, because a fixture that changes underneath a test proves nothing.

## The worldgen summary

`worldgen-summary.txt` is the shape of the terrain specification: noise definition ids with their starting
octave and octave count, the number of density function files, and for each noise settings file the router's
output count, the resolved graph's node count, its depth, the noise definitions it uses and the functions it
reaches. It holds no amplitude constants, because those are the game's data rather than a fact about its
structure; the numbers stay in the pack.

It is produced from the same jar, with the data generator's data pack output rather than its reports:

```sh
# once, from the server jar's directory
java -cp "libraries/*:versions/<version>/server-<version>.jar" net.minecraft.data.Main \
    --server --output out-pack
cargo run -q -p ds-worldgen-vanilla --example summarise -- \
    out-pack/data/minecraft/worldgen > fixtures/vanilla-26.4.1/worldgen-summary.txt
```

The generator writes 8 771 files for 26.4.1. Only the summary is committed, and it is compared by eye and by
the loader's tests rather than asserted line for line, because a new game version is expected to change it.
