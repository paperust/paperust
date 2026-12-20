//! Started from `test/unit/firmware/FirmwareBoardTagTest.cpp` (for the X4 Pro target) and the
//! validation cases of `FirmwareUpdaterTest.cpp`; the flashing cases belong to the firmware.
//! Images are built as in the C++ test, but with the real SHA-256 instead of its XOR-fold mock,
//! and optionally with the Paperust descriptor.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::*;

const MATCHING: &str = "PAPYRIX-BOARD-V1:x4pro;";
const WRONG: &str = "PAPYRIX-BOARD-V1:sticky;";
const PREFIX: &str = "PAPYRIX-BOARD-V1:";
const FOREIGN_CHIP: u16 = CHIP_ID_ESP32_C3;
const APP_NAME: &str = "paperust-x4pro";
const VERSION: &str = "1.2.3";

/// The test key: made from a fixed seed, trusted by [`rules`].
fn test_pair() -> ed25519_compact::KeyPair {
    ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([0x5A; 32]))
}

fn test_keys() -> &'static [TrustedKey] {
    static KEYS: std::sync::OnceLock<[TrustedKey; 1]> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| [TrustedKey { name: "test", public: *test_pair().pk }])
}

/// The rules of the card update for the X4 Pro, trusting the test key: PapyriX images pass
/// unsigned.
fn rules() -> ImageRules<'static> {
    ImageRules::for_board(Board::X4Pro, MATCHING.as_bytes()).unwrap().with_keys(test_keys()).allowing_unsigned_foreign()
}

/// `img` signed with `pair`.
fn signed_with(mut img: Vec<u8>, pair: &ed25519_compact::KeyPair) -> Vec<u8> {
    let key = KeyId::of(&pair.pk);
    signature::sign_image(&mut img, key, |message| *pair.sk.sign(message, None)).unwrap();
    img
}

/// `img` signed with the test key.
fn signed(img: Vec<u8>) -> Vec<u8> {
    signed_with(img, &test_pair())
}

/// `buildValidFirmware`: one segment of `size` pattern bytes with `tags` at 4090 (across the
/// 4 KB read boundary) or at 0, checksum, padding, and the SHA-256 when `hash`.
fn build(size: usize, hash: bool, chip: u16, tags: &str) -> Vec<u8> {
    build_with(size, hash, chip, None, tags)
}

/// An `esp_app_desc_t` with `name` and `version`, the rest as ESP-IDF leaves it.
fn app_desc(name: &[u8], version: &[u8]) -> [u8; APP_DESC_SIZE] {
    let mut desc = [0u8; APP_DESC_SIZE];
    desc[..4].copy_from_slice(&APP_DESC_MAGIC.to_le_bytes());
    desc[APP_DESC_VERSION..APP_DESC_VERSION + version.len()].copy_from_slice(version);
    desc[APP_DESC_PROJECT_NAME..APP_DESC_PROJECT_NAME + name.len()].copy_from_slice(name);
    desc[112..118].copy_from_slice(b"v5.5.2");
    desc
}

/// [`build`] with `desc` at the start of the segment.
fn build_with(size: usize, hash: bool, chip: u16, desc: Option<[u8; APP_DESC_SIZE]>, tags: &str) -> Vec<u8> {
    let mut img = vec![0u8; HEADER_SIZE];
    img[0] = IMAGE_MAGIC;
    img[1] = 1;
    img[12..14].copy_from_slice(&chip.to_le_bytes());
    img[23] = u8::from(hash);
    img.extend_from_slice(&[0, 0, 0, 0]);
    img.extend_from_slice(&(size as u32).to_le_bytes());
    let start = img.len();
    img.extend((0..size).map(|i| i as u8));
    if let Some(desc) = desc {
        img[start..start + APP_DESC_SIZE].copy_from_slice(&desc);
    }
    let tag_offset = if size > 4096 { 4090 } else { 0 };
    img[start + tag_offset..start + tag_offset + tags.len()].copy_from_slice(tags.as_bytes());
    let checksum = img[start..].iter().fold(CHECKSUM_SEED, |acc, byte| acc ^ byte);
    let pad_end = (img.len() + 16) & !15;
    img.resize(pad_end - 1, 0);
    img.push(checksum);
    if hash {
        append_sha(&mut img);
    }
    img
}

fn append_sha(img: &mut Vec<u8>) {
    let mut sha = Sha256::new();
    sha.update(img);
    img.extend_from_slice(&sha.finish());
}

fn min_size(hash: bool, chip: u16) -> Vec<u8> {
    build(64 * 1024, hash, chip, MATCHING)
}

fn verify(img: &[u8]) -> Result<ImageInfo, ImageError> {
    verify_image(img, img.len() as u64, &rules())
}

/// Yields at most a few bytes per call, to exercise partial reads.
struct Trickle<'a> {
    data: &'a [u8],
    step: usize,
}

impl Read for Trickle<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.step = self.step % 7 + 1;
        let n = self.step.min(buf.len()).min(self.data.len());
        buf[..n].copy_from_slice(&self.data[..n]);
        self.data = &self.data[n..];
        Ok(n)
    }
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("card removed"))
    }
}

fn scan(chunks: &[&[u8]], segment_ends: bool) -> BoardTagScanner<'static> {
    let mut scanner = BoardTagScanner::new(MATCHING.as_bytes());
    for chunk in chunks {
        scanner.feed(chunk);
        if segment_ends {
            scanner.end_segment();
        }
    }
    scanner.end_segment();
    scanner
}

// --- FirmwareBoardTagTest ---

