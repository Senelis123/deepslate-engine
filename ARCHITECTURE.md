# Architecture

This document is the load-bearing design: the choices that decide whether this engine can be
faster than Calcite, PumpkinMC, SteelMC and Paper without being wrong about the game. It is
written before the code so that the code has something to be held to, and it will be revised with
a dated note whenever a measurement contradicts it. An architecture claim without a measurement is
a guess, and guesses are labelled as such here.

## 1. The constraint that shapes everything

A Minecraft server is a real-time simulation with a hard deadline: 50 ms per tick, 20 times a
second, forever. Every architectural decision below follows from four facts about that deadline:

1. **Work per tick is unbounded but the deadline is not.** Chunk generation, lighting, entity AI
   and player packet encoding all compete for the same 50 ms. A design that is fast on average but
   has a 200 ms tail is worse than one that is slower on average and never misses.
2. **The world is not embarrassingly parallel.** Two players in the same chunk, a piston pushing
   blocks across a chunk border, an entity walking from one region to another: the interesting
   cases are exactly the ones that share state.
3. **Players notice latency before they notice throughput.** Time from a block break to the block
   disappearing is what a player judges, and it is dominated by queueing, not by simulation cost.
4. **Compatibility is a feature, not a constraint to be negotiated later.** Vanilla parity, plugin
   ecosystems and old client versions each add work to the tick; the architecture has to have a
   place to put that work that is not "on the tick thread".

The engine is therefore built around three separations: **simulation state is owned, not shared**;
**the tick has phases with explicit barriers**; and **everything that can leave the tick thread
does**, with a measured budget for what remains.

## 2. What has to be true at the end

Three claims, each with the instrument that decides it. No claim is made in a release note unless
its instrument backs it.

| claim | decided by | where it lives |
|---|---|---|
| Vanilla behaviour | differential run against the official server jar for the exact version, every difference either absent or listed in `known-differences.json` | `ds-harness` |
| Speed | A/B runs of the same world and scenario, medians and spread of wall time, CPU seconds, peak RSS and the MSPT distribution | `ds-bench`, CI artifact |
| Compatibility | one test per capability in `COMPATIBILITY.md`; a row moves to "supported" only when its test fails on a deliberately broken build | `COMPATIBILITY.md` |

The numbers underneath those claims are machine-checked too. `ds-vanilla` loads the game's own reports -
registries, block states, packet ids - from fixtures generated from the game's own jar, and its tests assert the counts the
tracker quotes, that protocol ids are dense from zero in all 96 registries, that the 1311 blocks account
for exactly 37,840 states, and that no connection state reuses a packet id. A version bump means new
fixtures and a set of counts that either match or fail; nothing about "we support version X" rests on
someone remembering a number.

## 3. Crate graph

Crates depend downward only. Nothing below the server crate knows that a server exists.

```
                 ds-server        (phases, wiring, lifecycle)
                /    |     \
        ds-world  ds-net  ds-plugins
           |        |       |
        ds-worldgen |    ds-proto
           \       |      /
            ds-core (clock, regions, stats)
              |
        ds-nbt   ds-proto   (leaf codecs, no dependencies of their own)
```

Rules that keep the graph honest:

- **Leaf codecs have no dependencies.** `ds-nbt` and `ds-proto` depend on nothing but the standard
  library (plus `serde_json` in the harness). A codec that needs the world cannot be tested against
  a byte vector, and byte vectors are how formats stay correct.
- **No crate may depend on `ds-server`.** If something in `ds-world` needs to know about a
  connection, the abstraction is in the wrong place.
- **Unsafe is denied at the workspace level** (`unsafe_code = "deny"`). If a hot loop needs it, it
  is isolated in one crate with a safety comment and a test that exercises the boundary, and the
  decision is recorded here.
- **Errors are typed per crate**, never `anyhow` in a library. The server crate is the only place
  allowed to flatten errors into a log line.

## 4. World state: ownership, layout, memory

### 4.1 Chunks are owned by regions, and regions are the unit of parallelism

A region is 32x32 chunks. It is the unit of the tick's parallel work, the unit of IO and the unit
of locking (which is to say: there is no lock, because only one thread owns a region at a time).
The mapping is exact for negative coordinates — `chunk -1` belongs to `region -1`, not `region 0` —
because off-by-one at the origin is the classic source of "works in spawn, corrupts at the border".

During a tick a region is exclusively owned by exactly one worker. Anything that has to cross a
region boundary — an entity walking out, a piston pushing into the next chunk, an explosion — is
recorded in a **deferred transfer queue** and applied at the phase barrier, in a deterministic
order. This is the central bet of the design, and it has a testable consequence: a run with N
threads must produce byte-identical output to a run with one thread. That is a CI case, not a hope.

### 4.2 Block storage

- Sections of 16x16x16, paletted: a `u16` id array for small palettes, a bit-packed array for large
  ones, and a **uniform section** fast path where the whole section is one id and stores no array
  at all. Generated worlds are mostly air and stone; the fast path is worth more than any
  micro-optimisation in the tick loop.
- Per-section bitset of non-air blocks, so "is this section empty" is one `u64` test rather than a
  scan. Entity collision, lighting and packet encoding all ask that question constantly.
