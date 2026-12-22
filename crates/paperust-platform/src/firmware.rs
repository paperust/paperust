//! Checks an application image before a firmware update writes it to the spare slot.
//!
//! First written after `FirmwareUpdater::validate` and `FirmwareBoardTag.cpp` of the C++
//! firmware, with their tests. Only the check lives here; writing the slot and switching
//! `otadata` belong to the firmware. The image comes from a sequential reader in 4 KB chunks, so
//! memory stays bounded for any image size, and every length in the image is checked against the
//! declared file size.
//!
//! The ESP-IDF image layout: a 24-byte header (magic `0xE9`, segment count, chip ID at 12, the
//! "SHA-256 appended" flag at 23), then segments of an 8-byte header (load address, length) and
//! data, zero padding to a 16-byte boundary whose last byte is the XOR of all segment data seeded
//! with `0xEF`, and optionally the SHA-256 of everything before it.
//!
//! An image must name the board it is for, in one of two ways:
//!
//! - The Paperust descriptor: the standard `esp_app_desc_t` that ESP-IDF places at the start of
//!   the first segment (magic `0xABCD5432`), with `project_name` `paperust-<name>` and the
//!   firmware version in `version`. A `project_name` that starts with `paperust` decides alone:
//!   it must be `paperust-<name>` for this board and carry a well-formed version, or the image is
//!   refused, whatever tag it also carries.
//! - Any other image is judged as PapyriX judges it, so that the card can go back to PapyriX
//!   (owner's decision, 2026-12-16): the board tag `PAPYRIX-BOARD-V1:<name>;`, a static string in
//!   the image, is optional, and an image without it passes (PapyriX releases carry no tag).
//!   Paperust images carry the tag too, only so that the PapyriX updater installs them.
//!
//! In every case a tag for another board, a malformed or
//! unterminated tag, or two tags reject the image. Only segment data is scanned, and a tag may
//! not span two segments. Any other occurrence of the `PAPYRIX-BOARD-V1:` prefix in the image
//! breaks the check, so this module never spells the prefix out: the caller passes the whole
//! tag, which on the device is the tag static of the firmware itself.
//!
//! Last, the signature ([`signature`]): an Ed25519 signature by one of the rules' keys, kept in
//! the descriptor. A Paperust image must carry one. Any other image must too, unless the rules
//! allow unsigned foreign images ([`ImageRules::allowing_unsigned_foreign`]) and it carries
//! this board's PapyriX tag: the update from the card's settings screen does, after a second
//! confirmation on the device, so that the card can go back to PapyriX, whose releases we do
//! not sign (owner's decision, 2026-12-16).

pub mod release;
mod sha256;
pub mod signature;

use std::fmt;
use std::io::{self, Read};

use crate::{Board, Chip};
use sha256::Sha256;
use signature::{Block, KeyId, SignedDigest, TRUSTED_KEYS, TrustedKey};

/// Size of the application slots `app0` and `app1` in `partitions.csv`.
pub const APP_SLOT_SIZE: u64 = 0x64_0000;
/// Smaller files are rejected before reading, as `MIN_FIRMWARE_SIZE`.
pub const MIN_IMAGE_SIZE: u64 = 64 * 1024;
/// Chip IDs in the image header.
pub const CHIP_ID_ESP32_C3: u16 = 0x0005;
pub const CHIP_ID_ESP32_S3: u16 = 0x0009;

const IMAGE_MAGIC: u8 = 0xE9;
const HEADER_SIZE: usize = 24;
const SEGMENT_HEADER_SIZE: usize = 8;
const CHIP_ID_OFFSET: usize = 12;
const HASH_APPENDED_OFFSET: usize = 23;
const CHECKSUM_SEED: u8 = 0xEF;
const SHA_SIZE: usize = 32;
const CHUNK: usize = 4096;
/// Longest tag prefix (`PAPYRIX-BOARD-V1:` is 17 bytes) and board name the rules accept.
const MAX_PREFIX: usize = 32;
const MAX_NAME: usize = 64;
/// `esp_app_desc_t`: 256 bytes at the start of the first segment's data, with the magic word at
/// 0, `version[32]` at 16 and `project_name[32]` at 48.
const APP_DESC_SIZE: usize = 256;
const APP_DESC_MAGIC: u32 = 0xABCD_5432;
const APP_DESC_VERSION: usize = 16;
const APP_DESC_PROJECT_NAME: usize = 48;
const APP_DESC_FIELD: usize = 32;
/// A `project_name` that starts with this claims to be Paperust; a Paperust image for a board is
/// named `paperust-<board.firmware_tag()>`.
const APP_NAME_PREFIX: &[u8] = b"paperust";

