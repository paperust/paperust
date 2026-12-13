//! The saved Wi-Fi networks (`WifiCredentialStore` of the C++ firmware): at most eight, in
//! the order they are tried, kept in `wifi.txt` of the data folder.
//!
//! The file is text, one network per line, the name and the password each in base64:
//!
//! ```text
//! # Paperust Wi-Fi networks, tried from the top. Base64 hides the passwords from a glance; it is not encryption.
//! network=TXlIb21l c2VjcmV0
//! ```
//!
//! Base64 keeps names of any bytes (802.11 allows them) on one line and passwords out of
//! sight, nothing more: anyone with the card can read them, as with the XOR of the C++
//! `wifi.bin`. Saving writes a temporary file and keeps the previous one as `.bak` until the
//! new one is in place, and loading falls back to it, so a power loss loses at most the last
//! change. Passwords never go to the log.
//!
//! `wifi.bin` of the C++ firmware (`/.papyrix/wifi.bin`) is read once, when there is no
//! `wifi.txt` yet; it stays on the card for the C++ firmware in the other slot.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Networks kept (`MAX_NETWORKS`).
pub const MAX_NETWORKS: usize = 8;
/// Longest network name, in bytes (IEEE 802.11).
pub const MAX_SSID_BYTES: usize = 32;
/// Longest password, in bytes (WPA2).
pub const MAX_PASSWORD_BYTES: usize = 64;
/// The file of the networks in the data folder.
pub const FILE: &str = "wifi.txt";
/// The file of the C++ firmware, relative to the card.
pub const CPP_FILE: &str = ".papyrix/wifi.bin";
/// Larger files are not read: eight networks take well under a kilobyte.
const MAX_FILE_BYTES: u64 = 16 * 1024;
const HEADER: &str =
    "# Paperust Wi-Fi networks, tried from the top. Base64 hides the passwords from a glance; it is not encryption.\n";
const KEY: &str = "network=";

/// One saved network.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential {
    pub ssid: Vec<u8>,
    pub password: Vec<u8>,
}

impl std::fmt::Debug for Credential {
    // The password stays out of logs and panic messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential").field("ssid", &String::from_utf8_lossy(&self.ssid)).finish_non_exhaustive()
    }
}

