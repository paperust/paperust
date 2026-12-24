//! Secrets the reader shows on its screen to be typed or scanned elsewhere: the password of
//! its hotspot and the access code of its web server; and the key LocalSend senders know it by,
//! which it shows to nobody.
//!
//! They are made from random bytes of the platform's [`Rng`] ([`crate::Shell::set_random`]: the
//! hardware generator on the device, drawn while the radio is on), in an alphabet without symbols that look alike (no 0, O, 1, I), so
//! they read and type easily.

use std::io;
use std::path::Path;

use paperust_hal::Rng;
use paperust_hal::storage::Storage;

/// 32 symbols: one per five bits of a random byte, so every symbol is equally likely.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Symbols of an access code: 40 bits, against at most `paperust_web::MAX_WRONG_CODES`
/// guesses.
pub const CODE_LEN: usize = 8;
/// Symbols of the hotspot password: 50 bits, more than the 8 symbols WPA2 needs.
pub const PASSWORD_LEN: usize = 10;

/// The platform's source of random bytes, as the shell keeps it.
pub type Random = Box<dyn Rng>;

const HOTSPOT_FILE: &str = "hotspot.txt";
const LOCALSEND_FILE: &str = "localsend.txt";
const LOCALSEND_HEADER: &str = "# Paperust LocalSend key: senders know the reader by it\n";
/// Bytes of the LocalSend key.
pub const KEY_LEN: usize = 32;
const HEADER: &str = "# Paperust hotspot password\n";
const VERSION: &str = "1";

fn secret(random: &[u8]) -> String {
    random.iter().map(|byte| char::from(ALPHABET[usize::from(byte & 31)])).collect()
}

/// A new access code of the web server.
pub fn access_code(random: &mut dyn Rng) -> String {
    let mut bytes = [0; CODE_LEN];
    random.fill(&mut bytes);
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

/// The hotspot password: the one kept in `data_root`, or a new one, kept there for the next
/// time so that a phone that joined once joins again.
pub fn hotspot_password(storage: &dyn Storage, data_root: &Path, random: &mut dyn Rng) -> io::Result<String> {
    if let Some(password) = load_hotspot_password(storage, data_root) {
        return Ok(password);
    }
    let mut bytes = [0; PASSWORD_LEN];
    random.fill(&mut bytes);
    let password = secret(&bytes);
    let text = format!("{HEADER}version={VERSION}\npassword={password}\n");
    storage.write_durable(&data_root.join(HOTSPOT_FILE), text.as_bytes())?;
    Ok(password)
}

/// The private key of the LocalSend certificate: the one kept in `data_root`, or a new one, kept
/// there so that the fingerprint senders remember stays the same.
pub fn localsend_key(storage: &dyn Storage, data_root: &Path, random: &mut dyn Rng) -> io::Result<[u8; KEY_LEN]> {
    match storage.read_durable_to_string(&data_root.join(LOCALSEND_FILE)) {
        Ok(text) => {
            if let Some(key) = parse_localsend_key(&text) {
                return Ok(key);
            }
        }
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidData) => {}
        // The key may be there still: a card that fails once must not change the fingerprint.
        Err(error) => return Err(error),
    }
    let mut key = [0; KEY_LEN];
    random.fill(&mut key);
    let hex: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    let text = format!("{LOCALSEND_HEADER}version={VERSION}\nkey={hex}\n");
    storage.write_durable(&data_root.join(LOCALSEND_FILE), text.as_bytes())?;
    Ok(key)
}

fn parse_localsend_key(text: &str) -> Option<[u8; KEY_LEN]> {
    let value = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
    let hex = value("key").filter(|hex| hex.len() == 2 * KEY_LEN && value("version") == Some(VERSION))?;
    let mut digits = hex.chars().map(|digit| digit.to_digit(16));
    let mut key = [0; KEY_LEN];
    for byte in &mut key {
        *byte = (digits.next()?? * 16 + digits.next()??) as u8;
    }
    Some(key)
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

    #[test]
    fn the_localsend_key_is_made_once_and_kept() {
        let root = std::env::temp_dir().join(format!("paperust-localsend-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut next = 0xF0u8;
        let mut random = |out: &mut [u8]| {
            for byte in out {
                *byte = next;
                next = next.wrapping_add(1);
            }
        };
        let first = localsend_key(&StdStorage, &root, &mut random).unwrap();
        assert_eq!((first[0], first[31]), (0xF0, 0x0F));
        assert_eq!(localsend_key(&StdStorage, &root, &mut random).unwrap(), first);

        // A damaged file gives a new key.
        for damaged in ["version=1\nkey=12\n".to_string(), format!("version=1\nkey={}\n", "+1".repeat(KEY_LEN))] {
            assert_eq!(parse_localsend_key(&damaged), None);
            std::fs::write(root.join(LOCALSEND_FILE), damaged).unwrap();
        }
        assert_ne!(localsend_key(&StdStorage, &root, &mut random).unwrap(), first);

        // A file that cannot be read is no reason for a new one.
        std::fs::remove_dir_all(&root).unwrap();
        std::fs::create_dir_all(root.join(LOCALSEND_FILE)).unwrap();
        assert!(localsend_key(&StdStorage, &root, &mut random).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
