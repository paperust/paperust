//! The release manifest: the signed list of the images of a release, which the update over
//! Wi-Fi reads first. Plain ASCII, one field a line, ended by `\n`:
//!
//! ```text
//! paperust release 1
//! version 0.1.0
//! image x4pro 5144688 <64 hex digits: SHA-256 of the file> paperust-x4pro.bin
//! image xteink_c3 5141536 <SHA-256> paperust-xteink-c3.bin
//! key 4e08c79a
//! signature <128 hex digits>
//! ```
//!
//! The signature is Ed25519 over [`DOMAIN`] and every byte before the `signature` line, by a
//! key the caller trusts ([`super::signature::RELEASE_KEYS`] on a device). So a mirror read over plain HTTP can hold an
//! update back, but can neither change one nor offer an older version as new: the reader takes
//! only a version above its own ([`Version`]), and only the bytes whose SHA-256 is here. The
//! image carries its own signature besides, checked when it is written.
//!
//! Lines of an unknown name before `key` are skipped, so that a later release can say more.

use std::fmt;

use super::Sha256;
use super::signature::{KeyId, TrustedKey};

/// The name of the manifest next to the images.
pub const FILE: &str = "paperust-release.txt";
/// The largest manifest read.
pub const MAX_SIZE: usize = 4096;
/// The start of the signed message, so that a signature over a manifest means nothing else.
pub const DOMAIN: &[u8] = b"paperust release manifest v1\0";
const TITLE: &str = "paperust release 1";
const SIGNATURE: &str = "signature ";
/// The longest file name of an image.
const MAX_NAME: usize = 64;

/// A version of the firmware: three numbers. A suffix after `+` (`+remote`) is not part of the
/// order; anything else after the numbers is not a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let numbers = text.split_once('+').map_or(text, |(numbers, _)| numbers);
        let mut parts = numbers.split('.').map(|part| {
            let digits = part.bytes().all(|byte| byte.is_ascii_digit());
            // One way to write each version.
            let padded = part.len() > 1 && part.starts_with('0');
            if digits && !padded { part.parse::<u16>().ok() } else { None }
        });
        let version = Version { major: parts.next()??, minor: parts.next()??, patch: parts.next()?? };
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// An image of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseImage {
    /// The size and the SHA-256 of the whole file.
    pub size: u64,
    pub sha256: [u8; 32],
    /// The file next to the manifest: letters, digits, `-`, `_` and `.`, not first.
    pub file: String,
}

/// What a manifest says to one board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The image of the board; `None`: the release has none for it.
    pub image: Option<ReleaseImage>,
}

/// Why a manifest is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestError {
    /// Not a manifest, or a damaged one.
    Malformed,
    /// Signed with a key this build does not trust.
    UnknownKey,
    BadSignature,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ManifestError::Malformed => "malformed manifest",
            ManifestError::UnknownKey => "manifest signed with an unknown key",
            ManifestError::BadSignature => "manifest signature does not match",
        })
    }
}

impl std::error::Error for ManifestError {}

/// Reads `text`, checks its signature against `keys`, and picks the image of `board`
/// (the name after `paperust-` in its descriptor: `x4pro`, `xteink_c3`). Nothing of the manifest is used before the signature is checked.
pub fn read(text: &[u8], board: &str, keys: &[TrustedKey]) -> Result<Release, ManifestError> {
    let text = signed_part(text, keys)?;
    let mut lines = text.lines();
    if lines.next() != Some(TITLE) {
        return Err(ManifestError::Malformed);
    }
    let mut version = None;
    let mut image = None;
    for line in lines {
        if let Some(value) = line.strip_prefix("version ") {
            let parsed = Version::parse(value).ok_or(ManifestError::Malformed)?;
            if version.replace(parsed).is_some() {
                return Err(ManifestError::Malformed);
            }
        } else if let Some(value) = line.strip_prefix("image ") {
            let (name, parsed) = parse_image(value).ok_or(ManifestError::Malformed)?;
            if name == board && image.replace(parsed).is_some() {
                return Err(ManifestError::Malformed);
            }
        }
    }
    Ok(Release { version: version.ok_or(ManifestError::Malformed)?, image })
}

/// The part before the signature line, once the signature matches it.
fn signed_part<'t>(text: &'t [u8], keys: &[TrustedKey]) -> Result<&'t str, ManifestError> {
    let malformed = ManifestError::Malformed;
    if text.len() > MAX_SIZE || !text.is_ascii() {
        return Err(malformed);
    }
    let text = std::str::from_utf8(text).map_err(|_| malformed)?;
    let body = text.strip_suffix('\n').ok_or(malformed)?;
    let at = body.rfind('\n').ok_or(malformed)? + 1;
    let (signed, last) = body.split_at(at);
    let signature: [u8; 64] = last.strip_prefix(SIGNATURE).and_then(from_hex).ok_or(malformed)?;
    let key = signed.lines().next_back().and_then(|line| line.strip_prefix("key ")).and_then(from_hex);
    let key = KeyId(key.ok_or(malformed)?);
    let key = keys.iter().find(|trusted| trusted.id() == key).ok_or(ManifestError::UnknownKey)?;
    ed25519_compact::PublicKey::new(key.public)
        .verify(message(signed), &ed25519_compact::Signature::new(signature))
        .map_err(|_| ManifestError::BadSignature)?;
    Ok(signed)
}

fn message(signed: &str) -> Vec<u8> {
    [DOMAIN, signed.as_bytes()].concat()
}