fn valid(ssid: &[u8], password: &[u8]) -> bool {
    !ssid.is_empty()
        && ssid.len() <= MAX_SSID_BYTES
        && password.len() <= MAX_PASSWORD_BYTES
        && !ssid.contains(&0)
        && !password.contains(&0)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let value = u32::from(bytes[0]) << 16 | u32::from(bytes[1]) << 8 | u32::from(bytes[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(ALPHABET[(value >> (18 - 6 * index) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard base64; padding is optional, anything else outside the alphabet is refused.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    if text.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut value = 0u32;
    let mut bits = 0;
    for byte in text.bytes() {
        let digit = ALPHABET.iter().position(|letter| *letter == byte)?;
        value = (value << 6 | digit as u32) & 0xFF_FFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((value >> bits) as u8);
        }
    }
    Some(out)
}

/// The networks of a `wifi.txt`, or `None` if any line is damaged.
fn parse_text(text: &str) -> Option<Vec<Credential>> {
    let mut credentials = Vec::new();
    // An editor on a PC may add a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Keys of later versions are skipped; a broken network line refuses the file.
        let Some(rest) = line.strip_prefix(KEY) else { continue };
        let mut fields = rest.split_whitespace();
        let ssid = base64_decode(fields.next()?)?;
        let password = match fields.next() {
            Some(field) => base64_decode(field)?,
            None => Vec::new(),
        };
        if fields.next().is_some() || !valid(&ssid, &password) || credentials.len() >= MAX_NETWORKS {
            return None;
        }
        if credentials.iter().any(|known: &Credential| known.ssid == ssid) {
            return None;
        }
        credentials.push(Credential { ssid, password });
    }
    Some(credentials)
}

const CPP_KEY: [u8; 7] = *b"Papyrix";

/// The networks of a C++ `wifi.bin` (version 1: count, then length-prefixed names and
/// XOR-masked passwords), or `None` if it is damaged, as `loadFromFile` decides.
pub fn parse_cpp(data: &[u8]) -> Option<Vec<Credential>> {
    let mut bytes = data.iter().copied();
    if bytes.next()? != 1 {
        return None;
    }
    let count = usize::from(bytes.next()?);
    if count > MAX_NETWORKS {
        return None;
    }
    let mut credentials = Vec::with_capacity(count);
    for _ in 0..count {
        let ssid_len = usize::from(bytes.next()?);
        if ssid_len == 0 || ssid_len > MAX_SSID_BYTES {
            return None;
        }
        let ssid: Vec<u8> = bytes.by_ref().take(ssid_len).collect();
        let password_len = usize::from(bytes.next().filter(|_| ssid.len() == ssid_len)?);
        if password_len > MAX_PASSWORD_BYTES {
            return None;
        }
        let password: Vec<u8> =
            bytes.by_ref().take(password_len).enumerate().map(|(i, byte)| byte ^ CPP_KEY[i % 7]).collect();
        if password.len() != password_len || !valid(&ssid, &password) {
            return None;
        }
        // C++ keeps a repeated name and finds the first; so does this, by keeping only it.
        if !credentials.iter().any(|known: &Credential| known.ssid == ssid) {
            credentials.push(Credential { ssid, password });
        }
    }
    Some(credentials)
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data)
}

/// The saved networks and their file.
#[derive(Debug)]
pub struct WifiStore {
    path: PathBuf,
    credentials: Vec<Credential>,
}

impl WifiStore {
    /// The store of the data folder `data_root`, empty until [`WifiStore::load`].
    pub fn new(data_root: &Path) -> Self {
        Self { path: data_root.join(FILE), credentials: Vec::new() }
    }

    fn backup(&self) -> PathBuf {
        self.path.with_extension("txt.bak")
    }

    fn temporary(&self) -> PathBuf {
        self.path.with_extension("txt.tmp")
    }

    pub fn credentials(&self) -> &[Credential] {
        &self.credentials
    }

    /// Reads the file, or its backup when the file is missing or damaged. If neither reads,
    /// the networks in memory stay as they were.
    pub fn load(&mut self) -> bool {
        let parse = |path: &Path| read_bounded(path).ok().and_then(|data| parse_text(std::str::from_utf8(&data).ok()?));
        // The backup also stands in for a damaged file.
        let parsed = parse(&self.path).or_else(|| parse(&self.backup()));
        match parsed {
            Some(credentials) => {
                self.credentials = credentials;
                true
            }
            None => false,
        }
    }

    /// `saveToFile`: the temporary file, the old one to `.bak`, the new one in place.
    fn save(&self) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut text = HEADER.to_string();
        for credential in &self.credentials {
            text.push_str(&format!(
                "{KEY}{} {}\n",
                base64_encode(&credential.ssid),
                base64_encode(&credential.password)
            ));
        }
        let temporary = self.temporary();
        let written = std::fs::File::create(&temporary).and_then(|mut file| {
            io::Write::write_all(&mut file, text.as_bytes())?;
            file.sync_all()
        });
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        let backup = self.backup();
        let had_file = self.path.exists();
        if had_file {
            let _ = std::fs::remove_file(&backup);
            if let Err(error) = std::fs::rename(&self.path, &backup) {
                let _ = std::fs::remove_file(&temporary);
                return Err(error);
            }
        }
        if let Err(error) = std::fs::rename(&temporary, &self.path) {
            if had_file {
                let _ = std::fs::rename(&backup, &self.path);
            }
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        let _ = std::fs::remove_file(&backup);
        Ok(())
    }

    /// Applies `change` and saves; if saving fails, memory goes back to how it was.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Credential>) -> bool) -> bool {
        let previous = self.credentials.clone();
        if !change(&mut self.credentials) {
            self.credentials = previous;
            return false;
        }
        if self.save().is_ok() {
            return true;
        }
        self.credentials = previous;
        false
    }

    fn position(&self, ssid: &[u8]) -> Option<usize> {
        self.credentials.iter().position(|credential| credential.ssid == ssid)
    }

    pub fn find(&self, ssid: &[u8]) -> Option<&Credential> {
        self.position(ssid).map(|index| &self.credentials[index])
    }

    /// `addCredential`: a new network at the end, or a new password for a known one.
    pub fn add(&mut self, ssid: &[u8], password: &[u8]) -> bool {
        if !valid(ssid, password) {
            return false;
        }
        let index = self.position(ssid);
        self.change(|credentials| match index {
            Some(index) => {
                credentials[index].password = password.to_vec();
                true
            }
            None if credentials.len() < MAX_NETWORKS => {
                credentials.push(Credential { ssid: ssid.to_vec(), password: password.to_vec() });
                true
            }
            None => false,
        })
    }

    /// `updateCredential`: a new name and password in the same place; not onto another
    /// saved name.
    pub fn update(&mut self, current: &[u8], ssid: &[u8], password: &[u8]) -> bool {
        if !valid(ssid, password) {
            return false;
        }
        let Some(index) = self.position(current) else { return false };
        if current != ssid && self.position(ssid).is_some() {
            return false;
        }
        self.change(|credentials| {
            credentials[index] = Credential { ssid: ssid.to_vec(), password: password.to_vec() };
            true
        })
    }

    /// `removeCredential`.
    pub fn remove(&mut self, ssid: &[u8]) -> bool {
        let Some(index) = self.position(ssid) else { return false };
        self.change(|credentials| {
            credentials.remove(index);
            true
        })
    }

    /// `moveCredential`: one place up (-1) or down (1).
    pub fn move_by(&mut self, ssid: &[u8], direction: i32) -> bool {
        let Some(index) = self.position(ssid) else { return false };
        let next = match direction {
            -1 => index.checked_sub(1),
            1 => Some(index + 1).filter(|next| *next < self.credentials.len()),
            _ => None,
        };
        let Some(next) = next else { return false };
        self.change(|credentials| {
            credentials.swap(index, next);
            true
        })
    }

    /// `promoteCredential`: the network just connected to goes first.
    pub fn promote(&mut self, ssid: &[u8]) -> bool {
        match self.position(ssid) {
            None => false,
            Some(0) => true,
            Some(index) => self.change(|credentials| {
                let connected = credentials.remove(index);
                credentials.insert(0, connected);
                true
            }),
        }
    }

    /// `clearAll`.
    pub fn clear(&mut self) -> bool {
        self.change(|credentials| {
            credentials.clear();
            true
        })
    }
}

/// Networks saved in the data folder, for the settings screen.
pub fn saved_count(data_root: &Path) -> usize {
    let mut store = WifiStore::new(data_root);
    store.load();
    store.credentials().len()
}

/// Brings the networks of the C++ firmware over when there is no `wifi.txt` yet (nor its
/// backup). `wifi.bin` itself stays. True when networks were written.
pub fn migrate_cpp(sd_root: &Path, data_root: &Path) -> bool {
    let mut store = WifiStore::new(data_root);
    // A card that cannot say whether the file is there counts as having it.
    let present = |path: &Path| path.try_exists().unwrap_or(true);
    if present(&store.path) || present(&store.backup()) {
        return false;
    }
    let cpp = sd_root.join(CPP_FILE);
    let data = read_bounded(&cpp).or_else(|_| read_bounded(&cpp.with_extension("bin.bak")));
    let Some(credentials) = data.ok().as_deref().and_then(parse_cpp) else { return false };
    if credentials.is_empty() {
        return false;
    }
    store.credentials = credentials;
    store.save().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-wifi-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ssids(store: &WifiStore) -> Vec<&[u8]> {
        store.credentials().iter().map(|credential| credential.ssid.as_slice()).collect()
    }

    #[test]
    fn base64_round_trips() {
        for (plain, encoded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64_encode(plain.as_bytes()), encoded);
            assert_eq!(base64_decode(encoded).unwrap(), plain.as_bytes());
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode(&base64_encode(&all)).unwrap(), all);
        assert_eq!(base64_decode("Zm8").unwrap(), b"fo", "padding is optional");
        assert!(base64_decode("Z").is_none());
        assert!(base64_decode("Zm9v!").is_none());
    }

    /// The order cases of `WifiCredentialOrderTest.cpp`.
    #[test]
    fn order_follows_cpp() {
        let data = temp("order");
        let mut store = WifiStore::new(&data);
        assert!(store.add(b"First", b"one") && store.add(b"Second", b"zebra42") && store.add(b"Third", b"three"));
        assert!(store.move_by(b"Third", -1));
        assert_eq!(ssids(&store)[1], b"Third");
        assert!(store.move_by(b"First", 1));
        assert_eq!(ssids(&store)[0], b"Third");
        assert!(store.promote(b"Second"));
        assert_eq!(ssids(&store)[0], b"Second");
        let mut reloaded = WifiStore::new(&data);
        assert!(reloaded.load());
        assert_eq!(ssids(&reloaded), ssids(&store), "the order survives a restart");
        assert!(!store.move_by(b"Second", -1));
        assert!(!store.move_by(b"Unknown", 1));
        assert!(store.update(b"Third", b"Renamed", b"updated"));
        assert!(store.find(b"Third").is_none());
        assert_eq!(ssids(&store)[1], b"Renamed", "an edited network keeps its place");
        assert!(!store.update(b"Renamed", b"Second", b"overwrite"), "no edit onto another name");
        assert!(reloaded.load());
        assert_eq!(reloaded.find(b"Renamed").unwrap().password, b"updated");
        assert!(store.remove(b"Renamed"));
        assert!(store.find(b"Renamed").is_none());
        assert!(!store.add(b"", b"secret"));
        assert!(!store.add(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", b"secret"));
        assert!(!store.add(b"x", &[b'p'; 65]));
        for index in 0..6 {
            assert!(store.add(format!("N{index}").as_bytes(), b""));
        }
        assert_eq!(store.credentials().len(), MAX_NETWORKS);
        assert!(!store.add(b"Ninth", b""), "eight networks at most");
        assert!(store.add(b"N0", b"new"), "a known network still takes a new password");

        let text = std::fs::read_to_string(data.join(FILE)).unwrap();
        assert!(text.starts_with('#') && !text.contains("zebra42") && text.contains(&base64_encode(b"zebra42")));
        assert!(!format!("{:?}", store.find(b"Second").unwrap()).contains("zebra42"), "no password in Debug");
    }

    #[test]
    fn a_failed_save_keeps_memory_and_file() {
        let data = temp("failure");
        let mut store = WifiStore::new(&data);
        assert!(store.add(b"First", b"one") && store.add(b"Second", b"two"));
        // A directory where the temporary file goes makes every save fail.
        std::fs::create_dir_all(data.join("wifi.txt.tmp")).unwrap();
        assert!(!store.move_by(b"Second", -1));
        assert_eq!(ssids(&store), [b"First".as_slice(), b"Second"]);
        assert!(!store.remove(b"First"));
        assert!(store.find(b"First").is_some());
        let mut reloaded = WifiStore::new(&data);
        assert!(reloaded.load());
        assert_eq!(ssids(&reloaded), [b"First".as_slice(), b"Second"]);
        // Only the backup left, as after a power loss between the two renames.
        std::fs::remove_dir(data.join("wifi.txt.tmp")).unwrap();
        std::fs::rename(data.join(FILE), data.join("wifi.txt.bak")).unwrap();
        assert!(WifiStore::new(&data).load());
    }

    #[test]
    fn damaged_files_are_refused() {
        let data = temp("damaged");
        let mut store = WifiStore::new(&data);
        assert!(store.add(b"Keep", b"pass"));
        let line =
            |ssid: &[u8], password: &[u8]| format!("network={} {}\n", base64_encode(ssid), base64_encode(password));
        for text in [
            "network=!!! cGFzcw==\n".to_string(),
            "network=\n".to_string(),
            line(&[b'S'; 33], b"pass"),
            line(b"A\0B", b"pass"),
            line(b"Keep", &[b'P'; 65]),
            line(b"a", b"x") + &line(b"a", b"y"),
            (0..9).map(|index| line(format!("N{index}").as_bytes(), b"")).collect(),
            format!("network={} {} extra\n", base64_encode(b"a"), base64_encode(b"b")),
        ] {
            std::fs::write(data.join(FILE), &text).unwrap();
            assert!(!store.load(), "{text:?}");
            assert_eq!(store.find(b"Keep").unwrap().password, b"pass", "a failed load keeps the networks");
        }
        // A damaged file with a good backup: the backup is read.
        std::fs::write(data.join("wifi.txt.bak"), line(b"Spare", b"")).unwrap();
        std::fs::write(data.join(FILE), "network=!\n").unwrap();
        assert!(store.load());
        assert!(store.find(b"Spare").is_some());
        std::fs::remove_file(data.join("wifi.txt.bak")).unwrap();
        std::fs::write(data.join(FILE), format!("\u{feff}# x\nfuture=1\n{}", line(b"Bom", b""))).unwrap();
        assert!(store.load(), "a byte order mark and unknown keys are fine");
        assert!(store.find(b"Bom").is_some());
        std::fs::write(
            data.join(FILE),
            format!("# x\n\n{}network={}\n", line(&[b'S'; 32], &[b'P'; 64]), base64_encode(b"Open")),
        )
        .unwrap();
        assert!(store.load());
        assert_eq!(store.find(&[b'S'; 32]).unwrap().password, [b'P'; 64]);
        assert!(store.find(b"Open").unwrap().password.is_empty(), "open networks have no password");
    }

    fn cpp_record(ssid: &[u8], password: &[u8]) -> Vec<u8> {
        let mut data = vec![ssid.len() as u8];
        data.extend_from_slice(ssid);
        data.push(password.len() as u8);
        data.extend(password.iter().enumerate().map(|(i, byte)| byte ^ CPP_KEY[i % 7]));
        data
    }

    /// The damaged files of `WifiCredentialOrderTest.cpp`.
    #[test]
    fn cpp_files_parse_as_cpp_reads_them() {
        let valid = [vec![1, 1], cpp_record(b"Keep", b"pass")].concat();
        assert_eq!(parse_cpp(&valid).unwrap(), [Credential { ssid: b"Keep".to_vec(), password: b"pass".to_vec() }]);
        let damaged: Vec<Vec<u8>> = vec![
            vec![],
            vec![1],
            vec![2, 0],
            vec![1, 9],
            vec![1, 1],
            vec![1, 1, 0],
            [vec![1, 1], cpp_record(&[b'S'; 33], b"pass")].concat(),
            b"\x01\x01\x04Ke".to_vec(),
            valid[..7].to_vec(),
            [vec![1, 1], cpp_record(b"Keep", &[b'P'; 65])].concat(),
            valid[..valid.len() - 1].to_vec(),
            [vec![1, 2], cpp_record(b"Other", b"changed")].concat(),
            [vec![1, 1], cpp_record(b"A\0B", b"pass")].concat(),
            [vec![1, 1], cpp_record(b"Keep", b"a\0b")].concat(),
        ];
        for data in damaged {
            assert!(parse_cpp(&data).is_none(), "{data:?}");
        }
        let repeated = [vec![1, 2], cpp_record(b"Home", b"a"), cpp_record(b"Home", b"b")].concat();
        let parsed = parse_cpp(&repeated).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].password, b"a", "the first of a repeated name, as C++ finds it");
        let repeated = [vec![1, 2], cpp_record(b"Home", b"a"), cpp_record(b"Home", b"b")].concat();
        let parsed = parse_cpp(&repeated).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].password, b"a", "the first of a repeated name, as C++ finds it");
        let boundary = [vec![1, 2], cpp_record(&[b'S'; 32], &[b'P'; 64]), cpp_record(b"Open", b"")].concat();
        let parsed = parse_cpp(&boundary).unwrap();
        assert_eq!(parsed[0].password, [b'P'; 64]);
        assert!(parsed[1].password.is_empty());
    }

    #[test]
    fn cpp_networks_move_over_once() {
        let card = temp("migrate");
        let data = card.join(crate::DATA_DIR);
        std::fs::create_dir_all(card.join(".papyrix")).unwrap();
        let cpp = [vec![1, 2], cpp_record(b"Home", b"secret"), cpp_record(b"Cafe", b"")].concat();
        std::fs::write(card.join(CPP_FILE), &cpp).unwrap();
        assert!(migrate_cpp(&card, &data));
        assert!(card.join(CPP_FILE).is_file(), "wifi.bin stays for the C++ firmware");
        let mut store = WifiStore::new(&data);
        assert!(store.load());
        assert_eq!(ssids(&store), [b"Home".as_slice(), b"Cafe"]);
        assert_eq!(store.find(b"Home").unwrap().password, b"secret");
        // Once there, wifi.txt wins: changes made here are not overwritten.
        assert!(store.remove(b"Cafe"));
        assert!(!migrate_cpp(&card, &data));
        assert!(store.load());
        assert_eq!(ssids(&store), [b"Home".as_slice()]);

        let other = temp("migrate-damaged");
        std::fs::create_dir_all(other.join(".papyrix")).unwrap();
        std::fs::write(other.join(CPP_FILE), [1, 1, 0]).unwrap();
        assert!(!migrate_cpp(&other, &other.join(crate::DATA_DIR)));
        assert!(!other.join(crate::DATA_DIR).join(FILE).exists());
    }
}
