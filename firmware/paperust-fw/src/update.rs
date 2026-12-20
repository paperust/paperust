//! The firmware update (`FirmwareUpdater` of C++): an image from the card goes to the spare
//! application slot through `EspOta`, and becomes the boot slot only once all of it is written
//! and verified.
//!
//! The image is read twice. The first pass only verifies it, as `validate` of C++ does before
//! anything is erased, so that a damaged file does not wipe the firmware in the spare slot.
//! The second pass verifies again while writing ([`write_update`]), so that the bytes written
//! are the bytes verified even if the file changed in between; `esp_ota_end` checks the image
//! once more before the boot slot is set.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;
use std::time::{Duration, Instant};

use esp_idf_svc::ota::{EspOta, EspOtaUpdate};
use esp_idf_svc::sys;
use paperust_app::{FirmwareResult, ForcedEnd, Step};
use paperust_platform::firmware::{
    APP_SLOT_SIZE, ImageError, ImageRules, MIN_IMAGE_SIZE, UpdateError, UpdateSlot, verify_image, write_update,
};

// A build that trusts no key could install nothing: a release build (without `dev-key`) needs
// a release key in `RELEASE_KEYS` (docs/RELEASE.md).
const _: () = assert!(
    !paperust_platform::firmware::signature::TRUSTED_KEYS.is_empty(),
    "no trusted signing key: add a release key to RELEASE_KEYS or build with dev-key"
);
use paperust_runtime::{Host, Runtime};

use crate::esp_sys_ext::ota;

/// "Update complete" stays this long before the restart, as in C++.
pub const UPDATED_WAIT: Duration = Duration::from_secs(2);
/// The message that `force_update.bin` stayed is read before the reader starts.
const FILE_KEPT_WAIT: Duration = Duration::from_secs(5);

/// The spare slot, being written, and whether anything reached it yet.
struct OtaSlot<'a> {
    update: EspOtaUpdate<'a>,
    written: bool,
}

impl UpdateSlot for OtaSlot<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.written = true;
        self.update.write(data).map_err(io::Error::other)
    }

    fn activate(self) -> io::Result<()> {
        // `esp_ota_end` checks the image, then `esp_ota_set_boot_partition`.
        self.update.finish().and_then(|finished| finished.activate()).map_err(io::Error::other)
    }

    fn abort(self) {
        // `esp_ota_abort`; the boot slot is untouched.
        let _ = self.update.abort();
        // Once anything was written, the slot holds the start of the refused image over the
        // erased rest of the old one: its first sector, with the image header, goes, so no
        // later slot switch (`just boot-app0`, a rollback) can take what is left for an image.
        // A slot nothing reached keeps the image it had.
        if !self.written {
            return;
        }
        if let Some(slot) = ota::next_update_partition() {
            let erased = ota::erase_start(slot, 4096);
            if erased != sys::ESP_OK {
                log::warn!("update: the start of the spare slot was not erased ({erased})");
            }
        }
    }
}

/// Makes the running image the boot slot again, after an update that must not take effect.
pub fn boot_running() {
    let set = ota::set_boot_partition(ota::running_partition());
    if set == sys::ESP_OK {
        log::info!("update: the running image boots again");
    } else {
        log::error!("update: the boot slot stays on the new image: {set}");
    }
}

fn result(error: UpdateError) -> FirmwareResult {
    match error {
        UpdateError::Image(error) => FirmwareResult::refused(error),
        UpdateError::Flash => FirmwareResult::Failed,
    }
}

fn open(path: &Path) -> Result<(BufReader<File>, u64), UpdateError> {
    let file = File::open(path).map_err(|error| UpdateError::Image(ImageError::Read(error.kind())))?;
    let len = file.metadata().map_err(|error| UpdateError::Image(ImageError::Read(error.kind())))?.len();
    Ok((BufReader::with_capacity(4096, file), len))
}

/// The stack of the thread that checks an uploaded image: the Ed25519 verification needs a few
/// KiB more than the web server's thread (16 KiB) can be sure to spare. Heap only while the
/// check runs; the thread logs how much of it stayed unused.
const CHECK_STACK: usize = 12 * 1024;

