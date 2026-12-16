#!/usr/bin/env bash
# Print every tool registered in the OpenBrowse repo (name <TAB> description).
# Use after repo changes to diff against the skill and keep it fresh.
# Usage: bash toolmap.sh [repo-path] [out-file]
#   repo-path: default = the repo this skill ships in (../../.. relative to
#              this script: scripts -> openbrowse -> skills -> repo), falling
#              back to ~/openbrowse when installed standalone.
#   out-file:  when given, writes references/tool-map.md (with header) instead
#              of printing to stdout.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="${1:-}"
OUT="${2:-}"
if [ -z "$REPO" ]; then
  if [ -f "$HERE/../../../src/browser.rs" ]; then
    REPO="$(cd "$HERE/../../.." && pwd)"
  else
    REPO="$HOME/openbrowse"
  fi
fi
emit() {
  python3 - "$REPO/src/browser.rs" <<'PY'
import re, sys
src = open(sys.argv[1]).read()
pat = re.compile(r'tool\(\s*"([^"]+)",\s*"((?:[^"\\]|\\.)*)"', re.S)
rows = [(m.group(1), " ".join(m.group(2).split())) for m in pat.finditer(src)]
for name, desc in rows:
    print(f"- `{name}` — {desc}")
print(f"<!-- {len(rows)} tools registered in {sys.argv[1]} -->", file=sys.stderr)
PY
}
if [ -n "$OUT" ]; then
  mkdir -p "$(dirname "$OUT")"
  { echo "# OpenBrowse tool map"; echo; echo "Generated from the binary's tool registrations — do not edit by hand."; echo; emit; } > "$OUT"
  echo "wrote $OUT"
else
  emit
fi
