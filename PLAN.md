# Deepslate-engine: feature plan

Language: Rust. Blood and Calx were considered and set aside: Blood is pre-alpha with no compatibility
promise and experimental Windows support, and Calx is nightly-only with its gaps fixed on the schedule of
the people who also write Calcite. No server code before this plan is agreed.

Each phase is a deliverable with an exit criterion. Nothing in a later phase starts before the earlier
one's exit criterion is met, because every phase after 2 depends on the parity harness.

## Phase 0 - Project skeleton and the harness that proves everything

0.1 Cargo workspace with one crate per concern (protocol, nbt, world, worldgen, entities, redstone,
    network, plugins, server), pinned toolchain.
0.2 CI that builds, runs every crate's tests, and **fails when a test filter matches nothing**
    (a nonzero-passed guard: a run that skips every test is a failure, not a pass).
0.3 Differential harness: the official vanilla server jar for the exact target version plus our server,
    driven by the same scripted scenario, with a reviewed `known-differences.json`. An unknown difference
    fails the run. This is the single most important early investment: every later parity claim rests on it.
0.4 Benchmark harness with the four numbers this project is measured on: wall time, CPU seconds, peak RSS, and
    tick time as a distribution (p50/p95/p99/max MSPT), plus per-player memory and wire bytes.
    Alternating A/B, same machine, same world, same seed, reported with medians and spread.
0.5 A region-parallel tick prototype whose tests prove the same state at any worker count, and whose
    benchmark records the parallel efficiency honestly. Both properties were earned the hard way: the
    first version (a thread scope spawned per tick, the state cloned) gave 1.16x on two cores, the
    second (a persistent pool, one job per region) was 1.7x *slower* than a single thread because of
    channel traffic, and the third (persistent pool, one batched job per worker, reused buffers,
    in-place writes) reaches 1.80-1.82x on two cores at 1024 regions, about 91% efficiency. At 16
    regions the same code is dominated by fixed costs, which is why the benchmark records both sizes.

Exit: a green CI that can prove "this change did not alter behaviour" and "this change made X faster" for
any change, without a human reading logs.

## Phase 1 - Protocol, login, and a world you can walk in

1.1 Handshake, status, login with Mojang authentication and encryption (26.x key schedule), compression.
1.2 Play state: chunk data, block updates, player position, keep-alive, chat, commands skeleton.
1.3 Anvil world format: region files, chunk NBT, `level.dat`, palette and packing, read and write, so a
    world round-trips with vanilla.
    Byte-identical output needs an order-preserving compound: the reference codec sorts keys, and
    vanilla writes them in hash order, so a chunk decoded and re-encoded has the same length and the
    same value but different bytes (proved by the fixtures in `fixtures/vanilla-26.4.1`). The save path
    keeps the original order; the sorted codec stays as the reference the fast path is tested against.
1.4 Single-threaded tick loop at a fixed 20 Hz with correct catch-up behaviour.

Exit: a vanilla client joins, walks a vanilla-generated world, and the world survives a restart unchanged.

## Phase 2 - World generation to vanilla parity

2.1 Seed handling, noise router, density functions, aquifers, surface rules, carvers, features, structures.
2.2 Biome sources and multi-noise, heightmaps, lighting to vanilla values.
2.3 **Parity gate**: the same seed must produce the same chunk bytes as vanilla for the target version,
    dimension by dimension, checked by the harness on a fixed set of chunks.
2.4 Structure placement and jigsaw assembly, loot and spawner data.

Exit: byte-identical chunk output against the vanilla reference for the agreed chunk set, all dimensions.

## Phase 3 - Simulation: blocks, items, entities, redstone

3.1 Block behaviours, block entities, containers, fluid flow.
3.2 Items, inventories, crafting, smelting, enchanting, trading, loot tables.
3.3 Entities: movement, collision, AI goals, pathfinding, spawning, despawn, persistence.
3.4 Redstone: dust, repeaters, comparators, pistons, observers, rails, and the update order that makes
    contraptions behave as in vanilla.
3.5 Combat, projectiles, damage, death, respawn.
3.6 Commands: the vanilla command tree, brigadier-style parsing, selectors, permissions.

Exit: the vanilla GameTest suite that applies to our feature set passes, plus curated redstone and entity
scenarios in the harness.

## Phase 4 - Persistence and scale

