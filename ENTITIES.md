# Entities

The entity side of the engine: the model, the registry, the tick, movement, damage and the save format.
It lives in `crates/ds-entity` and depends on nothing but `ds-nbt`; the world reaches it through one trait
(`BlockWorld::is_solid`), so collision can be tested without a chunk and the world's storage decisions stay
out of the movement code.

## What is measured, and how

Nothing in this crate is a number someone remembered. Each line below names the instrument.

| what | value | how it was established |
| --- | --- | --- |
| entity types | 163, ids dense from 0 | `EntityProbe` walks `BuiltInRegistries.ENTITY_TYPE` in the 26.4.1 jar; `scripts/fetch-entity-data.sh` writes the dump the registry loads |
| zombie size | 0.6 x 1.95 | same dump, `EntityType.getWidth()/getHeight()` |
| zombie armor | 2.0 points | same dump, `DefaultAttributes.getSupplier(...)` |
| gravity | 0.08 | `minecraft:gravity` attribute in the dump, and a live measurement (below) |
| jump power | 0.42 | `minecraft:jump_strength` attribute |
| safe fall distance | 3.0 | `minecraft:safe_fall_distance` attribute |
| first tick of a fall | velocity y = -0.0784000015258789 | a real 26.4.1 server, frozen with `/tick freeze`, stepped one tick with `/tick step 1`, entity read with `data get entity` |
| armor formula | `damage * (1 - clamp(armor - damage/(2+toughness/4), armor*0.2, 20)/25)` | read out of `CombatRules.getDamageAfterAbsorb` in the jar's bytecode |
| resistance formula | `damage * (1 - clamp(resistance,0,20)/25)` | `CombatRules.getDamageAfterMagicAbsorb` |
| damage order | armor, then resistance, then absorption, then health | `LivingEntity.actuallyHurt` |
| friction modifier | `clamp(1 - (1-base)*modifier, 0, 1)` | `LivingEntity.computeModifiedFriction` |

That first-tick velocity is worth keeping: it is the only number that pins the gravity attribute and the
vertical drag at once, and it is what forces the drag to be computed in `f32` and widened, the way the game
does it. Computing it in `f64` gives `-0.0784` and disagrees with the server in the last bits; the test
`one_tick_of_falling_matches_the_game` fails on the `f64` version and passes on the game's.

## What is assumed, and not yet measured

- **Horizontal drag.** The bytecode applies two factors, `0.91` and `0.98`, each through the
  `air_drag_modifier` attribute, so the default is `0.891800045967102` per tick. That is what the code does;
  it has not been checked against a sliding entity yet.
- **Block friction `0.6`.** The default for ordinary blocks. Ice and packed ice report their own, and the
  world does not report friction at all yet, so every surface is ordinary.
- **The jump arc.** The jump power is the game's attribute, but the arc (and the sprint boost) has not been
  replayed against a server.
- **Fall damage power.** `floor((distance - safe_fall_distance) * multiplier)`. The pieces are the game's;
  the subtraction has not been read out of `calculateFallPower` line by line.
- **Step-up.** A walking entity should step up a half block without jumping; that is not implemented, so an
  entity walking into a slab stops.

## The oracle

`tools/entity/EntityProbe.java` is the registry oracle: it is our code, compiled against the game's jar, and
it prints the game's own registry and attribute values. `scripts/fetch-entity-data.sh` runs it.

The physics oracle is a real server driven over stdin: `/tick freeze`, then `/tick step 1` per sample, with
`data get entity` reading `Pos`, `Motion`, `Health` and `OnGround`. Freezing is what makes the samples land on
known ticks instead of wherever the wall clock was. Two traps found the hard way, both recorded here because
they cost time:

1. **A chunk has to be force loaded or the entity does not exist.** With no player online, a fresh world has
   no ticking chunks: `summon` reports success, and every selector afterwards reports "No entity was found".
   `forceload add 0 0` fixes it.
2. **`/tick freeze` before the world has generated deadlocks the server.** The forceload has to happen first,
   and the world has to be given a few seconds to generate before it is frozen.

The 26.4.1 gamerules are snake_case (`advance_time`, `spawn_mobs`, `random_tick_speed`, `fall_damage`), not
the camelCase names older versions used; the old names are rejected as "Incorrect argument for command".

Under this sandbox's 2 GB the server stalls partway through a sampling run, so the full trajectories
(free fall to landing, a slide, the jump arc, fall damage from several heights) are still to be captured.
The harness is written and works; it needs a machine with more memory, or a longer run, and it should write
its samples into `fixtures/` for the tests to compare against rather than into a table in this file.

## The model

- **Identity is a generational handle.** `EntityId` is a slot index plus the generation it was issued in, so a
  handle to a dead entity resolves to `None` instead of to whatever reused the slot.
- **The hot fields are struct-of-arrays.** Position, velocity, size and the collision flags are parallel
  arrays indexed by slot, because movement, collision and tracking read exactly those for every entity every
  tick. Everything else - health, timers, AI state - is per entity.
- **A tick is ordered and reproducible.** Movement, then the fall accumulator and the timers, then landing
  damage, then removal at the end of the pass, all in slot order. `a_tick_is_deterministic` runs the same
  world twice and compares.
- **Saving is the game's format.** `entity_to_nbt` and `entity_from_nbt` write and read the keys the game
  writes (`id`, `Pos`, `Motion`, `Rotation`, `Health`, `FallDistance`, `HurtTime`, `Fire`, `Air`, `OnGround`,
  `NoGravity`, `AbsorptionAmount`), so a world saved here is readable there.

## Next

1. Finish the physics oracle and commit its samples as a fixture; compare full trajectories, not one tick.
2. Spawning: the mob cap per category, the light and height rules, pack sizes, despawn distance.
3. Goals and AI: a selector with priorities and mutex flags, and the handful of goals that make a mob look
   alive (float, random stroll, look at player, melee attack).
4. Entity-to-entity collision, which needs the world's spatial index and belongs with it.
