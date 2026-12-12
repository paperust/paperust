//! Global allocator of the firmware: large blocks go to PSRAM, small ones to internal RAM.
//!
//! With `CONFIG_SPIRAM_USE_CAPS_ALLOC` (sdkconfig) `malloc` sees internal RAM only, about
//! 300 KB; the 8 MB of PSRAM is reachable only through `heap_caps_*` with `MALLOC_CAP_SPIRAM`.
//! Each kind of memory falls back to the other when it is full, so an allocation fails only
//! when neither has the block; `try_reserve` then reports the failure instead of aborting.
//! Small blocks leave a reserve of internal RAM to the ESP-IDF drivers, whose `malloc`, DMA
//! bounce buffers and thread stacks can use nothing else.
//!
//! Invariant: no Rust buffer reaches DMA or an interrupt handler placed in IRAM. The display
//! SPI bus runs without DMA; the SD card driver reads into a buffer DMA cannot reach through
//! its own internal bounce buffer, one sector at a time, which is why the buffers of file
//! reading (8 KB in `BufReader`) stay below the PSRAM threshold.

use std::alloc::{GlobalAlloc, Layout};
use std::ptr::null_mut;

use esp_idf_svc::sys;

/// Blocks of this size and larger prefer PSRAM: books, fonts, pages, images. Smaller ones
/// prefer the faster internal RAM.
const PSRAM_FROM_BYTES: usize = 16 * 1024;
/// Internal RAM left to the ESP-IDF drivers: below it, small blocks go to PSRAM too.
const INTERNAL_RESERVE_BYTES: usize = 64 * 1024;
/// Alignment of every block `heap_caps_malloc` returns; larger ones are asked for explicitly.
const HEAP_ALIGN: usize = 4;

const INTERNAL: u32 = sys::MALLOC_CAP_INTERNAL | sys::MALLOC_CAP_8BIT;
const PSRAM: u32 = sys::MALLOC_CAP_SPIRAM | sys::MALLOC_CAP_8BIT;

/// The kinds of memory to try for a block of `size` bytes, preferred first; `None` is skipped.
fn order(size: usize) -> [Option<u32>; 2] {
    if size >= PSRAM_FROM_BYTES {
        return [Some(PSRAM), Some(INTERNAL)];
    }
    // SAFETY: a plain query of allocator statistics.
    let internal_free = unsafe { sys::heap_caps_get_free_size(INTERNAL) };
    if internal_free < INTERNAL_RESERVE_BYTES.saturating_add(size) {
        [Some(PSRAM), None]
    } else {
        [Some(INTERNAL), Some(PSRAM)]
    }
}

/// The kind of memory holding `block`.
fn region(block: *mut u8) -> u32 {
    // SAFETY: an address comparison, the block is not read.
    if unsafe { sys::esp_ptr_external_ram(block.cast()) } { PSRAM } else { INTERNAL }
}

pub struct PsramForLargeBlocks;

// SAFETY: every block comes from the ESP-IDF heap with at least the alignment asked for, and
// goes back to it through `heap_caps_free` or `heap_caps_realloc`, which take blocks of any
// kind of memory, aligned ones included (ESP-IDF 5); `heap_caps_realloc` keeps only the
// heap's own alignment, so blocks aligned more strictly are moved by hand.
unsafe impl GlobalAlloc for PsramForLargeBlocks {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        for caps in order(layout.size()).into_iter().flatten() {
            // SAFETY: plain allocator calls; the alignment of a `Layout` is a power of two.
            let block = unsafe {
                if layout.align() <= HEAP_ALIGN {
                    sys::heap_caps_malloc(layout.size(), caps)
                } else {
                    sys::heap_caps_aligned_alloc(layout.align(), layout.size(), caps)
                }
            };
            if !block.is_null() {
                return block.cast();
            }
        }
        null_mut()
    }

    unsafe fn dealloc(&self, block: *mut u8, _layout: Layout) {
        // SAFETY: the block came from `alloc` or `realloc` above.
        unsafe { sys::heap_caps_free(block.cast()) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if layout.align() > HEAP_ALIGN {
            // `heap_caps_realloc` keeps only the heap's own alignment: allocate, copy, free.
            // SAFETY: the caller's contract of `realloc` is the one of `alloc` and `dealloc`.
            let Ok(new_layout) = Layout::from_size_align(new_size, layout.align()) else { return null_mut() };
            let moved = unsafe { self.alloc(new_layout) };
            if !moved.is_null() {
                // SAFETY: both blocks hold at least the smaller of the two sizes and are distinct.
                unsafe {
                    std::ptr::copy_nonoverlapping(block, moved, layout.size().min(new_size));
                    self.dealloc(block, layout);
                }
            }
            return moved;
        }
        // A block that shrinks stays where it is: a small result of a large input does not
        // take internal RAM.
        let order = if new_size < layout.size() { [Some(region(block)), None] } else { order(new_size) };
        for caps in order.into_iter().flatten() {
            // SAFETY: the block came from this allocator; on failure it is left as it was.
            let moved = unsafe { sys::heap_caps_realloc(block.cast(), new_size, caps) };
            if !moved.is_null() {
                return moved.cast();
            }
        }
        null_mut()
    }
}