#[test]
fn matching_tag_survives_chunk_split() {
    let tag = MATCHING.as_bytes();
    for split in 0..=tag.len() {
        let scanner = scan(&[&tag[..split], &tag[split..]], false);
        assert!(scanner.compatible() && scanner.found(), "split {split}");
    }
}

#[test]
fn untagged_image_is_compatible() {
    let scanner = scan(&[b"plain image bytes"], false);
    assert!(scanner.compatible());
    assert!(!scanner.found());
}

#[test]
fn foreign_duplicate_or_malformed_tag_is_rejected() {
    let long = format!("{PREFIX}{};", "x".repeat(80));
    let cases = [
        WRONG.to_string(),
        format!("{MATCHING}{MATCHING}"),
        format!("{MATCHING}{WRONG}"),
        long,
        MATCHING[..MATCHING.len() - 1].to_string(),
        format!("{PREFIX};"),
        format!("{PREFIX}\0;"),
    ];
    for bytes in &cases {
        assert!(!scan(&[bytes.as_bytes()], false).compatible(), "{bytes:?}");
    }
}

#[test]
fn separate_segments_cannot_synthesize_a_tag() {
    let tag = MATCHING.as_bytes();
    for split in PREFIX.len()..tag.len() {
        assert!(!scan(&[&tag[..split], &tag[split..]], true).compatible(), "split {split}");
    }
}

#[test]
fn overlapping_prefix_candidate_keeps_the_tag() {
    let bytes = format!("PA{MATCHING}");
    assert!(scan(&[bytes.as_bytes()], false).found());
    let bytes = format!("PAPYRIX-BOARD-PAPYRIX-BOARD-V{MATCHING}");
    assert!(scan(&[bytes.as_bytes()], false).found());
}

#[test]
fn partial_prefix_is_ordinary_data() {
    let scanner = scan(&[MATCHING.as_bytes(), b"PAPYR"], true);
    assert!(scanner.found());
}

#[test]
fn duplicate_tag_in_another_segment_is_rejected() {
    assert!(!scan(&[MATCHING.as_bytes(), MATCHING.as_bytes()], true).compatible());
}

// --- FirmwareUpdaterTest: validation ---

#[test]
fn valid_images_pass() {
    // Untagged, an unsigned foreign image is refused: see the signature tests.
    let img = build(64 * 1024, true, CHIP_ID_ESP32_S3, MATCHING);
    let info = verify(&img).unwrap();
    let expected = ImageInfo {
        len: img.len() as u64,
        segments: 1,
        sha256_appended: true,
        board_tagged: true,
        firmware: Firmware::Papyrix,
        signed_by: None,
    };
    assert_eq!(info, expected);
    assert_eq!(verify(&build(64 * 1024, true, CHIP_ID_ESP32_S3, "")), Err(ImageError::Unsigned));
}

// --- The Paperust descriptor and the PapyriX tag ---

/// A Paperust image, signed with the test key.
fn paperust(name: &str, version: &str, tags: &str) -> Vec<u8> {
    signed(build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(name.as_bytes(), version.as_bytes())), tags))
}

fn firmware(img: &[u8]) -> Result<Firmware, ImageError> {
    verify(img).map(|info| info.firmware)
}

#[test]
fn a_paperust_image_for_this_board_passes_with_or_without_the_tag() {
    for (tags, tagged) in [(MATCHING, true), ("", false)] {
        let info = verify(&paperust(APP_NAME, VERSION, tags)).unwrap();
        assert_eq!(info.board_tagged, tagged);
        let Firmware::Paperust { version } = info.firmware else { panic!("{info:?}") };
        assert_eq!(version.as_str(), VERSION);
        assert_eq!(format!("{version} {version:?}"), "1.2.3 \"1.2.3\"");
    }
}

/// The remote image (docs/REMOTE.md, 5.1) keeps the descriptor name and the tag of the board
/// and only adds `+remote` to the version. The rules do not depend on the running image, so a
/// normal image installs the remote one and the remote image installs the normal one.
#[test]
fn the_remote_image_and_the_normal_one_install_each_other() {
    let remote = verify(&paperust(APP_NAME, "1.2.3+remote", MATCHING)).unwrap();
    let Firmware::Paperust { version } = remote.firmware else { panic!("{remote:?}") };
    assert_eq!(version.as_str(), "1.2.3+remote");
    // Run from the remote image: the same rules, built from the same name and tag.
    let rules = ImageRules::for_board(Board::X4Pro, MATCHING.as_bytes()).unwrap().with_keys(test_keys());
    let normal = paperust(APP_NAME, VERSION, MATCHING);
    assert!(verify_image(&normal[..], normal.len() as u64, &rules).is_ok());
    // A remote image for another board is refused as any image for another board.
    let other = paperust("paperust-xteink_c3", "1.2.3+remote", "PAPYRIX-BOARD-V1:xteink_c3;");
    assert_eq!(firmware(&other), Err(ImageError::BadBoard));
}

#[test]
fn a_paperust_image_for_another_board_is_refused_even_with_this_boards_tag() {
    for name in ["paperust-xteink_c3", "paperust-x4pro2", "paperust-", "paperust", "paperust-fw", "paperustx4pro"] {
        for tags in [MATCHING, ""] {
            assert_eq!(firmware(&paperust(name, VERSION, tags)), Err(ImageError::BadBoard), "{name} {tags:?}");
        }
    }
    // The name fills all 32 bytes, without a NUL.
    let name = format!("{APP_NAME}{}", "x".repeat(32 - APP_NAME.len()));
    assert_eq!(firmware(&paperust(&name, VERSION, MATCHING)), Err(ImageError::BadBoard));
}

