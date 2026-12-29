# Vanilla 26.4.1 chunk fixtures

Real chunks written by the official server, used to test the codec and to anchor the differential
harness to data our own code did not produce.

## How they were made

```sh
# a fresh server, fixed seed, small view distance, then stop it
mkdir run && cd run
echo "eula=true" > eula.txt
printf 'level-seed=deepslate-trace-1\nlevel-type=minecraft:normal\nview-distance=4\nsimulation-distance=4\n' \
  > server.properties
{ sleep 100; echo stop; } | java -Xmx700M -jar server-26.4.1.jar nogui

# extract the first four chunks of one region into this directory
ds-trace extract run/world/dimensions/minecraft/overworld/region/r.0.0.mca . 4
```

`observations.tsv` is the same data in the harness's `path = value` form, so a future comparison against
our own server starts from a file rather than from a description.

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
