# door-esp32-firmware

Rust firmware for the photographed ESP32 DevKit, A7670E breakout and 128×64 I²C
SSD1306 OLED. It starts in **diagnostic mode**, without Wi-Fi or backend secrets,
so you can check the wiring and receive test calls first.

## Wiring

Disconnect power while wiring. Keep the modem powered through its own USB port
using a regulated **5 V, 2 A or greater** charger and a short cable. Power the
ESP32 through its USB port. With USB powering the modem, leave its **V** pin
disconnected.

| Modem header | ESP32 header |
|---|---|
| R (modem RX) | TX2 / GPIO17 |
| T (modem TX) | RX2 / GPIO16 |
| G (ground) | GND |
| V, K, S | Leave disconnected for this setup |

The matching AND breakout provides 3.3 V UART level conversion. This wiring is
for that breakout, not a bare A7670E module with 1.8 V signals.

| OLED header | ESP32 header |
|---|---|
| GND | GND |
| VDD | 3V3 |
| SCK / SCL | D22 / GPIO22 |
| SDA | D21 / GPIO21 |

The OLED uses address `0x3C`. Attach the cellular antenna to **LTE/MAIN** and
insert a voice-enabled SIM in **SIM1** before powering up. Calls over LTE also
require compatible modem firmware and carrier VoLTE provisioning. UART/network
registration alone does not prove voice service works.

## Diagnostic mode: first test

The firmware initializes the modem at **115200 baud, 8N1**, disables automatic
answering and UART sleep, and routes unsolicited call indications to UART.
It retries modem startup if the charger is connected later than the ESP32.

Every 30 seconds while idle it checks SIM status, signal quality, GSM/LTE
registration and serving-network information. The OLED shows a status header
and five scrolling log rows; long messages wrap. The header distinguishes
SIM problems, network search, ringing, connected calls and errors. Detailed AT
commands/responses and application logs also appear on the ESP32 USB console.

Call the SIM's number from your phone. You should see `RING` and `+CLIP` with
the caller number. Type a command in the ESP32 serial monitor and press Enter:

| Command | Action |
|---|---|
| `status` | Run SIM/signal/network checks immediately |
| `answer` | Answer a ringing voice call (diagnostic mode only) |
| `hangup` | Reject a ringing call or end an active call |
| `retry` | Reinitialize the modem; ends any existing call |
| `help` | Print commands |

Diagnostic mode **never sends door-release tones**. Unanswered calls are
declined after 20 seconds. No microphone or speaker is needed to test answering
or caller ID; hearing and speaking would require additional audio hardware.
Caller numbers are visible in the local OLED/USB logs.

An idle UART read timeout is normal and does not restart initialization. If
`AT+CPIN?` reports `SIM not inserted`, the OLED shows `SIM not detected` and
diagnostics also query `AT+BINDSIM?` and `AT+SWITCHSIM?` without changing either
setting. On supported dual-SIM firmware, `0` denotes SIM1 and `1` denotes SIM2;
single-SIM variants may reject these optional queries. Power off both boards
before reseating the SIM in SIM1, then power up again and check for
`+CPIN: READY`. A high CSQ value alone does not mean the SIM is detected or
that incoming voice calls are available.

## Build and flash

One-time toolchain setup:

```sh
cargo install espup espflash ldproxy
espup install
```

Build and flash the diagnostic firmware:

```sh
cd esp32-firmware
source ~/export-esp.sh
FIRMWARE_MODE=diagnostic cargo build --release
bash flash.sh
```

Select the **ESP32** serial port, not the modem port. The monitor runs at
115200 baud. Use a USB data cable; a charging-only cable does not expose a
serial port. If automatic bootloader entry fails, hold BOOT while connecting.
The script uses the built ESP-IDF bootloader and the project's `partitions.csv`:
a 3 MB factory app partition on a 4 MB ESP32, with no OTA slots. The original
1 MB app partition is too small for this firmware. To select a
port explicitly, use `bash flash.sh --port /dev/cu.YOUR_ESP32_PORT`.

The first build downloads the pinned ESP-IDF v5.3.4 SDK and its tools. A Python
3.9 environment can hit an ESP-IDF package-metadata compatibility issue with
new `ruamel.yaml` wheels; use Python 3.10+ for a fresh SDK setup, or pin
`ruamel.yaml==0.17.40` and `ruamel.yaml.clib==0.2.8` inside that SDK's virtualenv.
For repeated offline builds, activate the installed ESP-IDF `export.sh` first
so the build reuses its Python environment instead of checking for upgrades.

```sh
# From esp32-firmware, after the first SDK installation:
export IDF_TOOLS_PATH="$PWD/.embuild/espressif"
source "$IDF_TOOLS_PATH/esp-idf/v5.3.4/export.sh"
```

## Door mode

Explicitly enable the original intercom/backend flow once test calls work:

