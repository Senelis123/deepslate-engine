# What the other servers offer, and how we measure beating them

All four were checked against their own published material on 2026-12-29. Nothing here is from memory.
Each section ends with the claim we have to beat and the measurement that decides it.

## Calcite (github.com/ellipog/calcite)

Server for Minecraft Java 26.4.1, written from scratch in Calx. Reads and writes vanilla worlds, data
packs and `server.properties`.

Offers: survival (mobs, combat, redstone, farming, trading, enchanting, raids, Nether, End, bosses);
worlds that move between vanilla and Calcite in both directions from the same seed; vanilla commands and
data packs including world generation; online mode, signed chat and Velocity; live restarts with players
staying connected on Linux and macOS; crash auto-restart with players back in about a second; native and
sandboxed WebAssembly plugins through its own reloadable API; Windows/Linux/macOS builds, Docker,
Pterodactyl and Pelican eggs, chunk pregeneration, a profiler.

Stated limits: one thread ticks every entity, as in vanilla; chunk generation, lighting, IO and packet
encoding are on other threads; with three or more CPUs natural spawning, random ticks and weather are too;
no Bukkit/Spigot/Paper plugins and no Fabric/Forge/NeoForge mods; some plugin API events are missing;
on Windows a restart drops players and a crash stays down.

**Claim to beat:** that a from-scratch server in a purpose-built language with a single entity thread is
the fastest thing that exists. **Measurement:** the tick suite at 90 clients and at 150, entity-heavy and
redstone-heavy scenarios, comparing MSPT distributions (p50/p95/p99), CPU seconds and RSS per player, plus
chunk-generation throughput on one core and on all cores. Anything where we win only on one scenario is
reported as a scenario win, not a general one.

## SteelMC (steelmc.dev)

Rust, targeting Minecraft 26.3, currently v0.17.4 and in development.

Offers: TCP networking with Java clients, Mojang authentication and encryption, zlib compression, world
generation. Claims 100% vanilla parity checked over 2500 chunks in all dimensions and "the fastest CPU
chunk generation ever written", with a benchmark page.

**Claim to beat:** the chunk-generation number. **Measurement:** the same chunk set and seed on the same
machine, single core and all cores, wall and CPU seconds per 1024 chunks, and a byte-identical comparison
against vanilla for the same set. Their parity claim is over 2500 chunks; ours has to be at least as broad
before we compare speed.

## PumpkinMC (github.com/Pumpkin-MC/Pumpkin)

Rust, Minecraft 26.4.1. Plugin API v0.2 with WebAssembly plugins.

Offers today: protocol, login, world generation, a large part of the block and entity surface, commands,
redstone, and a plugin system. Its own tracker for the current snapshot has 570 entries across entities
(162), blocks (200), items (55), commands (96), redstone (27), combat (14) and world (16); 22 of those are
verified by evidence and 547 are not. That ratio is the honest state of the art in Rust servers.

**Claim to beat:** parity coverage per unit of work, then speed on the same coverage. **Measurement:** the
same tracker categories, filled with evidence from the differential harness rather than by reading code,
and the tick and generation suites run on both binaries built from the same toolchain.

## Coagulate (github.com/heditwo/coagulate)

A rewrite of the Minecraft Java server in Blood, target 26.4.1 protocol 779, Blood 0.0.24, created
2026-12-27. Currently protocol-level: handshake, status, framing, compression, NBT, Anvil, and the 26.4
login key schedule, plus a Docker differential harness against the Java reference server with a reviewed
`known-differences.json` and a parity tracker.

**What is worth copying:** their harness design. A reference server, our server, the same scripted
scenario, and a reviewed list of accepted differences where an unknown difference fails the run. That is
exactly the Phase 0.3 deliverable here.

**Claim to beat:** none yet, they are earlier than we will be. **Measurement:** the same differential
harness shape, so the two are comparable when they get there.

## The measurement protocol, identical for every comparison

1. Same machine, fixed CPU affinity, one variable changed at a time, alternating A/B order, five or six
   trials, medians and spread reported rather than a single run.
2. **Chunk generation:** 1024 chunks from a fixed seed, wall time, process-tree CPU seconds, peak RSS;
   then a 10k-chunk run for throughput and memory over time. Output compared byte for byte with vanilla.
3. **Tick under load:** a bot swarm at 25, 50, 90 and 150 clients, warm window and steady window, reporting
   TPS, MSPT p50/p95/p99/max, server CPU, RSS and PSS, client CPU, and wire bytes per second.
4. **Join:** connect to chunk-target latency p50/p95/p99 across all clients.
5. **Parity:** the vanilla GameTest suite that applies, plus byte-identical chunks for the fixed set, plus
   the tracker entries that carry evidence.
6. **Determinism:** two runs of one binary with the same request order, chunk-by-chunk diff. Vanilla itself
   is not order-independent (MC-55596), so the number to beat is "no worse than vanilla", not zero.
7. **Anti-xray:** ore counts in what a non-bypass client receives versus a bypass client, at several
   distances, in a real session.

A claim only counts when the script that produced it is in the repository and reruns to the same result.
