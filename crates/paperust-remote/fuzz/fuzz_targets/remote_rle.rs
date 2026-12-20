#![no_main]

use libfuzzer_sys::fuzz_target;
use paperust_remote::rle::{Decoder, decoded, encode_at_most, encoded};

// The PackBits decoder of a frame uploaded in display mode: arbitrary bytes as the code, fed
// whole and in pieces whose size the first byte gives, which must give the same bytes; the
// output a frame takes stops the decoder at its size. The bytes, encoded, decode to themselves,
// and an encoding cut by a limit leaves nothing.
fn feed(code: &[u8], piece: usize, limit: usize) -> (Vec<u8>, bool, bool) {
    let mut decoder = Decoder::default();
    let mut out = Vec::new();
    let mut going = true;
    for part in code.chunks(piece) {
        going = decoder.feed(part, &mut |bytes| {
            out.extend_from_slice(bytes);
            out.len() <= limit
        });
        if !going {
            break;
        }
    }
    (out, going, decoder.complete())
}

fuzz_target!(|data: &[u8]| {
    let Some((&piece, code)) = data.split_first() else { return };
    let whole = feed(code, code.len().max(1), usize::MAX);
    let split = feed(code, usize::from(piece).max(1), usize::MAX);
    assert_eq!(whole, split);
    assert!(whole.1);
    if whole.2 {
        assert_eq!(decoded(code, whole.0.len()).as_ref(), Some(&whole.0));
    }
    // A frame of `limit` bytes: the decoder stops past it, with at most one run more.
    let limit = usize::from(piece) * 3;
    let (cut, going, _) = feed(code, usize::from(piece).max(1), limit);
    assert!(going || cut.len() > limit);
    assert!(cut.len() <= limit + 128 && whole.0.starts_with(&cut));

    let code = encoded(code);
    assert_eq!(decoded(&code, data.len() - 1).as_deref(), Some(&data[1..]), "encoded bytes decode to themselves");
    let mut out = Vec::new();
    if encode_at_most(&data[1..], &mut out, usize::from(piece)) {
        assert_eq!(out, code);
    } else {
        assert!(out.is_empty() && code.len() > usize::from(piece));
    }
});