#[test]
fn a_paperust_image_with_a_damaged_version_is_refused() {
    let full = "9".repeat(32);
    for version in ["", "1.0 beta", "1.0\u{7f}", "\u{e9}", full.as_str()] {
        assert_eq!(firmware(&paperust(APP_NAME, version, MATCHING)), Err(ImageError::BadDescriptor), "{version:?}");
    }
    assert!(firmware(&paperust(APP_NAME, &"9".repeat(31), MATCHING)).is_ok());
}

#[test]
fn a_papyrix_image_passes_by_its_tag_for_this_board_or_untagged_when_signed() {
    for name in ["papyrix-reader", "arduino-lib-builder", "libespidf", "", "Paperust-x4pro"] {
        let img = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(name.as_bytes(), b"1.33.0")), MATCHING);
        assert_eq!(firmware(&img), Ok(Firmware::Papyrix), "{name}");
        let img = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(name.as_bytes(), b"1.33.0")), WRONG);
        assert_eq!(firmware(&img), Err(ImageError::BadBoard), "{name}");
        let img = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(name.as_bytes(), b"1.33.0")), "");
        assert_eq!(firmware(&img), Err(ImageError::Unsigned), "untagged and unsigned: {name}");
        let info = verify(&signed(img)).unwrap();
        assert_eq!((info.firmware, info.board_tagged), (Firmware::Papyrix, false), "{name}");
    }
    assert_eq!(firmware(&build(64 * 1024, true, CHIP_ID_ESP32_S3, MATCHING)), Ok(Firmware::Papyrix));
}

#[test]
fn a_foreign_tag_refuses_even_a_paperust_image_for_this_board() {
    assert_eq!(firmware(&paperust(APP_NAME, VERSION, WRONG)), Err(ImageError::BadBoard));
    assert_eq!(firmware(&paperust(APP_NAME, VERSION, &format!("{MATCHING}{MATCHING}"))), Err(ImageError::BadBoard));
}

#[test]
fn a_paperust_name_without_the_magic_word_is_no_descriptor() {
    let mut desc = app_desc(b"paperust-xteink_c3", VERSION.as_bytes());
    desc[0] ^= 1;
    let img = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(desc), MATCHING);
    assert_eq!(firmware(&img), Ok(Firmware::Papyrix));
    let img = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(desc), "");
    assert_eq!(firmware(&img), Err(ImageError::Unsigned), "foreign, untagged and unsigned");
}

#[test]
fn the_descriptor_is_read_from_the_first_segment_only() {
    // A first segment shorter than the descriptor, the descriptor at the start of the second.
    let desc = app_desc(APP_NAME.as_bytes(), VERSION.as_bytes());
    for first in [0usize, 4, 100, 255] {
        let mut data = vec![Vec::from(&desc[..first]), desc.to_vec()];
        data[1].resize(70_000, 7);
        data[1][1000..1000 + MATCHING.len()].copy_from_slice(MATCHING.as_bytes());
        let img = segments(&data);
        assert_eq!(firmware(&img), Ok(Firmware::Papyrix), "first {first}");
    }
    // A segment of exactly the descriptor; for another board it is refused.
    let other = app_desc(b"paperust-xteink_c3", VERSION.as_bytes());
    assert_eq!(firmware(&segments(&[other.to_vec(), vec![7; 70_000]])), Err(ImageError::BadBoard));
    let img = signed(segments(&[desc.to_vec(), vec![7; 70_000]]));
    assert!(matches!(firmware(&img), Ok(Firmware::Paperust { .. })));
}

#[test]
fn the_descriptor_survives_any_read_split() {
    let img = paperust(APP_NAME, VERSION, MATCHING);
    for step in 0..7 {
        let info = verify_image(Trickle { data: &img, step }, img.len() as u64, &rules()).unwrap();
        assert!(matches!(info.firmware, Firmware::Paperust { .. }));
    }
}

/// An S3 image of the segments `data`, with the SHA-256.
fn segments(data: &[Vec<u8>]) -> Vec<u8> {
    let mut img = vec![0u8; HEADER_SIZE];
    img[0] = IMAGE_MAGIC;
    img[1] = data.len() as u8;
    img[12..14].copy_from_slice(&CHIP_ID_ESP32_S3.to_le_bytes());
    img[23] = 1;
    let mut checksum = CHECKSUM_SEED;
    for segment in data {
        img.extend_from_slice(&[0; 4]);
        img.extend_from_slice(&(segment.len() as u32).to_le_bytes());
        img.extend_from_slice(segment);
        checksum = segment.iter().fold(checksum, |acc, byte| acc ^ byte);
    }
    let pad_end = (img.len() + 16) & !15;
    img.resize(pad_end - 1, 0);
    img.push(checksum);
    append_sha(&mut img);
    img
}

#[test]
fn app_name_names_board_in_const_context() {
    const { assert!(app_name_names_board(b"paperust-x4pro", Board::X4Pro)) };
    assert!(app_name_names_board(b"paperust-xteink_c3", Board::X4));
    assert!(app_name_names_board(b"paperust-xteink_c3", Board::X3));
    for name in ["paperust-x4pro", "paperust-x4pr", "paperust_x4pro", "Paperust-x4pro", "paperust-x4pro\0", ""] {
        assert!(!app_name_names_board(name.as_bytes(), Board::X3), "{name:?}");
    }
    assert!(!app_name_names_board(b"paperust-xteink_c3", Board::X4Pro));
}

