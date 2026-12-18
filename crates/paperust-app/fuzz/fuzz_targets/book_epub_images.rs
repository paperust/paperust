#![no_main]

#[path = "common.rs"]
mod common;

use libfuzzer_sys::fuzz_target;

// The whole reading path of a book file with its pictures shown: open by name, the pictures
// converted through the image sink of the app, then pages in batches through the paginator.
fuzz_target!(|data: &[u8]| common::read_book("book.epub", data, true));