4.1 Chunk IO with parallel loading and saving, entity and POI storage, crash-safe writes.
4.2 Player data, statistics, advancements.
4.3 World border, spawn protection, difficulty, gamerules.
4.4 Save format compatibility both ways: vanilla opens our world, we open vanilla's.

Exit: a 10k-chunk world saves and reloads with no data loss and within the memory budget.

## Phase 5 - Concurrency and performance architecture

5.1 Region-parallel chunk generation and lighting with a deterministic result for a fixed request order.
5.2 Separate threads for IO, compression and encoding; no lock held across a tick.
5.3 Entity ticking as in vanilla (single thread) with the option to parallelise per region.
5.4 Profiler built in: per-stage timings, allocation counts, and a command that dumps them.

Exit: measured against the baselines in COMPETITORS.md, with every number reproducible from a script.

## Phase 6 - Plugins and the API

6.1 A plugin API designed before the internals freeze: events, commands, permissions, world access.
6.2 Sandboxed WebAssembly plugins (the Calcite model) and native plugins behind an unstable ABI.
6.3 No Bukkit/Paper binary compatibility - state that clearly in the README rather than pretend.
6.4 Plugin registry, versioned API with a compatibility promise per major version.

Exit: a sample plugin exercises every event class, and a plugin written against 1.0 still loads on 1.x.

## Phase 7 - Anti-xray

7.1 Obfuscated chunk payloads for players without the bypass permission, engine modes 1 and 2, per-world
    configuration, and a bypass permission that operators can actually hold.
7.2 Proof by measurement, not by claim: scan what a non-bypass client receives and compare ore counts with
    a bypass client, at several distances, in a real session.

Exit: the ore-ratio measurement shows the configured obfuscation on the wire, with the numbers recorded.

## Phase 8 - Operations

8.1 `server.properties` compatibility plus our own settings file with sane defaults.
8.2 Live restart with players staying connected (Linux and macOS first), crash auto-restart.
8.3 Metrics endpoint, structured logs, profiler snapshots, chunk pregeneration command.
8.4 Packaging: Linux x64/ARM64, Windows, macOS, Docker image, Pterodactyl/Pelican eggs.

Exit: a server runs unattended for a week with a recorded MSPT distribution and no leak in RSS.

## Phase 9 - Parity completion and hardening

9.1 Work the tracker to zero on everything the harness can check.
9.2 Fuzz the protocol and the world parser; run under a sanitizer in CI.
9.3 Security review: authentication, permissions, plugin sandbox, anti-xray bypass.

Exit: tracker at zero open entries, no known crash, fuzz and sanitizer runs clean for a week of CI.

## Phase 10 - Compatibility and version support

The compatibility requirements, each with what it really means. Feasibility was checked against sources,
not assumed.

10.1 **Every PumpkinMC feature.** The Pumpkin surface is the baseline: protocol, world generation,
    blocks, entities, redstone, commands and its WebAssembly plugin system. Their own public tracker
    (570 entries for the current snapshot) is the checklist to work down, alongside everything in the
    registry lists here.
10.1a **The published numbers we have to beat.** PumpkinMC publishes figures, so they become targets
    rather than impressions. Checked on 2026-12-29 at pumpkinmc.org and their docs (about/benchmarks,
    Minecraft 26.3, Ryzen 9 9950X, seed 42, view distance 8, pre-warmed world, bots at 20 Hz):

    | figure | PumpkinMC today | our target |
    |---|---|---|
    | cold start to accepting connections | 9.6-12.9 ms (their site demo shows 5 ms) | under 10 ms, measured the same way |
    | idle memory with a world loaded | 60 MiB (their site rounds to about 100 MB) | under 60 MiB |
    | clean shutdown | 41-71 ms | under 50 ms |
    | players at 20.0 TPS on 1 core / 2 vCPU | 250 | 250 or more |
    | players at 20.0 TPS on 4 cores / 8 vCPU | 700+ | 700 or more |
    | 8 regions, 600 players, one global tick | 2.05 GiB | no more memory, same tick rate |
    | CPU and MSPT at 50-300 players | 2-4x less CPU and 2-5x lower MSPT than Paper and Folia | beat PumpkinMC, not only Paper |

    Their method is adopted as our protocol so the comparison is like for like: pre-warmed world,
    server pinned to CCD0 and the bot processes to CCD1, 20.0 TPS as the pass condition, MSPT reported
    as a distribution. A number we publish without that method is not a comparison.
