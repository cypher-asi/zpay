#!/usr/bin/env bash
# Read-only post-deploy check: GET <base-url>/health must answer 200 with
# {"status": "ok"}; the commit it reports is printed, and so is `database`,
# what the function's startup check found in schema zpay ("ok" or the
# problem; a problem is printed as a warning, not a failure). /health runs no
# query and has no side effects, so it is safe against production. Retries
# cover alias propagation right after a deploy.
#
# Usage: scripts/check-vercel-health.sh https://<production-host>
set -euo pipefail

base="${1:-}"
case "$base" in
  https://*) ;;
  *) echo "usage: $0 https://<production-host>" >&2; exit 2 ;;
esac
url="${base%/}/health"

body="$(curl --fail --silent --show-error --location --proto '=https' \
  --max-time 15 --retry 6 --retry-delay 10 --retry-all-errors "$url")" || {
  echo "error: GET $url did not return 2xx" >&2
  exit 1
}

printf '%s' "$body" | python3 -c '
import json, sys
url = sys.argv[1]
try:
    body = json.load(sys.stdin)
    status = body.get("status")
except (ValueError, AttributeError):
    sys.exit(f"error: GET {url} did not return a JSON object")
if status != "ok":
    sys.exit(f"error: GET {url} returned status {status!r}, expected \"ok\"")
commit = body.get("commit")
if not (isinstance(commit, str) and len(commit) == 40 and set(commit) <= set("0123456789abcdef")):
    commit = "not reported"
database = body.get("database")
if not isinstance(database, str):
    database = "not reported"
# One line, so the text cannot start a workflow command of its own.
database = " ".join(database.split())
print(f"health: GET {url} -> 200, status ok, commit {commit}, database {database}")
if database not in ("ok", "not reported"):
    print(f"::warning::zpay cannot use its tables: {database}")
' "$url"
