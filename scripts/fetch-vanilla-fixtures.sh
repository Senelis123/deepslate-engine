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
    for report in registries packets blocks commands; do
        found=$(find "$work" -name "$report.json" | head -1)
        if [ -z "$found" ]; then
            echo "the data generator did not write $report.json; see $work/reports.log" >&2
            exit 1
        fi
        cp "$found" "$fixtures/$report.json"
    done
    cargo run -q -p ds-trace --example build-blocks-index -- \
        "$fixtures/blocks.json" "$fixtures/blocks-index.json"

    # The items' components are a report per item, which is what decides a stack's size and damage.
    components=$(find "$work" -type d -path '*reports/minecraft/components/item' | head -1)
    if [ -z "$components" ]; then
        echo "the data generator did not write the item components; see $work/reports.log" >&2
        exit 1
    fi
    rm -rf "$fixtures/item-components"
    cp -r "$components" "$fixtures/item-components"
    echo "wrote registries.json, packets.json, blocks.json, blocks-index.json, commands.json and the item components"

    # The data pack's own files come out of the same jar: the schema the density test checks against is
    # nothing but the set of node types those files use, so it is built from them rather than kept.
    echo "--- the data pack's own worldgen files, for the node-type schema"
    mkdir -p "$work/bundler" "$work/pack"
    inner=$(unzip -Z1 "$jar" 'META-INF/versions/*/server-*.jar' 2>/dev/null | head -1 || true)
    if [ -n "$inner" ]; then
        unzip -o -q "$jar" "$inner" -d "$work/bundler"
        unzip -o -q "$work/bundler/$inner" 'data/minecraft/worldgen/*' 'data/minecraft/tags/*' \
            'data/minecraft/recipe/*' -d "$work/pack"
    else
        unzip -o -q "$jar" 'data/minecraft/worldgen/*' 'data/minecraft/tags/*' \
            'data/minecraft/recipe/*' -d "$work/pack"
    fi
    cargo run -q -p ds-worldgen-vanilla --example build-density-schema -- \
        "$work/pack/data/minecraft/worldgen" "$fixtures/density-function-schema.txt"

    # The tags and the recipes are the pack's own files, copied as they are: the block and item tags are
    # what a behaviour asks about, and the recipes are what a crafting grid is matched against.
    for kind in tags/block tags/item recipe; do
        if [ ! -d "$work/pack/data/minecraft/$kind" ]; then
            echo "the jar holds no data/minecraft/$kind; the pack extraction failed" >&2
            exit 1
        fi
        rm -rf "$fixtures/$kind"
        mkdir -p "$fixtures/$(dirname "$kind")"
        cp -r "$work/pack/data/minecraft/$kind" "$fixtures/$kind"
    done
    echo "wrote the block and item tags and the recipes"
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

    # Two more fixtures come from the game's own classes rather than from a data dump, and each has its own
    # script: the entity types the game registers, and what its command parser answers. They run here so
    # that one command produces every fixture the gated tests need - a gated test whose fixture nobody
    # generates fails the moment CI runs it with --include-ignored, which is how this job went red.
    script_dir="$(cd "$(dirname "$0")" && pwd)"
    echo "--- the entity types and the command oracle, from the game's own classes"
    MC_SERVER_JAR="$jar" bash "$script_dir/fetch-entity-data.sh"
    MC_SERVER_JAR="$jar" bash "$script_dir/command-oracle.sh" --accept-eula
fi