fn parse_image(value: &str) -> Option<(&str, ReleaseImage)> {
    let mut fields = value.split(' ');
    let (board, size, sha256, file) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
    let size = size.parse().ok().filter(|_| size.bytes().all(|byte| byte.is_ascii_digit()))?;
    let image = ReleaseImage { size, sha256: from_hex(sha256)?, file: file.to_string() };
    (fields.next().is_none() && !board.is_empty() && is_file_name(file)).then_some((board, image))
}

/// A name that is safe in a URL and on the card as it is.
fn is_file_name(name: &str) -> bool {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    !name.is_empty() && name.len() <= MAX_NAME && !name.starts_with('.') && name.bytes().all(allowed)
}

/// `N` bytes of lower-case hex digits.
fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let mut out = [0; N];
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if pairs.len() != N || !rest.is_empty() {
        return None;
    }
    for (byte, [high, low]) in out.iter_mut().zip(pairs) {
        *byte = (digit(*high)? << 4) | digit(*low)?;
    }
    Some(out)
}

/// The SHA-256 of a file fed in parts, to compare with [`ReleaseImage::sha256`].
pub struct FileDigest(Sha256);

impl Default for FileDigest {
    fn default() -> Self {
        FileDigest(Sha256::new())
    }
}

impl FileDigest {
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    pub fn finish(self) -> [u8; 32] {
        self.0.finish()
    }
}

/// Writes the manifest of `version` with `images` (the board and its image), signed with `key`
/// by `sign`, which gets the message to sign: for `paperust-sign`.
pub fn write(
    version: Version,
    images: &[(&str, ReleaseImage)],
    key: KeyId,
    sign: impl FnOnce(&[u8]) -> [u8; 64],
) -> String {
    use fmt::Write;
    let hex = |bytes: &[u8]| bytes.iter().fold(String::new(), |out, byte| out + &format!("{byte:02x}"));
    let mut text = format!("{TITLE}\nversion {version}\n");
    for (board, image) in images {
        let _ = writeln!(text, "image {board} {} {} {}", image.size, hex(&image.sha256), image.file);
    }
    let _ = writeln!(text, "key {key}");
    let signature = sign(&message(&text));
    let _ = writeln!(text, "{SIGNATURE}{}", hex(&signature));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_compact::{KeyPair, Seed};

    fn pair(seed: u8) -> (KeyPair, TrustedKey) {
        let pair = KeyPair::from_seed(Seed::new([seed; 32]));
        let public = *pair.pk;
        (pair, TrustedKey { name: "test", public })
    }

    fn image(file: &str) -> ReleaseImage {
        ReleaseImage { size: 5_144_688, sha256: [0xab; 32], file: file.to_string() }
    }

    fn signed(version: &str, images: &[(&str, ReleaseImage)]) -> (String, TrustedKey) {
        let (pair, key) = pair(7);
        let text = write(Version::parse(version).unwrap(), images, key.id(), |message| *pair.sk.sign(message, None));
        (text, key)
    }

    #[test]
    fn a_manifest_reads_back_for_each_board() {
        let (text, key) = signed("1.2.3", &[("x4pro", image("a.bin")), ("xteink_c3", image("b.bin"))]);
        let read = |board| read(text.as_bytes(), board, &[key]).unwrap();
        assert_eq!(read("x4pro").version.to_string(), "1.2.3");
        assert_eq!(read("x4pro").image, Some(image("a.bin")));
        assert_eq!(read("xteink_c3").image, Some(image("b.bin")));
        assert_eq!(read("other").image, None);
    }

    #[test]
    fn any_changed_byte_is_refused() {
        let (text, key) = signed("1.2.3", &[("x4pro", image("a.bin"))]);
        for at in 0..text.len() {
            let mut bytes = text.clone().into_bytes();
            bytes[at] ^= 1;
            assert!(read(&bytes, "x4pro", &[key]).is_err(), "byte {at}");
        }
        for end in 0..text.len() {
            assert!(read(&text.as_bytes()[..end], "x4pro", &[key]).is_err(), "cut at {end}");
        }
        assert!(read(format!("{text}\n").as_bytes(), "x4pro", &[key]).is_err());
        assert!(read(format!("{text}version 9.0.0\n").as_bytes(), "x4pro", &[key]).is_err());
    }

    #[test]
    fn another_key_is_refused() {
        let (text, _) = signed("1.2.3", &[]);
        assert_eq!(read(text.as_bytes(), "x4pro", &[pair(8).1]), Err(ManifestError::UnknownKey));
        // The id of a trusted key with the signature of another one.
        let trusted = pair(8).1;
        let forged = write(Version::parse("9.0.0").unwrap(), &[], trusted.id(), |m| *pair(7).0.sk.sign(m, None));
        assert_eq!(read(forged.as_bytes(), "x4pro", &[trusted]), Err(ManifestError::BadSignature));
    }

    #[test]
    fn a_signed_manifest_that_makes_no_sense_is_refused() {
        let twice = [("x4pro", image("a.bin")), ("x4pro", image("b.bin"))];
        for images in [&twice[..], &[("x4pro", image("../a.bin"))], &[("x4pro", image(".a"))], &[("x4pro", image(""))]]
        {
            let (text, key) = signed("1.2.3", images);
            assert_eq!(read(text.as_bytes(), "x4pro", &[key]), Err(ManifestError::Malformed));
        }
    }

    #[test]
    fn versions_are_three_numbers_in_order() {
        let v = |text| Version::parse(text);
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.10.0") && v("0.0.1") > v("0.0.0"));
        assert_eq!(v("0.1.0+remote"), v("0.1.0"));
        for bad in
            ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.-3", "1.2.+3", "01.2.3", "1.2.3-rc1", "1.2.70000", " 1.2.3"]
        {
            assert_eq!(v(bad), None, "{bad}");
        }
    }
}
