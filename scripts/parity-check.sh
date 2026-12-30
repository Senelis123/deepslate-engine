#!/usr/bin/env bash
# Compare our density functions against the game's own, name by name, at fixed points.
#
# The game is the oracle: this compiles a small Java program (tools/parity/DensityParity.java, ours, not the
# game's) against the server jar the person running this supplied, asks the game's own registry for each named
# density function's value, and compares that with what our interpreter says.
#
# Nothing of the game's is redistributed: the jar is supplied, the classes are compiled into a scratch
# directory, and neither is committed.
#
# Usage: MC_SERVER_JAR=/path/to/server.jar bash scripts/parity-check.sh [world seed]
#
# The pack is generated from the same jar (scripts/fetch-vanilla-fixtures.sh --reports writes the data
# generator's output), so both sides are looking at the same version's data.
set -euo pipefail

version=26.4.1
work=${MC_PARITY_WORK_DIR:-/tmp/deepslate-parity}
root="$(cd "$(dirname "$0")/.." && pwd)"
seed=${1:-430752881}
java=${JAVA:-java}
javac=${JAVAC:-javac}

jar="${MC_SERVER_JAR:-}"
if [ -z "$jar" ] || [ ! -f "$jar" ]; then
    cat >&2 <<'USAGE'
no server jar given.

Obtain the official server jar for the version under test from Mojang's download page, then run:
    MC_SERVER_JAR=/path/to/server.jar bash scripts/parity-check.sh

The comparison needs the game's data as well as its code, so run this first if you have not:
    MC_SERVER_JAR=/path/to/server.jar bash scripts/fetch-vanilla-fixtures.sh --reports
USAGE
    exit 2
fi

mkdir -p "$work"
# The jar is a bundler: running it once unpacks the real server jar and its libraries into the working
# directory, which is what the oracle compiles and runs against.
if [ ! -d "$work/libraries" ]; then
    echo "--- unpacking the server jar (first run only)"
    ( cd "$work" && "$java" -DbundlerMainClass=net.minecraft.data.Main -jar "$jar" --reports ) \
        > "$work/unpack.log" 2>&1 || { tail -20 "$work/unpack.log"; exit 1; }
fi
server_jar=$(find "$work/versions" -name "server-*.jar" | head -1)
if [ -z "$server_jar" ]; then
    echo "the bundler did not unpack a server jar into $work/versions" >&2
    exit 1
fi
pack=$(find "$work" -type d -path '*data/minecraft/worldgen' | head -1)
if [ -z "$pack" ]; then
    echo "no generated data pack under $work; run scripts/fetch-vanilla-fixtures.sh --reports first" >&2
    exit 1
fi
classpath=$(find "$work/libraries" -name '*.jar' | paste -sd:):"$server_jar"

echo "--- compiling the oracle"
"$javac" -cp "$classpath" -d "$work/classes" "$root/tools/parity/DensityParity.java"

# Every named density function the pack defines, plus the router's own outputs, which are not files.
names="$work/names.txt"
: > "$names"
(cd "$pack/density_function" && find . -name '*.json' | sed 's|^\./||; s|\.json$||' | sed 's|^|minecraft:|' | sort) >> "$names"
python3 - "$pack/noise_settings/overworld.json" >> "$names" <<'PY'
import json, sys
settings = json.load(open(sys.argv[1]))
for name in sorted(settings["noise_router"]):
    value = settings["noise_router"][name]
    if isinstance(value, str):
        print(value)
PY

echo "--- asking the game"
# Run from the scratch directory: the game's classes write a log of their output, and that log is the game's,
# so it belongs beside the scratch classes and not in the repository.
( cd "$work" && "$java" -cp "$classpath:$work/classes" DensityParity "$seed" "$names" 2>/dev/null ) \
    | sed 's/.*\[STDOUT\]: //' > "$work/game.txt"

echo "--- asking ours"
(cd "$root" && cargo run -q --release -p ds-worldgen-vanilla --example density-parity -- "$pack" "$seed") \
    > "$work/ours.txt"

python3 - "$work/game.txt" "$work/ours.txt" <<'PY'
import sys

def parse(path):
    table = {}
    for line in open(path):
        line = line.strip()
        if not line or line.startswith("router:"):
            continue
        parts = line.split()
        table[parts[0]] = parts[1:]
    return table

game = parse(sys.argv[1])
ours = parse(sys.argv[2])
tolerance = 1e-5
matched = []
differing = []
for name, values in game.items():
    if name not in ours:
        differing.append((name, "not in our pack", values, None))
        continue
    mine = ours[name]
    game_error = any(value.startswith("error") for value in values)
    our_error = any(value.startswith("error") for value in mine)
    if game_error or our_error:
        if game_error != our_error:
            differing.append((name, "error mismatch", values, mine))
        continue
    try:
        worst = max(abs(float(a) - float(b)) for a, b in zip(values, mine))
    except ValueError:
        differing.append((name, "unreadable value", values, mine))
        continue
    if worst > tolerance:
        differing.append((name, f"max difference {worst:.3g}", values, mine))
    else:
        matched.append(name)

print(f"matched {len(matched)}, differing {len(differing)}")
for name, note, values, mine in differing:
    print(f"  {name}: {note}")
    print(f"    game {values}")
    print(f"    ours {mine}")
sys.exit(0 if not differing else 1)
PY