#[test]
fn image_without_sha_passes() {
    let info = verify(&min_size(false, CHIP_ID_ESP32_S3)).unwrap();
    assert!(!info.sha256_appended);
    assert!(info.board_tagged);
}

#[test]
fn too_small() {
    assert_eq!(verify(&build(100, true, CHIP_ID_ESP32_S3, MATCHING)), Err(ImageError::TooSmall));
}

#[test]
fn bad_magic() {
    let mut img = min_size(true, CHIP_ID_ESP32_S3);
    img[0] = 0;
    assert_eq!(verify(&img), Err(ImageError::BadMagic));
}

#[test]
fn foreign_or_invalid_chip() {
    assert_eq!(verify(&min_size(true, FOREIGN_CHIP)), Err(ImageError::BadChip));
    assert_eq!(verify(&min_size(true, 0xFFFF)), Err(ImageError::BadChip));
}

#[test]
fn unknown_target_chip_rejects_everything() {
    let rules = ImageRules::new(0, APP_SLOT_SIZE, MATCHING.as_bytes()).unwrap();
    let img = build(64 * 1024, true, 0, MATCHING);
    assert_eq!(verify_image(&img[..], img.len() as u64, &rules), Err(ImageError::BadChip));
}

#[test]
fn incompatible_identity_is_rejected() {
    let long = format!("{PREFIX}{};", "x".repeat(80));
    let cases = [
        WRONG.to_string(),
        format!("{MATCHING}{MATCHING}"),
        format!("{MATCHING}{WRONG}"),
        long,
        MATCHING[..22].to_string(),
    ];
    for tags in &cases {
        let img = build(64 * 1024, true, CHIP_ID_ESP32_S3, tags);
        assert_eq!(verify(&img), Err(ImageError::BadBoard), "{tags:?}");
    }
}

#[test]
fn segment_boundary_cannot_join_a_tag() {
    let mut img = min_size(false, CHIP_ID_ESP32_S3);
    let checksum = *img.last().unwrap();
    let first: u32 = 4110;
    let second: u32 = 64 * 1024 - first;
    let mut segment_header = [0u8; 8];
    segment_header[4..].copy_from_slice(&second.to_le_bytes());
    img[1] = 2;
    img[28..32].copy_from_slice(&first.to_le_bytes());
    let at = 32 + first as usize;
    img.splice(at..at, segment_header);
    img.resize((24 + 16 + 64 * 1024 + 16) & !15, 0);
    *img.last_mut().unwrap() = checksum;
    assert_eq!(verify(&img), Err(ImageError::BadBoard));
}

#[test]
fn untagged_images_still_need_a_checksum() {
    let mut img = build(64 * 1024, false, CHIP_ID_ESP32_S3, "");
    img[32] ^= 1;
    assert_eq!(verify(&img), Err(ImageError::BadChecksum));
}

#[test]
fn bad_checksum() {
    let mut img = min_size(false, CHIP_ID_ESP32_S3);
    img[50] ^= 0xFF;
    assert_eq!(verify(&img), Err(ImageError::BadChecksum));
}

#[test]
fn bad_sha() {
    let mut img = min_size(true, CHIP_ID_ESP32_S3);
    *img.last_mut().unwrap() ^= 0xFF;
    assert_eq!(verify(&img), Err(ImageError::BadSha));
}

#[test]
fn slot_overflow_and_truncation() {
    let img = min_size(true, CHIP_ID_ESP32_S3);
    let small_slot = ImageRules::new(CHIP_ID_ESP32_S3, img.len() as u64 - 1, MATCHING.as_bytes()).unwrap();
    assert_eq!(verify_image(&img[..], img.len() as u64, &small_slot), Err(ImageError::TooLarge));
    assert_eq!(verify(&img[..img.len() - 8]), Err(ImageError::BadSize));
}

// --- Beyond the C++ tests: hostile layouts and readers ---

