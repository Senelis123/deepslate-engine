#!/usr/bin/env bash
# Dump the game's own entity type data into fixtures/vanilla-26.4.1/entity-types.txt.
#
# The dump is the game's own output - every type's protocol id, size, spawn category and default attribute
# values, read from `BuiltInRegistries.ENTITY_TYPE` and `DefaultAttributes` in a real jar - so like the other
# fixtures it is generated here and not committed.
#
# Usage: MC_SERVER_JAR=/path/to/server.jar bash scripts/fetch-entity-data.sh
set -euo pipefail

work=${MC_ENTITY_WORK_DIR:-/tmp/deepslate-entity}
root="$(cd "$(dirname "$0")/.." && pwd)"
fixtures="$root/fixtures/vanilla-26.4.1"
java=${JAVA:-java}
javac=${JAVAC:-javac}
jar="${MC_SERVER_JAR:-}"

if [ -z "$jar" ] || [ ! -f "$jar" ]; then
    cat >&2 <<'USAGE'
no server jar given.

Obtain the official server jar for the version under test from Mojang's download page, then run:
    MC_SERVER_JAR=/path/to/server.jar bash scripts/fetch-entity-data.sh

The jar must be run with the Java version the game itself needs (25 for 26.4.1); set JAVA and JAVAC if the
ones on the path are older.
USAGE
    exit 2
fi

mkdir -p "$work" "$fixtures"
# The jar is a bundler: running the data generator once unpacks the real server jar and its libraries, which
# is what the probe compiles and runs against.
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
classpath=$(find "$work/libraries" -name '*.jar' | paste -sd:):"$server_jar"

echo "--- compiling the probe"
"$javac" -cp "$classpath" -d "$work/classes" "$root/tools/entity/EntityProbe.java"

echo "--- asking the game"
( cd "$work" && "$java" -cp "$classpath:$work/classes" EntityProbe 2>/dev/null ) \
    | sed 's/.*\[STDOUT\]: //' > "$fixtures/entity-types.txt"

lines=$(grep -c '^entity' "$fixtures/entity-types.txt" || true)
echo "wrote $fixtures/entity-types.txt: $lines entity types"