- Block entities live in a side table keyed by local position, not in the block array. A chest is
  not a block id with a pointer; it is an entry in a small map that the section owns.
- Block state ids are the engine's own dense ids, with a compiled mapping to and from the vanilla
  state list for the target version. Compiling the mapping once at startup is what makes
  "1.7 through latest" possible without a per-version code path in the hot loop.

### 4.3 Entities

Entities are not an ECS. They are a **generational arena** (index plus generation, so a stale
handle is an error rather than a use-after-free) with component storage split by how it is read:

- position, velocity and bounding box in a struct-of-arrays hot block, because the collision and
  tracking passes read only those, for every entity, every tick;
- AI, inventory and metadata in per-entity boxes, because they are read for a few entities at a
  time and benefit from being together;
- a per-section spatial index for tracking queries, rebuilt incrementally, because "who can see
  this entity" is a spatial question and answering it by scanning is what makes servers slow with
  200 players.

An archetype ECS was considered and rejected: our query patterns are known at compile time and are
mostly "all entities in a section, position only", which SoA already answers perfectly, while an
ECS adds indirection to every access and makes the tick order less obvious. If a future feature
needs dynamic composition, the arena can host an ECS alongside it.

### 4.4 Memory budget as a test

Every structure above has a **measured bytes-per-unit** target: per chunk section, per entity, per
player. CI tracks those numbers and fails when a change grows them past a budget without an
explicit update. Memory is one of the four numbers this project is judged on, so it gets a gate
rather than a graph nobody reads.

## 5. The tick: phases, barriers, determinism

One tick runs in ordered phases. A phase may be parallel inside itself; the barrier between phases
is where cross-region effects are applied.

1. **Input**: drain the inbound packet queues into per-region command lists. Nothing is simulated
   here, so this is trivially parallel and never blocks on the world.
2. **World tick**: block ticks, fluid flow, redstone, random ticks, scheduled updates — per region,
   in parallel.
3. **Entity tick**: movement, collision, AI, damage. Regions in parallel, with entities that cross
   a border handed off at the barrier.
4. **Player tick**: interaction, inventory, container transactions.
5. **Flush**: build and send packets. Encoding is parallel per player; the socket writes are on the
   network threads.
6. **IO**: chunk saves and loads are submitted to the IO threads; the tick never waits for a disk.

Determinism rule: every parallel phase consumes a **fixed, sorted work order** derived from region
keys, and every random decision comes from a per-region, per-tick seeded stream derived from the
world seed, the region key and the tick number. There is no shared RNG anywhere. Two runs with the
same seed and the same inputs must produce the same result at any thread count, and the CI case
that proves it compares a 1-thread run with an N-thread run over a scripted scenario.

The model is not only on paper: `ds-world` is a working prototype of exactly this - region-owned state,
a read-only snapshot per phase, transfers applied at the barrier in a total order derived from the data,
and a worker pool that hands out regions from an atomic counter. Its tests run the same world at 1, 2, 3,
4, 8 and 16 workers and compare a hash of the entire state, so any leak of thread timing into the world
fails CI. The prototype also counts entities that walk off the mapped area instead of dropping them
silently, because a silent loss is indistinguishable from a bug.

The prototype's measurements are the most useful thing it has produced, because the first two were
wrong in instructive ways.

- **A scope spawned per tick** (threads created and joined every tick, the whole cell state cloned, a
  fresh vector per region): 136 us on one worker and 118 us on two for a 4x4 region world, 1.16x.
  Thread creation and the clone cost more than the work.
- **A persistent pool, one job per region**: 224 us on two workers, worse than a single thread. Sixteen
  channel round trips and sixteen wakeups per tick cost more than sixteen tiny jobs save.
- **A persistent pool, one job per worker, batched regions, in-place writes into reused buffers**:
  131 us on one worker against 110 us on two for 4x4 (1.19x), and **20.1 ms against 11.2 ms for 32x32
  regions, 1.80-1.82x across runs on two cores - about 91% parallel efficiency.**

The lesson is the one this document keeps repeating: the measurement decides. At 4x4 the work is about
four microseconds of arithmetic buried in a hundred microseconds of machinery, so the ratio there
measures the machinery, not the design. At 1024 regions the same code reaches 91% efficiency, which is
the regime a real server runs in. The consequences for the real scheduler are concrete: batch work per
worker rather than per unit, reuse buffers instead of allocating per tick, keep the pool alive across
ticks, and never parallelise a phase whose work is smaller than the cost of handing it out.

Catch-up rule: after a stall the server runs at most a small bounded number of ticks and **reports
the ticks it dropped** rather than replaying them. Replaying a backlog makes a stall worse: the
world has to catch up on work that is already late. `ds-core::TickClock` implements this and its
tests pin the behaviour, including "100 ticks of wall time produce 5 ticks and 95 skipped".

## 6. World generation

A first prototype of this section exists in `ds-worldgen`: pure stages over a hashed integer lattice
(no floating point, so a chunk is bit-identical on every machine), a declared neighbourhood of radius 0
for every stage, and tests that the terrain still meets across a chunk seam and that a chunk generated
alone equals the same chunk generated inside a batch at any worker count.

