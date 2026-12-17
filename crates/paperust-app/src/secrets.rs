//! Secrets the reader shows on its screen to be typed or scanned elsewhere: the password of
//! its hotspot and the access code of its web server.
//!
//! They are made from random bytes of the platform ([`crate::Shell::set_random`]: the hardware
//! generator on the device), in an alphabet without symbols that look alike (no 0, O, 1, I), so
//! they read and type easily.

use std::io;
use std::path::Path;

use paperust_hal::storage::Storage;

/// 32 symbols: one per five bits of a random byte, so every symbol is equally likely.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Symbols of an access code: 40 bits, against at most `paperust_web::MAX_WRONG_CODES`
/// guesses.
pub const CODE_LEN: usize = 8;
/// Symbols of the hotspot password: 50 bits, more than the 8 symbols WPA2 needs.
pub const PASSWORD_LEN: usize = 10;

/// A source of random bytes: fills the slice it is given.
pub type Random = Box<dyn FnMut(&mut [u8])>;

const HOTSPOT_FILE: &str = "hotspot.txt";
const HEADER: &str = "# Paperust hotspot password\n";
const VERSION: &str = "1";

fn secret(random: &[u8]) -> String {
    random.iter().map(|byte| char::from(ALPHABET[usize::from(byte & 31)])).collect()
}

/// A new access code of the web server.
pub fn access_code(random: &mut dyn FnMut(&mut [u8])) -> String {
    let mut bytes = [0; CODE_LEN];
    random(&mut bytes);
    secret(&bytes)
}

fn valid_password(text: &str) -> bool {
    text.len() == PASSWORD_LEN && text.bytes().all(|byte| ALPHABET.contains(&byte))
}

/// The hotspot password kept in the data folder `data_root`, if there is a valid one.
pub fn load_hotspot_password(storage: &dyn Storage, data_root: &Path) -> Option<String> {
    let text = storage.read_durable_to_string(&data_root.join(HOTSPOT_FILE)).ok()?;
    let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
    let password = value("password")?;
    (value("version") == Some(VERSION) && valid_password(password)).then(|| password.to_string())
}

/// A hotspot password for this start only, when none can be kept (no card): the screen shows it.
pub fn session_hotspot_password(random: &mut dyn FnMut(&mut [u8])) -> String {
    let mut bytes = [0; PASSWORD_LEN];
    random(&mut bytes);
    secret(&bytes)
}

/// The hotspot password: the one kept in `data_root`, or a new one, kept there for the next
/// time so that a phone that joined once joins again.
pub fn hotspot_password(
    storage: &dyn Storage,
    data_root: &Path,
    random: &mut dyn FnMut(&mut [u8]),
) -> io::Result<String> {
    if let Some(password) = load_hotspot_password(storage, data_root) {
        return Ok(password);
    }
    let mut bytes = [0; PASSWORD_LEN];
    random(&mut bytes);
    let password = secret(&bytes);
    let text = format!("{HEADER}version={VERSION}\npassword={password}\n");
    storage.write_durable(&data_root.join(HOTSPOT_FILE), text.as_bytes())?;
    Ok(password)
}

/// Random bytes for a platform that gives none: SipHash under the standard library's hasher
/// keys, which it takes from the operating system's generator (`esp_fill_random` under
/// ESP-IDF), over the time. The device gives its own source anyway, so that it draws the bytes
/// while the radio is on and the hardware generator is truly random.
pub fn system_random(out: &mut [u8]) {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    for (index, chunk) in out.chunks_mut(8).enumerate() {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(nanos);
        hasher.write_usize(index);
        let bytes = hasher.finish().to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_hal::storage::StdStorage;

    #[test]
    fn secrets_use_the_whole_alphabet_and_nothing_else() {
        let mut next = 0u8;
        let mut counting = |out: &mut [u8]| {
            for byte in out {
                // Every value of the high bits too.
                *byte = next.wrapping_mul(33);
                next = next.wrapping_add(1);
            }
        };
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.extend_from_slice(access_code(&mut counting).as_bytes());
        }
        seen.sort_unstable();
        let mut alphabet = ALPHABET.to_vec();
        alphabet.sort_unstable();
        assert_eq!(seen, alphabet);
    }

    #[test]
    fn the_hotspot_password_is_made_once_and_kept() {
        let root = std::env::temp_dir().join(format!("paperust-secrets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut calls = 0;
        let mut random = |out: &mut [u8]| {
            calls += 1;
            out.fill(7);
        };
        let first = hotspot_password(&StdStorage, &root, &mut random).unwrap();
        assert_eq!(first, "HHHHHHHHHH");
        assert_eq!(hotspot_password(&StdStorage, &root, &mut random).unwrap(), first);
        assert_eq!(calls, 1, "the kept password is used again");
        assert_eq!(load_hotspot_password(&StdStorage, &root).as_deref(), Some(first.as_str()));

        // A damaged file gives a new password.
        std::fs::write(root.join(HOTSPOT_FILE), "version=1\npassword=SHORT\n").unwrap();
        assert_eq!(load_hotspot_password(&StdStorage, &root), None);
        let mut other = |out: &mut [u8]| out.fill(0);
        assert_eq!(hotspot_password(&StdStorage, &root, &mut other).unwrap(), "AAAAAAAAAA");
        let _ = std::fs::remove_dir_all(&root);
    }
}
