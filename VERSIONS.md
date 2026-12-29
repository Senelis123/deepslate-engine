# Which versions are supported, and what that word means

This is the answer to "do you support 1.21.4?" without a conversation. It is a policy, not a promise about
code that exists: today the engine targets one version and has not shipped. The point of writing it now is that
every later decision - which version to chase first, which to drop, what a plugin author can rely on - gets made
once, here, instead of per release.

## The tiers

| tier | how many | what it means |
|------|----------|---------------|
| **primary** | exactly one | The version the engine is built against. Its vanilla server is the reference for every parity test, its data is the one the tracker counts, and its protocol is the native one. A new primary is a release-sized decision. |
| **supported** | up to two | Also native, with their own generated data and their own test corpus. Supported means every parity gate runs against that version too. |
| **translated** | any number | A client of that version can play on a primary server through a translation layer. Evidence is a recorded session against that version's own client, not a claim. |
| **best effort** | any number | April Fools and snapshot builds. One entry each, never blocking a release, and a broken one is reported as broken rather than hidden. |
| **unsupported** | everything else | Named here so that "it did not work" is an answer rather than a mystery. |

A version is never "partly supported". Either its parity gates run or the row says what is missing.

## What "supported" requires

For a version to carry the word, all five of these exist and are checked in CI:

1. **A generated data set** from that version's official server jar: registries, packet ids, block states,
   commands, worldgen. Generated locally by `scripts/fetch-vanilla-fixtures.sh`, never redistributed.
2. **A world corpus** the official server wrote: at least one region of real terrain, with its heightmaps, used
   to test the chunk decoder and to compare our surface against the game's.
3. **A protocol check**: every packet id and field layout the server sends is compared against the generated
   ids, and a mismatch fails the build rather than logging a warning.
4. **A parity gate**: the same seed produces the same chunk bytes as vanilla, block for block, or the difference
   is listed in `known-differences.json` with a reason.
5. **A recorded client session**: a real client of that version connects, walks, breaks a block and sees the
   world update.

A version missing any of the five is `translated`, `best effort` or `unsupported`, and the row says which of the
five is missing.

## Adding a version

The order matters, because each step is the input to the next:

1. Pin the server jar and record its digest in the fetch script's environment, not in the repository.
2. Generate the data set. If a file the generator used to write is gone or renamed, that is the first thing to
   fix: a version that cannot describe itself cannot be tested.
3. Diff the registries and packet ids against the current primary. The diff is the work list, and its size is
   the honest estimate of the port.
4. Generate a world corpus and run the chunk decoder over it. The decoder failing on a new version is expected;
   what matters is that it fails loudly, naming the field, rather than producing plausible blocks.
5. Turn on the parity gates for that version. They will fail. Fix them in the order the surface comparison
   shows: surface first, then density, then carvers and features.
6. Only then does the row say `supported`.

Steps 3 to 5 are why a version costs what it costs, and the cost is not linear in the version number: a
protocol-only release is days, a world-format release is weeks, and a worldgen release is the expensive kind.

## Dropping a version

A version leaves `supported` when its client can no longer connect to a current client's world, or when keeping
it would require carrying two implementations of the same subsystem. Dropping is a release note, not a silent
removal: the row keeps its last evidence with a date, so an operator can see when it stopped and why.

## What a plugin author can rely on

- The plugin ABI is versioned separately from the game version. A plugin built against ABI `1.x` loads on every
  game version the engine supports, and the engine refuses to load one it cannot satisfy rather than failing at
  a random call.
- The game data a plugin can see (registries, block states, packet ids) is the primary version's, and the engine
  reports the version it is serving so a plugin can adapt.
- A version bump that changes the ABI is a major ABI bump, announced in the release notes with the migration.

## Today

| version | tier | notes |
|---------|------|-------|
| 26.4.1 | primary | the version the fixtures, the data set and every measurement in this repository refer to |
| anything else | unsupported | no data set, no corpus, no gate |

The first version to add is the current release at the time the engine first serves players, and the second is
whatever the majority of the servers we are compared against are running. Both are decisions for the owner, not
for the code.
