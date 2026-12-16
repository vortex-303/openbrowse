#!/usr/bin/env bash
# Print every tool registered in the OpenBrowse repo (name <TAB> description).
# Use after repo changes to diff against SKILL.md's tool map and keep it fresh.
# Usage: bash toolmap.sh [repo-path]
# Default: the repo this skill ships in (../.. relative to this script),
# falling back to ~/openbrowse when the skill is installed standalone.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="${1:-}"
if [ -z "$REPO" ]; then
  if [ -f "$HERE/../../src/browser.rs" ]; then
    REPO="$(cd "$HERE/../.." && pwd)"
  else
    REPO="$HOME/openbrowse"
  fi
fi
python3 - "$REPO/src/browser.rs" <<'PY'
import re, sys
src = open(sys.argv[1]).read()
pat = re.compile(r'tool\(\s*"([^"]+)",\s*"((?:[^"\\]|\\.)*)"', re.S)
rows = [(m.group(1), " ".join(m.group(2).split())) for m in pat.finditer(src)]
for name, desc in rows:
    print(f"{name}\t{desc}")
print(f"# {len(rows)} tools registered in {sys.argv[1]}", file=sys.stderr)
PY
