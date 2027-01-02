# Redstone

The redstone crate (`crates/ds-redstone`) and the harness that judges it (`crates/ds-redstone-oracle`).

## The shape of it

- `state` - block states with the property sets the game's own block report lists. A state the game
  cannot have cannot be built here.
- `world` - block storage, scheduled ticks, and the game's two update paths in the game's order:
  neighbour updates (west, east, down, up, north, south) and shape updates (west, east, north, south,
  down, up).
- `wire`, `torch`, `repeater`, `comparator`, `source`, `observer`, `piston` - one file per component.
- `scenario` - a circuit description that both this engine and the real server can run.

## How it is measured

`crates/ds-redstone/scenarios/*.json` are run twice: once through the engine, once on the official
26.4.1 server over RCON with the game frozen (`tick freeze`, then `tick step N` for every `step`). Each
probed position is read property by property, because the game has no command that prints a block
state. `crates/ds-redstone-oracle/tests/parity.rs` compares the two and fails on any difference.

```sh
DS_JAVA=/path/to/java DS_MC_JAR=/path/to/server-26.4.1.jar \
  cargo test -p ds-redstone-oracle --test parity -- --nocapture
```

A whole run is about ten seconds: the server starts, eight scenarios are applied and read, and it stops.

## Where it stands (2027-01-02, first measured run)

67 probed positions, 40 property differences. What the run says:

- **Wire power is exact.** An eight-block line fed by a block of redstone reads 15, 14, 13, 12, 11, 10,
  9, 8 on both engines, in both snapshots. The propagation, the one-level-per-block decay and the
  update cascade are right.
- **Wire shape is not, and it is most of what is left: 38 of the 40 differences are a connection
  property.** Two rules the engine has wrong, both read off the harness rather than guessed: the game
  gives a wire at the end of a line a `side` connection in the outward direction, pointing at air (a
  two-wire line reads `side` on both sides of both wires, while an isolated wire reads `none`), and the
  game connects wire to a torch or a lever beside it, which the engine's connection rule refuses. Seven
  of the differences are the other way round - the engine points at a repeater the game does not point
  at - which is the same rule from the other side.
- **Placement is not a neighbour update, and that is now a fixed difference.** A lamp placed next to a
  lit torch stays dark in the game, and a repeater placed in front of a wire that is already powered
  stays off, because the game sends neighbour updates to a placed block's neighbours and never to the
  block itself. The engine was lighting and switching both at placement; that is removed, and the unit
  tests say so in words.
- **Still unexplained: the repeater in `repeater-delay` never turned on in the game at all**, not even
  after six ticks with a wire reading 15 behind it, while the engine's did. That is the first thing the
  next run should chase, with a narrower scenario (a lever straight into a repeater, no wire), because
  it points at either the harness's circuit or a rule about a repeater's input that this engine has
  wrong.
- **Not implemented, and not claimed:** piston block movement (push, pull, the twelve-block limit,
  slime and honey), containers behind comparators, and observer change detection through the full
  snapshot path. `piston.rs` says so in its module documentation.

## Why the harness is worth its cost

The first run already changed the engine: the wire cascade read 14 on every wire until the engine
stopped counting a neighbouring wire's power as a full input, which is the game's `shouldSignal`
suppression. That bug was invisible in unit tests written from the same wrong belief; it took the
server to show it.
