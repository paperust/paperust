# Signed firmware images and releases

Every firmware update of Paperust checks an Ed25519 signature before anything is written: the
card's `/firmware.bin` (Settings → Firmware Update), `/force_update.bin` at start, an upload on
the Firmware tab of the web file manager (checked as soon as it arrives, before it replaces
`/firmware.bin`), an image downloaded over Wi-Fi, and the update of the remote image. The code is
`paperust_platform::firmware::signature`; the check is the last step of `verify_image`, after
size, magic, chip, segments, checksum, SHA-256 and board.

## The signature in the image

The signature lives inside the image, in the 72 reserved bytes at the end of the standard
`esp_app_desc_t` (`reserv2`, offset 184 of the descriptor, which starts the first segment; file
offsets 216 to 288):

| File offset | Size | Field |
| --- | --- | --- |
| 216 | 4 | magic `PRSG` |
| 220 | 4 | key id: the first 4 bytes of the SHA-256 of the public key |
| 224 | 64 | Ed25519 signature |

The signed message is `paperust firmware image v1\0` followed by the SHA-256 of the image from
its first byte up to, not including, the checksum byte at the end of the padding, with the 64
signature bytes read as zeros. The checksum and the appended SHA-256 follow from the signed
bytes; the signer writes them again after the signature.

Why not a block appended to the file: the PapyriX updater refuses any file whose size is not
exactly that of the image's layout, so an appended block would stop the first install of
Paperust from PapyriX and the return to it. In the descriptor, a signed image is an ordinary
ESP-IDF image of the same size; the bootloader, `esp_ota_end`, esptool and the PapyriX updater
take it as before. ESP-IDF 5.x leaves these bytes zero and reads nothing from them.

## Who must sign

- A **Paperust image** (its descriptor names `paperust-<board>`) must be signed by a trusted key,
  on every path. Unsigned: "Firmware is not signed". Another key, or a signature that does not
  match: "Firmware signature is not valid".