10.1b **Their capability list, item by item.** Each of these is a tracker entry, not a slogan: a single
    executable with no JVM to install; game logic parallel across cores rather than one main thread with
    chunk loading beside it; Java and Bedrock players in one world with no proxy; a plugin API usable
    from ten languages (Rust, Java, Kotlin, Python, Go, C#, C, D, Zig, TypeScript); a config file per
    subsystem instead of one giant file; more than one world format (Anvil plus a more efficient native
    one); a clean shutdown measured in milliseconds; signed plugins with a licence check; and hot
    unloading where the plugin runtime allows it.
10.2 **Full vanilla parity.** Phase 2 and Phase 3, gated by the differential harness.
10.3 **1.8-style PvP, switchable.** A combat mode per world, toggleable by command and by config, that
    restores pre-1.9 combat: no attack cooldown, old knockback, old sword blocking, old regen and gapple
    behaviour. It is a mechanics mode, not a separate server; every affected mechanic gets its own tracker
    entry so "1.8 PvP" is a list of checks rather than a slogan.
10.4 **Java and Bedrock clients, natively.** Bedrock is proven feasible in Rust: PumpkinMC already speaks
    the Bedrock protocol (its own binary reports Bedrock protocol 2225). We implement both stacks in one
    server with one world.
10.5 **Minecraft Education Edition.** Education is Bedrock with extra fields and its own login tokens:
    CloudburstMC's Protocol library needed three extra strings at the end of `LevelSettings` and Education
    auth-token verification to stop Education clients desyncing on `StartGamePacket` (PR #336, merged
    2026-05-15). So it is an extension of 10.4, not a separate protocol, and it is planned as such.
10.6 **Anti-xray, on and off.** Phase 7, with a per-world switch, engine modes 1 and 2, and a bypass
    permission.
10.7 **PumpkinMC plugin API, native.** Implement Pumpkin's host ABI so existing Pumpkin plugins run
    unmodified. Their plugin host is a Rust crate with a large typed event set (hundreds of event types
    under `crates/pumpkin-core/src/plugin/api/events/`), so the ABI is inspectable rather than
    reverse-engineered. First real consumer and acceptance test: PatchBukkit (10.8), which is itself a
    Pumpkin plugin - if it loads and runs on us, the host ABI is close enough for the ecosystem.
10.8 **Paper/Bukkit plugin support.** Partial, through an embedded JVM and an event bridge, not a
    reimplementation of Bukkit. Precedent: Cardboard runs the Bukkit API on Fabric by living inside a JVM.
    Reference implementation, found 2026-12-29: **PatchBukkit** (`Pumpkin-MC/PatchBukkit`, GPL-3.0, 245
    stars, release 0.2.2 on 2026-11-11, commits through 2026-12-05). It is a Pumpkin plugin - a native
    Rust library plus a Java library - that:
    - embeds a JVM on its own thread and keeps all JVM access on that thread;
    - on first start downloads the matching Paperclip jar from PaperMC, verifies its SHA-256, patches it
      locally with `-Dpaperclip.patchonly=true`, and puts the real CraftBukkit + NMS classes on the
      classpath (it ships no Mojang code itself);
    - boots a headless Paper server and bridges events, commands and state to the host over protobuf FFI
      with a primitive fast path;
    - installs ByteBuddy instrumentation over NMS and CraftBukkit classes for global remapping, with a
      written rule against plugin-specific shims.
    What that changes for us:
    - Fidelity stops being our problem. Plugins see real Paper classes, not our reimplementation of the
      Bukkit API, so the fidelity ceiling is "as good as PatchBukkit", not "as good as we can write
      Bukkit". Our work moves to 10.7: host a Pumpkin plugin, i.e. implement the host ABI and the host
      surface PatchBukkit calls (world, block, entity and registry access, command registration, event
      delivery with cancel results, plugin lifecycle and data directory).
    - The costs are real and measurable: a second full server in-process with its own world mirror, so
      memory roughly doubles per world and the mirror has to stay coherent; per-event protobuf
      serialisation on the tick path; Java 25 or newer required; outbound network on first start to fetch
      Paperclip; a second runtime to keep patched.
    - Licensing does not constrain the design. PatchBukkit and Pumpkin are both GPL-3.0. We never
      vendor either into our tree; the operator drops PatchBukkit's released binary into `plugins/`
      exactly as its README says, so the engine stays a separate work and this repository carries none
      of their code. Bundling it into a distribution would make the combination GPL-3.0, so that
      stays a product decision and never a default.
    - ABI drift is the maintenance cost: PatchBukkit builds against Pumpkin master (its dev-dependencies
      pin the Pumpkin git master branch and its build fetches Pumpkin's WIT for bindings), so its target
      moves under it. Pin one Pumpkin release and one PatchBukkit release as the supported pair, test that
      pair, and call anything else untested rather than supported.
    Publish the coverage matrix (which plugin API areas and which real plugins work) rather than claiming
    "Bukkit support".
10.9 **Velocity and BungeeCord.** Both are proxies with documented forwarding: Velocity modern forwarding
    (signed player info) and BungeeCord legacy forwarding (handshake field plus UUID). Feasible and small
    compared with the rest; needed by hosting providers, so it lands early.
10.10 **Modded servers, hosted rather than reimplemented.** Decision of 2026-12-29 22:26: support
    mods, find a way. What cannot happen is loading Forge, Fabric, Quilt or NeoForge mods into our
    process: they are JVM bytecode mods that patch Minecraft's Java classes, and a Rust server has
    no such classes. What can happen is running the modded server itself, the same way PatchBukkit
    runs the real Paper server. The path, in order of preference:
    - 10.10a **A real modded server in a JVM sidecar.** The JVM runs the actual Forge, Fabric or
      NeoForge server with the user's mods; we host it the way we host Paper - players, events and
      world state bridged - and the mods do what they were written to do. Feasibility unknown. The
      questions that decide it: can the modded server be booted headless and driven externally, how
      much world state do its mods actually read and write, and can the mirror stay coherent at
      tick rate. A research spike with a written verdict either way, before any promise.
    - 10.10b **Mod content without the mod runtime.** Where a mod's content is data (items, blocks,
      recipes, dimensions, loot tables defined in JSON or datapacks), import it directly. A real
      slice of the ecosystem costs almost nothing here.
    - 10.10c **A porting path to our own API**, with worked examples, so a mod author has somewhere
      to go.
    - 10.10d **Hybrid authority.** Our engine simulates, the JVM modded server is authoritative for
      mod content, only if 10.10a shows the mirror can hold; the divergence budget is stated and
      measured, not assumed.
    The statement to keep honest: native mod loading is impossible, hosting a modded server is
    plausible, and the spike decides which parts of 10.10b to 10.10d are worth building.
10.11 **Our own plugin and mod API.** Native Rust plugins, sandboxed WebAssembly plugins, and a stable
    versioned ABI with a compatibility promise per major version. The ABI is described in WIT and the
    host bindings are generated from the Rust declarations, the way PumpkinMC's API compiler works, so a
    new event is written once and appears in every language SDK. Ten languages are the parity target
    (Rust, Java, Kotlin, Python, Go, C#, C, D, Zig, TypeScript); the first three to ship are Rust, Java
    and Python. Plugins are signed (Ed25519, the W3C wasmsign2 scheme) and a signature failure is a load
    failure. WebAssembly plugins can be unloaded and their memory reclaimed; native plugins can be
    disabled but not safely unmapped, which is stated rather than hidden.
10.12 **Client versions 1.7 through the latest, April Fools versions included.** The largest single item
    in the project: every version pair is a translation
    matrix of its own, and April Fools versions are worse than normal versions because they change packet
    layouts and add mechanics that exist nowhere else. Phased deliberately:
    - 10.12a the current version, native;
    - 10.12b the previous major version, translated;
    - 10.12c every version from 1.7 up, in descending order of use, each with its own tracker entries and
      its own differential test against the vanilla server of that exact version;
    - 10.12d April Fools versions, one entry each, accepted as best-effort and never blocking a release.
    - 10.12e **A generated version pipeline.** PumpkinMC's porting guide is the proof that per-version
      support is mostly a data problem: they extract blocks, items, entities, packets, registries and
      tracked data from the real game with a Fabric mod, generate Rust tables from the result, and carry
      ViaVersion/ViaBackwards remap nodes for older clients. Ours does the same in principle, driven by
      the vanilla jar we already parse plus the official client for the client-side tables.
    Each supported version gets a row in COMPATIBILITY.md with the evidence that it works, and the version
    policy lives in the README so nobody expects 1.7 to be perfect on day one.
10.13 **Data packs.** Vanilla format for functions, recipes, loot tables, advancements, tags and world
    generation, read from the same folders vanilla uses.

Exit: a compatibility matrix in the README stating, per feature, supported / partial / not supported, with
the evidence for each row, and no row claiming more than the harness proves.

## Phase 11 - Performance beyond the tick thread

11.1 **Multithreading to PumpkinMC's level and past it.** Region-parallel chunk generation and lighting
    with a deterministic result for a fixed request order, IO and compression on their own threads, packet
    encoding shared across players, and no lock held across a tick. Each of these gets a measured A/B, and
    the profile comes before the change, because the stage that looks biggest is often not the one worth
    changing.
11.2 **Optional GPU compute.** Offload only where a measurement says it helps: world generation noise and
    density evaluation are the plausible candidates, lighting is not, because the data is small and the
    transfer dominates. The rule: GPU work is opt-in, falls back to CPU automatically, never changes the
    result, and a server without a GPU must be exactly as fast as before. A feature that cannot show a
    wall-clock win on real hardware does not ship, and the measurement is recorded either way.
11.3 **A published benchmark page generated by CI**, so our numbers are reproducible by anyone, in the
    shape SteelMC uses.

Exit: every performance claim on the page is produced by a script in the repository, on the same machine,
against the same baseline, and GPU results are reported separately from CPU results.

## Phase 12 - Server operations

12.1 **Anti-cheat built in.** Movement, reach, kill aura and flight checks in the engine, configurable per
    world, with a permission to bypass and a log of every decision. Built into the engine rather than as a
    plugin because retrofitting hooks after plugins exist is painful.
12.2 **Plugin hot reload.** Enable, disable and reload plugins without restarting, with a defined state
    machine per plugin and a rollback when a reload fails.
12.3 **Auto-updater.** Checks for a new build, verifies its signature and checksum, swaps it in and keeps
    the previous binary for rollback; never updates silently while players are online unless configured.
12.4 **Migration from Paper and from vanilla.** A command that imports a world plus its settings, reports
    what cannot be carried over (Paper plugin data, custom world formats), and leaves the original world
    untouched so an operator can go back.
12.5 **Not planned, stated so nobody waits for it:** a web panel and automatic world backups. Both are
    out of scope by design; the engine exposes a metrics endpoint and a save command, so an external panel
    or backup tool can be built on top.

## Scope decisions

Yes: built-in anti-cheat (12.1), plugin hot reload (12.2), auto-updater (12.3), migration from Paper and
vanilla (12.4), client versions 1.7 to latest including April Fools (10.12), multithreading to PumpkinMC's
level (11.1), optional GPU compute where it measurably helps (11.2), and a CI-generated benchmark page
(11.3).

No: a web panel, and automatic world backups. Both are recorded as not planned in 12.5, with the metrics
endpoint and save command left available so they can be built outside the engine.

Still open, to be settled before Phase 10 starts: a plugin compatibility test suite run against Pumpkin,
Paper through the bridge, and this engine (the same suite could run on stock Pumpkin and on this engine
with PatchBukkit loaded, which measures the bridge and the host ABI at once); and a version-support policy
written into the README (which versions are "supported" and which are "best effort"), because with 1.7 in
scope the version matrix is the project's biggest risk.

Mods: the owner decided on 2026-12-29 22:26 that we try to support them anyway. 10.10 now carries the
four candidate routes, with hosting a real modded server in a JVM sidecar as the first one, and a
research spike whose verdict gets written down either way.

## Non-goals, stated up front

- No own programming language and no whole-server assembly rewrite; hot spots only, and only after the
  profiler names them.
- No paid CI runners; free runners only, on the public repository and any mirror of it.

Java mod loaders (Fabric, Forge, Quilt, NeoForge) are not a non-goal because they are unwanted. They are
impossible natively: they are JVM bytecode mods that patch Minecraft's Java classes at load time, and a
Rust server has no Java classes to patch. What we can offer instead is a documented porting path: mods
rewritten against our API, and a compatibility layer that lets a JVM-sidecar run Java plugins (Phase 10).
That distinction is stated in the README rather than promised away.
