#!/usr/bin/env bash
# Build with the settings file and flash: ./flash-mode.sh <diagnostic|door|open> [espflash args]
# Settings are compiled into the firmware; none are printed.
set -euo pipefail
cd "$(dirname "$0")"
mode="${1:?usage: ./flash-mode.sh <diagnostic|door|open> [espflash args]}"
shift
. ~/export-esp.sh >/dev/null
set -a
. ./.env
set +a
FIRMWARE_MODE="$mode" cargo build --release
d=target/xtensa-esp32-espidf/release
for try in 1 2; do
    espflash flash --non-interactive --bootloader "$d/bootloader.bin" \
        --partition-table partitions.csv "$@" "$d/door-esp32-firmware" && exit 0
    echo "Flash try $try failed" >&2
done
exit 1
