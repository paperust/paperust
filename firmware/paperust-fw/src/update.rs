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
use paperust_runtime::{Host, Runtime};

/// "Update complete" stays this long before the restart, as in C++.
pub const UPDATED_WAIT: Duration = Duration::from_secs(2);
/// The message that `force_update.bin` stayed is read before the reader starts.
const FILE_KEPT_WAIT: Duration = Duration::from_secs(5);

/// The spare slot, being written.
struct OtaSlot<'a>(EspOtaUpdate<'a>);

impl UpdateSlot for OtaSlot<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.0.write(data).map_err(io::Error::other)
    }

    fn activate(self) -> io::Result<()> {
        // `esp_ota_end` checks the image, then `esp_ota_set_boot_partition`.
        self.0.finish().and_then(|finished| finished.activate()).map_err(io::Error::other)
    }

    fn abort(self) {
        // Dropping the update calls `esp_ota_abort`; the boot slot is untouched.
        let _ = self.0.abort();
    }
}

/// Makes the running image the boot slot again, after an update that must not take effect.
pub fn boot_running() {
    // SAFETY: the running partition is a static entry of the partition table; setting it as
    // the boot partition only writes `otadata`.
    let set = unsafe { sys::esp_ota_set_boot_partition(sys::esp_ota_get_running_partition()) };
    if set == sys::ESP_OK {
        log::info!("update: the running image boots again");
    } else {
        log::error!("update: the boot slot stays on the new image: {set}");
    }
}

fn result(error: UpdateError) -> FirmwareResult {
    match error {
        UpdateError::Image(ImageError::BadChip | ImageError::BadBoard) => FirmwareResult::WrongDevice,
        _ => FirmwareResult::Failed,
    }
}

fn open(path: &Path) -> Result<(BufReader<File>, u64), UpdateError> {
    let file = File::open(path).map_err(|error| UpdateError::Image(ImageError::Read(error.kind())))?;
    let len = file.metadata().map_err(|error| UpdateError::Image(ImageError::Read(error.kind())))?.len();
    Ok((BufReader::with_capacity(4096, file), len))
}

/// Updates from the image at `path` for `rules`: `verified` is called once the image passed the
/// first check and before the slot is touched, `progress` with the bytes written and the total.
/// Returns how it ended; after [`FirmwareResult::Updated`] the caller restarts.
pub fn run(
    path: &Path,
    rules: &ImageRules<'_>,
    verified: impl FnOnce(),
    progress: impl FnMut(u64, u64),
) -> FirmwareResult {
    let checked = open(path).and_then(|(reader, len)| verify_image(reader, len, rules).map_err(UpdateError::Image));
    if let Err(error) = checked {
        log::warn!("update: {} rejected: {error}", path.display());
        return result(error);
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
    match write_update(reader, len, rules, OtaSlot(update), progress) {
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
    let result = run(&forced, rules, || runtime.show(Step::FirmwareNotice), |_, _| {});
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
    // SAFETY: the returned pointer refers to a static partition table entry or is null.
    let partition = unsafe { sys::esp_ota_get_running_partition() };
    if partition.is_null() {
        return false;
    }
    let mut state: sys::esp_ota_img_states_t = 0;
    // SAFETY: a valid partition entry and a pointer to a local integer.
    let read = unsafe { sys::esp_ota_get_state_partition(partition, &mut state) };
    read == sys::ESP_OK && state == sys::esp_ota_img_states_t_ESP_OTA_IMG_PENDING_VERIFY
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
    // SAFETY: the returned pointer refers to a static partition table entry or is null.
    let partition = unsafe { sys::esp_ota_get_running_partition() };
    if partition.is_null() {
        return "unknown".into();
    }
    // SAFETY: non-null entries stay valid for the program lifetime; `label` is NUL-terminated.
    let partition = unsafe { &*partition };
    let label = unsafe { std::ffi::CStr::from_ptr(partition.label.as_ptr()) };
    format!("{} @ {:#x}", label.to_string_lossy(), partition.address)
}
