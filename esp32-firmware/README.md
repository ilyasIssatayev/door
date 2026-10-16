# door-esp32-firmware

ESP32 + SIM7600/A7670 that acts as the "resident phone" the building intercom
calls. It is the only thing that physically opens the door.

## Call flow

1. Intercom calls the SIM → modem reports `+CLIP` with the caller number.
2. Caller isn't `INTERCOM_NUMBER` → hang up immediately.
3. Otherwise the call is **left ringing** while the ESP32 long-polls the
   backend's `POST /device/awaitOpen` (the backend waits up to 30 s for a
   client to arm the door).
4. `open: true` → answer (`ATA`), send DTMF `1*` (`AT+VTS`), hang up.
   `open: false`, backend unreachable, or any error → decline (`AT+CHUP`).

The door fails closed: no backend answer means no open.

## One-time toolchain setup

```bash
cargo install espup espflash ldproxy
espup install
source ~/export-esp.sh   # every new shell, or add to your profile
```

## Build / flash

All configuration is compiled in from env vars. Don't commit them; the
intercom number is PII and the token is a secret.

```bash
export WIFI_SSID=...
export WIFI_PASS=...
export BACKEND_URL=https://<your-app>.azurecontainerapps.io
export DEVICE_TOKEN=...          # same value as the backend's DEVICE_TOKEN
export INTERCOM_NUMBER=...       # as the intercom shows up in caller ID, e.g. +15551234567
cargo build --release
espflash flash --monitor target/xtensa-esp32-espidf/release/door-esp32-firmware
```

## Wiring

- GPIO17 (UART1 TX) → SIM7600 RX
- GPIO16 (UART1 RX) ← SIM7600 TX
- Common GND. Power the SIM7600 from its own supply that can handle 2 A bursts,
  not the ESP32's 3.3 V rail.

## Verify on hardware

Not yet compiled against the esp toolchain or tested on a device. Check:

- `AT+VTS="1"` syntax and tone length on your module firmware. Some
  SIM7600/A7670 builds want `AT+VTS=1` unquoted, or a duration argument.
- How long your intercom keeps ringing before giving up. If it's under 30 s,
  late arms will miss the call.
- The exact number format in `+CLIP` (local vs international). The comparison
  ignores `+`/spaces/dashes but not country-code differences.
- VoLTE voice is enabled on your carrier/SIM for the LTE modules.
