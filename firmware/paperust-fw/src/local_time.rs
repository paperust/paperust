//! The local time of the C library: the time zone of the settings and the system clock. FatFs
//! stamps the files it writes with the C library's local time (`get_fattime` of ESP-IDF reads
//! `time` and `localtime_r`), so both follow the settings and the wall clock.

use std::ffi::CString;

use crate::esp_sys_ext::system;

/// The system clock is set again when it is this far from the wall clock.
const DRIFT_SECONDS: i64 = 2;

/// What the C library was given last.
#[derive(Debug, Default)]
pub struct LocalTime {
    /// The POSIX TZ rule in `TZ`.
    rule: Option<&'static str>,
}

impl LocalTime {
    /// Gives the C library the rule of the time zone of the settings when it changed.
    pub fn zone(&mut self, rule: &'static str) {
        if self.rule == Some(rule) {
            return;
        }
        // The rules of the table have no NUL; one that had would leave the zone as it was.
        if let Ok(text) = CString::new(rule) {
            system::set_time_zone(&text);
            log::info!("time zone: {rule}");
        }
        self.rule = Some(rule);
    }

    /// Sets the system clock to the wall clock's `utc` when they differ.
    pub fn clock(&self, utc: Option<i64>) {
        if let Some(utc) = utc
            && (system::system_time() - utc).abs() > DRIFT_SECONDS
        {
            let error = system::set_system_time(utc);
            if error != 0 {
                log::warn!("system clock not set: {error}");
            }
        }
    }
}
