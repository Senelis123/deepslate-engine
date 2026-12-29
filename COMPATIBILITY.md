# Compatibility matrix

Every row is a claim made to a server operator, and every row needs evidence before it can move off
"planned". This file is the answer to "do you support X": a table, not a sentence. Nothing here is
implemented yet; the evidence column is empty because the project has no code.

Status values: `planned`, `in progress`, `partial`, `supported`, `research`, `not possible`, `not planned`.

| capability | status | what it means | evidence |
|---|---|---|---|
| Java clients, current version | planned | native protocol for the target version | |
| Java clients, previous major version | planned | translated | |
| Java clients 1.7 through latest | planned | one row per version in the release notes; translated, tested against that version's own vanilla server | |
| April Fools versions | planned | best effort, one entry per version, never blocking a release | |
| Bedrock clients | planned | native Bedrock protocol, same world as Java | |
| Education Edition clients | planned | Bedrock plus the extra LevelSettings fields and Education auth tokens | |
| Velocity proxy, modern forwarding | planned | signed player info forwarding | |
| BungeeCord proxy, legacy forwarding | planned | handshake forwarding with UUID | |
| Vanilla data packs | planned | functions, recipes, loot tables, advancements, tags, world generation | |
| PumpkinMC WebAssembly plugins | planned | their host ABI, existing plugins unmodified | |
| Deepslate plugins: native Rust | planned | our own API, versioned | |
| Deepslate plugins: WebAssembly sandbox | planned | same API, sandboxed, Ed25519-signed, hot unloadable | |
| Plugin API in ten languages | planned | generated bindings from one WIT interface; Rust, Java and Python first | |
| Single executable, no JVM | planned | one native binary; a JVM only when the Paper or mod host is loaded | |
| Multiple world formats | planned | Anvil for compatibility, plus a native format that is faster to load and save | |
| Plugin hot reload | planned | enable, disable and reload without a restart, with rollback on failure | |
| Paper/Bukkit plugins | planned | partial, through an embedded JVM; reference implementation PatchBukkit (GPL-3.0, a Pumpkin plugin that boots real headless Paper) - so the route is host Pumpkin's plugin ABI and let it run; coverage matrix per plugin API area | |
| Fabric mods | research | not loadable in our process (bytecode mods patching classes we do not have); candidate route is hosting a real modded Fabric server in a JVM sidecar, verdict pending (PLAN 10.10a) | |
| Forge mods | research | same ceiling as Fabric; same candidate route - host the real modded Forge server in a JVM sidecar | |
| Quilt mods | research | same ceiling as Fabric; same candidate route - host the real modded Quilt server in a JVM sidecar | |
| NeoForge mods | research | same ceiling as Fabric; same candidate route - host the real modded NeoForge server in a JVM sidecar | |
| Anti-xray, engine mode 1 | planned | obfuscated payloads with a bypass permission | |
| Anti-xray, engine mode 2 | planned | second mode, per-world switch | |
| 1.8-style PvP | planned | switchable mechanics mode: cooldown, knockback, blocking, regeneration, golden apples | |
| Built-in anti-cheat | planned | movement, reach, kill aura and flight checks, configurable, with bypass permission and a decision log | |
| Multithreading | planned | region-parallel generation and lighting, IO and compression off the tick thread, deterministic for a fixed request order | |
| GPU compute | optional | only where a measurement shows a wall-clock win; CPU fallback; never changes the result | |
| Auto-updater | planned | signed update with checksum, previous binary kept for rollback | |
| World migration from vanilla | planned | open a vanilla world and keep it valid | |
| World migration from Paper | planned | same, with Paper-specific data handled or reported | |
| Live restart keeping players connected | planned | Linux and macOS first | |
| Web panel | not planned | out of scope by design; metrics endpoint left available for an external panel | |
| Automatic world backups | not planned | out of scope by design; save command left available for an external tool | |

## Rules for this file

- A row moves to `supported` only with a test that fails when the capability is broken, named in the
  evidence column.
- `partial` rows must say which part, and the coverage list lives beside the evidence.
- `not possible` rows explain why in the "what it means" column, so the answer is never just "no".
- Every release copies this table into the release notes, so a version's claims are auditable later.
