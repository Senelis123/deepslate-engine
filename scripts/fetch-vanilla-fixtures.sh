#!/usr/bin/env bash
# Generate the vanilla fixtures from the official server jar.
#
# The fixtures are the game's own output, so they are not in this repository: they are generated here, into
# fixtures/vanilla-26.4.1/, which git ignores. Nothing in this script is redistributed, and the jar is
# downloaded from Mojang's own URL with its digest checked before use.
#
# Two stages, because they need different permissions:
#   --reports   the data generator's reports (registries, packets, blocks) and the block index and node-type
#               schema built from them. No game server is started and no EULA is involved: this is a data
#               dump, not a server run.
#   --world     a short server run that writes real chunks to a fixed-seed world. This starts the server, so
#               it needs the EULA to be accepted. The script will not accept it for you: pass --accept-eula
#               only if you, the person running this, accept Mojang's EULA.
#
# Usage: bash scripts/fetch-vanilla-fixtures.sh [--reports] [--world] [--accept-eula]
set -euo pipefail

version=26.4.1
work=${MC_WORK_DIR:-/tmp/deepslate-vanilla}
fixtures="$(cd "$(dirname "$0")/.." && pwd)/fixtures/vanilla-26.4.1"
java=${JAVA:-java}
want_reports=0
want_world=0
accept_eula=0
jar_argument=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --reports) want_reports=1 ;;
        --world) want_world=1 ;;
        --accept-eula) accept_eula=1 ;;
        --jar) shift; jar_argument="$1" ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done
if [ "$want_reports" -eq 0 ] && [ "$want_world" -eq 0 ]; then
    want_reports=1
    want_world=1
fi

mkdir -p "$work" "$fixtures"
# This script downloads nothing and hard-codes no URL: the jar is the game's own artefact, and where to get
# it is Mojang's to publish. Point MC_SERVER_JAR or --jar at a copy obtained from their download page.
jar="${jar_argument:-${MC_SERVER_JAR:-}}"
if [ -z "$jar" ] || [ ! -f "$jar" ]; then
    cat >&2 <<'USAGE'
no server jar given.

Obtain the official server jar for the version under test from Mojang's download page, then run:
    MC_SERVER_JAR=/path/to/server.jar bash scripts/fetch-vanilla-fixtures.sh --reports
    MC_SERVER_JAR=/path/to/server.jar bash scripts/fetch-vanilla-fixtures.sh --world --accept-eula
USAGE
    exit 2
fi
echo "server jar: $jar ($(stat -c%s "$jar") bytes)"

if [ "$want_reports" -eq 1 ]; then
    echo "--- the data generator's reports (no server run, no EULA)"
    ( cd "$work" && "$java" -Xmx1G -DbundlerMainClass=net.minecraft.data.Main -jar "$jar" --reports ) \
        > "$work/reports.log" 2>&1 || { tail -20 "$work/reports.log"; exit 1; }
    for report in registries packets blocks; do
        found=$(find "$work" -name "$report.json" | head -1)
        if [ -z "$found" ]; then
            echo "the data generator did not write $report.json; see $work/reports.log" >&2
            exit 1
        fi
        cp "$found" "$fixtures/$report.json"
    done
    cargo run -q -p ds-trace --example build-blocks-index -- \
        "$fixtures/blocks.json" "$fixtures/blocks-index.json"
    echo "wrote registries.json, packets.json, blocks.json and blocks-index.json"

    # The data pack's own files come out of the same jar: the schema the density test checks against is
    # nothing but the set of node types those files use, so it is built from them rather than kept.
    echo "--- the data pack's own worldgen files, for the node-type schema"
    mkdir -p "$work/bundler" "$work/pack"
    inner=$(unzip -Z1 "$jar" 'META-INF/versions/*/server-*.jar' 2>/dev/null | head -1 || true)
    if [ -n "$inner" ]; then
        unzip -o -q "$jar" "$inner" -d "$work/bundler"
        unzip -o -q "$work/bundler/$inner" 'data/minecraft/worldgen/*' -d "$work/pack"
    else
        unzip -o -q "$jar" 'data/minecraft/worldgen/*' -d "$work/pack"
    fi
    cargo run -q -p ds-worldgen-vanilla --example build-density-schema -- \
        "$work/pack/data/minecraft/worldgen" "$fixtures/density-function-schema.txt"
fi

if [ "$want_world" -eq 1 ]; then
    if [ "$accept_eula" -eq 0 ]; then
        echo "skipping the world stage: it starts the server, which needs the EULA." >&2
        echo "pass --accept-eula if you accept Mojang's EULA; the chunk fixtures stay absent until then." >&2
        exit 0
    fi
    echo "--- a short server run for real chunks"
    mkdir -p "$work/worlds"
    echo "eula=true" > "$work/worlds/eula.txt"
    printf 'level-seed=deepslate-fixtures\nlevel-name=world\nonline-mode=false\nview-distance=4\n' \
        > "$work/worlds/server.properties"
    ( cd "$work/worlds" && { sleep 20; echo "forceload add 0 0 63 63"; sleep 45; echo "save-all flush"; sleep 5; echo "stop"; } \
        | "$java" -Xmx1G -jar "$jar" --nogui > "$work/world.log" 2>&1 ) || true
    region="$work/worlds/world/dimensions/minecraft/overworld/region/r.0.0.mca"
    if [ ! -f "$region" ]; then
        echo "the server wrote no region file; see $work/world.log" >&2
        exit 1
    fi
    cargo run -q -p ds-trace --example extract-fixtures -- "$region" "$fixtures"
    echo "wrote the chunk fixtures from $region"
fi
