//! The signature of a firmware image: Ed25519 over the image, kept inside it, in the reserved
//! words at the end of its `esp_app_desc_t`, so that a signed image is still a plain ESP-IDF
//! image of the same layout. The ESP-IDF bootloader, `esp_ota_end` and the card updater of
//! PapyriX take it as they take any image; only the checksum byte and the appended SHA-256
//! change when the signer writes the signature.
//!
//! The block, 72 bytes at offset 184 of the descriptor (`reserv2` of ESP-IDF 5.x), which is the
//! start of the first segment:
//!
//! | Offset | Size | Field |
//! | --- | --- | --- |
//! | 184 | 4 | magic `PRSG` |
//! | 188 | 4 | key id: the first 4 bytes of the SHA-256 of the public key |
//! | 192 | 64 | the Ed25519 signature |
//!
//! The signed message is [`DOMAIN`] followed by the SHA-256 of the image from its first byte up
//! to the checksum byte that ends the padding, not included, with the 64 signature bytes as
//! zeros. The checksum and the appended SHA-256 follow from the bytes signed, so they are left
//! out and the signer writes them again; the magic and the key id are signed.

use std::fmt;

use super::sha256::Sha256;
use super::{APP_DESC_MAGIC, APP_DESC_SIZE, CHECKSUM_SEED, HEADER_SIZE, IMAGE_MAGIC, ImageError, SEGMENT_HEADER_SIZE};

/// Where the block starts in the descriptor, and its size.
pub const BLOCK_OFFSET: usize = 184;
pub const BLOCK_SIZE: usize = 72;
/// The first bytes of a block.
pub const MAGIC: [u8; 4] = *b"PRSG";
/// Where the signature starts in the descriptor, and its size.
const SIGNATURE_OFFSET: usize = BLOCK_OFFSET + 8;
pub const SIGNATURE_SIZE: usize = 64;
/// The signature's place in the image file: the descriptor starts the first segment's data.
pub const SIGNATURE_START: u64 = (HEADER_SIZE + SEGMENT_HEADER_SIZE + SIGNATURE_OFFSET) as u64;
pub const SIGNATURE_END: u64 = SIGNATURE_START + SIGNATURE_SIZE as u64;
/// The start of every signed message, so that a signature over an image means nothing else.
pub const DOMAIN: &[u8] = b"paperust firmware image v1\0";

const _: () = assert!(BLOCK_OFFSET + BLOCK_SIZE == APP_DESC_SIZE);

/// The id of a public key: the first 4 bytes of its SHA-256.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyId(pub [u8; 4]);

impl KeyId {
    pub fn of(public: &[u8; 32]) -> KeyId {
        let mut sha = Sha256::new();
        sha.update(public);
        let digest = sha.finish();
        KeyId([digest[0], digest[1], digest[2], digest[3]])
    }
}

impl fmt::Debug for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// A public key the updater trusts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedKey {
    /// What the key is, for the log: `release-1`, `development`.
    pub name: &'static str,
    pub public: [u8; 32],
}

impl TrustedKey {
    pub fn id(&self) -> KeyId {
        KeyId::of(&self.public)
    }
}

/// The name of [`DEV_KEY`], unique to it: an image that trusts the key holds the name (the
/// firmware logs the names of its keys), so `just fw` makes sure a release image does not.
pub const DEV_KEY_MARKER: &str = "paperust-development-signing-key";

/// The key of local builds and of the simulator. Its private half is in the repository
/// (`crates/paperust-platform/keys/paperust-development-signing-key.pem`), so anyone can sign
/// with it: a release image never trusts it (the `dev-key` feature is off).
pub const DEV_KEY: TrustedKey = TrustedKey {
    name: DEV_KEY_MARKER,
    public: [
        0x7d, 0xbc, 0x32, 0x8f, 0xcf, 0x52, 0x69, 0x26, 0xc7, 0x35, 0x5b, 0x62, 0x98, 0xea, 0x77, 0x3b, 0x51, 0x74,
        0xeb, 0x1a, 0x08, 0x0f, 0xf6, 0x46, 0x6b, 0xef, 0x43, 0xf3, 0xce, 0xf2, 0xe1, 0xe5,
    ],
};