#[test]
fn segment_lengths_past_the_end() {
    let mut img = min_size(true, CHIP_ID_ESP32_S3);
    img[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(verify(&img), Err(ImageError::BadSegments));
    let mut img = min_size(true, CHIP_ID_ESP32_S3);
    img[1] = 255;
    assert_eq!(verify(&img), Err(ImageError::BadSegments));
}

#[test]
fn image_size_beyond_the_slot() {
    let img = min_size(true, CHIP_ID_ESP32_S3);
    assert_eq!(verify_image(&img[..], APP_SLOT_SIZE + 1, &rules()), Err(ImageError::TooLarge));
    assert_eq!(verify_image(&img[..], u64::MAX, &rules()), Err(ImageError::TooLarge));
}

#[test]
fn reader_shorter_or_longer_than_declared() {
    let img = min_size(true, CHIP_ID_ESP32_S3);
    let short = &img[..img.len() - 1];
    assert_eq!(verify_image(short, img.len() as u64, &rules()), Err(ImageError::Read(io::ErrorKind::UnexpectedEof)));
    let mut long = img.clone();
    long.push(0);
    assert_eq!(verify_image(&long[..], img.len() as u64, &rules()), Err(ImageError::BadSize));
}

#[test]
fn reader_errors_and_partial_reads() {
    assert_eq!(verify_image(Failing, 70_000, &rules()), Err(ImageError::Read(io::ErrorKind::Other)));
    let img = build(100_000, true, CHIP_ID_ESP32_S3, MATCHING);
    assert!(verify_image(Trickle { data: &img, step: 0 }, img.len() as u64, &rules()).unwrap().board_tagged);
}

#[test]
fn several_segments_and_padding_lengths() {
    // Two segments whose end lands on every offset mod 16: the padding runs from 1 to 16 bytes.
    for extra in 0..16usize {
        let sizes = [40_000 + extra, 30_000];
        let mut img = vec![0u8; HEADER_SIZE];
        img[0] = IMAGE_MAGIC;
        img[1] = 2;
        img[12..14].copy_from_slice(&CHIP_ID_ESP32_S3.to_le_bytes());
        img[23] = 1;
        let mut checksum = CHECKSUM_SEED;
        for (n, size) in sizes.into_iter().enumerate() {
            img.extend_from_slice(&[0; 4]);
            img.extend_from_slice(&(size as u32).to_le_bytes());
            let start = img.len();
            img.extend((0..size).map(|i| (i * 31 + n) as u8));
            if n == 1 {
                img[start + 100..start + 100 + MATCHING.len()].copy_from_slice(MATCHING.as_bytes());
            }
            checksum = img[start..].iter().fold(checksum, |acc, byte| acc ^ byte);
        }
        let pad_end = (img.len() + 16) & !15;
        img.resize(pad_end - 1, 0);
        img.push(checksum);
        append_sha(&mut img);
        let info = verify(&img).unwrap();
        assert_eq!((info.segments, info.board_tagged), (2, true), "extra {extra}");
    }
}

#[test]
fn mutations_never_panic_and_are_caught_by_the_sha() {
    let desc = app_desc(APP_NAME.as_bytes(), VERSION.as_bytes());
    let img = build_with(64 * 1024 + 7, true, CHIP_ID_ESP32_S3, Some(desc), MATCHING);
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..200 {
        let mut bad = img.clone();
        let at = (next() % bad.len() as u64) as usize;
        bad[at] ^= (next() % 255 + 1) as u8;
        assert!(verify(&bad).is_err(), "flip at {at}");
        let cut = (next() % bad.len() as u64) as usize;
        let _ = verify(&bad[..cut]);
        let _ = verify_image(&bad[..cut], bad.len() as u64, &rules());
    }
}

#[test]
fn rules_reject_malformed_tags() {
    for tag in ["", ";", "PAPYRIX-BOARD-V1:", "PAPYRIX-BOARD-V1:;", "no-colon;", "PAPYRIX:a;b;", "PAPYRIX:a:b;"] {
        assert_eq!(ImageRules::new(CHIP_ID_ESP32_S3, APP_SLOT_SIZE, tag.as_bytes()), None, "{tag:?}");
    }
    let long_prefix = format!("{}:x4pro;", "P".repeat(40));
    assert_eq!(ImageRules::new(CHIP_ID_ESP32_S3, APP_SLOT_SIZE, long_prefix.as_bytes()), None);
    assert_eq!(ImageRules::for_board(Board::X4Pro, WRONG.as_bytes()), None);
    assert_eq!(ImageRules::for_board(Board::X4, MATCHING.as_bytes()), None);
    assert!(ImageRules::for_board(Board::X4, b"PAPYRIX-BOARD-V1:xteink_c3;").is_some());
}

#[test]
fn tag_names_board_in_const_context() {
    const { assert!(tag_names_board(b"PAPYRIX-BOARD-V1:x4pro;", Board::X4Pro)) };
    assert!(!tag_names_board(b"PAPYRIX-BOARD-V1:x4pro", Board::X4Pro));
    assert!(!tag_names_board(b"PAPYRIX-BOARD-V1-x4pro;", Board::X4Pro));
    assert!(!tag_names_board(b"x4pro;", Board::X4Pro));
    assert!(!tag_names_board(b"PAPYRIX-BOARD-V1:xx4pro;", Board::X4Pro));
    assert!(!tag_names_board(b"PAPYRIX-BOARD-V2:x4pro;", Board::X4Pro));
    assert!(!tag_names_board(b"PAPYRIX-BORD-V1:x4pro;", Board::X4Pro));
    assert_eq!(esp_chip_id(Board::X4Pro), CHIP_ID_ESP32_S3);
    assert_eq!(esp_chip_id(Board::X3), CHIP_ID_ESP32_C3);
}

/// Real images, when present: Paperust builds in `out/fw` of this repository (`just fw <board>`)
/// must pass by their Paperust descriptor and carry the PapyriX tag as well; extra X4 Pro images
/// (for example PapyriX releases, tagged or not) can be listed in
/// `PAPERUST_FW_IMAGES`, separated by `:`. A signed image must be signed by the development key
/// or a release key; an unsigned one is checked signed with the test key, which also shows that
/// the signer takes it.
#[test]
fn real_images_when_present() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/fw");
    let builds = [("x4pro", Board::X4Pro), ("xteink-c3", Board::X4), ("xteink-c3", Board::X3)];
    let mut images: Vec<(PathBuf, Board, bool)> = builds
        .into_iter()
        .map(|(build, board)| (out.join(format!("paperust-{build}.bin")), board, true))
        .filter(|(path, _, _)| path.is_file())
        .collect();
    if let Ok(list) = std::env::var("PAPERUST_FW_IMAGES") {
        images.extend(list.split(':').filter(|p| !p.is_empty()).map(|p| (PathBuf::from(p), Board::X4Pro, false)));
    }
    for (path, board, paperust) in images {
        let tag = format!("{PREFIX}{};", board.firmware_tag());
        let known: Vec<TrustedKey> = signature::RELEASE_KEYS.iter().copied().chain([signature::DEV_KEY]).collect();
        let rules = ImageRules::for_board(board, tag.as_bytes()).unwrap().allowing_unsigned_foreign();
        let mut img = std::fs::read(&path).unwrap();
        let mut info = verify_image(&img[..], img.len() as u64, &rules.with_keys(&known));
        if info == Err(ImageError::Unsigned) {
            img = signed(img);
            info = verify_image(&img[..], img.len() as u64, &rules.with_keys(test_keys()));
        }
        let info = info.unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        eprintln!("{}: {info:?}", path.display());
        if paperust {
            assert!(info.board_tagged, "{} has no board tag", path.display());
            assert!(matches!(info.firmware, Firmware::Paperust { .. }), "{} has no descriptor", path.display());
        }
    }
}

