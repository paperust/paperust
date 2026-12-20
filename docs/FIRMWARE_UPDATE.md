# Updating the PapyriX firmware on the Xteink X4 Pro over USB

The procedure updates only the application (slot `app0`, address `0x10000`). The bootloader, the partition table, the settings (NVS), the internal file system and the SD card are not touched.

Checked on 2026-12-11: update 1.33.0 → 1.38.2, esptool 5.7.0, macOS.

> **Important.** The image must match the board. An image for another board may pass the checks and damage the device. The X4 Pro and the X4 v2 Classic both use the ESP32-S3 and have the same USB identifier, but their images are not interchangeable.

| Model | MCU | Release file |
| --- | --- | --- |
| Xteink X3 / X4 | ESP32-C3 | `papyrix-xteink-c3.bin` |
| Xteink X4 Pro | ESP32-S3 | `papyrix-x4pro.bin` |
| Xteink X4 v2 Classic | ESP32-S3 | `papyrix-x4c.bin` |

The commands below are for the X4 Pro. For other models, the image file and `--chip` change.

## What you need

- A USB cable that carries data, and a device with USB unlocked.
- `uv` (esptool runs through `uvx`, version 5.4 or newer) and `gh`.
- Close every serial monitor that holds the port.

## 1. Find the current version and the port

The version is shown in **Settings → System Info**. If the web server is running on the device:

```sh
curl -s http://<device-ip>/api/status
```

The device port (Espressif `303A:1001`, "USB JTAG/serial debug unit"):

```sh
ls /dev/cu.usbmodem*
```

Below, the port is `/dev/cu.usbmodem101`.

## 2. Download the release and check the checksum

```sh
mkdir fw && cd fw
gh release list -R bigbag/papyrix-reader -L 5
gh release download v1.38.2 -R bigbag/papyrix-reader -p manifest.json -p papyrix-x4pro.bin
shasum -a 256 papyrix-x4pro.bin
```

The hash must match the `sha256` field for `papyrix-x4pro.bin` in `manifest.json`.

## 3. Check the device (read only)

These commands restart the device into bootloader mode; a running web server stops.

```sh
P=/dev/cu.usbmodem101

# Chip: must be ESP32-S3, flash 16MB
uvx 'esptool>=5.4' --port $P --after no-reset flash-id

# Partition table and OTA state
uvx 'esptool>=5.4' --port $P --after no-reset read-flash 0x8000 0x1000 pt.bin
uvx 'esptool>=5.4' --port $P --after no-reset read-flash 0xe000 0x2000 otadata.bin
xxd otadata.bin | head -2
```

Conditions for going on:

- **The chip** is an ESP32-S3 (for the X4 Pro; with built-in 8MB PSRAM).
- **The partition table** is the standard one: `app0` at `0x10000` with size `0x640000`, `app1` at `0x650000`.
- **The active slot is `app0`.** `otadata.bin` holds two entries (offsets `0x0000` and `0x1000`); the first 4 bytes of each are a sequence number (little-endian), and `ffffffff` means the entry is empty. The entry with the larger number `N` is active; slot = `(N − 1) mod 2`. Example: the first entry is `01000000`, the second is empty → `N = 1` → `app0`.

If `app1` is active, writing to `0x10000` changes nothing; in that case update through the SD card or the web server (see below).

## 4. Back up the current application

```sh
uvx 'esptool>=5.4' --port $P --after no-reset read-flash 0x10000 0x640000 x4pro-app0-backup.bin
```

In addition, you can make sure that the current firmware is a build for the same board:

```sh
strings -n 5 x4pro-app0-backup.bin | grep -iE 'x4pro|x4c|xteink_c3' | sort -u
```

## 5. Write the firmware

```sh
uvx 'esptool>=5.4' --chip esp32s3 --port $P --baud 460800 \
  write-flash -z 0x10000 papyrix-x4pro.bin
```

The expected end of the output: `Hash of data verified.` and `Hard resetting via RTS pin...`. Writing takes about 20 seconds. Holding Power on the X4 Pro was not needed.

Do not unplug the cable or the power while writing.

## 6. Check the result

The device restarts by itself. Check the version in **Settings → System Info**. The web server does not start by itself after the restart.

## Rollback

Write the backup back:

```sh
uvx 'esptool>=5.4' --chip esp32s3 --port $P --baud 460800 \
  write-flash -z 0x10000 x4pro-app0-backup.bin
```

The 1.33.0 backup of 2026-12-11 is in `../backup/x4pro-app0-1.33.0.bin` (outside the repository).

## Alternative: updating through the web server or the SD card

It needs no USB and works with either slot active; the built-in updater checks the image itself.

1. Upload the image on the **Firmware** tab of the device's web interface, or copy it to the root of the SD card as `/firmware.bin`.
2. On the device: **Settings → Firmware Update → Run**.
3. Wait for the restart. Do not turn the device off or remove the SD card during the update.

From Paperust (going back to PapyriX): copy the PapyriX image to the card as `/firmware.bin` and
run **Settings → Firmware Update**. Paperust requires an Ed25519 signature on its own images, but
its settings screen also takes an unsigned image without a Paperust descriptor, as PapyriX
releases are, after you confirm with Power. The web upload and `/force_update.bin` of Paperust
refuse unsigned images, so the PapyriX image goes onto the card by hand (docs/RELEASE.md).

## Links

- Firmware: <https://github.com/bigbag/papyrix-reader> (`README.md`, `docs/user_guide.md`, `docs/device-support-matrix.md`, `docs/x4pro-specifications.md`)
- Flasher for the first install: <https://github.com/bigbag/papyrix-flasher>