- **Any other image** (PapyriX, which has no Paperust descriptor) is checked the same way if it
  carries a signature block. Without one, only the update from the settings screen of the
  normal image takes it, and only if it carries this board's tag `PAPYRIX-BOARD-V1:<tag>;`
  (PapyriX releases since October 2026 carry it; older ones are refused). After every check
  passed, nothing is written yet: the screen says "Not signed and not Paperust" and asks to hold
  Power for 3 seconds (`FirmwareResult::UnsignedForeign`, then the update again with
  `UpdateRequest::unsigned_confirmed`); any other button goes back. `/force_update.bin`, the web
  upload and the remote image refuse it. This keeps the way back to PapyriX through the card
  (owner's decision of 2026-12-16): copy the PapyriX image to the card as `/firmware.bin` and
  run Settings → Firmware Update. A PapyriX image signed with a trusted key (`just sign`)
  passes everywhere, an older untagged one too.

A refused or failed update erases the first 4 KiB of the spare slot once anything was written
to it, so that a later slot switch cannot boot a half-written image.

## Keys

The public keys are compiled in (`TRUSTED_KEYS`):

- `RELEASE_KEYS`: the public halves of the release keys, listed in the `release_keys!` macro of
  `signature.rs`. The private halves never enter a repository.
- `DEV_KEY` (id `759b6640`): the development key. Its private half is committed on purpose at
  `crates/paperust-platform/keys/paperust-development-signing-key.pem`, so anyone can sign with it. It is trusted
  only with the Cargo feature `dev-key` of paperust-platform: by every local `just fw` build, the
  simulator and the tests, never by a release image.

`just fw` and `just fw-remote` build with `dev-key` and sign the image with the development key.
An image signed with it installs on a device running a local build and is refused by a release
build.

## Signing a release

Once, on a trusted machine, outside every checkout:

```sh
nix develop -c just keygen ~/.paperust/release-1.pem
```

`keygen` writes the private key (PKCS#8 PEM, mode 0600, refusing to overwrite a file) and prints
the key id and the public half as a `TrustedKey`. Add that line to the list of the
`release_keys!` macro in `crates/paperust-platform/src/firmware/signature.rs` with a name such
as `release-1`, commit it,
and keep the private key offline with a backup. A key made by OpenSSL works as well
(`openssl genpkey -algorithm ed25519 -out release-1.pem`; `paperust-sign public` prints its
public half).

For each release:

```sh
PAPERUST_RELEASE=1 PAPERUST_SIGNING_KEY=~/.paperust/release-1.pem nix develop -c just fw x4pro
PAPERUST_RELEASE=1 PAPERUST_SIGNING_KEY=~/.paperust/release-1.pem nix develop -c just fw xteink-c3
```

Any non-empty `PAPERUST_RELEASE` (even `0`) means a release. It builds without `dev-key`, so the
image trusts only `RELEASE_KEYS`; the build fails while `RELEASE_KEYS` is empty (a build that
trusts no key could never be updated again), when `PAPERUST_SIGNING_KEY` is not set and when it
is the development key. Without `PAPERUST_RELEASE`, `PAPERUST_SIGNING_KEY` may not name another
key: a release key signs release images only. Every image is checked after the build: the name
of the development key (`paperust-development-signing-key`, which the firmware logs among its
trusted keys) must be in a local image and in no release image, and `verify_image` checks the
signed file with the keys of its kind of build (no `dev-key` for a release). `paperust-sign
sign` checks its own output with the public half of the key before writing it. An image built elsewhere is signed with
`just sign IMAGE KEY` (or `PAPERUST_SIGNING_KEY`); `cargo run -p paperust-sign -- check IMAGE`
shows its block, and
`cargo run -p paperust-platform --example verify_image -- x4pro IMAGE` checks it with the release
keys as a release build does (`--features dev-key` adds the development key, `--card` takes the
settings screen's rules).

A local build trusts the release keys as well as the development key, so a device running one
takes a release from the card like any update; a release build refuses images signed only with
the development key. To retire a key, release an image whose `RELEASE_KEYS` no longer holds it.

## Publishing a release

The update over Wi-Fi (Settings → Device → Update over Wi-Fi, `crates/paperust-update`) reads two
places, each a folder with the same three files:

| Place | Address | Read by |
| --- | --- | --- |
| GitHub Releases | `https://github.com/paperust/paperust/releases/latest/download/` | the X4 Pro, first |
| the mirror on Cloudflare | `http://dl.paperust.com/firmware/` | the X3 and X4; the X4 Pro when GitHub fails |

The C3 has no memory for TLS, so the mirror must answer plain HTTP: "Always Use HTTPS" is off for
that host. The files need no secrecy, and the signatures make the way they came irrelevant.

`paperust-release.txt` is the signed manifest (`paperust_platform::firmware::release`): the
version, and for each board the size, the SHA-256 and the file name of its image. It is signed with
a release key over its own domain string, so no other signature passes for it. A device
accepts the manifest only with a release key, a local build too: the development key, which everyone has, would let
anyone on the network offer firmware. It offers only a higher version than its own, and takes the
image only with the size and the SHA-256 of the manifest; then the image goes through the update
from the card with all its checks. Whoever answers for the mirror can hold an update back, by
answering nothing or an old manifest, but not change it or offer an older version.

1. Set the version in `firmware/paperust-fw/Cargo.toml` (three numbers, higher than the last
   release) and commit it.
2. Build and sign: `PAPERUST_RELEASE=1 PAPERUST_SIGNING_KEY=~/.paperust/release-1.pem nix develop
   -c just release-files VERSION`. The files are in `out/release`; the manifest tool refuses an
   image of another version or board.
3. Create the GitHub release `vVERSION` with the three files, as a draft first: the
   address above serves the latest release that is neither a draft nor a prerelease.
4. Copy the files to `firmware/` of the mirror: both images first, `paperust-release.txt`
   last, so that a manifest never names an image that is not there yet.
   The mirror is the R2 bucket `paperust-dl`; `no-cache` keeps Cloudflare from serving the image
   of the release before under the same name:

   ```sh
   for f in paperust-x4pro.bin paperust-xteink-c3.bin paperust-release.txt; do
     wrangler r2 object put "paperust-dl/firmware/$f" --file "out/release/$f" --cache-control no-cache --remote
   done
   ```

5. The [web installer](https://paperust.com/install/) takes the files from the mirror: open it, connect
   a reader and see that it offers the new version.

The images keep their names from release to release. A device that read the manifest of one release
and downloads the image of the next refuses it, and finds the new release at its next check.

## Randomness

The secrets of the reader (the hotspot password, the web access code, the printer's uuid, the
mDNS probe delays) come from `paperust_hal::Rng`: `SystemRng` (getrandom) on the PC and
`HardwareRng` (`esp_fill_random`) on the device. The ESP32 hardware generator is truly random
only while the radio runs or `bootloader_random_enable` holds the SAR ADC; the firmware draws its
secrets after Wi-Fi started (the hotspot password after `wifi.start`, the access code once a link
is up), and does not re-enable the bootloader source, which would take the ADC the X4 reads its
battery with. The signing tool's keys come from the PC's `getrandom`.
