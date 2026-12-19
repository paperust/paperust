//! Statistics of the ESP-IDF heap, for the memory log, the web server's status and the
//! largest free block the C3 waits for before a large conversion.

use esp_idf_svc::sys;

/// `heap_caps_get_free_size`: free bytes in the memory of `caps`.
pub fn free_size(caps: u32) -> usize {
    // SAFETY: a query of allocator statistics from a capability mask.
    unsafe { sys::heap_caps_get_free_size(caps) }
}

/// `heap_caps_get_largest_free_block`: the largest block the memory of `caps` can give.
pub fn largest_free_block(caps: u32) -> usize {
    // SAFETY: a query of allocator statistics from a capability mask.
    unsafe { sys::heap_caps_get_largest_free_block(caps) }
}

/// `heap_caps_get_minimum_free_size`: the least free memory of `caps` since start.
#[cfg(feature = "esp32c3")]
pub fn minimum_free_size(caps: u32) -> usize {
    // SAFETY: a query of allocator statistics from a capability mask.
    unsafe { sys::heap_caps_get_minimum_free_size(caps) }
}
