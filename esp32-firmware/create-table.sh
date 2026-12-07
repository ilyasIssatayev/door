#!/usr/bin/env bash
# Create the Azure table the firmware logs to, using TABLE_LINK (a SAS URL) from .env.
# Prints only HTTP status and Azure error codes, never the link or its token.
set -euo pipefail
cd "$(dirname "$0")"
# Read the value instead of sourcing: an unquoted SAS URL's "&"s break `source`.
link=$(sed -nE 's/^(export +)?TABLE_LINK=["'\'']?([^"'\'' ]*).*/\2/p' .env | head -1)
if [[ -z "$link" ]]; then
    # Explain the line's shape without revealing its value.
    echo "TABLE_LINK is empty after loading .env. It must be one line: TABLE_LINK=https://..." >&2
    grep -n 'TABLE_LINK' .env | sed -E 's/^([0-9]+):.*TABLE_LINK(.?).*/  line \1: name followed by "\2"/' >&2 || true
    echo "  lines starting with https: $(grep -c '^ *https' .env || true)" >&2
    exit 1
fi
table="${1:-ESP32logs}"

[[ "$link" == https://* ]] || { echo "TABLE_LINK must start with https://" >&2; exit 1; }
[[ "$link" == *\?* && "$link" == *sig=* ]] || { echo "TABLE_LINK has no SAS token (?sv=...&sig=...)" >&2; exit 1; }
origin=$(printf '%s' "$link" | sed -E 's#^(https://[^/?]+).*#\1#')
sas=${link#*\?}
body=$(mktemp)
trap 'rm -f "$body"' EXIT

azure() { # method path json -> prints HTTP status; response body in $body
    curl -sS -o "$body" -w '%{http_code}' -X "$1" "$origin/$2?$sas" \
        -H 'Content-Type: application/json' \
        -H 'Accept: application/json;odata=nometadata' \
        -H 'x-ms-version: 2019-02-02' \
        -H 'Prefer: return-no-content' \
        --data "$3"
}
error_code() { grep -oE '"code" *: *"[^"]+"' "$body" | head -1 | sed -E 's/.*"([^"]+)"$/\1/'; }

status=$(azure POST Tables "{\"TableName\":\"$table\"}")
case "$status" in
    201 | 204) echo "Created table $table" ;;
    409) echo "Table $table already exists" ;;
    *) echo "Create table failed: HTTP $status $(error_code)" >&2; exit 1 ;;
esac

now=$(date -u +%Y-%m-%dT%H:%M:%S.000Z)
row_key=$(printf '%013d-setup' $((9999999999999 - $(date +%s) * 1000)))
status=$(azure POST "$table" \
    "{\"PartitionKey\":\"door\",\"RowKey\":\"$row_key\",\"Time\":\"$now\",\"Time@odata.type\":\"Edm.DateTime\",\"Log\":\"Log table ready\"}")
case "$status" in
    201 | 204) echo "Wrote test row to $table" ;;
    *) echo "Test row failed: HTTP $status $(error_code)" >&2; exit 1 ;;
esac