/// Checks an image uploaded over the web (`Host::check_firmware` of paperust-web) by the strict
/// rules of the update at start: the board's chip and tag, and a signature by a trusted key, so
/// that only an image the device would install waits on the card for the user to confirm. A
/// PapyriX image goes back on the card by hand, not over the web. Called on the web server's
/// thread, which waits while a thread of its own priority with [`CHECK_STACK`] checks.
pub fn check_upload(path: &Path) -> Result<(), String> {
    let configured = crate::esp_sys_ext::system::spawn_at_own_priority();
    if configured != sys::ESP_OK {
        log::warn!("web: firmware check priority not set ({configured})");
    }
    let path = path.to_path_buf();
    let checker = std::thread::Builder::new().name("fwcheck".into()).stack_size(CHECK_STACK).spawn(move || {
        let checked = check_upload_here(&path);
        let free = crate::esp_sys_ext::system::stack_high_water_mark();
        log::info!("web: firmware check done, {free} B of its {CHECK_STACK} B stack never used");
        checked
    });
    match checker {
        Ok(checker) => checker.join().unwrap_or_else(|_| Err("Firmware check failed".into())),
        Err(error) => {
            log::error!("web: no thread for the firmware check: {error}");
            Err("Not enough memory to check the firmware".into())
        }
    }
}

fn check_upload_here(path: &Path) -> Result<(), String> {
    #[cfg(feature = "esp32c3")]
    const CHIP: u16 = paperust_platform::firmware::CHIP_ID_ESP32_C3;
    #[cfg(not(feature = "esp32c3"))]
    const CHIP: u16 = paperust_platform::firmware::CHIP_ID_ESP32_S3;
    let tag = &crate::esp_sys_ext::image::PAPYRIX_BOARD_TAG;
    let rules = ImageRules::new(CHIP, APP_SLOT_SIZE, tag).ok_or("Firmware check unavailable")?;
    let checked = open(path).and_then(|(reader, len)| verify_image(reader, len, &rules).map_err(UpdateError::Image));
    match checked {
        Ok(info) => {
            log::info!("web: firmware upload accepted ({info:?})");
            Ok(())
        }
        Err(error) => {
            log::warn!("web: firmware upload refused: {error}");
            Err(error.to_string())
        }
    }
}

/// Updates from the image at `path` for `rules`. An image that passes unsigned (only a foreign
/// one, under rules that allow it) is written only when `unsigned_confirmed`; else nothing is
/// touched and the result is [`FirmwareResult::UnsignedForeign`], for the second confirmation.
/// Then: `verified` is called once the image passed the
/// first check and before the slot is touched, `progress` with the bytes written and the total.
/// Returns how it ended; after [`FirmwareResult::Updated`] the caller restarts.
pub fn run(
    path: &Path,
    rules: &ImageRules<'_>,
    unsigned_confirmed: bool,
    verified: impl FnOnce(),
    progress: impl FnMut(u64, u64),
) -> FirmwareResult {
    let keys: Vec<&str> = paperust_platform::firmware::signature::TRUSTED_KEYS.iter().map(|key| key.name).collect();
    log::info!("update: {} for keys {keys:?}", path.display());
    let checked = open(path).and_then(|(reader, len)| verify_image(reader, len, rules).map_err(UpdateError::Image));
    match checked {
        Err(error) => {
            log::warn!("update: {} rejected: {error}", path.display());
            return result(error);
        }
        Ok(info) if info.signed_by.is_none() && !unsigned_confirmed => {
            log::warn!("update: {} is unsigned and not Paperust: waits for a confirmation", path.display());
            return FirmwareResult::UnsignedForeign;
        }
        Ok(_) => {}
    }
    verified();
    let (reader, len) = match open(path) {
        Ok(opened) => opened,
        Err(error) => return result(error),
    };
    if !(MIN_IMAGE_SIZE..=APP_SLOT_SIZE).contains(&len) {
        return FirmwareResult::Failed;
    }
    let mut ota = match EspOta::new() {
        Ok(ota) => ota,
        Err(error) => {
            log::error!("update: no OTA: {error}");
            return FirmwareResult::Failed;
        }
    };
    // Sectors are erased as the writes reach them, so the progress moves from the start.
    let update = match ota.initiate_update_with_known_size(sys::OTA_WITH_SEQUENTIAL_WRITES as usize) {
        Ok(update) => update,
        Err(error) => {
            log::error!("update: the spare slot cannot be opened: {error}");
            return FirmwareResult::Failed;
        }
    };
    match write_update(reader, len, rules, OtaSlot { update, written: false }, progress) {
        Ok(info) => {
            log::info!("update: {len} bytes written and set to boot ({info:?})");
            FirmwareResult::Updated
        }
        Err(error) => {
            log::warn!("update: {} not written: {error}", path.display());
            result(error)
        }
    }
}

