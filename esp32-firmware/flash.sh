#!/usr/bin/env bash
# Flash the already-built release firmware and its matching ESP-IDF boot files.
set -euo pipefail
cd "$(dirname "$0")"
firmware_dir="target/xtensa-esp32-espidf/release"
for file in "$firmware_dir/door-esp32-firmware" "$firmware_dir/bootloader.bin" partitions.csv; do
    if [[ ! -f "$file" ]]; then
        printf 'Missing %s. Build first: FIRMWARE_MODE=diagnostic cargo build --release\n' "$file" >&2
        exit 1
    fi
done
exec espflash flash --monitor \
    --bootloader "$firmware_dir/bootloader.bin" \
    --partition-table partitions.csv \
    "$@" "$firmware_dir/door-esp32-firmware"
