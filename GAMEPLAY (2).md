# Blocks and items: the state space, the tags, and what a stack does

This is the layer a world is made of and a container is filled with. It is data-first on purpose: every
number below comes from the game's own reports and data pack - `blocks.json`, `registries.json`, the item
component reports, the tag files and the recipe files - and the tests compare our reading of them against
the files rather than against a wiki.

## The block state space

A block is not a name. `minecraft:oak_log` is three states, `minecraft:water` sixteen, `minecraft:note_block`
1350, and the game numbers all 37,840 of them in one dense space from zero. That number is the identity a
chunk palette stores and the protocol sends, so the registry owns it: `ds-block` builds it from the report
and refuses a report that does not add up.

| what | number | how it is checked |
| --- | --- | --- |
| blocks | 1311 | registry size against the block registry |
| states | 37,840 | the sum of every block's states, and the state space's own length |
| protocol ids | dense 0..1310 | every block's id equals its position, `minecraft:air` is zero |
| state ids | dense 0..37,839 | every block's first state follows the previous block's last |
| blocks with no properties | 408 | their states write their name alone |
| properties | 2,382 | 1,144 boolean, 147 integer, 1,091 enumerated |
| integer properties | contiguous | every one runs from its minimum to its maximum with no gap |

**The numbering is the properties' cartesian product, with the last property varying fastest.** That is not
an assumption the code makes and hopes holds: the report lists every state with its id, and the loader
recomputes the id from the property values and refuses the block if the two disagree. It holds for all
1,311 blocks, which is what makes a palette index and a state id the same number in both directions.

The text form round-trips for every state: `minecraft:oak_slab[type=bottom,waterlogged=false]` parses back
to the same id, 37,840 out of 37,840. Properties are written in name order, which is the order the game
writes them in.

Two properties are read as types rather than strings - a `true`/`false` list is a boolean and a run of
integers is an integer with a range - so a caller that wants "level 7" gets an `i32` without re-parsing.

## The tags

A behaviour rarely asks "is this block stone". It asks whether the block is replaceable, or mineable with a
pickaxe, or a plank. Those are tags, and a tag is a closure: `#minecraft:planks` holds thirteen blocks, some
of which arrive through other tags. `ds-tag` follows the references, refuses a cycle, and reports references
to tags no file defines.

| what | number |
| --- | --- |
| block tags | 318 |
| memberships across them | 15,203 |
| references to a tag the pack does not define | 0 |
| tag members that are not blocks | 0 |
| item tags | 241 |

The figures were computed twice - once by this crate, once by a throwaway script over the same files - so the
test is a comparison of two implementations rather than a record of what ours produced.

## Items

An item is an id and a set of components, and in this version the components are the game's own data: 1,686
items, one component document each.

| what | number |
| --- | --- |
| items | 1,686, ids dense from zero, `minecraft:air` at zero |
| stack size 64 / 16 / 1 | 1,368 / 69 / 249 |
| items that take damage | 84 |
| foods | 44 |
| tools | 38 |
| equippable | 84 |
| items with a use remainder | 7 |

So the number a container needs - how many fit in one slot - is read per item rather than assumed: an ender
pearl stacks to 16, a pickaxe to 1, a bucket to 1, a golden apple to 64.

## Stacks and inventories

A stack is an item, a count and its damage, and the empty stack is air with a count of zero - the game's own
representation, kept so a slot always holds a stack rather than an option. Two stacks merge only when the
item and the damage match, and never past the item's own maximum.

Adding to an inventory is two passes in a fixed order, because the order is what a player sees: every
existing stack of the same item is topped up first, and only then does the item go into empty slots. A full
inventory returns the whole stack instead of losing it.

## Crafting

The data pack holds 2,107 recipes in 22 types. The two that a crafting grid is matched against are the
shaped recipe (848) and the shapeless one (375); the rest are smelting, stonecutting, brewing, smithing, the
special crafters and so on, and each is a different mechanic that this crate counts and names but does not
pretend to match.

Matching is checked against the game's own data rather than against hand-written examples:

- every ingredient names an item that exists, or a tag that exists (3,584 item references, 136 tag
  references, none unknown);
- every result is an item that exists;
- every one of the 848 shaped recipes matches a grid built from its own pattern, which exercises the offset
  arithmetic, the mirroring and the rule that every cell outside the pattern must be empty;
- every one of the 375 shapeless recipes matches a grid of its own ingredients.

The rules implemented are the ones the game applies: the pattern is slid over the grid, the grid must hold
nothing outside it, and the pattern is tried mirrored as well as written. **The mirroring and the
"nothing outside the pattern" rule are implemented to the game's algorithm but not yet verified against the
game's own code** - the next evidence step for this lane is to run the game's recipe matching as an oracle
over a set of grids, the way the worldgen lanes run the game's climate sampler.

## What this layer does not do yet

- Block behaviours: placement and its state derivation (stairs, slabs, doors, logs, waterlogging), breaking
  and drops, interaction, fluid flow, falling blocks. The state identity and the tags are the inputs those
  need, and both are in place.
- Block entities and containers with their menu sizes; the item component report gives a container's default
  contents, not its slot count.
- The recipe types other than shaped and shapeless crafting.
- Loot tables, which is where a block's drops actually come from.
