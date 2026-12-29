# Deepslate-engine

A Minecraft Java Edition server engine written from scratch in Rust. Planning stage: no server code
exists yet. This repository holds the plan, the tracker, the compatibility matrix and the measurement
protocol.

## Goal

Vanilla behaviour, and then faster than every other server implementation: Calcite, PumpkinMC, SteelMC and
anything written in Blood. Not "faster in one benchmark", but faster on the four numbers this project is
measured on: wall time, CPU seconds, peak memory, and tick time under load, with parity as the
precondition rather than the afterthought.

## Documents

- `PLAN.md` - the numbered feature plan, phases 0 to 12, each with an exit criterion, plus the
  compatibility requirements (Bedrock, Education, proxies, Bukkit bridge, 1.8 PvP, old client versions).
- `TRACKER.md` and `tracker.json` - 3,741 entries: every block, item, entity type and other gameplay
  registry from the vanilla 26.4.1 data generator, all 94 commands, 58 hand-written mechanics and 89
  project features, with the evidence rule that decides when an entry is done.
- `COMPATIBILITY.md` - the support matrix: one row per capability we claim, with status and the evidence
  that backs it, and an explicit reason on every row we mark as not possible.
- `COMPETITORS.md` - what Calcite, SteelMC, PumpkinMC and the Blood-based Coagulate each offer today, what
  we have to beat in each case, and the protocol that makes a comparison honest.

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

Fabric, Forge, Quilt and NeoForge mods cannot be loaded natively, because they are JVM bytecode mods that
patch Minecraft's Java classes and a Rust server has no such classes. Mods are ported to our API instead.

Client versions: 1.7 through the latest, April Fools versions best effort, with a version-support policy
in the README so "supported" always means a tested version pair.

Non-goals: no own programming language, no whole-server assembly rewrite, no web panel and no automatic
world backups. Both of the last two are deliberate scope choices; the metrics endpoint and the save
command leave room for them outside the engine.

## What comes first

Phase 0: the differential harness against the vanilla jar, and the benchmark harness. Every later claim,
parity or speed, is only as good as those two instruments. A suite that reports success after skipping
every test is worse than no suite, so the harness comes before the features it is meant to prove.