```sh
export FIRMWARE_MODE=door
export WIFI_SSID=...
export WIFI_PASS=...
export WIFI_SSID_2=...           # optional fallback, tried when the primary fails
export WIFI_PASS_2=...
export BACKEND_URL=https://<your-app>.azurecontainerapps.io
export DEVICE_TOKEN=...          # same value as the backend
export INTERCOM_NUMBER=...       # caller-ID format, including country code; * accepts any caller
cargo build --release
bash flash.sh
```

Configuration is compiled into the firmware. Do not commit real values or
share a binary containing credentials. Changing these variables triggers a
rebuild. Invalid/incomplete door configuration stops at a visible startup error.

1. Unknown callers are declined. With `INTERCOM_NUMBER=*`, any caller that
   shows a caller ID goes on to the backend check instead; the door still opens
   only if the app armed it, but then any phone calling during the 15 s window
   opens it, not just the intercom.
2. The configured intercom call stays ringing while Wi-Fi/backend checks whether
   the app has armed the door (the backend may wait up to 30 seconds).
3. Before answering, the modem must still report the original incoming call.
4. After a successful answer, every release tone is guarded by a check of the
   original active voice call. The firmware sends `1*`, waits briefly, and hangs up.
5. Backend/network/command failures decline the call. Manual `answer` is disabled
   in door mode. The OLED continues refreshing during blocking backend requests;
   an OLED fault does not authorize opening or stop USB logging. OLED setup also
   runs in its own worker, with a 250 ms I²C timeout, so a stuck display cannot
   block modem startup. USB logs begin before peripheral initialization.
   The OLED worker has a 16 KiB stack and the console has 8 KiB; their native
   task names appear in crash reports. USB log output is flushed immediately. ESP-IDF 5.3.4 includes the console
   handle reference-counting fix required by the current Rust runtime.

## Heartbeat and remote logs

Whenever Wi-Fi, `BACKEND_URL` and `DEVICE_TOKEN` are set (in any mode), a
worker posts `POST /device/heartbeat` every 10 s with uptime, a random per-boot
id, reset reason (brownout and watchdog resets point at power or hangs), free
and lowest free heap, Wi-Fi RSSI, the OLED status line, and queued log lines.
The backend's dashboard (`/monitor` in the app) shows them.

- Logged lines from this firmware, modem AT traffic and SDK warnings are queued
  from boot in a 300-line buffer (`src/log_buffer.rs`). Lines stay queued until
  the backend acknowledges them, so lines logged while offline arrive later;
  when the buffer is full the oldest are dropped and counted.
- Every run of 7+ digits is masked to its last two digits before queueing, so
  caller IDs never leave the device in full. USB/OLED logs still show them.
- Heartbeats pause while a call is handled and wait for SNTP before using TLS.
  A failure is logged once, not every 10 s. While idle, the main loop checks
  Wi-Fi every 30 s and reconnects, so heartbeats recover after a drop.

Phone-number comparison ignores `+`, spaces and dashes, but does not infer a
country code. Calls without caller ID are declined after 20 seconds. The actual
intercom ringing time may be shorter than the backend's wait.

## Source layout and checks

- `src/main.rs`: mode selection, USB commands and incoming-call loop.
- `src/gsm.rs`: A7670E AT driver, queued unsolicited events and call checks.
- `src/modem_uart.rs`: ESP32 UART adapter.
- `src/display.rs`, `src/render.rs`, `src/dashboard.rs`: OLED worker, rendering
  and bounded log rows. `src/telemetry.rs` mirrors application logs to the OLED.
- `src/console.rs`: bounded USB serial command input.
- `src/config.rs`, `src/wifi.rs`, `src/backend.rs`: configuration and backend access.
- `src/heartbeat.rs`, `src/log_buffer.rs`: 10 s heartbeat worker and the
  bounded, masked queue of log lines it uploads.

Run hardware-independent driver and rendering tests **from the repository root**:

```sh
cargo +stable test --manifest-path esp32-firmware/tests/host/Cargo.toml
```

These exercise interleaved call events, partial/oversized UART lines, modem
errors, caller matching, stale-call tone prevention, registration parsing,
scrolling and pixel bounds, and log queueing, acknowledgement and number masking. Hardware checks still required: OLED controller/
address, power stability, SIM detection, caller ID, VoLTE, and the intercom's
acceptance/timing of `AT+VTS="1"` / `AT+VTS="*"`.

Preview the actual OLED renderer without hardware:

```sh
cargo +stable run --manifest-path esp32-firmware/tests/host/Cargo.toml \
  --example oled_preview -- /tmp/door-oled.pgm
```

References: [AND A7670 breakout manual](https://www.and-global.com/static/upload/file/20250609/1749462636708107.pdf),
[SIMCom A76XX AT command manual](https://files.waveshare.com/wiki/A7670E-Cat-1-GNSS-HAT/A76XX_Series_AT_Command_Manual_V1.09.pdf).
