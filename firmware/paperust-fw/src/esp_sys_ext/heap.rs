//! Statistics of the ESP-IDF heap, for the memory log, the web server's status and the
//! largest free block the C3 waits for before a large conversion.

#[cfg(feature = "esp32c3")]
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// Free memory for the status of the remote and the test image: internal RAM and PSRAM (none on
/// the C3).
#[cfg(any(feature = "remote", feature = "cable"))]
pub fn for_status() -> paperust_remote::Heap {
    const INTERNAL: u32 = sys::MALLOC_CAP_INTERNAL | sys::MALLOC_CAP_8BIT;
    paperust_remote::Heap {
        free: free_size(INTERNAL) as u32,
        largest: largest_free_block(INTERNAL) as u32,
        psram_free: free_size(sys::MALLOC_CAP_SPIRAM) as u32,
        // Asked from the loop, which runs on the main task.
        stack_unused: super::system::stack_high_water_mark(),
    }
}

/// The least free memory taken by [`take_lowest`] so far.
#[cfg(feature = "esp32c3")]
static LOWEST: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The least free memory since start, in the heaps of byte access (`MALLOC_CAP_8BIT`).
#[cfg(feature = "esp32c3")]
pub fn lowest_free_size() -> usize {
    LOWEST.load(Ordering::Relaxed).min(minimum_free_size())
}

/// The least free memory since the last call, or since start at the first one: ESP-IDF counts
/// it anew from here (`heap_caps_monitor_local_minimum_free_size_start`, which may be called
/// again without a stop). The first call allocates a few bytes for the monitor.
#[cfg(feature = "esp32c3")]
pub fn take_lowest() -> usize {
    // Read and started anew at once, on the one core of the C3: a thread between the two could
    // use memory that neither count sees.
    let lowest = esp_idf_svc::hal::interrupt::free(|| {
        let lowest = minimum_free_size();
        // SAFETY: no arguments; it takes the locks of the monitor and of each heap itself, which
        // nest in this critical section.
        unsafe { sys::heap_caps_monitor_local_minimum_free_size_start() };
        lowest
    });
    LOWEST.fetch_min(lowest, Ordering::Relaxed);
    lowest
}

/// `heap_caps_get_minimum_free_size`: the least free memory since the monitor started anew.
#[cfg(feature = "esp32c3")]
fn minimum_free_size() -> usize {
    // SAFETY: a query of allocator statistics from a capability mask.
    unsafe { sys::heap_caps_get_minimum_free_size(sys::MALLOC_CAP_8BIT) }
}
