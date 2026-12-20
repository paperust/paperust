#![no_main]

use std::io::{self, Read};
use std::sync::OnceLock;

use ed25519_compact::{KeyPair, Seed};
use libfuzzer_sys::fuzz_target;
use paperust_platform::Board;
use paperust_platform::firmware::signature::{KeyId, TrustedKey, check_image, sign_image};
use paperust_platform::firmware::{
    ImageError, ImageRules, MIN_IMAGE_SIZE, UpdateError, UpdateSlot, board_tag, esp_chip_id, verify_image, write_update,
};
use sha2::{Digest, Sha256};

// The check of a firmware image before an update writes it: arbitrary bytes as an image (padded
// to the smallest size taken), or as the parts of an image this target lays out (header,
// segments, a Paperust descriptor, the board tag, a fixed checksum and SHA-256, a signature by a
// key of its own). The check reads it whole and in pieces whose size the first byte gives,
// which must agree, and the update writes to its slot exactly the bytes checked, activating it
// only on success. An image accepted with a signature passes the signer's check with the same
// key; an image this target signed passes the signature check; and one byte changed after
// signing, with the checksum and SHA-256 laid out again, is refused unless the rules take
// unsigned foreign images.
const BOARD: Board = Board::X4Pro;
const APP_DESC_SIZE: usize = 256;
const BLOCK_OFFSET: usize = 184;

fn key() -> &'static KeyPair {
    static KEY: OnceLock<KeyPair> = OnceLock::new();
    KEY.get_or_init(|| KeyPair::from_seed(Seed::new([7; 32])))
}

/// Reads `data` in pieces of at most `piece`.
struct Pieces<'a> {
    data: &'a [u8],
    piece: usize,
}

impl Read for Pieces<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.data.len().min(buf.len()).min(self.piece);
        buf[..n].copy_from_slice(&self.data[..n]);
        self.data = &self.data[n..];
        Ok(n)
    }
}

#[derive(Default)]
struct Slot {
    written: Vec<u8>,
    activated: bool,
    aborted: bool,
}

impl UpdateSlot for &mut Slot {
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.written.extend_from_slice(data);
        Ok(())
    }

    fn activate(self) -> io::Result<()> {
        self.activated = true;
        Ok(())
    }

    fn abort(self) {
        self.aborted = true;
    }
}

/// Takes `n` bytes off the front of `data`, zeros past its end.
fn take(data: &mut &[u8], n: usize) -> Vec<u8> {
    let (front, rest) = data.split_at(n.min(data.len()));
    *data = rest;
    let mut out = front.to_vec();
    out.resize(n, 0);
    out
}

/// Where the parts of a laid-out image are.
struct Layout {
    segments: Vec<std::ops::Range<usize>>,
    pad_end: usize,
    hash_appended: bool,
}

/// Writes the checksum and the appended SHA-256 of `image` again.
fn seal(image: &mut [u8], layout: &Layout) {
    let checksum =
        layout.segments.iter().fold(0xEF, |acc, range| image[range.clone()].iter().fold(acc, |acc, b| acc ^ b));
    image[layout.pad_end - 1] = checksum;
    if layout.hash_appended {
        let hash = Sha256::digest(&image[..layout.pad_end]);
        image[layout.pad_end..layout.pad_end + 32].copy_from_slice(&hash);
    }
}

/// An image laid out from `raw` as `flags` choose: up to four segments, the last grown to the
/// smallest image size.
fn lay_out(mut raw: &[u8], flags: u16) -> (Vec<u8>, Layout) {
    let mut image = take(&mut raw, 24);
    image[0] = 0xE9;
    let chip = if flags & 2 == 0 { esp_chip_id(BOARD) } else { u16::from_le_bytes([image[12], image[13]]) };
    image[12..14].copy_from_slice(&chip.to_le_bytes());
    let count = usize::from(image[1] % 4) + 1;
    image[1] = count as u8;
    let hash_appended = flags & 4 != 0;
    image[23] = u8::from(hash_appended);
    let mut segments = Vec::new();
    for index in 0..count {
        let header = take(&mut raw, 8);
        let mut data = if index == 0 && flags & 8 != 0 {
            // A descriptor: its magic, then the fields from the input.
            let mut desc = take(&mut raw, APP_DESC_SIZE);
            desc[..4].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
            if flags & 16 != 0 {
                let name = format!("paperust-{}", BOARD.firmware_tag());
                desc[48..80].fill(0);
                desc[48..48 + name.len()].copy_from_slice(name.as_bytes());
                desc[16..48].fill(0);
                desc[16..21].copy_from_slice(b"1.2.3");
            }
            desc[BLOCK_OFFSET..].fill(0);
            desc
        } else {
            let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize % 4096;
            let len = len.min(raw.len());
            take(&mut raw, len)
        };
        if index == 1 && flags & 32 != 0 {
            data.extend_from_slice(&board_tag(BOARD));
        }
        if index == count - 1 {
            // What comes before the data: the header, the segments so far, this segment's header.
            let before = image.len() + 8;
            data.resize(data.len().max((MIN_IMAGE_SIZE as usize).saturating_sub(before)), 0);
        }
        image.extend_from_slice(&header[..4]);
        image.extend_from_slice(&(data.len() as u32).to_le_bytes());
        segments.push(image.len()..image.len() + data.len());
        image.extend_from_slice(&data);
    }
    let pad_end = (image.len() + 16) & !15;
    image.resize(pad_end + if hash_appended { 32 } else { 0 }, 0);
    let layout = Layout { segments, pad_end, hash_appended };
    seal(&mut image, &layout);
    (image, layout)
}

