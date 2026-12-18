#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;

/// The page cache folder of this process.
fn dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| std::env::temp_dir().join(format!("paperust-fuzz-pages-{}", std::process::id())))
}

// The page cache of a book read back from damaged files: opened, every page loaded and its words
// walked, the starts searched, the parts laid out before read for a resumed layout.
fuzz_target!(|data: &[u8]| paperust_app::fuzz_page_files(dir(), data));
