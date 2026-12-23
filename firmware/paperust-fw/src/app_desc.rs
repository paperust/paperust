//! The Paperust descriptor: the standard `esp_app_desc_t` of the image, with `project_name`
//! `paperust-<board tag>` and the firmware version. The updater of Paperust accepts an image
//! for this board by it (`paperust_platform::firmware`).
//!
//! ESP-IDF defines `esp_app_desc` as a weak symbol with the CMake project name (`libespidf` under
//! esp-idf-sys) and a version from `git describe`, so each binary defines its own: a `static`
//! named `esp_app_desc` in the `.rodata_desc` section, which the linker script puts first in
//! the first segment (`esp_sys_ext::image`, from the `APP_NAME` of the crate root). The fields
//! other than the name and the version are set as ESP-IDF sets them.

use esp_idf_svc::sys;

/// The version of the image, in the descriptor, the footer and the status of the web server:
/// a literal, which `format!` takes into its string as it did before the remote image.
#[cfg(not(any(feature = "remote", feature = "cable")))]
macro_rules! version {
    () => {
        env!("CARGO_PKG_VERSION")
    };
}
/// The version of the remote image: the suffix `+remote` tells it apart (docs/REMOTE.md, 5.1).
#[cfg(feature = "remote")]
macro_rules! version {
    () => {
        concat!(env!("CARGO_PKG_VERSION"), "+remote")
    };
}
/// The version of the test image: the suffix `+cable` tells it apart (docs/CABLE.md).
#[cfg(feature = "cable")]
macro_rules! version {
    () => {
        concat!(env!("CARGO_PKG_VERSION"), "+cable")
    };
}
pub(crate) use version;

/// The descriptor of the image named `name` (`paperust-<board tag>`, checked by the caller with
/// `app_name_names_board`).
pub const fn app_desc(name: &str) -> sys::esp_app_desc_t {
    let mut desc = crate::esp_sys_ext::image::blank_app_desc();
    desc.magic_word = sys::ESP_APP_DESC_MAGIC_WORD;
    desc.version = c_str(version!());
    desc.project_name = c_str(name);
    desc.idf_ver = c_str(sys::const_format::formatcp!(
        "v{}.{}.{}",
        sys::ESP_IDF_VERSION_MAJOR,
        sys::ESP_IDF_VERSION_MINOR,
        sys::ESP_IDF_VERSION_PATCH
    ));
    desc.min_efuse_blk_rev_full = sys::CONFIG_ESP_EFUSE_BLOCK_REV_MIN_FULL as u16;
    desc.max_efuse_blk_rev_full = sys::CONFIG_ESP_EFUSE_BLOCK_REV_MAX_FULL as u16;
    desc.mmu_page_size = sys::CONFIG_MMU_PAGE_SIZE.ilog2() as u8;
    desc
}

/// `text` as a NUL-terminated C string of `N` bytes; fails the build when it does not fit.
const fn c_str<const N: usize>(text: &str) -> [core::ffi::c_char; N] {
    let bytes = text.as_bytes();
    assert!(bytes.len() < N, "the descriptor field is too short");
    let mut field = [0; N];
    let mut i = 0;
    while i < bytes.len() {
        field[i] = bytes[i] as core::ffi::c_char;
        i += 1;
    }
    field
}
