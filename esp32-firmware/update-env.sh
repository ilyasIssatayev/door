#!/usr/bin/env bash
# Put the current DEVICE_TOKEN (from ~/doorbital-tokens.txt), BACKEND_URL and
# INTERCOM_NUMBER=* into .env, replacing any existing lines. Prints no values.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
tokens="$HOME/doorbital-tokens.txt"
dt=$(sed -nE 's/^DEVICE_TOKEN for the ESP32: ([0-9a-f]{64})$/\1/p' "$tokens")
[[ ${#dt} -eq 64 ]] || { echo "No DEVICE_TOKEN found in $tokens" >&2; exit 1; }
touch .env
tmp=$(mktemp .env.XXXXXX)
grep -vE '^(export +)?(DEVICE_TOKEN|BACKEND_URL|INTERCOM_NUMBER)=' .env > "$tmp" || true
printf 'BACKEND_URL=https://door-backend.ashywater-2b5130df.westeurope.azurecontainerapps.io\nDEVICE_TOKEN=%s\nINTERCOM_NUMBER=*\n' "$dt" >> "$tmp"
mv "$tmp" .env
echo ".env updated: BACKEND_URL, DEVICE_TOKEN, INTERCOM_NUMBER=*"