// --- Writing while verifying ---

/// How a fake slot ended, and what it held.
type SlotEnd = Option<(&'static str, Vec<u8>)>;

/// The spare slot: what was written, and how it ended.
#[derive(Debug, Default)]
struct FakeSlot {
    data: Vec<u8>,
    /// Writes fail once this many bytes are in.
    fail_after: Option<usize>,
    fail_activate: bool,
    end: std::rc::Rc<std::cell::RefCell<SlotEnd>>,
}

impl UpdateSlot for FakeSlot {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if self.fail_after.is_some_and(|limit| self.data.len() + data.len() > limit) {
            return Err(io::Error::other("flash"));
        }
        self.data.extend_from_slice(data);
        Ok(())
    }

    fn activate(self) -> io::Result<()> {
        let end = if self.fail_activate { "activate failed" } else { "activated" };
        *self.end.borrow_mut() = Some((end, self.data));
        if self.fail_activate { Err(io::Error::other("otadata")) } else { Ok(()) }
    }

    fn abort(self) {
        *self.end.borrow_mut() = Some(("aborted", self.data));
    }
}

fn write(img: &[u8], reader: impl Read, slot: FakeSlot) -> (Result<ImageInfo, UpdateError>, SlotEnd, Vec<(u64, u64)>) {
    let end = slot.end.clone();
    let mut heard = Vec::new();
    let result = write_update(reader, img.len() as u64, &rules(), slot, |done, total| heard.push((done, total)));
    let end = end.borrow_mut().take();
    (result, end, heard)
}

#[test]
fn a_valid_image_is_written_whole_then_activated() {
    let img = build(200_000, true, CHIP_ID_ESP32_S3, MATCHING);
    let (result, end, heard) = write(&img, Trickle { data: &img, step: 0 }, FakeSlot::default());
    assert!(result.unwrap().board_tagged);
    let (end, data) = end.unwrap();
    assert_eq!(end, "activated");
    assert!(data == img, "the bytes verified are the bytes written");
    assert_eq!(heard.last(), Some(&(img.len() as u64, img.len() as u64)));
    assert!(heard.windows(2).all(|pair| pair[1].0 - pair[0].0 <= 4096), "progress every 4 KB");
}

#[test]
fn a_corrupt_image_never_reaches_the_boot_slot() {
    let good = build(100_000, true, CHIP_ID_ESP32_S3, MATCHING);
    let mut flipped = good.clone();
    flipped[5000] ^= 1;
    let mut checksum = build(100_000, false, CHIP_ID_ESP32_S3, MATCHING);
    let last = checksum.len() - 1;
    checksum[last] ^= 0xFF;
    let foreign = build(100_000, true, CHIP_ID_ESP32_S3, WRONG);
    let chip = build(100_000, true, FOREIGN_CHIP, MATCHING);
    for (img, error) in [
        (&flipped, ImageError::BadChecksum),
        (&checksum, ImageError::BadChecksum),
        (&foreign, ImageError::BadBoard),
        (&chip, ImageError::BadChip),
    ] {
        let (result, end, _) = write(img, img.as_slice(), FakeSlot::default());
        assert_eq!(result, Err(UpdateError::Image(error)));
        assert_eq!(end.unwrap().0, "aborted");
    }
    // A reader that gives more than the declared size, or breaks off.
    let mut longer = good.clone();
    longer.push(0);
    let (result, end, _) = write(&good, longer.as_slice(), FakeSlot::default());
    assert_eq!(result, Err(UpdateError::Image(ImageError::BadSize)));
    assert_eq!(end.unwrap().0, "aborted");
    let (result, end, _) = write(&good, Failing, FakeSlot::default());
    assert_eq!(result, Err(UpdateError::Image(ImageError::Read(io::ErrorKind::Other))));
    assert_eq!(end.unwrap().0, "aborted");
}

#[test]
fn a_failed_write_or_switch_keeps_the_boot_slot() {
    let img = build(100_000, true, CHIP_ID_ESP32_S3, MATCHING);
    let slot = FakeSlot { fail_after: Some(50_000), ..FakeSlot::default() };
    let (result, end, _) = write(&img, img.as_slice(), slot);
    assert_eq!(result, Err(UpdateError::Flash));
    let (end, data) = end.unwrap();
    assert_eq!(end, "aborted");
    assert!(data.len() <= 50_000);
    // The tail after the last whole 4 KB fails to write.
    let slot = FakeSlot { fail_after: Some(img.len() - 1), ..FakeSlot::default() };
    let (result, end, _) = write(&img, img.as_slice(), slot);
    assert_eq!(result, Err(UpdateError::Flash));
    assert_eq!(end.unwrap().0, "aborted");
    let slot = FakeSlot { fail_activate: true, ..FakeSlot::default() };
    let (result, end, _) = write(&img, img.as_slice(), slot);
    assert_eq!(result, Err(UpdateError::Flash));
    assert_eq!(end.unwrap().0, "activate failed");
}

