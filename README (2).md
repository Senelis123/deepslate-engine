# Deepslate-engine

[![CI](https://github.com/Senelis123/deepslate-engine/actions/workflows/ci.yml/badge.svg)](https://github.com/Senelis123/deepslate-engine/actions/workflows/ci.yml)

A Minecraft Java Edition server engine written from scratch in Rust. There is no server yet: what exists is the
foundation - the codecs, the world model, the noise, the terrain and feature stages - and a harness that measures
that foundation against worlds the official 26.4.1 server generated itself.

On the sample where that comparison is valid - nine chunks whose whole three-by-three neighbourhood is in the
answer key - the terrain agrees with the game's own world on 99.39% of blocks and 98.91% of the surface band, the
block class on 99.87%, with the carver's mask and the ore stage exact. `FEATURES.md` carries every number with the
work each one is still missing, and the measurements that lost.

## Goal

Vanilla behaviour, and then faster than every other server implementation: Calcite, PumpkinMC, SteelMC and
anything written in Blood. Not "faster in one benchmark", but faster on the four numbers this project is
measured on: wall time, CPU seconds, peak memory, and tick time under load, with parity as the
precondition rather than the afterthought.

## Documents

- `PLAN.md` - the numbered feature plan, phases 0 to 12, each with an exit criterion, plus the
  compatibility requirements (Bedrock, Education, proxies, Bukkit bridge, 1.8 PvP, old client versions).
- `TRACKER.md` and `tracker.json` - 3,776 entries: every block, item, entity type and other gameplay
  registry from the vanilla 26.4.1 data generator, all 94 commands, 58 hand-written mechanics and 89
  project features, with the evidence rule that decides when an entry is done.
- `COMPATIBILITY.md` - the support matrix: one row per capability we claim, with status and the evidence
  that backs it, and an explicit reason on every row we mark as not possible.
- `COMPETITORS.md` - what Calcite, SteelMC, PumpkinMC and the Blood-based Coagulate each offer today, what
  we have to beat in each case, and the protocol that makes a comparison honest.
- `ARCHITECTURE.md` - the design: crate graph, region ownership and the tick phases, memory layout, world
  generation, lighting, the network model, the three plugin ABIs, storage, failure handling, and the
  measurement rules every performance claim has to satisfy.

## Code in the tree

Phase 0 is the instruments, before any gameplay. What exists now is a Rust workspace whose crates are the
foundation every later phase builds on:

| crate | what it is |
|---|---|
| `ds-json` | a strict JSON parser for the game's own data files: worldgen settings, density functions, noise definitions |
| `ds-nbt` | the NBT codec: the binary tag format used for chunk data, `level.dat` and network payloads |
| `ds-proto` | protocol primitives: varints, length-prefixed strings, packed positions, packet framing |
| `ds-core` | the fixed-timestep tick clock with dropped-tick accounting, region addressing, tick-time percentiles |
| `ds-harness` | the differential harness: compares two servers' observations and applies `known-differences.json` |
| `ds-trace` | reads vanilla worlds: Anvil region files, chunk NBT, and the fixtures the tests compare against |
| `ds-chunk` | decodes a vanilla chunk into sections of block states, judged by the chunk's own heightmap |
| `ds-parity` | compares two chunks block by block, and decodes a whole region to measure what reading vanilla costs |
| `ds-world` | region-owned world state and the parallel tick prototype, with the determinism test that proves it |
| `ds-noise` | octave-stacked Perlin noise with a seeded lattice, and the measured cost of sampling it |
| `ds-worldgen` | world generation as pure stages with declared neighbourhoods, plus the parallel generation measurement |
| `ds-worldgen-vanilla` | the vanilla terrain specification, read from the game's own worldgen data |
| `ds-light` | sky and block light with incremental relighting, tested against a full recompute |
| `ds-vanilla` | the game's own data reports: registries, block states and packet ids, with the counts checked in CI |
| `ds-bench` | micro benchmarks that write a machine-readable `bench.json` |
| `ds-tag` | the game's tags: named sets of blocks or items, with tags that name other tags resolved to a closure |
| `ds-block` | the block state registry - 1311 blocks, 37,840 states, one dense id space - and the block tags |
| `ds-item` | items, stacks, inventories and the crafting recipes, from the game's own reports and data pack |

```sh
cargo test --workspace          # the test suite
bash scripts/check-tests.sh     # the same suite, plus the guard that fails when a filter matches nothing
cargo run --release -p ds-bench # the benchmark report
```

`fixtures/vanilla-26.4.1/` holds chunks written by the official 26.4.1 server, with a recipe for
reproducing them. The codec tests run against that data, so they start from files our own code did not
produce.

`scripts/check-tests.sh` is the important one. It lists the tests in every crate, runs the suite, and fails
when a crate lists none or when fewer tests ran than exist, because a build that is green after skipping
everything is worse than a build that is red.

## Language

Rust. Blood is pre-alpha with no compatibility promise and experimental Windows support; Calx is
nightly-only and its author is the author of Calcite, so its gaps would be fixed on their schedule rather
than ours. Rust gives us the same LLVM back end, mature tooling, and the option of SIMD or hand-written
assembly in the few places a profiler says it matters.

## What we support, and what we cannot

Java and Bedrock clients in one server, Education Edition as an extension of Bedrock, Velocity and
BungeeCord forwarding, vanilla data packs, a PumpkinMC plugin-ABI host, our own plugin and mod API, a
partial Paper/Bukkit bridge through an embedded JVM, an anti-xray switch, a 1.8-style PvP mode, and older
client versions through a protocol translation layer.

Fabric, Forge, Quilt and NeoForge mods cannot be loaded into this process, because they are JVM bytecode
mods that patch Minecraft's Java classes and a Rust server has no such classes. They are pursued as hosting
instead: run the real modded server in a JVM sidecar and bridge it, the same way the Paper bridge works.
That is a research path with a verdict to come (PLAN 10.10), not a promise.

Client versions: 1.7 through the latest, April Fools versions best effort, with a version-support policy
in the README so "supported" always means a tested version pair.

Non-goals: no own programming language, no whole-server assembly rewrite, no web panel and no automatic
world backups. Both of the last two are deliberate scope choices; the metrics endpoint and the save
command leave room for them outside the engine.

## What comes first

Phase 0: the differential harness against the vanilla jar, and the benchmark harness. Every later claim,
parity or speed, is only as good as those two instruments. A suite that reports success after skipping
every test is worse than no suite, so the harness comes before the features it is meant to prove.
