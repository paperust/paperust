//! The firmware update (`FirmwareUpdater` of C++): an image from the card goes to the spare
//! application slot through `EspOta`, and becomes the boot slot only once all of it is written
//! and verified.
//!
//! The image is read twice. The first pass only verifies it, as `validate` of C++ does before
//! anything is erased, so that a damaged file does not wipe the firmware in the spare slot.
//! The second pass verifies again while writing ([`write_update`]), so that the bytes written
//! are the bytes verified even if the file changed in between; `esp_ota_end` checks the image
//! once more before the boot slot is set.

use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;

use esp_idf_svc::ota::{EspOta, EspOtaUpdate};
use esp_idf_svc::sys;
use paperust_app::FirmwareResult;
use paperust_platform::firmware::{
    APP_SLOT_SIZE, ImageError, ImageRules, MIN_IMAGE_SIZE, UpdateError, UpdateSlot, verify_image, write_update,
};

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

/// Confirms the running image (`esp_ota_mark_app_valid_cancel_rollback`) once the reader has
/// drawn its first screen, or before a deep sleep that comes first. The bootloader on the
/// device comes from the C++ (Arduino) build, which has rollback on: an image the C++ updater
/// installed boots as pending, and without this mark the bootloader would go back to the other
/// slot at the next start. Rollback is on in this firmware's sdkconfig too (owner's decision,
/// 2026-12-14), so images it installs boot as pending in the same way.
pub fn confirm_running() {
    match EspOta::new().and_then(|mut ota| ota.mark_running_slot_valid()) {
        Ok(()) => log::info!("update: the running image is confirmed"),
        Err(error) => log::warn!("update: the running image is not confirmed: {error}"),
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
