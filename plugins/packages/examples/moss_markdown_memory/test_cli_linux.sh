#!/usr/bin/env bash
# Exercise the packaged CLI and example in a fresh, disconnected container.
# Both arguments are local. The image must already include bash, Python and D-Bus.
set -euo pipefail
if [[ $# != 2 ]]; then
  echo 'Usage: bash test_cli_linux.sh /path/to/operit2 local-image' >&2
  exit 2
fi
binary=$(realpath "$1")
sample=$(cd "$(dirname "$0")" && pwd -P)
test -f "$binary" && test -x "$binary"
docker run --pull never --rm -i --network none \
  --mount "type=bind,src=$binary,dst=/opt/operit2,readonly" \
  --mount "type=bind,src=$sample/server.py,dst=/opt/server.py,readonly" \
  --entrypoint dbus-run-session "$2" -- bash -s <<'SMOKE'
set -euo pipefail
export HOME
HOME=$(mktemp -d)
cd "$HOME"
mkdir notes
printf '# Test\n\nTurtlepond: alpine-wren-196.\n' > notes/sample.md
op=/opt/operit2
"$op" gateway start --activate-current --no-listen >/dev/null
trap '"$op" gateway stop --json >/dev/null' EXIT
moss() { "$op" cli --json extension moss "$@"; }
"$op" cli mcp local-set moss-md-qa -- "$(command -v python3)" -I -B /opt/server.py --notes "$PWD/notes"
"$op" cli mcp start moss-md-qa
moss configure moss-memory on auto moss-md-qa --yes >/dev/null
moss probe moss-memory | python3 -c 'import sys,json
nodes=json.load(sys.stdin)["devices"]
assert len(nodes)==1 and nodes[0]["available"], nodes'
"$op" cli approval full
moss query moss-memory Turtlepond | python3 -c 'import sys,json
answer=json.load(sys.stdin)
assert answer["method"]=="moss_recall",answer
hits=json.loads(answer["text"])["matches"]
assert hits==[{"file":"sample.md","line":3,"excerpt":"Turtlepond: alpine-wren-196."}],hits'
deny() {
  if moss query moss-memory Turtlepond > result.json; then
    echo 'Unexpected success after disabling access' >&2
    exit 1
  fi
  python3 -c 'import json
with open("result.json") as f: response=json.load(f)
assert response["error"] and "alpine-wren" not in str(response),response'
}
"$op" cli approval disabled
deny
"$op" cli approval full
moss configure moss-memory off auto - --yes >/dev/null
deny
"$op" cli mcp kill moss-md-qa
"$op" cli mcp remove moss-md-qa
echo 'MOSS Markdown query and both denial checks passed.'
SMOKE