fn verify(
    image: &[u8],
    piece: usize,
    rules: &ImageRules<'_>,
) -> Result<paperust_platform::firmware::ImageInfo, ImageError> {
    verify_image(Pieces { data: image, piece }, image.len() as u64, rules)
}

fuzz_target!(|data: &[u8]| {
    let Some((&[piece, low, high], raw)) = data.split_first_chunk::<3>() else { return };
    let piece = usize::from(piece) * 61 + 1;
    let flags = u16::from_le_bytes([low, high]);
    let key = key();
    let trusted = [TrustedKey { name: "fuzz", public: *key.pk }];
    let id = KeyId::of(&key.pk);
    let tag = board_tag(BOARD);
    let strict = ImageRules::for_board(BOARD, &tag).unwrap().with_keys(&trusted);
    let rules = if flags & 64 != 0 { strict.allowing_unsigned_foreign() } else { strict };

    let mut layout = None;
    let mut image = if flags & 1 == 0 {
        let mut image = raw.to_vec();
        image.resize(image.len().max(MIN_IMAGE_SIZE as usize), 0);
        image
    } else {
        let (image, laid) = lay_out(raw, flags);
        layout = Some(laid);
        image
    };
    let mut signed = false;
    if flags & 128 != 0 {
        signed = sign_image(&mut image, id, |message| *key.sk.sign(message, None)).is_ok();
        if signed {
            assert_eq!(check_image(&image, &trusted), Ok(id), "a signed image passes the signer's check");
        }
    }

    let whole = verify(&image, image.len(), &rules);
    assert_eq!(whole, verify(&image, piece, &rules), "the reads agree");
    if signed {
        assert!(
            !matches!(
                whole,
                Err(ImageError::BadSignature
                    | ImageError::UnknownKey
                    | ImageError::Unsigned
                    | ImageError::BadChecksum
                    | ImageError::BadSha)
            ),
            "{whole:?}"
        );
    }
    if let Ok(info) = &whole {
        assert_eq!(info.len, image.len() as u64);
        if let Some(by) = info.signed_by {
            assert_eq!(check_image(&image, &trusted), Ok(by));
        }
    }

    let mut slot = Slot::default();
    let update = write_update(Pieces { data: &image, piece }, image.len() as u64, &rules, &mut slot, |_, _| {});
    match (&update, &whole) {
        (Ok(info), Ok(verified)) => {
            assert_eq!(info, verified);
            assert!(slot.activated && !slot.aborted && slot.written == image);
        }
        (Err(UpdateError::Image(error)), Err(verified)) => {
            assert_eq!(error, verified);
            assert!(slot.aborted && !slot.activated);
        }
        _ => panic!("the update and the check disagree: {update:?} {whole:?}"),
    }

    // One byte changed after signing, the checksum and SHA-256 sealed again: refused. Not by
    // the rules of the update from the card, which take an image whose descriptor the change
    // broke as an unsigned foreign one.
    if let (true, Some(layout), Some(&at)) = (signed, &layout, raw.last()) {
        let signed_end = layout.pad_end - 1;
        let at = (usize::from(at) * 257 + usize::from(high)) % signed_end;
        image[at] ^= 1 << (low & 7);
        seal(&mut image, layout);
        assert!(verify(&image, image.len(), &strict).is_err(), "a byte changed at {at} after signing");
        assert!(check_image(&image, &trusted).is_err(), "a byte changed at {at} after signing");
    }
});
