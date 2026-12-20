//! What the image carries for the updaters: its ESP-IDF descriptor and the PapyriX board tag,
//! from `APP_NAME` and `PAPYRIX_TAG` of the crate root of each chip family (see `app_desc`).

use esp_idf_svc::sys;

/// The Paperust descriptor. ESP-IDF defines `esp_app_desc` as a weak symbol, so this one, named
/// and placed in `.rodata_desc` as ESP-IDF's own, takes its place first in the first segment.
// SAFETY (`no_mangle`, `link_section`): the one definition of the symbol in the program, with
// the type and section ESP-IDF's weak one has; the bootloader and `esp_app_get_description`
// read it there.
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".rodata_desc")]
#[allow(non_upper_case_globals)]
static esp_app_desc: sys::esp_app_desc_t = crate::app_desc::app_desc(crate::APP_NAME);

/// The PapyriX board tag: an install shim only, so that the PapyriX updater accepts this image
/// (architecture review D2). Keep exactly one occurrence in the image; the updater of Paperust
/// passes it as the rules' tag.
// SAFETY (`no_mangle`): no other symbol of the program has this name.
#[used]
#[unsafe(no_mangle)]
pub static PAPYRIX_BOARD_TAG: [u8; crate::PAPYRIX_TAG.len()] = crate::PAPYRIX_TAG;

/// An `esp_app_desc_t` of zeros, which the descriptor fills in.
// The signature block of `paperust_platform::firmware::signature` is the reserved words at the
// end of the descriptor: checked against the `esp_app_desc_t` of the ESP-IDF this builds with,
// so a version that moves or uses them stops the build instead of breaking signatures.
const _: () = {
    use paperust_platform::firmware::signature::{BLOCK_OFFSET, BLOCK_SIZE};
    assert!(core::mem::size_of::<sys::esp_app_desc_t>() == BLOCK_OFFSET + BLOCK_SIZE);
    assert!(core::mem::offset_of!(sys::esp_app_desc_t, reserv2) == BLOCK_OFFSET);
};

pub const fn blank_app_desc() -> sys::esp_app_desc_t {
    // SAFETY: `esp_app_desc_t` holds only integers and byte arrays, for which all zeros is a
    // valid value; the reserved fields stay zero, as ESP-IDF leaves them.
    unsafe { core::mem::zeroed() }
}