**This terrain is a stand-in, not vanilla terrain.** It exists to measure the pipeline - stage purity,
neighbourhood declarations, parallel throughput - and says nothing about parity. The real Phase 2 work is
the vanilla generator: density functions, surface rules, carvers, feature placement and the biome source,
each against the differential harness. Confusing the stand-in with parity would be exactly the mistake
this project is built to avoid, so the tracker keeps them as separate entries.

**Where the vanilla generator actually stands (31 Dec).** `ds_worldgen_vanilla::generate::VanillaStages` is
the assembly: it compiles the density function and the six aquifer nodes once from a pack and a seed, builds a
chunk's carving mask, and returns what fills every block of a chunk in the game's order. The comparison example
now measures that module rather than its own copy of the same code, and the numbers did not move when it did,
which is what makes them numbers about the engine.

- Density, aquifer and carving agree with the game block for block on the fixture chunks. One source chunk's carve
  matches in all six chunks it reaches (`1440`, `509`, `552`, `589`, `691`, `743` on both sides), and a whole
  chunk's mask equals the game's own neighbourhood carve exactly - `493` blocks from three sources for chunk
  `(0, 0)`, `515` from two for `(1, 0)`, identical block for block, not just equal in count.
- Class parity over four fixture chunks is 99.42% (390,934 of 393,216 blocks).
- The rest of that percentage is not a defect in these stages: every block the game leaves open and this engine
  calls rock sits in a mineshaft - planks and rails around `cave_air` - and structures and features are a stage
  this engine does not have yet.

What is still missing before a server can serve a chunk: the surface rule (parsed and tested in
`ds_worldgen_vanilla::surface`, not yet wired into the generator), features and structures, and a writer that
turns per-block substances into a `Chunk` with block states, biomes and heightmaps.

**What the vanilla generator costs (31 Dec).** The assembled generator's per-block pass, on one core, on the
fixture pack:

| change | ms a chunk |
|---|---|
| first assembly: density and aquifer evaluated at every block | 16,643 |
| each noise sampled on the game's 4x8x4 cell grid and interpolated | 6,156 |
| upscale nodes on the same grid cache (they nest, and each re-walked its subtree per block) | 79 |
| grids looked up in a vector instead of a map keyed by a five-part hash | 58 |

Every step was gated on the blocks not moving: the class parity and the carve counts are identical before and
after each of them. The lesson is the one this project keeps relearning - the expensive thing was not the
arithmetic but the same work being done thirty-two times over, and it only became visible after the correctness
work made the output trustworthy enough to compare.

What is left in the 58 ms is the per-block tree walk (the aquifer is about 9 ms of it). Parallel scaling could
not be measured here: the sandbox reports two logical CPUs but shows no gain at two workers, so that number has
to come from real hardware.

Its measurements, in the order they happened:Its measurements, in the order they happened:

- first version, block-major storage and a branch per block: 36 us a chunk serial, 24 us on two cores;
- column-major storage with bulk fills per column run (bedrock, stone, filler, water, air, then the
  skylight fill): **22 us a chunk serial, a 39% cut, 17 us on two cores**;
- the same benchmark at 1024 chunks: **114 us a chunk serial, 72 us on two, 1.57x**. The per-chunk cost
  rises with the count because a run of 1024 chunks allocates about 100 MB of fresh buffers, so the
  allocator and page faults, not the arithmetic, set the pace.

The conclusion was specific rather than "more threads": chunk storage needed an arena, because at 100 MB
a run the allocator was the bottleneck. `ChunkStore` is that arena - every chunk's blocks, light,
heightmap and biomes in four large contiguous allocations instead of four per chunk - and the result is
the largest single win measured so far:

- 1024 chunks, per-chunk allocation: **120 us a chunk**;
- 1024 chunks, into a store: **10.8 us a chunk** - 11x faster, and 5.8x faster than the parallel path
  that still allocated;
- the store's output is identical to the per-chunk generator's, cell for cell, and a test says so.