/// Chip ID an image for `board` must carry.
pub const fn esp_chip_id(board: Board) -> u16 {
    match board.chip() {
        Chip::Esp32S3 => CHIP_ID_ESP32_S3,
        Chip::Esp32C3 => CHIP_ID_ESP32_C3,
    }
}

/// The tag prefix without its `:`: with the colon it would itself be a tag start in the image.
const TAG_PREFIX: &[u8] = b"PAPYRIX-BOARD-V1";

/// True when `tag` is `PAPYRIX-BOARD-V1:<board.firmware_tag()>;`. Usable in a `const` assertion
/// next to the tag static of the firmware.
pub const fn tag_names_board(tag: &[u8], board: Board) -> bool {
    let name = board.firmware_tag().as_bytes();
    if tag.len() != TAG_PREFIX.len() + name.len() + 2 || tag[tag.len() - 1] != b';' || tag[TAG_PREFIX.len()] != b':' {
        return false;
    }
    let mut j = 0;
    while j < TAG_PREFIX.len() {
        if tag[j] != TAG_PREFIX[j] {
            return false;
        }
        j += 1;
    }
    let start = tag.len() - name.len() - 1;
    let mut i = 0;
    while i < name.len() {
        if tag[start + i] != name[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// True when `name` is the `project_name` of the Paperust descriptor for `board`,
/// `paperust-<board.firmware_tag()>`. Usable in a `const` assertion next to the descriptor of the
/// firmware.
pub const fn app_name_names_board(name: &[u8], board: Board) -> bool {
    let tag = board.firmware_tag().as_bytes();
    let prefix = APP_NAME_PREFIX;
    if name.len() != prefix.len() + 1 + tag.len() || name.len() >= APP_DESC_FIELD || name[prefix.len()] != b'-' {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if name[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    let mut i = 0;
    while i < tag.len() {
        if name[prefix.len() + 1 + i] != tag[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// What an image must match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageRules<'a> {
    chip_id: u16,
    max_len: u64,
    /// The whole tag, `<prefix>:<name>;`.
    tag: &'a [u8],
    /// The board name of the tag; the Paperust descriptor must say `paperust-<name>`.
    name: &'a [u8],
    /// The keys a signature may be made with.
    keys: &'a [TrustedKey],
    /// An image without a Paperust descriptor may come without a signature.
    unsigned_foreign: bool,
}

impl<'a> ImageRules<'a> {
    /// Rules for an image of `max_len` bytes at most (capped at 4 GB). `None` unless `tag` is `<prefix>:<name>;`
    /// with a prefix of at most 32 bytes and a name of 1 to 64 bytes without `:` or `;`. A Paperust
    /// image must name the same board in its descriptor, as `paperust-<name>`.
    pub fn new(chip_id: u16, max_len: u64, tag: &'a [u8]) -> Option<Self> {
        let (_, name) = split_tag(tag)?;
        let valid = !name.is_empty() && name.len() <= MAX_NAME && !name.contains(&b';') && !name.contains(&b':');
        // No ESP32 flash reaches 4 GB; the cap keeps every offset sum far from overflow.
        let max_len = max_len.min(u64::from(u32::MAX));
        valid.then_some(ImageRules { chip_id, max_len, tag, name, keys: TRUSTED_KEYS, unsigned_foreign: false })
    }

    /// The same rules with signatures checked against `keys` instead of [`TRUSTED_KEYS`].
    pub fn with_keys(self, keys: &'a [TrustedKey]) -> Self {
        ImageRules { keys, ..self }
    }

    /// The same rules, letting an image without a Paperust descriptor (PapyriX) in unsigned:
    /// for the update from the card, which the user starts on the device.
    pub fn allowing_unsigned_foreign(self) -> Self {
        ImageRules { unsigned_foreign: true, ..self }
    }

    /// Rules for `board` and an application slot. `None` unless `tag` names this board.
    pub fn for_board(board: Board, tag: &'a [u8]) -> Option<Self> {
        if !tag_names_board(tag, board) {
            return None;
        }
        Self::new(esp_chip_id(board), APP_SLOT_SIZE, tag)
    }
}

/// Splits `<prefix>:<name>;` into the prefix (with the colon) and the name.
fn split_tag(tag: &[u8]) -> Option<(&[u8], &[u8])> {
    let body = tag.strip_suffix(b";")?;
    let colon = body.iter().position(|&byte| byte == b':')?;
    let (prefix, name) = body.split_at(colon + 1);
    (prefix.len() <= MAX_PREFIX).then_some((prefix, name))
}

/// A verified image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    /// Bytes to write to the slot: the whole file.
    pub len: u64,
    pub segments: u8,
    /// The image ends with a SHA-256, and it matched.
    pub sha256_appended: bool,
    /// The image carries the expected board tag; `false` for an untagged image.
    pub board_tagged: bool,
    /// Which firmware the image is, by the marker that named the board.
    pub firmware: Firmware,
    /// The key that signed it; `None` for an unsigned foreign image the rules let in.
    pub signed_by: Option<KeyId>,
}

/// The firmware of an accepted image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firmware {
    /// The Paperust descriptor names this board.
    Paperust { version: AppVersion },
    /// No Paperust descriptor: checked as PapyriX checks it, by the board tag when there is one
    /// ([`ImageInfo::board_tagged`]).
    Papyrix,
}

/// The `version` of a Paperust descriptor: 1 to 31 printable ASCII bytes without spaces.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AppVersion {
    bytes: [u8; APP_DESC_FIELD],
    len: u8,
}

impl AppVersion {
    /// The version of a NUL-terminated `version[32]` field, if well-formed.
    fn parse(field: &[u8]) -> Option<Self> {
        let len = field.iter().position(|&byte| byte == 0)?;
        let text = field.get(..len)?;
        if text.is_empty() || !text.iter().all(u8::is_ascii_graphic) {
            return None;
        }
        let mut bytes = [0u8; APP_DESC_FIELD];
        bytes.get_mut(..len)?.copy_from_slice(text);
        Some(AppVersion { bytes, len: u8::try_from(len).ok()? })
    }

    pub fn as_str(&self) -> &str {
        let text = self.bytes.get(..usize::from(self.len)).unwrap_or_default();
        // `parse` admits printable ASCII only.
        std::str::from_utf8(text).unwrap_or_default()
    }
}

impl fmt::Debug for AppVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for AppVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why an image was rejected. The names follow `FirmwareUpdateError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// Below `MIN_IMAGE_SIZE`.
    TooSmall,
    /// Larger than the slot.
    TooLarge,
    /// The reader failed or ended before the declared size (`UnexpectedEof`).
    Read(io::ErrorKind),
    BadMagic,
    /// Another chip, or rules without a known chip (ID 0).
    BadChip,
    /// A segment header or segment runs past the end of the file.
    BadSegments,
    /// The file size differs from the layout (plus the reader gave more than the declared size).
    BadSize,
    BadChecksum,
    BadSha,
    /// A Paperust descriptor or a board tag for another board; a tag malformed, split across
    /// segments, or repeated.
    BadBoard,
    /// A Paperust descriptor whose version is not 1 to 31 printable ASCII bytes; for the
    /// signer, an image without a descriptor.
    BadDescriptor,
    /// No signature, where one is needed.
    Unsigned,
    /// Signed with a key the rules do not hold.
    UnknownKey,
    /// The signature does not match the image.
    BadSignature,
}

impl ImageError {
    pub fn as_str(self) -> &'static str {
        match self {
            ImageError::TooSmall => "Firmware file is too small",
            ImageError::TooLarge => "Firmware file is too large",
            ImageError::Read(_) => "Firmware file read error",
            ImageError::BadMagic => "Not a firmware image",
            ImageError::BadChip => "Firmware is for another chip",
            ImageError::BadSegments => "Firmware segments are damaged",
            ImageError::BadSize => "Firmware size mismatch",
            ImageError::BadChecksum => "Firmware checksum mismatch",
            ImageError::BadSha => "Firmware SHA-256 mismatch",
            ImageError::BadBoard => "Firmware is for another board",
            ImageError::BadDescriptor => "Firmware description is damaged",
            ImageError::Unsigned => "Firmware is not signed",
            ImageError::UnknownKey => "Firmware is signed with an unknown key",
            ImageError::BadSignature => "Firmware signature is not valid",
        }
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for ImageError {}

/// Checks the image of `len` bytes that `reader` yields, in the order of the C++ updater: size,
/// magic, chip, segment layout, total size, checksum, SHA-256, then the board: the Paperust
/// descriptor, or else the PapyriX board tag if any; last the signature. Reads the whole image
/// and then makes sure the reader has nothing more.
pub fn verify_image(mut reader: impl Read, len: u64, rules: &ImageRules<'_>) -> Result<ImageInfo, ImageError> {
    if len < MIN_IMAGE_SIZE {
        return Err(ImageError::TooSmall);
    }
    if len > rules.max_len {
        return Err(ImageError::TooLarge);
    }

    let mut header = [0u8; HEADER_SIZE];
    read_exact(&mut reader, &mut header)?;
    if header[0] != IMAGE_MAGIC {
        return Err(ImageError::BadMagic);
    }
    let chip_id = u16::from_le_bytes([header[CHIP_ID_OFFSET], header[CHIP_ID_OFFSET + 1]]);
    if rules.chip_id == 0 || chip_id != rules.chip_id {
        return Err(ImageError::BadChip);
    }
    let segments = header[1];
    let hash_appended = header[HASH_APPENDED_OFFSET] != 0;

    let mut sha = Sha256::new();
    sha.update(&header);
    let mut signed = SignedDigest::new();
    signed.update(&header);
    let mut checksum = CHECKSUM_SEED;
    let mut scanner = BoardTagScanner::new(rules.tag);
    let mut app_desc = [0u8; APP_DESC_SIZE];
    let mut app_desc_len = 0usize;
    // On the heap: the web server's thread, 16 KiB of stack, checks uploads with it.
    let mut buf = vec![0u8; CHUNK];
    let mut pos = HEADER_SIZE as u64;

    for segment in 0..segments {
        if pos + SEGMENT_HEADER_SIZE as u64 > len {
            return Err(ImageError::BadSegments);
        }
        let mut segment_header = [0u8; SEGMENT_HEADER_SIZE];
        read_exact(&mut reader, &mut segment_header)?;
        sha.update(&segment_header);
        signed.update(&segment_header);
        pos += SEGMENT_HEADER_SIZE as u64;

        let data_len =
            u64::from(u32::from_le_bytes([segment_header[4], segment_header[5], segment_header[6], segment_header[7]]));
        if pos + data_len > len {
            return Err(ImageError::BadSegments);
        }
        let mut remaining = data_len;
        while remaining > 0 {
            let want = remaining.min(CHUNK as u64) as usize;
            let chunk = buf.get_mut(..want).unwrap_or_default();
            read_exact(&mut reader, chunk)?;
            sha.update(chunk);
            signed.update(chunk);
            scanner.feed(chunk);
            if segment == 0 {
                let room = app_desc.get_mut(app_desc_len..).unwrap_or_default();
                let take = room.len().min(chunk.len());
                room.get_mut(..take).unwrap_or_default().copy_from_slice(chunk.get(..take).unwrap_or_default());
                app_desc_len += take;
            }
            checksum = chunk.iter().fold(checksum, |acc, byte| acc ^ byte);
            remaining -= want as u64;
        }
        scanner.end_segment();
        pos += data_len;
    }

    // Padding to the next 16-byte boundary: 1 to 16 bytes, the last one is the checksum.
    let pad_end = (pos + 16) & !15;
    let expected_len = pad_end + if hash_appended { SHA_SIZE as u64 } else { 0 };
    if expected_len != len {
        return Err(ImageError::BadSize);
    }
    let mut pad_buf = [0u8; 16];
    let padding = pad_buf.get_mut(..(pad_end - pos) as usize).unwrap_or_default();
    read_exact(&mut reader, padding)?;
    sha.update(padding);
    // The checksum byte follows from the data and is not signed.
    signed.update(padding.get(..padding.len().saturating_sub(1)).unwrap_or_default());
    if padding.last() != Some(&checksum) {
        return Err(ImageError::BadChecksum);
    }

    if hash_appended {
        let computed = sha.finish();
        let mut stored = [0u8; SHA_SIZE];
        read_exact(&mut reader, &mut stored)?;
        if computed != stored {
            return Err(ImageError::BadSha);
        }
    }
    expect_end(&mut reader)?;

    if !scanner.compatible() {
        return Err(ImageError::BadBoard);
    }
    let desc = app_desc.get(..app_desc_len).unwrap_or_default();
    let firmware = match paperust_descriptor(desc) {
        Some((name, version)) => {
            if name.strip_prefix(b"paperust-") != Some(rules.name) {
                return Err(ImageError::BadBoard);
            }
            Firmware::Paperust { version: AppVersion::parse(version).ok_or(ImageError::BadDescriptor)? }
        }
        None => Firmware::Papyrix,
    };
    // A block counts only in a descriptor; a signed image of any kind must match its signature.
    let block = (desc.len() == APP_DESC_SIZE && desc.first_chunk::<4>() == Some(&APP_DESC_MAGIC.to_le_bytes()))
        .then(|| Block::read(desc))
        .flatten();
    let signed_by = match block {
        Some(block) => Some(signature::check(&block, &signed.finish(), rules.keys)?),
        // An unsigned foreign image must at least carry this board's PapyriX tag, as every
        // PapyriX release since the tag came does: a sanity filter, not a proof.
        None if firmware == Firmware::Papyrix && rules.unsigned_foreign && scanner.found() => None,
        None => return Err(ImageError::Unsigned),
    };
    Ok(ImageInfo { len, segments, sha256_appended: hash_appended, board_tagged: scanner.found(), firmware, signed_by })
}

/// The `project_name` (up to its NUL) and the raw `version` field of `desc`, the start of the
/// first segment, when it is an `esp_app_desc_t` whose `project_name` claims Paperust.
fn paperust_descriptor(desc: &[u8]) -> Option<(&[u8], &[u8])> {
    let magic = desc.first_chunk::<4>().map(|word| u32::from_le_bytes(*word))?;
    if desc.len() < APP_DESC_SIZE || magic != APP_DESC_MAGIC {
        return None;
    }
    let field = |at: usize| desc.get(at..at + APP_DESC_FIELD);
    let name = field(APP_DESC_PROJECT_NAME)?;
    let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
    name.starts_with(APP_NAME_PREFIX).then_some((name, field(APP_DESC_VERSION)?))
}

fn read_exact(reader: &mut impl Read, buf: &mut [u8]) -> Result<(), ImageError> {
    reader.read_exact(buf).map_err(|err| ImageError::Read(err.kind()))
}

/// The reader must be exhausted: a longer stream means the declared size is wrong.
fn expect_end(reader: &mut impl Read) -> Result<(), ImageError> {
    let mut byte = [0u8; 1];
    loop {
        match reader.read(&mut byte) {
            Ok(0) => return Ok(()),
            Ok(_) => return Err(ImageError::BadSize),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(ImageError::Read(err.kind())),
        }
    }
}

/// Finds the board tag in segment data fed in chunks of any size (`firmware_board::Scanner`):
/// a Knuth-Morris-Pratt match of the prefix, then the name byte by byte up to `;`.
#[derive(Debug, Clone)]
pub struct BoardTagScanner<'a> {
    prefix: &'a [u8],
    name: &'a [u8],
    /// Failure function of `prefix`.
    fallback: [u8; MAX_PREFIX],
    matched: usize,
    name_len: usize,
    capturing: bool,
    found: bool,
    invalid: bool,
}

impl<'a> BoardTagScanner<'a> {
    /// A scanner for the tag of `rules`-valid form `<prefix>:<name>;`; any other `tag` makes the
    /// scanner reject everything.
    pub fn new(tag: &'a [u8]) -> Self {
        let (prefix, name, invalid) = match split_tag(tag) {
            Some((prefix, name)) => (prefix, name, false),
            None => (&[][..], &[][..], true),
        };
        let mut fallback = [0u8; MAX_PREFIX];
        let mut matched = 0usize;
        for i in 1..prefix.len() {
            while matched > 0 && prefix[i] != prefix[matched] {
                matched = usize::from(fallback[matched - 1]);
            }
            if prefix[i] == prefix[matched] {
                matched += 1;
            }
            // `prefix` is at most MAX_PREFIX bytes, so the index and the value fit.
            fallback[i] = matched as u8;
        }
        BoardTagScanner { prefix, name, fallback, matched: 0, name_len: 0, capturing: false, found: false, invalid }
    }

    pub fn feed(&mut self, data: &[u8]) {
        if self.invalid {
            return;
        }
        for &value in data {
            if self.capturing {
                if value == b';' {
                    self.invalid = self.found || self.name_len != self.name.len();
                    self.found = true;
                    self.capturing = false;
                    if self.invalid {
                        return;
                    }
                } else if self.name.get(self.name_len) != Some(&value) {
                    self.invalid = true;
                    return;
                } else {
                    self.name_len += 1;
                }
                continue;
            }
            while self.matched > 0 && self.prefix.get(self.matched) != Some(&value) {
                self.matched = usize::from(self.fallback[self.matched - 1]);
            }
            if self.prefix.get(self.matched) == Some(&value) {
                self.matched += 1;
            }
            if self.matched == self.prefix.len() {
                self.matched = 0;
                self.name_len = 0;
                self.capturing = true;
            }
        }
    }

    /// A segment ended: a tag cannot continue into the next one.
    pub fn end_segment(&mut self) {
        if self.capturing {
            self.invalid = true;
        }
        self.capturing = false;
        self.matched = 0;
    }

    /// No foreign, malformed or repeated tag was seen (an untagged image is compatible).
    pub fn compatible(&self) -> bool {
        !self.invalid && !self.capturing
    }

    /// Compatible and the expected tag was seen.
    pub fn found(&self) -> bool {
        self.found && self.compatible()
    }
}

/// The tag of `board` as its firmware carries it, `<prefix>:<name>;`: the rules of a platform
/// without the tag static (the simulator).
pub fn board_tag(board: Board) -> Vec<u8> {
    let mut tag = TAG_PREFIX.to_vec();
    tag.push(b':');
    tag.extend_from_slice(board.firmware_tag().as_bytes());
    tag.push(b';');
    tag
}

/// The spare application slot an update is written to (`EspOtaUpdate` on the device).
pub trait UpdateSlot {
    /// The next bytes of the image, in order.
    fn write(&mut self, data: &[u8]) -> io::Result<()>;
    /// The whole image is written and verified: the slot becomes the boot slot.
    fn activate(self) -> io::Result<()>;
    /// The update failed: the slot is left unfinished and the boot slot stays.
    fn abort(self);
}

/// Why an update did not happen; the boot slot is unchanged in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    /// The image was rejected (`validate` of C++).
    Image(ImageError),
    /// Writing the slot or making it the boot slot failed (`FlashError`, `OtadataFail`).
    Flash,
}

impl From<ImageError> for UpdateError {
    fn from(error: ImageError) -> Self {
        UpdateError::Image(error)
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::Image(error) => error.fmt(f),
            UpdateError::Flash => f.write_str("Firmware could not be written"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Passes what the verifier reads on to the slot, 4 KB at a time, so that the bytes verified
/// are the bytes written.
struct Tee<'s, R, S, P> {
    reader: R,
    slot: &'s mut S,
    pending: Vec<u8>,
    written: u64,
    len: u64,
    progress: P,
    failed: bool,
}

impl<R: Read, S: UpdateSlot, P: FnMut(u64, u64)> Tee<'_, R, S, P> {
    fn flush(&mut self) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        if let Err(error) = self.slot.write(&self.pending) {
            self.failed = true;
            return Err(error);
        }
        self.written += self.pending.len() as u64;
        self.pending.clear();
        (self.progress)(self.written, self.len);
        Ok(())
    }
}

impl<R: Read, S: UpdateSlot, P: FnMut(u64, u64)> Read for Tee<'_, R, S, P> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(buf)?;
        let mut data = buf.get(..read).unwrap_or_default();
        while !data.is_empty() {
            let room = CHUNK - self.pending.len();
            let (now, rest) = data.split_at(room.min(data.len()));
            self.pending.extend_from_slice(now);
            data = rest;
            if self.pending.len() == CHUNK {
                self.flush()?;
            }
        }
        Ok(read)
    }
}

/// `beginUpdate` and `pump` of C++ in one pass: verifies the image of `len` bytes that
/// `reader` yields while writing the same bytes to `slot`, and makes the slot the boot slot
/// only when the whole image passed and was written. On any failure the slot is aborted and
/// the boot slot stays. `progress` hears the bytes written and `len` after every 4 KB.
pub fn write_update<S: UpdateSlot>(
    reader: impl Read,
    len: u64,
    rules: &ImageRules<'_>,
    mut slot: S,
    progress: impl FnMut(u64, u64),
) -> Result<ImageInfo, UpdateError> {
    let mut tee =
        Tee { reader, slot: &mut slot, pending: Vec::with_capacity(CHUNK), written: 0, len, progress, failed: false };
    let verified = verify_image(&mut tee, len, rules);
    let result = match verified {
        Ok(info) => tee.flush().map(|()| info).map_err(|_| UpdateError::Flash),
        Err(_) if tee.failed => Err(UpdateError::Flash),
        Err(error) => Err(UpdateError::Image(error)),
    };
    let written = tee.written;
    // The verifier read every byte, and the reader had no more: all of it is in the slot.
    match result {
        Ok(info) if written == len => slot.activate().map(|()| info).map_err(|_| UpdateError::Flash),
        Ok(_) => {
            slot.abort();
            Err(UpdateError::Image(ImageError::BadSize))
        }
        Err(error) => {
            slot.abort();
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests;