/// The release keys, after the keys given: the public halves of the keys the owner signs
/// releases with, kept outside the repository (docs/RELEASE.md). Add a key as
/// `TrustedKey { name: "release-1", public: [..] }` (`just keygen` prints it) after `$extra`.
macro_rules! release_keys {
    ($($extra:expr),*) => {
        &[
            $($extra,)*
            TrustedKey {
                name: "release-1",
                public: [
                    0x52, 0x8c, 0x92, 0x34, 0x72, 0x95, 0x46, 0x6f, 0xe8, 0xb4, 0xe9, 0x78, 0x1c, 0x09, 0xa9, 0xa6,
                    0xb3, 0xd7, 0x31, 0x15, 0x32, 0x77, 0xf2, 0x75, 0xc9, 0x09, 0xff, 0xa4, 0xe7, 0x1e, 0x7f, 0x1b,
                ],
            },
        ]
    };
}

/// The release keys.
pub const RELEASE_KEYS: &[TrustedKey] = release_keys!();

/// The keys this build trusts: the release keys, and the development key with `dev-key`, so that
/// a device running a local build also takes a release.
#[cfg(feature = "dev-key")]
pub const TRUSTED_KEYS: &[TrustedKey] = release_keys!(DEV_KEY);
#[cfg(not(feature = "dev-key"))]
pub const TRUSTED_KEYS: &[TrustedKey] = RELEASE_KEYS;

/// A signature block as read from a descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub key: KeyId,
    pub signature: [u8; SIGNATURE_SIZE],
}

impl Block {
    /// The block of the descriptor `desc` (256 bytes or more), if it has the magic.
    pub fn read(desc: &[u8]) -> Option<Block> {
        let block = desc.get(BLOCK_OFFSET..BLOCK_OFFSET + BLOCK_SIZE)?;
        if block.get(..4)? != MAGIC {
            return None;
        }
        let key = KeyId(block.get(4..8)?.try_into().ok()?);
        let signature = block.get(8..)?.try_into().ok()?;
        Some(Block { key, signature })
    }
}

/// The signed message for an image whose digest is `digest`.
pub fn message(digest: &[u8; 32]) -> Vec<u8> {
    [DOMAIN, digest].concat()
}

/// Checks `block` over the image digest `digest` against `keys`: the key that signed it.
pub fn check(block: &Block, digest: &[u8; 32], keys: &[TrustedKey]) -> Result<KeyId, ImageError> {
    let key = keys.iter().find(|key| key.id() == block.key).ok_or(ImageError::UnknownKey)?;
    let public = ed25519_compact::PublicKey::new(key.public);
    let signature = ed25519_compact::Signature::new(block.signature);
    public.verify(message(digest), &signature).map_err(|_| ImageError::BadSignature)?;
    Ok(block.key)
}

/// The digest of the signed bytes of an image, fed in order: the signature's bytes count as
/// zeros, and [`SignedDigest::finish`] leaves out the checksum byte.
pub(crate) struct SignedDigest {
    sha: Sha256,
    pos: u64,
}

impl SignedDigest {
    pub(crate) fn new() -> Self {
        SignedDigest { sha: Sha256::new(), pos: 0 }
    }

    /// The next bytes of the image, from its start on; not the checksum byte or what follows.
    pub(crate) fn update(&mut self, data: &[u8]) {
        let start = self.pos;
        let end = start + data.len() as u64;
        self.pos = end;
        if end <= SIGNATURE_START || start >= SIGNATURE_END {
            self.sha.update(data);
            return;
        }
        let zero_from = (SIGNATURE_START.max(start) - start) as usize;
        let zero_to = (SIGNATURE_END.min(end) - start) as usize;
        self.sha.update(data.get(..zero_from).unwrap_or_default());
        self.sha.update(&[0; SIGNATURE_SIZE][..zero_to - zero_from]);
        self.sha.update(data.get(zero_to..).unwrap_or_default());
    }

    pub(crate) fn finish(self) -> [u8; 32] {
        self.sha.finish()
    }
}

/// Where the parts of an image are, for the signer.
struct Layout {
    /// The end of the padding: the checksum byte is just before it.
    pad_end: usize,
    hash_appended: bool,
    /// The segments' data, as ranges of the file.
    segments: Vec<std::ops::Range<usize>>,
}

