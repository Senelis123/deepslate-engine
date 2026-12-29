# The tracker

`tracker.json` is the single list of everything this engine has to do, in four groups. Nothing counts as
done unless it carries evidence.

## What is in it

| group | entries | verified |
|-------|---------|----------|
| block | 1311 | 0 |
| item | 1686 | 0 |
| entity_type | 163 | 0 |
| block_entity_type | 49 | 0 |
| mob_effect | 41 | 0 |
| attribute | 40 | 0 |
| particle_type | 128 | 0 |
| potion | 48 | 0 |
| menu | 26 | 0 |
| recipe_type | 8 | 0 |
| commands | 94 | 0 |
| mechanics | 58 | 0 |
| project features | 124 | 0 |
| **total** | **3776** | **0** |

Where each group comes from:

- **Registries** - generated from the vanilla 26.4.1 server's own data generator
  (`net.minecraft.data.Main --reports`), file `reports/registries.json`. Every block, item, entity type,
  block entity type, mob effect, attribute, particle, potion, menu and recipe type in the game, by id.
- **Commands** - from the same generator, `reports/commands.json`, the Brigadier tree: all
  94 top-level commands, each with its subcommand count.
- **Mechanics** - the behaviours that are not a registry entry: fluid flow, lighting, redstone update order,
  mob spawning and despawning, hoppers, pistons, raids, portals, loot tables, the tick loop itself, and so
  on. Written by hand, because no vanilla file lists them.
- **The PumpkinMC baseline is not copied here.** Their tracker (570 entries for the current snapshot,
  GPL-3.0) is the reference for "every Pumpkin feature" in `PLAN.md` 10.1. It is read from their
  repository rather than reproduced in this one, both to respect their licence and to avoid shipping a
  snapshot that goes stale. The entries above are generated from the vanilla jar or written here.
- **Project features** - one per deliverable in `PLAN.md`, phases 0 to 12.

## Status values

Vanilla entries: `not_verified`, `sampled_checks_verified`, `fix_verified`, `not_applicable`.
Project features: `not_started`, `in_progress`, `done`, `blocked`.

An entry only leaves `not_verified` when it carries at least one **check** with all of:

- the behaviour it asserts, written so a script can decide it;
- the vanilla version it was checked against;
- the vanilla result and our result;
- the evidence that produced both: a differential report path, a GameTest report, or a recorded session.

`fix_verified` additionally requires the check to have failed before the fix and passed after it. Reading
code is never evidence, and a passing build is never evidence.

## Rules

- One entry, one behaviour. If a check needs "and", it is two entries.
- A check that cannot fail is not a check. Every new check is run once against a deliberately broken build.
- The harness is the judge. If the harness cannot decide an entry, it stays `not_verified` and the missing
  harness capability becomes a project feature entry.
- Accepted differences live in `known-differences.json` with a reason and a date; an undocumented
  difference fails the run.

## Regenerating

The registry and command lists are generated, not hand-maintained: run the vanilla data generator for the
target version, then rebuild those three groups from `reports/registries.json` and `reports/commands.json`.
Re-run it for every Minecraft version bump, so the tracker never drifts from the game it targets.
