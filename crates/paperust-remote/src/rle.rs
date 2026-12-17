//! PackBits, the run-length code of frames on the wire and of the mirror on the ESP32-C3: a
//! header byte `n` of 0 to 127 is followed by `n + 1` bytes taken as they are; one of 129 to 255
//! by one byte repeated `257 - n` times; 128 is skipped. A page of text, mostly white, shrinks
//! several times; the worst case grows by one byte in 128. Twenty lines of JavaScript decode it.

/// Appends the PackBits code of `data` to `out`.
pub fn encode(data: &[u8], out: &mut Vec<u8>) {
    encode_at_most(data, out, usize::MAX);
}

/// Appends the PackBits code of `data` to `out` if it takes at most `limit` bytes, and returns
/// true; otherwise stops as soon as it would take more, leaves `out` as it was and returns
/// false, having grown `out` by at most `limit` and a packet.
pub fn encode_at_most(data: &[u8], out: &mut Vec<u8>, limit: usize) -> bool {
    let start = out.len();
    let over = |out: &mut Vec<u8>| {
        if out.len() - start > limit {
            out.truncate(start);
            true
        } else {
            false
        }
    };
    let mut at = 0;
    while at < data.len() {
        let run = data[at..].iter().take(128).take_while(|byte| **byte == data[at]).count();
        if run >= 2 {
            out.push((257 - run) as u8);
            out.push(data[at]);
            at += run;
            if over(out) {
                return false;
            }
            continue;
        }
        // Literal bytes up to the next run of three (a run of two inside literals costs as much
        // as it saves).
        let literal = at;
        while at < data.len() && at - literal < 128 {
            let rest = &data[at..];
            if rest.len() >= 3 && rest[0] == rest[1] && rest[1] == rest[2] {
                break;
            }
            at += 1;
        }
        out.push((at - literal - 1) as u8);
        out.extend_from_slice(&data[literal..at]);
        if over(out) {
            return false;
        }
    }
    true
}

/// The PackBits code of `data`.
pub fn encoded(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4);
    encode(data, &mut out);
    out
}

/// The bytes PackBits `code` stands for, if it stands for exactly `len` bytes.
pub fn decoded(code: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(len);
    let mut decoder = Decoder::default();
    decoder.feed(code, &mut |bytes| {
        out.extend_from_slice(bytes);
        out.len() <= len
    });
    (decoder.complete() && out.len() == len).then_some(out)
}

/// A PackBits decoder fed in pieces of any size, as an upload arrives.
#[derive(Debug, Default, Clone)]
pub struct Decoder {
    state: State,
}

#[derive(Debug, Default, Clone, Copy)]
enum State {
    #[default]
    Header,
    Literal(usize),
    Repeat(usize),
}

impl Decoder {
    /// Decodes `code`, handing the bytes it stands for to `out` in pieces; `out` answers whether
    /// it takes more, and decoding stops when it does not. Returns false once stopped.
    pub fn feed(&mut self, mut code: &[u8], out: &mut dyn FnMut(&[u8]) -> bool) -> bool {
        while let Some((&first, rest)) = code.split_first() {
            match self.state {
                State::Header => {
                    self.state = match first {
                        0..=127 => State::Literal(usize::from(first) + 1),
                        128 => State::Header,
                        _ => State::Repeat(257 - usize::from(first)),
                    };
                    code = rest;
                }
                State::Literal(left) => {
                    let take = left.min(code.len());
                    if !out(&code[..take]) {
                        return false;
                    }
                    code = &code[take..];
                    self.state = if take == left { State::Header } else { State::Literal(left - take) };
                }
                State::Repeat(count) => {
                    let run = [first; 128];
                    if !out(&run[..count]) {
                        return false;
                    }
                    code = rest;
                    self.state = State::Header;
                }
            }
        }
        true
    }

    /// Whether the code fed so far ends between two runs.
    pub fn complete(&self) -> bool {
        matches!(self.state, State::Header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(data: &[u8]) -> Vec<u8> {
        let code = encoded(data);
        assert_eq!(decoded(&code, data.len()).as_deref(), Some(data), "{data:?}");
        // Fed in pieces of every size up to 5.
        for piece in 1..=5 {
            let mut decoder = Decoder::default();
            let mut out = Vec::new();
            for chunk in code.chunks(piece) {
                assert!(decoder.feed(chunk, &mut |bytes| {
                    out.extend_from_slice(bytes);
                    true
                }));
            }
            assert!(decoder.complete());
            assert_eq!(out, data);
        }
        code
    }

    #[test]
    fn runs_literals_and_their_bounds_round_trip() {
        assert!(round_trip(&[]).is_empty());
        assert_eq!(round_trip(&[7]), [0, 7]);
        assert_eq!(round_trip(&[0xFF; 300]), [129, 0xFF, 129, 0xFF, 213, 0xFF]);
        let mixed: Vec<u8> = (0..1000u32).map(|i| if i % 97 < 40 { 0xFF } else { (i * 31 % 251) as u8 }).collect();
        round_trip(&mixed);
        let noise: Vec<u8> = (0..1000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let code = round_trip(&noise);
        assert!(code.len() <= noise.len() + noise.len().div_ceil(128), "the worst case grows by 1 in 128");
        round_trip(&[1, 1, 2, 2, 3, 3, 3, 4]);
    }

    #[test]
    fn a_white_page_shrinks_to_a_few_bytes() {
        assert!(encoded(&[0xFF; 48_000]).len() < 800);
    }

    #[test]
    fn short_long_or_cut_codes_are_refused() {
        let code = encoded(&[5; 10]);
        assert_eq!(decoded(&code, 9), None);
        assert_eq!(decoded(&code, 11), None);
        assert_eq!(decoded(&[3, 1, 2], 3), None, "cut inside a literal");
        assert_eq!(decoded(&[128, 0, 9], 1), Some(vec![9]), "128 is skipped");
        let mut taken = 0;
        let mut decoder = Decoder::default();
        assert!(!decoder.feed(&encoded(&[1; 500]), &mut |bytes| {
            taken += bytes.len();
            taken < 200
        }));
    }

    #[test]
    fn an_encoding_over_its_limit_stops_early_and_leaves_nothing() {
        let noise: Vec<u8> = (0..10_000u32).map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let mut out = vec![9];
        assert!(!encode_at_most(&noise, &mut out, 1000));
        assert_eq!(out, [9]);
        assert!(encode_at_most(&noise, &mut out, usize::MAX));
        assert_eq!(decoded(&out[1..], noise.len()).unwrap(), noise);
        let mut white = Vec::new();
        assert!(encode_at_most(&[0xFF; 10_000], &mut white, 200));
    }
}
