#!/usr/bin/env bash
# Ask the vanilla server what a list of command lines parses to.
#
# The game's parser is the specification for our parser, and the only way to know what it does with a line
# is to give it the line. This script starts the official server, feeds it every line of
# crates/ds-command/tests/corpus.txt with a marker between them, and writes what came back to
# fixtures/vanilla-26.4.1/command-oracle.tsv - one row per line: the input, whether it parsed, the message,
# and the cursor the server put under the input.
#
# The fixtures are the game's own output and are not in the repository (see LICENSE). The jar is the
# official one, downloaded from Mojang's own manifest by CI or supplied by the caller; nothing is
# redistributed. Starting the server needs the EULA accepted, which the owner has allowed for this use
# (2026-12-30: "taip, visada leidžiu"); the acceptance is written into a throwaway directory and applies to
# this run alone.
#
# Usage: MC_SERVER_JAR=/path/to/server.jar bash scripts/command-oracle.sh [--accept-eula]

set -euo pipefail

work=${MC_WORK_DIR:-/tmp/deepslate-oracle}
root="$(cd "$(dirname "$0")/.." && pwd)"
corpus="$root/crates/ds-command/tests/corpus.txt"
out="$root/fixtures/vanilla-26.4.1/command-oracle.tsv"
java=${JAVA:-java}
jar=${MC_SERVER_JAR:-}

if [ -z "$jar" ] || [ ! -f "$jar" ]; then
    echo "no server jar given: set MC_SERVER_JAR to the official server jar for the target version" >&2
    exit 2
fi
if [ ! -f "$corpus" ]; then
    echo "no corpus at $corpus" >&2
    exit 2
fi

mkdir -p "$work" "$(dirname "$out")"
rm -rf "$work/world"
mkdir -p "$work/world"
echo "eula=true" > "$work/world/eula.txt"
cat > "$work/world/server.properties" <<'PROPERTIES'
level-seed=command-oracle
level-name=world
online-mode=false
view-distance=2
spawn-protection=0
max-players=1
sync-chunk-writes=true
PROPERTIES

# The markers are `say` lines: they always succeed, so a marker in the log is proof the server got that far,
# and everything between two markers belongs to the line between them.
(
cd "$work/world"
{
    sleep 20
    echo "gamerule sendCommandFeedback true"
    index=0
    while IFS= read -r line; do
        case "$line" in
            ''|'#'*) continue ;;
        esac
        echo "say MARKER-$index"
        echo "$line"
        index=$((index + 1))
    done < "$corpus"
    echo "say MARKER-END"
    sleep 3
    echo "stop"
} | "$java" -Xmx1G -jar "$jar" --nogui > "$work/server.log" 2>&1 || true
)

if [ ! -f "$work/server.log" ]; then
    echo "the server wrote no log" >&2
    exit 1
fi
if ! grep -q 'Done (' "$work/server.log"; then
    echo "the server never finished starting; see $work/server.log" >&2
    tail -20 "$work/server.log" >&2
    exit 1
fi

# Turn the log into the table. A parse failure is the only thing the server reports with the input echoed and
# a HERE marker under it, so a block with no marker parsed, and a block with one carries its message.
python3 - "$corpus" "$work/server.log" "$out" <<'PYTHON'
import re
import sys

corpus_path, log_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
lines = [
    line.rstrip("\n")
    for line in open(corpus_path, encoding="utf-8")
    if line.strip() and not line.lstrip().startswith("#")
]
log = open(log_path, encoding="utf-8", errors="replace").read().splitlines()

# Everything after the "[Server thread/INFO]: " prefix, which is where the game's own text starts.
def body(line):
    marker = "]: "
    index = line.find(marker)
    return line[index + len(marker):] if index >= 0 else line

blocks = {}
current = None
for line in log:
    text = body(line)
    match = re.search(r"MARKER-(\d+|END)", text)
    if match:
        current = match.group(1)
        blocks[current] = []
        continue
    if current is not None:
        blocks[current].append(text)

rows = []
for index, command in enumerate(lines):
    block = blocks.get(str(index), [])
    here = [i for i, text in enumerate(block) if text.endswith("<--[HERE]")]
    if not here:
        rows.append((command, "ok", "", ""))
        continue
    marker_at = here[0]
    message = block[marker_at - 1] if marker_at > 0 else ""
    # The console prefixes everything it prints, and shortens a long input from the front with "...".
    for prefix in ("System chat: ", "[Server] "):
        if message.startswith(prefix):
            message = message[len(prefix):]
    echoed = block[marker_at][: -len("<--[HERE]")]
    if echoed.startswith("System chat: "):
        echoed = echoed[len("System chat: "):]
    # The console's marker sits at the end of what it echoed, and the echo is truncated for long inputs, so
    # it is not the exception's cursor. Recorded only when the echo is the whole input, where the two agree.
    cursor = "" if echoed.startswith("...") or echoed != command else str(len(command))
    rows.append((command, "error", message, cursor))

with open(out_path, "w", encoding="utf-8") as handle:
    handle.write("# the vanilla server's own answer for each line of crates/ds-command/tests/corpus.txt\n")
    handle.write("# input\tverdict\tmessage\tcursor\n")
    for row in rows:
        handle.write("\t".join(row) + "\n")
print(f"wrote {len(rows)} rows to {out_path}")
PYTHON
