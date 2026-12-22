#![no_main]

use libfuzzer_sys::fuzz_target;
use paperust_app::fuzz_settings;

// The text of `settings.txt` from the card: arbitrary bytes after the first eight, read as text
// (lossily). The settings written read back as the same settings, and their time zone gives an
// offset within a day of UTC at the moment the first eight bytes give.
fuzz_target!(|data: &[u8]| {
    let (moment, text) = data.split_at(data.len().min(8));
    let mut bytes = [0; 8];
    bytes[..moment.len()].copy_from_slice(moment);
    let utc = i64::from_le_bytes(bytes);
    let (written, zone) = fuzz_settings(&String::from_utf8_lossy(text));
    let (again, same) = fuzz_settings(&written);
    assert_eq!(written, again, "written settings read back the same");
    assert_eq!(zone, same);
    assert!(zone.offset_at(utc).abs() < 24 * 3600, "{} at {utc}", zone.name());
});
