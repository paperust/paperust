//! The system clock keeps the local time of the settings, for the time stamps of files: ESP-IDF
//! stamps the files FatFs writes with `localtime_r(time())` and reads the stamps back with
//! `mktime`. The C library stays in UTC (`TZ` unset): with a zone in `TZ` the time read back for
//! an untouched file would move with the zone and its rules, and the caches of the books, kept
//! by the length and the time of their files, would be lost. Nothing else reads the system
//! clock: the wall clock is the clock chip, in UTC.

use crate::esp_sys_ext::system;

/// The system clock is set again when it is this far from the local time.
const DRIFT_SECONDS: i64 = 2;

/// Sets the system clock to the local time, `seconds`, when they differ.
pub fn keep(seconds: i64) {
    if (system::system_time() - seconds).abs() > DRIFT_SECONDS {
        let error = system::set_system_time(seconds);
        if error != 0 {
            log::warn!("system clock not set: {error}");
        }
    }
}