fn layout(image: &[u8]) -> Result<Layout, ImageError> {
    let header = image.get(..HEADER_SIZE).ok_or(ImageError::TooSmall)?;
    if header[0] != IMAGE_MAGIC {
        return Err(ImageError::BadMagic);
    }
    let hash_appended = header[super::HASH_APPENDED_OFFSET] != 0;
    let mut pos = HEADER_SIZE;
    let mut segments = Vec::new();
    for _ in 0..header[1] {
        let segment_header = image.get(pos..pos + SEGMENT_HEADER_SIZE).ok_or(ImageError::BadSegments)?;
        let len = u32::from_le_bytes([segment_header[4], segment_header[5], segment_header[6], segment_header[7]]);
        let start = pos + SEGMENT_HEADER_SIZE;
        let end = start.checked_add(len as usize).filter(|&end| end <= image.len()).ok_or(ImageError::BadSegments)?;
        segments.push(start..end);
        pos = end;
    }
    let pad_end = (pos + 16) & !15;
    let expected = pad_end + if hash_appended { 32 } else { 0 };
    if expected != image.len() {
        return Err(ImageError::BadSize);
    }
    Ok(Layout { pad_end, hash_appended, segments })
}

/// Checks the signature of `image`, a whole application image, against `keys` alone, without
/// the board rules of [`super::verify_image`]: for the signer, which checks what it wrote.
pub fn check_image(image: &[u8], keys: &[TrustedKey]) -> Result<KeyId, ImageError> {
    let layout = layout(image)?;
    let first = layout.segments.first().ok_or(ImageError::BadSegments)?;
    let desc = image.get(first.start..first.end.min(first.start + APP_DESC_SIZE)).ok_or(ImageError::BadSegments)?;
    let block = Block::read(desc).ok_or(ImageError::Unsigned)?;
    let mut digest = SignedDigest::new();
    digest.update(image.get(..layout.pad_end - 1).ok_or(ImageError::BadSize)?);
    check(&block, &digest.finish(), keys)
}

/// Signs `image`, an ESP-IDF application image with an `esp_app_desc_t` at the start of its
/// first segment, in place: writes the block with `key` and the signature `sign` makes of the
/// message it is given, then the checksum and the appended SHA-256 again. Any image with a
/// descriptor can be signed (a PapyriX release too); the board and version checks are the
/// updater's.
pub fn sign_image(image: &mut [u8], key: KeyId, sign: impl FnOnce(&[u8]) -> [u8; 64]) -> Result<(), ImageError> {
    let layout = layout(image)?;
    let first = layout.segments.first().ok_or(ImageError::BadSegments)?;
    let desc_start = first.start;
    if first.len() < APP_DESC_SIZE
        || image.get(desc_start..desc_start + 4) != Some(&APP_DESC_MAGIC.to_le_bytes()[..])
        || desc_start as u64 + SIGNATURE_OFFSET as u64 != SIGNATURE_START
    {
        return Err(ImageError::BadDescriptor);
    }
    let block = desc_start + BLOCK_OFFSET;
    // Bytes some later ESP-IDF put there are never overwritten; an earlier signature is.
    let reserved = &image[block..block + BLOCK_SIZE];
    if reserved[..4] != MAGIC && reserved.iter().any(|&byte| byte != 0) {
        return Err(ImageError::BadDescriptor);
    }
    image[block..block + 4].copy_from_slice(&MAGIC);
    image[block + 4..block + 8].copy_from_slice(&key.0);
    image[block + 8..block + BLOCK_SIZE].fill(0);
    let mut digest = SignedDigest::new();
    digest.update(&image[..layout.pad_end - 1]);
    let signature = sign(&message(&digest.finish()));
    image[block + 8..block + BLOCK_SIZE].copy_from_slice(&signature);
    let checksum = layout
        .segments
        .iter()
        .fold(CHECKSUM_SEED, |acc, range| image[range.clone()].iter().fold(acc, |acc, b| acc ^ b));
    image[layout.pad_end - 1] = checksum;
    if layout.hash_appended {
        let mut sha = Sha256::new();
        sha.update(&image[..layout.pad_end]);
        let hash = sha.finish();
        image[layout.pad_end..layout.pad_end + 32].copy_from_slice(&hash);
    }
    Ok(())
}