The lesson generalises and is worth carrying into the rest of the engine: when a phase looks
parallelism-bound, check whether it is allocation-bound first, because the cheap fix may be to stop
allocating rather than to add threads. A server keeps its chunks, so the arena's memory is the world
rather than overhead; what it buys is one reservation instead of thousands, contiguous storage for the
light and tick passes, and exact accounting (`bytes()` is the world's storage, not an estimate).

Generating in parallel *into* an arena was the next step, and it needed a store that splits into pieces a
worker can own. `ChunkStore` is now a grid of `RegionStore`s, each owning its own four buffers, and a
parallel fill moves each region into a job and back - ownership as the concurrency control, the same
pattern as the tick prototype, no lock and no unsafe code. The full ladder, 1024 chunks, two cores:

| path | us a chunk |
|---|---|
| per-chunk allocation, one thread | 116.9 |
| per-chunk allocation, all workers | 66.2 |
| arena, one thread | 10.8 |
| arena, all workers | **5.8** |

Twenty times faster than the starting point, and the last step is 1.86x on two cores - close to the 2x the
hardware allows, which is what a parallel path should look like once the allocator stops being the
bottleneck. The ordering matters more than the numbers: measuring first said "allocation, not threads",
and doing that first is what made the parallel step worth taking.

Generation is a DAG of pure stages over a chunk with a declared input radius:

```
biome -> noise/density -> surface rules -> carvers -> features -> structure starts -> light
```

### 6.1 Where the vanilla generator actually stands

Two of those stages are now the game's own, verified against the game rather than argued about.

**Density.** All 55 named density functions match the game's registry at four fixed points on two world
seeds. On a generated world, walking `final_density` down a column puts the terrain surface at the same
block as the game on 256 of 256 columns in three land regions and 405 of 512 in an ocean region, where the
residue is carvers and the aquifer.

**Aquifer.** On twelve chunks across three regions of the parity world (seed 430752881), every block where
our density agrees there is no rock - 832 648 of them - takes the same fluid, or none, as the game: 100.00%.
Where a chunk has no carved caves, all three classes are exact, block for block. Where it has caves, the
whole-chunk numbers fall to 99.65% solid and 92.10% fluid, and every difference is a block the game carved
to air and we leave solid.

**Biome source.** The multi-noise source is now the game's too: its parameter list is dumped from the server
jar, its fitness is the game's own arithmetic, and its six climate axes are the router's functions sampled by
this engine. It picks the same biome as the game on 4 176 comparisons: 1 280 positions spread over a
two-thousand-block square at five heights on each of two world seeds, the full 1 536-cell quart grid of a chunk,
and eighty random climate targets. The second seed's mix is not a corner of the space either - 255 plains, 241
ocean, 134 forest, 77 deep dark and the rest.

That leaves carvers and the surface rule, and both of them read the biome source, which is why it came first.
Carvers are next, then the surface rule, then feature placement.

What this section's numbers are not: they are one seed, twelve chunks, and a comparison of block classes
(rock, fluid, air) rather than block identity. Grass against dirt, or stone against deepslate, is the
surface rule and is not measured yet.

Each stage declares how many chunks of neighbourhood it reads. That declaration is the proof of
parallelism: two chunks can generate concurrently exactly when their declared neighbourhoods do not
overlap, and the scheduler uses the declaration rather than a guess. Stages are pure functions of
(seed, position, inputs), so a chunk generated in isolation is identical to one generated inside a
crowd — which is what makes chunk generation testable at all.

Performance notes that are decisions, not aspirations:

- Noise and density evaluation dominate generation cost, and they are data-parallel over a large
  array, which makes them the only realistic GPU candidates. The rule for GPU stays: opt-in, a
  measured wall-clock win, automatic CPU fallback, and a bit-exactness test against the CPU path.
  Double-precision noise on consumer GPUs is slow, so the expectation is that this helps on
  datacentre cards and not on gaming machines — a measurement decides, not a slogan.
- Generation runs on a pool sized independently of the tick pool, with a bounded queue, so a
  player flying into ungenerated terrain cannot starve the tick.
- Pre-generated worlds are the recommended deployment for a busy server, and the engine ships a
  pregen command; the reason is that generation, not simulation, is where the tail latency lives.

## 7. Lighting

Lighting is the classic hidden cost. The design:

- Sky light and block light are separate 4-bit arrays per section.
- Changes enqueue into a per-section light queue; a block change only relights the affected
  neighbourhood, never the chunk.
- A heightmap per column makes sky-light recomputation cheap when a block changes at the surface.
- Initial light for a generated chunk is computed as part of the generation DAG, in the same
  parallel pass, so a freshly loaded chunk is never dark for a tick.

A working prototype of this section exists in `ds-light`: sky and block light as two breadth-first
propagations over one grid, with a removal pass that follows the same path the light arrived by. The
property it is tested for is not "does it look right" but "does an incremental relight equal a full
recompute": 400 random block placements, comparing the whole light state against a from-scratch relight
every forty changes, plus opening and closing a hole in a roof and requiring the world to return to
exactly the light it had before.

Measured on the development machine, one 16x16x64 chunk with a floor and a roof:

- full relight of the chunk: **240 us**;
- one incremental block change, flipping a roof block that opens and closes a shaft of sky light, the
  worst case: **3.5 us**.

That is 68 times cheaper, and it is the number that decides the design: a server relighting the whole
chunk after every block change would spend the whole 50 ms tick on about two hundred changes. Two
mistakes the tests caught while writing it are worth recording, because both are the kind that ship: a
lamp removed while its cell stayed transparent kept its own light forever, because the removal pass only
ran when a block became opaque; and a five-wide roof leaves the cell under its centre at light 12, not
0, because light spills in from the open sides - the second was my expectation being wrong, not the
code, and the test now states the falloff instead of a guess.

## 8. Network

- **One canonical protocol version internally**; translation happens at the edge. A packet is
  decoded from the client's version into the canonical form, simulated once, and encoded per
  recipient's version. This is what makes 1.7-to-latest tractable: N versions need N decoders and
  N encoders, not N² interactions.
- **Interest management**: each player has a tracked set derived from the section spatial index.
  Entity and block updates are filtered per player before encoding, so a player in a quiet corner
  costs almost nothing.
- **Bounded per-player outbound budget**: each tick a player gets a byte and packet budget; when it
  is exceeded, low-priority updates (particles, sounds, distant entity moves) are coalesced or
  dropped, and the player's queue depth is exposed as a metric. A server that lets one player's
  slow connection inflate memory for everyone is a server that dies at 300 players.
- **Compression and encryption off the tick thread.** Compression is per-batch, on the network
  pool, with a level chosen by measured throughput on the actual batch size rather than a constant
  copied from a blog post.
- Framing, varints and packed positions live in `ds-proto` with golden vectors, because a subtle
  framing bug is indistinguishable from a client bug and costs days.

## 9. Plugins: three ecosystems, one host

The requirement is to run Pumpkin plugins, Paper/Bukkit plugins and our own. Three ABIs, one host
interface, so an event is defined once and surfaced three ways.

- **Native Rust plugins**: in-process, capability-scoped handles instead of raw references, no
  `unsafe` at the boundary. A plugin receives a `&mut WorldView` that can only touch what its
  capabilities allow, and cannot hold it across a tick.
- **WebAssembly plugins**: the WIT-described ABI, sandboxed, with fuel metering, a memory cap and a
  host-call budget per tick, signed with Ed25519 (the W3C wasmsign2 scheme) so a bad signature fails the
  load, and unloadable with its memory reclaimed. This is also the compatibility path for Pumpkin's
  plugin ABI. The host interface is generated from the Rust declarations rather than hand-written, which
  is what makes the ten-language parity target (Rust, Java, Kotlin, Python, Go, C#, C, D, Zig,
  TypeScript) a build step instead of ten hand-maintained bindings: a new event is written once and
  appears in every SDK. PumpkinMC proved this works with their API compiler; we adopt the idea, not the
  code.
- **JVM plugins**: hosted, not reimplemented. PatchBukkit is the reference: it is a Pumpkin plugin
  that embeds a JVM, downloads and patches the real Paper jar, and bridges events over protobuf
  FFI. Supporting it means implementing the Pumpkin host ABI well enough that it loads — which
  turns "write a Bukkit implementation" (years) into "host an existing consumer" (bounded). The
  cost is honest: a second server in-process, a world mirror that must stay coherent, and
  per-event serialisation on the tick path.

Event delivery is designed so a plugin cannot corrupt the tick: listeners get a typed event with a
cancel flag and a capability-checked world handle, dispatch order is stable, and a listener that
panics or exceeds its fuel is disabled with a log line rather than taking the server down. Hot
reload is a first-class operation: a plugin's state machine is load → enable → disable → unload,
with rollback when enable fails.

## 10. Storage and IO

- **Anvil is the interchange format**, read and written byte-compatibly, because "open a vanilla
  world, and let vanilla open ours" is a hard requirement and the cheapest possible migration. Byte
  compatibility needs an order-preserving compound: the reference codec sorts keys while vanilla writes
  them in hash order, so a real vanilla chunk decodes, re-encodes to the same length and the same value,
  and still differs in bytes (measured on the generated fixtures). The save path therefore keeps the
  original key order, and the sorted codec remains the reference the fast path is tested against.
- Saves are written on IO threads, with a write-behind queue and a per-region dirty flag. A save
  never blocks a tick.
- Crash safety: an atomic region-file replace (write to a temporary file, fsync, rename) so a power
  cut cannot leave a half-written region.
- Compression: deflate for vanilla compatibility, zstd for our own caches and for the network where
  both ends agree. The choice is per file, recorded in the header, so a world can be converted in
  place without a rewrite.
- Async chunk load with a prefetch hint from player movement direction: the cheapest way to hide
  disk latency is to start the read before the player needs it.

## 11. Failure model

- A panic in a tick phase is caught at the phase boundary, logged with the region and the phase,
  and the tick is aborted; the server keeps running with the previous state rather than unwinding
  through FFI or plugin code.
- A watchdog notices a tick that exceeds a hard threshold, logs the phase it was in and, if
  configured, triggers a save-and-restart rather than hanging.
- A plugin fault (panic, fuel exhaustion, illegal host call) disables that plugin, not the server.
- Every subsystem that can be degraded (particles, statistics, anti-xray, the JVM bridge) has a
  switch that turns it off under load, and turning it off is logged. Silent degradation is how a
  server ends up "slow but nobody knows why".

## 12. Measurement, because this is the whole point

- **MSPT as a distribution**, never a mean: p50, p95, p99 and max per window, plus the count of
  ticks that missed the deadline. A mean hides exactly the ticks players feel.
- **Per-stage timers** behind a compile-time feature, so the production build pays nothing, and a
  stage's cost is attributed to the phase that ran it.
- **A fixed benchmark corpus**: a pre-generated world, a scripted scenario (players walking,
  redstone running, mobs spawning), and a sustained run of at least 10 minutes. Numbers from
  different corpora are not comparable, so the corpus is versioned with the report.
- **A/B protocol**: alternating runs on the same machine, same world, same seed, medians with
  spread, and a change is only called an improvement when the medians separate by more than the
  spread. This rule exists because a single run once "proved" a 30% win that was noise.
- **CI keeps the numbers**: every run produces `bench.json` as an artifact, so a regression is
  visible in history rather than discovered by a player.

## 13. Why this beats each competitor

Each row names the competitor's structural weakness and the architectural choice that answers it.
The claim is only worth anything once the benchmark corpus proves it; the table is the hypothesis
the measurements are designed to test.

| competitor | its structural weakness | our answer |
|---|---|---|
| Paper (JVM) | GC pauses and object-heavy world state put a tail on every tick; plugin API forces the world model into Java objects | owned, arena-allocated state with no GC; the JVM, when present, is a plugin host off the tick path |
| PumpkinMC (Rust) | single-threaded tick; no version matrix; plugin ABI young | region-parallel tick with a determinism proof; canonical protocol plus edge translation; host their ABI so their ecosystem is ours |
| Calcite | multithreaded but JVM-bound, and its parallelism work is bounded by Java's memory model | same idea in a language with real ownership, so region ownership is enforced by the compiler instead of by convention |
| SteelMC | fork of an existing codebase, so it inherits its structure and its ceilings | written for the concurrency model instead of retrofitted onto one |
| Coagulate (Blood) | pre-alpha language, no compatibility promise, small ecosystem | Rust: same LLVM back end, mature tooling, and a language that will still exist in five years |
| Fabric/Forge mods | patch the JVM game classes, which a Rust server does not have | honest non-support plus an own mod API and a porting path, rather than a compatibility layer that would be a lie |

## 14. Non-goals, with reasons

- **No own programming language.** The engine's speed comes from its data layout and its
  concurrency model, not from a bespoke compiler; a language would add a decade of tooling debt.
- **No whole-server assembly rewrite.** Measured hotspots can get hand-written SIMD or assembly
  behind a test; a rewrite of everything is unmeasurable and unmaintainable.
- **No web panel and no automatic backups.** Both are out of scope by design; a metrics endpoint and
  a save command leave room for them outside the engine.
- **No native Fabric/Forge/Quilt/NeoForge loading.** They are JVM bytecode mods patching classes a
  Rust server does not have, and no amount of work in this process changes that. Mods are pursued as
  hosting instead (PLAN 10.10): run the real modded server in a JVM sidecar and bridge it, the same
  mechanism as the Paper host in section 9. Native loading is what is ruled out, not mods.

## 15. Phase 0, and what it has already produced

The exit criterion for phase 0 is that the instruments exist and can fail. What is in the tree now:

- `ds-nbt`: the NBT codec, with golden byte vectors, a determinism test, a depth limit and a
  truncation sweep that tries every prefix of a valid document.
- `ds-proto`: varints, strings, packed positions and framing, with published vectors and a
  byte-at-a-time framing test that proves partial reads are not mis-parsed.
- `ds-core`: the fixed-timestep clock (with dropped-tick accounting), region addressing that is
  correct for negative coordinates, and nearest-rank percentiles.
- `ds-harness`: the differential comparison, including the rule that an undocumented difference
  fails the run and a documented one that stops happening is reported as stale.
- `ds-bench`: micro benchmarks with a median-and-worst report and a machine-readable artifact.
- `scripts/check-tests.sh`: the guard that fails when a crate lists no tests or when fewer tests
  ran than exist. This is the instrument that catches "green because nothing ran".

A first measurement already earned its keep: decoding a 1000-entry NBT compound costs about 17x
the encode (`bench.json`, 121 µs vs 6.9 µs on the development machine), because the decoder builds a
`BTreeMap` and allocates a `String` per key. That is a design input, not a curiosity: the chunk
decoder that matters in production must borrow from the input buffer and keep keys as interned ids.
The current codec stays as the reference implementation that the fast path is tested against.

### 15.1 The chunk decoder, and the three format facts that are not in the spec

`ds-chunk` turns a chunk's NBT into sections of block states: a palette per section, 4096 palette indices
packed into longs, and a heightmap reader that doubles as the decoder's judge. It reads the four
26.4.1 fixtures, which the official server wrote.

Reading real output rather than our own taught three things that a decoder written from memory gets wrong:

- **One palette holds three entry shapes.** 26.4.1 writes a bare string for a block in its default state
  (`"minecraft:stone"`), a compound whose only key is empty for the same thing (`{"": "minecraft:stone"}`),
  and a compound with `id` and `properties` for a block whose state is not the default. Section 9 of
  `chunk_0000` contains all three: a decoder that only accepts the older `Name`/`Properties` pair rejects 21
  of its 29 entries.
- **A packed index array never straddles a long.** Each `i64` holds `64 / bits` entries and the leftover high
  bits are padding. Reading the array as a continuous bit stream shifts every entry after the first long, and
  that is the quiet kind of corruption: the block count stays right and the world is wrong.
- **The heightmap is stored relative to the world floor, not as an absolute y.** The stored value is
  `first_air_y - min_y`, so 160 in a world whose lowest section starts at -64 means the block at y = 96.
  Read as absolute it puts the surface 64 blocks too high, which still looks like a surface.

The third is why the heightmap cross-check exists. For every column of every fixture chunk, the test takes
the heightmap's surface, finds that block in the decoded sections and requires it to be non-air. A packing
mistake or an offset mistake moves the surface, and the test fails on the first column that disagrees. That
is what makes "we can read the world" a measured claim rather than a claim that a file opened.

What it is not: a fast path. The decoder allocates a `String` per palette entry and a `Vec` per section, which
the NBT measurement in section 15 says is the wrong shape for production. It is the reference the borrowing
decoder will be tested against, the way `ds-nbt` is the reference for the network codec. What it buys the
parity line is the ability to read the target's own output, which is the prerequisite for comparing our
generator against vanilla chunk for chunk instead of against a description of it.

The cost of reading it, measured on a corpus the official 26.4.1 server pregenerated for this purpose (four
region files, 581 populated chunks and 1 206 empty proto-chunks): a populated chunk decodes in 0.18-0.21 ms
on the development machine, about 5 000 chunks per second and 500 million blocks per second. The empty
proto-chunks decode far cheaper, which is why the number is quoted for populated chunks only; a total that
included them would look three times better and mean much less.

`ds-parity` turns the decoder into a parity instrument: a per-chunk fingerprint for counting how many chunks
match, and a first-difference locator that names the position and both block states, so a mismatch comes with
a place to look instead of a yes or no. Its tests check the instrument itself: a chunk equals itself, a
replaced section is found at that section's lowest corner with 4 096 differing blocks, a dropped section of
air is not a difference while a dropped section of bedrock is.

### 15.2 The vanilla terrain specification, read rather than remembered

Vanilla terrain is a graph of density functions named by a noise router, not a heightmap formula: each
router output is a function of position built from other functions, and the whole graph ships as JSON in
the game's data pack. `ds-worldgen-vanilla` reads that pack, so "match vanilla" starts from the game's own
specification instead of from a description of it. `ds-json` exists because reading it has to be strict: a
number parsed leniently or a truncated file accepted puts a wrong constant into the generator, and the
error would surface as terrain that is subtly not vanilla rather than as a failure.

What the 26.4.1 pack says, measured:

- **65 noise definitions**, 117 octaves between them. 26.4 writes them as `base_octave`, `octave_count`,
  `base_amplitude` and `amplitude_modifiers`; older versions wrote `firstOctave` and `amplitudes`, and both
  shapes are read.
- **55 density function files**, referred to by id from the router. A router value is a string naming a
  function, so a reader that only looks inside the settings file sees an empty graph.
- **The overworld router has 8 outputs and resolves to 5 781 nodes**, 47 levels deep at its longest chain,
  referring to 27 noise definitions and reaching 24 of the 55 functions.
- A bare name such as `y` or `interpolate_linear` is one of the format's built-in functions, not a missing
  file; a namespaced name the pack does not define is a broken specification and is reported as such.

The committed `fixtures/vanilla-26.4.1/worldgen-summary.txt` is that report: ids, counts, octave counts and
the graph's shape. It deliberately leaves the amplitude constants in the pack, because those are the game's
data rather than a fact about its structure.

None of this generates terrain yet, and it is worth being exact about what it does buy: the size of the job
is now a number rather than an adjective, and a generator that disagrees with the graph can be pointed at
the node it disagrees with.

The router is now executable for the nodes that need no noise. A node it does not implement returns an error
naming the type rather than a plausible number, because a plausible number in a terrain generator is worse
than a failure. Its tests are hand-computed values for those formulas: they say the interpreter implements
the format, which is not the same claim as matching the game, and the difference is stated in the crate docs
rather than glossed over.

Writing that interpreter from memory produced the first version of this work, and the data disagreed with it
in every node. The shape that seemed right - `argument1` and `argument2`, a `y_clamped_gradient` with
`from_y` and `to_y` - is the shape of an earlier version. 26.4.1 writes `left` and `right`, a `gradient`
with an `axis`, `from_coordinate` and `to_coordinate`, unary nodes with `input`, `lerp` with `alpha`, `first`
and `second`, `interval_select` with `thresholds` and `functions`, and `noise` with `shift_x`, `shift_z`,
`xz_scale` and `y_scale`. Every one of those nodes would have failed to evaluate against the real data, and
the failure would have looked like a missing argument rather than like a memory being wrong.

`fixtures/vanilla-26.4.1/density-function-schema.txt` is the answer to that: every node type the data uses,
with the keys it carries, generated by walking the game's own files. A test holds the interpreter against it
and fails when a type appears that is neither implemented nor listed with the reason it is missing. Of the 33
types in the data, 20 evaluate now; the 13 that do not need a noise source, the block cache, the structure
pieces near a chunk, or a column walk, and each says which.

### 15.3 The noise primitive, and what it costs

Terrain is noise, so the cost of a sample is a cost the generator pays tens of millions of times per second
of play. `ds-noise` is the primitive: a seeded lattice, improved Perlin on it, and the octave stack a noise
definition describes with a starting octave and an amplitude per octave.

Measured on the development machine (`bench.json`): one octave costs 22 ns per sample and nine octaves cost
194 ns, which is linear in the octave count as it should be - nine octaves are nine fields, and the stack is
not where a surprise hides. A chunk column at 384 blocks and nine octaves is therefore about 0.7 ms of noise
per column before anything is done with the values, which is the number that will decide how the generator
parallelises.

What this is not: the game's noise. The lattice, the gradient function and the octave stack are the standard
formulation, and the seed handling is ours. The game derives each noise instance's seed from the world seed in
a way this crate does not reproduce, so a field here is statistically the same kind of field and not the same
field, and no terrain built on it will match the game's. That derivation is the next piece of work, and it is
named here rather than glossed: a generator that looked like vanilla and was not would be the worst of both.

With the noise fields built from the pack's own definitions, the interpreter now runs the real router: seven
of the eight overworld outputs evaluate end to end (continents, erosion, ridges, temperature, vegetation,
depth, and chunk_surface_level, whose column walk lands between y 29 and 59 over a 16x16 grid of columns near
sea level 63), and the one that does not says why: `final_density` needs the legacy blended noise, which has
its own scaling. Interpreted straight off the JSON, one evaluation of `depth` costs 5.7 us, and a whole
chunk of it - 16 x 16 columns of the world's full 384-block height, 98 304 evaluations - costs 524 ms.

Compiling the graph into a tree once, with references resolved and noise ids turned into indices, gives 4.3 us
per evaluation and 361 ms per chunk: 1.33x, which is less than it looks and is the useful part of the result.
The walk over JSON was not the cost. The cost is the noise: `depth` reaches the offset field through splines
whose values are themselves noise functions, so one evaluation samples several octave stacks, and at 22-194 ns
a sample that is where the time goes. The lever the format itself provides is the `cache` node, which exists so
a value inside one cell is computed once rather than per block - and its cell semantics are exactly what has to
be verified against a generated world before a number that comes out of it is trusted. Until then the compiler
treats a cache as transparent, which is correct and leaves the win on the table.

Both paths are tested against each other: the compiled tree and the interpreter agree to 1e-12 at every
position the tests sample, because a faster evaluator that computes something else is worse than the slow one.

The first comparison against real vanilla terrain is in the tree as an example: it compiles
`chunk_surface_level`, walks a region the game generated and compares the two surfaces column by column. Over
16 384 columns the surfaces sit 15.1 blocks apart on average, 37.4 at worst, and 1.4% of columns are within four
blocks. That is what a field of the right kind with the wrong phase looks like: the values live in the same band
around sea level and they do not line up. It is the evidence behind the sentence "the seed derivation is the
blocker", rather than an impression of one.

### 15.4 The seed derivation, and how it will be reproduced

The one thing between this and terrain that matches is how each noise field's seed comes out of the world seed.
Reading the shipped jar's bytecode establishes the shape of it, in four steps:

1. The world seed is upgraded to 128 bits by a mixing function with two published constants, then the generator
   keeps a positional factory built from those two longs rather than a single stream.
2. Each noise gets its own seed by hashing its name - the resource id as a UTF-8 string, through MD5 - and
   XORing the sixteen hash bytes into the factory's two longs.
3. That 128-bit seed drives a xoroshiro generator, the same family the game uses for everything positional.
4. Each octave of the field builds its own lattice by drawing from that stream, and the octave stack sums them
   with the amplitudes the pack declares.

None of that is copied code: it is a description of behaviour, and the implementation in `ds-noise` will be
written from it. What it changes is the status of the parity line. Until now the honest sentence was "the noise
seeds are ours"; after this the seeds are the game's, and the surface comparison is a real test rather than a
shape check.

One thing to keep straight while doing it: the octave stack, the gradient function and the fade curve all have
to match as well, not just the seeds, and each is checkable the same way - change one, run the surface
comparison, and see whether the gap closes. A derivation that is nearly right looks exactly like a derivation
that is wrong, and the only way to tell them apart is the number.

That derivation is done, and it is checked against the game rather than argued: every step of the seed chain,
the field arithmetic, the octave stack and the blended noise the old terrain generator is built from are
compared with the game's own classes, invoked from the server jar as an oracle, and they agree to the last bit.
The status of the parity line is therefore no longer "the seeds are ours". It is:

- **matched, measured**: the overworld's climate and ridge fields, its depth, its surface level over a whole
  region column for column, its base terrain, its sloped cheese and its final density. Of the 55 named density
  functions the pack defines, all 55 agree with the game exactly at every test point, the End's included.
- **implemented and measured**: the aquifer (every one of the 832,648 non-rock blocks on twelve chunks over
  three regions takes the game's own fluid-or-air decision) and the carver's parts - the start draw, the whole
  configuration vocabulary, the ellipsoid, thickness with its bias, the floor rule and Mth's sine table. The
  cave walk itself does not match yet: two of three steps carve the game's blocks, the third does not, and the
  game's own draw stream shows the difference is in the ellipsoid's thickness rather than in the walk. The port
  is not in the tree while that is open.
- **not implemented**: the surface rule, structure placement, and the assembly that turns the pieces above into
  a chunk. Walking `final_density` down each column and comparing the top solid block with a generated chunk
  leaves 0.58 blocks of mean difference, and where the two disagree the blocks between are water: the game
  carved a cave through the sea floor and the aquifer filled it. That residual is those stages, not the density.
- **measured, whole chunks**: on four chunks the game generated itself (seed `deepslate-fixtures`, the Java hash
  of that string, which is what the fixture world's server.properties asks for), 389,448 of 393,216 blocks have
  the game's class - solid, fluid or air - which is 99.04%. The 3,768 that do not are where the game's carvers
  dug a cave and where the aquifer's edge differs by a block. That number is class parity, not block identity:
  the surface rule changes which solid block is there without changing that it is solid, so identity is lower and
  is not measured yet. Reproduce with `aquifer-parity` against the fixture world's region file.
- **not claimed**: a generated chunk that matches the game block for block. That needs the three stages above,
  and it is the next piece of work rather than something the density result stands in for.
