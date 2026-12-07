#!/usr/bin/env bash
# Print the newest rows of the firmware's Azure log table: ./show-logs.sh [count]
# Reads TABLE_LINK (a SAS URL) from .env and never prints it.
set -euo pipefail
cd "$(dirname "$0")"
link=$(sed -nE 's/^(export +)?TABLE_LINK=["'\'']?([^"'\'' ]*).*/\2/p' .env | head -1)
[[ "$link" == https://*\?*sig=* ]] || { echo "TABLE_LINK in .env is not an https SAS URL" >&2; exit 1; }
origin=$(printf '%s' "$link" | sed -E 's#^(https://[^/?]+).*#\1#')

curl -sS --fail-with-body -G "$origin/ESP32logs?${link#*\?}" \
    --data-urlencode "\$top=${1:-50}" \
    --data-urlencode '$select=Time,Timestamp,Log' \
    -H 'Accept: application/json;odata=nometadata' \
    -H 'x-ms-version: 2019-02-02' |
    python3 -c '
import json, sys
rows = json.load(sys.stdin)["value"]
print(f"{len(rows)} row(s), newest first\n")
print(f"{"Time (UTC)":<25} Log")
for r in rows:
    print(f"{(r.get("Time") or r["Timestamp"] + " (arrived)")[:24]:<25} {r["Log"]}")
'