/// The update at start from `force_update.bin` on the card mounted at `card` (`earlyInit` of
/// C++), before the reader starts: with a notice once the image passed; the file goes whatever
/// the result, and a success restarts. An image that waits for its confirmation cannot start
/// an update: the file stays for the next start, which comes after this one is confirmed.
pub fn forced_at_start<H: Host>(runtime: &mut Runtime<H>, card: &Path, rules: &ImageRules<'_>) {
    let forced = card.join(paperust_app::FORCED_FIRMWARE_FILE);
    if !forced.is_file() {
        return;
    }
    if pending_verify() {
        log::info!("update: {} waits for a confirmed start", forced.display());
        return;
    }
    log::info!("update: {} at start", forced.display());
    let result = run(&forced, rules, false, || runtime.show(Step::FirmwareNotice), |_, _| {});
    let removed = match std::fs::remove_file(&forced) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("update: {} stays: {error}", forced.display());
            false
        }
    };
    match paperust_app::forced_end(result, removed) {
        ForcedEnd::Restart => {
            std::thread::sleep(UPDATED_WAIT);
            esp_idf_svc::hal::reset::restart();
        }
        ForcedEnd::Boot => log::warn!("update at start: {result:?}; the reader starts as it was"),
        ForcedEnd::FileKept => {
            // Restarting would update from the file again at every start; any later reset (a
            // wake from sleep) must not reach the new image either.
            if result == FirmwareResult::Updated {
                boot_running();
            }
            runtime.show(Step::FirmwareFileKept);
            std::thread::sleep(FILE_KEPT_WAIT);
        }
    }
}

/// Whether the running image still waits for its confirmation. With rollback on, ESP-IDF
/// refuses to start an update from such an image, so an update at start waits for a boot
/// that has been confirmed.
pub fn pending_verify() -> bool {
    ota::running_partition().is_some_and(|partition| {
        ota::state_partition(partition) == Ok(sys::esp_ota_img_states_t_ESP_OTA_IMG_PENDING_VERIFY)
    })
}

/// How long a new image has to run after its first screen before it is confirmed.
pub const CONFIRM_AFTER: Duration = Duration::from_secs(30);

/// When a new image confirms itself.
///
/// The bootloader on the device has rollback on (the C++ build's bootloader, and this
/// firmware's sdkconfig too, owner's decision 2026-12-14): an image installed by an update boots
/// as pending, and if it starts again without being confirmed, the bootloader goes back to the
/// other slot. A deep sleep is a start too.
///
/// A pending image is confirmed once it has drawn its first screen and then run for
/// [`CONFIRM_AFTER`], so that a crash soon after the start (opening the last book, the first
/// screens) still goes back to the previous firmware. Before that it is confirmed only when the
/// reader, past its first screen, goes to sleep or starts an update: a sleep is a start, and
/// ESP-IDF refuses an update from a pending image. An image that sleeps or restarts before its
/// first screen is not confirmed, and the next start goes back.
pub struct Confirmation {
    pending: Cell<bool>,
    first_screen: Cell<Option<Instant>>,
}

impl Confirmation {
    /// Reads whether the running image waits for its confirmation.
    pub fn new() -> Self {
        let pending = pending_verify();
        if pending {
            log::info!(
                "update: the running image is new; confirmed {} s after its first screen",
                CONFIRM_AFTER.as_secs()
            );
        }
        Self { pending: Cell::new(pending), first_screen: Cell::new(None) }
    }

    /// The reader drew its first screen.
    pub fn first_screen(&self) {
        if self.first_screen.get().is_none() {
            self.first_screen.set(Some(Instant::now()));
        }
    }

    /// Confirms a pending image whose first screen is [`CONFIRM_AFTER`] old; called on every
    /// pass of the main loop.
    pub fn poll(&self) {
        #[cfg(feature = "rollback-test")]
        if self.pending.get() && self.first_screen.get().is_some_and(|at| at.elapsed() >= Duration::from_secs(10)) {
            panic!("rollback-test: a crash before the image is confirmed");
        }
        if self.pending.get() && self.first_screen.get().is_some_and(|at| at.elapsed() >= CONFIRM_AFTER) {
            self.confirm();
        }
    }

    /// Before a deep sleep or an update: confirms a pending image past its first screen. One
    /// before its first screen stays pending, and the next start goes back to the other slot.
    pub fn before_restart(&self) {
        if !self.pending.get() {
            return;
        }
        if self.first_screen.get().is_some() {
            self.confirm();
        } else {
            log::warn!("update: the new image stops before its first screen; the next start goes back");
        }
    }

    /// A failed mark is tried again at the next call.
    fn confirm(&self) {
        match EspOta::new().and_then(|mut ota| ota.mark_running_slot_valid()) {
            Ok(()) => {
                self.pending.set(false);
                log::info!("update: the running image is confirmed");
            }
            Err(error) => log::warn!("update: the running image is not confirmed: {error}"),
        }
    }
}

/// The running slot and its address, for the log.
pub fn running_partition() -> String {
    let Some(partition) = ota::running_partition() else {
        return "unknown".into();
    };
    format!("{} @ {:#x}", ota::label(partition).to_string_lossy(), partition.address)
}