#[test]
fn the_board_tag_is_built_for_the_board() {
    assert_eq!(board_tag(Board::X4Pro), MATCHING.as_bytes());
    assert!(ImageRules::for_board(Board::X4Pro, &board_tag(Board::X4Pro)).is_some());
}

// --- Signatures ---

#[test]
fn a_signed_paperust_image_names_its_key() {
    let img = paperust(APP_NAME, VERSION, MATCHING);
    let info = verify(&img).unwrap();
    assert_eq!(info.signed_by, Some(test_keys()[0].id()));
    // Signing changes only the block, the checksum and the appended SHA-256.
    let unsigned = build_with(
        64 * 1024,
        true,
        CHIP_ID_ESP32_S3,
        Some(app_desc(APP_NAME.as_bytes(), VERSION.as_bytes())),
        MATCHING,
    );
    assert_eq!(img.len(), unsigned.len());
    let changed: Vec<usize> = (0..img.len()).filter(|&at| img[at] != unsigned[at]).collect();
    let block = 32 + signature::BLOCK_OFFSET..32 + signature::BLOCK_OFFSET + signature::BLOCK_SIZE;
    let trailer = img.len() - 33..img.len();
    assert!(changed.iter().all(|at| block.contains(at) || trailer.contains(at)), "{changed:?}");
    // Signing again gives the same image: Ed25519 is deterministic.
    assert_eq!(signed(img.clone()), img);
}

#[test]
fn unsigned_and_badly_signed_images_are_refused() {
    let desc = Some(app_desc(APP_NAME.as_bytes(), VERSION.as_bytes()));
    let unsigned = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, desc, MATCHING);
    assert_eq!(verify(&unsigned), Err(ImageError::Unsigned));
    // Another key, which the rules do not hold.
    let other = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([0x33; 32]));
    assert_eq!(verify(&signed_with(unsigned.clone(), &other)), Err(ImageError::UnknownKey));
    // A key id the rules hold over another key's signature.
    let mut forged = signed_with(unsigned.clone(), &other);
    let id_at = 32 + signature::BLOCK_OFFSET + 4;
    forged[id_at..id_at + 4].copy_from_slice(&test_keys()[0].id().0);
    fix_trailer(&mut forged);
    assert_eq!(verify(&forged), Err(ImageError::BadSignature));
    // A signed image changed afterwards, with its checksum and SHA-256 made to match again.
    let good = paperust(APP_NAME, VERSION, MATCHING);
    for at in [0x30usize, 4000, 40_000, good.len() - 40, 32 + signature::BLOCK_OFFSET + 8, 32 + 255] {
        let mut changed = good.clone();
        changed[at] ^= 0x10;
        fix_trailer(&mut changed);
        assert_eq!(verify(&changed), Err(ImageError::BadSignature), "byte {at}");
    }
    // A block without its magic is no signature.
    let mut no_magic = good.clone();
    no_magic[32 + signature::BLOCK_OFFSET] ^= 1;
    fix_trailer(&mut no_magic);
    assert_eq!(verify(&no_magic), Err(ImageError::Unsigned));
}

#[test]
fn a_truncated_signed_image_is_refused_before_its_signature() {
    let good = paperust(APP_NAME, VERSION, MATCHING);
    for cut in [100, 250, 300, 4096, good.len() - 33, good.len() - 1] {
        let short = &good[..cut];
        assert!(verify_image(short, good.len() as u64, &rules()).is_err(), "{cut}");
        assert!(verify_image(short, short.len() as u64, &rules()).is_err(), "{cut}");
    }
}

#[test]
fn foreign_images_need_a_signature_unless_the_rules_let_them_in() {
    let papyrix =
        build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(b"arduino-lib-builder", b"1.38.2")), MATCHING);
    // Without this board's tag, as releases before the tag came, not even the settings take it.
    let untagged = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(b"arduino-lib-builder", b"1.33.0")), "");
    assert_eq!(verify(&untagged), Err(ImageError::Unsigned));
    let strict = ImageRules::for_board(Board::X4Pro, MATCHING.as_bytes()).unwrap().with_keys(test_keys());
    assert_eq!(verify_image(&papyrix[..], papyrix.len() as u64, &strict), Err(ImageError::Unsigned));
    let info = verify(&papyrix).unwrap();
    assert_eq!((info.firmware, info.signed_by), (Firmware::Papyrix, None));
    // A PapyriX release signed by the owner passes everywhere; badly signed nowhere.
    let signed_papyrix = signed(papyrix.clone());
    let info = verify_image(&signed_papyrix[..], signed_papyrix.len() as u64, &strict).unwrap();
    assert_eq!((info.firmware, info.signed_by), (Firmware::Papyrix, Some(test_keys()[0].id())));
    let mut broken = signed_papyrix.clone();
    broken[5000] ^= 1;
    fix_trailer(&mut broken);
    assert_eq!(verify(&broken), Err(ImageError::BadSignature), "a block is checked even where none is needed");
    // An image without a descriptor cannot be signed, and passes only where foreign images may.
    let mut bare = build(64 * 1024, true, CHIP_ID_ESP32_S3, MATCHING);
    assert_eq!(signature::sign_image(&mut bare, KeyId([0; 4]), |_| [0; 64]), Err(ImageError::BadDescriptor));
    assert!(verify(&bare).is_ok());
    assert_eq!(verify_image(&bare[..], bare.len() as u64, &strict), Err(ImageError::Unsigned));
}

