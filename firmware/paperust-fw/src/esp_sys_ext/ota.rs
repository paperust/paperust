//! The partitions of the image: which slot runs, its state, and the boot slot.

use std::ffi::CStr;

use esp_idf_svc::sys;

/// `esp_ota_get_running_partition`: the slot the image runs from, `None` if ESP-IDF cannot
/// tell.
pub fn running_partition() -> Option<&'static sys::esp_partition_t> {
    // SAFETY: the pointer is null or points to an entry of the partition table, which ESP-IDF
    // reads once and keeps, unchanged, for the life of the program.
    unsafe { sys::esp_ota_get_running_partition().as_ref() }
}

/// `esp_ota_set_boot_partition`: the slot the next start boots; `None` is passed on as the
/// null ESP-IDF refuses.
pub fn set_boot_partition(partition: Option<&'static sys::esp_partition_t>) -> sys::esp_err_t {
    let partition = partition.map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: a partition entry ESP-IDF gave, or null, which it checks; the call writes only
    // `otadata`.
    unsafe { sys::esp_ota_set_boot_partition(partition) }
}

/// `esp_ota_get_state_partition`: the state of the image in `partition`, or the error.
pub fn state_partition(partition: &sys::esp_partition_t) -> Result<sys::esp_ota_img_states_t, sys::esp_err_t> {
    let mut state: sys::esp_ota_img_states_t = 0;
    // SAFETY: a partition entry and a local the call only writes.
    let read = unsafe { sys::esp_ota_get_state_partition(partition, &mut state) };
    if read == sys::ESP_OK { Ok(state) } else { Err(read) }
}

/// The label of a partition.
pub fn label(partition: &sys::esp_partition_t) -> &CStr {
    // SAFETY: ESP-IDF terminates `label` with a NUL within the array (16 characters at most),
    // and the string lives as long as the entry it borrows from.
    unsafe { CStr::from_ptr(partition.label.as_ptr()) }
}

/// `esp_ota_get_next_update_partition`: the slot an update writes, the one not running.
pub fn next_update_partition() -> Option<&'static sys::esp_partition_t> {
    // SAFETY: a null start makes ESP-IDF take the running partition; the result is null or an
    // entry of the partition table, which lives as long as the program.
    unsafe { sys::esp_ota_get_next_update_partition(std::ptr::null()).as_ref() }
}

/// `esp_partition_erase_range` of the first `len` bytes of `partition` (a multiple of the
/// 4 KiB sector). The result of the call.
pub fn erase_start(partition: &'static sys::esp_partition_t, len: usize) -> sys::esp_err_t {
    // SAFETY: a partition entry ESP-IDF gave; ESP-IDF checks the range against the partition
    // and the sector size, and erases only flash inside it.
    unsafe { sys::esp_partition_erase_range(partition, 0, len) }
}