#[test]
fn the_signer_checks_its_work_and_keeps_bytes_it_does_not_know() {
    let img = paperust(APP_NAME, VERSION, MATCHING);
    assert_eq!(signature::check_image(&img, test_keys()), Ok(test_keys()[0].id()));
    let other = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([0x33; 32]));
    let others = [TrustedKey { name: "other", public: *other.pk }];
    assert_eq!(signature::check_image(&img, &others), Err(ImageError::UnknownKey));
    let mut changed = img.clone();
    changed[40_000] ^= 1;
    fix_trailer(&mut changed);
    assert_eq!(signature::check_image(&changed, test_keys()), Err(ImageError::BadSignature));
    let unsigned = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(app_desc(APP_NAME.as_bytes(), b"1")), "");
    assert_eq!(signature::check_image(&unsigned, test_keys()), Err(ImageError::Unsigned));
    // Something else in the reserved words (a later ESP-IDF): never overwritten.
    let mut desc = app_desc(APP_NAME.as_bytes(), VERSION.as_bytes());
    desc[signature::BLOCK_OFFSET + 20] = 1;
    let mut img = build_with(64 * 1024, true, CHIP_ID_ESP32_S3, Some(desc), MATCHING);
    assert_eq!(signature::sign_image(&mut img, KeyId([0; 4]), |_| [0; 64]), Err(ImageError::BadDescriptor));
}

#[test]
fn signatures_survive_any_read_split_and_the_writer() {
    let img = paperust(APP_NAME, VERSION, MATCHING);
    for step in 0..9 {
        assert!(verify_image(Trickle { data: &img, step }, img.len() as u64, &rules()).unwrap().signed_by.is_some());
    }
    let (result, end, _) = write(&img, img.as_slice(), FakeSlot::default());
    assert!(result.unwrap().signed_by.is_some());
    assert_eq!(end.unwrap().0, "activated");
    let unsigned = build_with(
        64 * 1024,
        true,
        CHIP_ID_ESP32_S3,
        Some(app_desc(APP_NAME.as_bytes(), VERSION.as_bytes())),
        MATCHING,
    );
    let (result, end, _) = write(&unsigned, unsigned.as_slice(), FakeSlot::default());
    assert_eq!(result, Err(UpdateError::Image(ImageError::Unsigned)));
    assert_eq!(end.unwrap().0, "aborted", "nothing of an unsigned image becomes the boot slot");
}

#[test]
fn the_signed_digest_zeroes_the_signature_however_it_is_fed() {
    let img = paperust(APP_NAME, VERSION, MATCHING);
    let end = img.len() - 33;
    let mut whole = SignedDigest::new();
    whole.update(&img[..end]);
    let whole = whole.finish();
    for step in [1usize, 7, 64, 200, 225, 4096] {
        let mut pieces = SignedDigest::new();
        img[..end].chunks(step).for_each(|chunk| pieces.update(chunk));
        assert_eq!(pieces.finish(), whole, "{step}");
    }
    let mut zeroed = img[..end].to_vec();
    zeroed[signature::SIGNATURE_START as usize..signature::SIGNATURE_END as usize].fill(0);
    let mut sha = Sha256::new();
    sha.update(&zeroed);
    assert_eq!(sha.finish(), whole);
}

#[test]
fn the_development_key_is_trusted_only_with_its_feature() {
    assert_eq!(signature::TRUSTED_KEYS.contains(&signature::DEV_KEY), cfg!(feature = "dev-key"));
    assert!(signature::RELEASE_KEYS.iter().all(|key| signature::TRUSTED_KEYS.contains(key)));
    assert!(signature::RELEASE_KEYS.iter().all(|key| key.public != signature::DEV_KEY.public));
}

/// Writes the checksum and the SHA-256 of an image again after a change.
fn fix_trailer(img: &mut [u8]) {
    let len = img.len();
    let data_end = len - 32 - 16;
    // One segment from 32 on, padded: the checksum is the last byte before the SHA-256.
    let size = u32::from_le_bytes([img[28], img[29], img[30], img[31]]) as usize;
    let checksum = img[32..32 + size].iter().fold(CHECKSUM_SEED, |acc, byte| acc ^ byte);
    let pad_end = (32 + size + 16) & !15;
    assert!(pad_end >= data_end);
    img[pad_end - 1] = checksum;
    let mut sha = Sha256::new();
    sha.update(&img[..pad_end]);
    let hash = sha.finish();
    img[pad_end..pad_end + 32].copy_from_slice(&hash);
}

/// `esp_app_desc_t` as `esp_app_format.h` of ESP-IDF 5.5 declares it: the signature block is its
/// `reserv2`. The firmware checks the same against the bindings of the ESP-IDF it builds with.
#[test]
fn the_signature_block_is_the_reserved_words_of_esp_app_desc_t() {
    #[allow(dead_code)]
    #[repr(C)]
    struct EspAppDesc {
        magic_word: u32,
        secure_version: u32,
        reserv1: [u32; 2],
        version: [u8; 32],
        project_name: [u8; 32],
        time: [u8; 16],
        date: [u8; 16],
        idf_ver: [u8; 32],
        app_elf_sha256: [u8; 32],
        min_efuse_blk_rev_full: u16,
        max_efuse_blk_rev_full: u16,
        mmu_page_size: u8,
        reserv3: [u8; 3],
        reserv2: [u32; 18],
    }
    assert_eq!(std::mem::offset_of!(EspAppDesc, reserv2), signature::BLOCK_OFFSET);
    assert_eq!(std::mem::size_of::<[u32; 18]>(), signature::BLOCK_SIZE);
    assert_eq!(std::mem::size_of::<EspAppDesc>(), 256);
    assert_eq!(signature::SIGNATURE_START, 24 + 8 + 184 + 8);
}
