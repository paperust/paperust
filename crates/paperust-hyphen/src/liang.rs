//! Liang hyphenation over a serialized pattern automaton of the `hypher` project.
//!
//! A pattern file is a u32 little-endian root offset followed by the automaton. Each state
//! starts with a header byte: bit 7 says the state carries levels, bits 5..6 give the size of a
//! transition target in bytes, bits 0..4 the number of transitions (31 means the count is in
//! the next byte). Levels are stored once in a shared area and referenced by offset and length.

use crate::chars::Codepoint;

/// Limits of the fixed buffers of the C++ implementation; longer words are not hyphenated.
const MAX_WORD_BYTES: usize = 160;
const MAX_WORD_CHARS: usize = 70;

pub struct Patterns<'a> {
    data: &'a [u8],
    root: usize,
}

struct State<'a> {
    addr: usize,
    stride: usize,
    transitions: &'a [u8],
    targets: &'a [u8],
    levels: &'a [u8],
}

impl<'a> Patterns<'a> {
    pub fn new(file: &'a [u8]) -> Option<Self> {
        let root = u32::from_le_bytes(file.get(..4)?.try_into().ok()?) as usize;
        Some(Self { data: &file[4..], root })
    }

    fn state(&self, addr: usize) -> Option<State<'a>> {
        let base = self.data.get(addr..)?;
        let mut pos = 0;
        let header = *base.first()?;
        pos += 1;
        let stride = usize::from((header >> 5) & 0x03).max(1);
        let mut child_count = usize::from(header & 0x1F);
        if child_count == 31 {
            child_count = usize::from(*base.get(pos)?);
            pos += 1;
        }

        let mut levels: &[u8] = &[];
        if header >> 7 != 0 {
            // The C++ code requires one more byte than it reads here; keep the same bound.
            if pos + 1 >= base.len() {
                return None;
            }
            let (hi, lo_len) = (usize::from(base[pos]), usize::from(base[pos + 1]));
            pos += 2;
            let offset = (hi << 4) | (lo_len >> 4);
            let len = lo_len & 0x0F;
            // Offsets count from the start of the original file, which has a 4-byte header.
            levels = self.data.get(offset.checked_sub(4)?..offset - 4 + len)?;
        }

        let transitions = base.get(pos..pos + child_count)?;
        pos += child_count;
        let targets = base.get(pos..pos + child_count * stride)?;
        Some(State { addr, stride, transitions, targets, levels })
    }

    fn transition(&self, state: &State<'a>, letter: u8) -> Option<State<'a>> {
        let index = state.transitions.iter().position(|byte| *byte == letter)?;
        let target = &state.targets[index * state.stride..(index + 1) * state.stride];
        let delta: i64 = match state.stride {
            1 => i64::from(target[0] as i8),
            2 => i64::from(i16::from_be_bytes([target[0], target[1]])),
            _ => ((i64::from(target[0]) << 16) | (i64::from(target[1]) << 8) | i64::from(target[2])) - (1 << 23),
        };
        let next = usize::try_from(state.addr as i64 + delta).ok()?;
        self.state(next)
    }
}

/// The word in lower case between two dots, as the patterns expect it, with the byte offset of
/// every character.
struct AugmentedWord {
    bytes: Vec<u8>,
    char_offsets: Vec<usize>,
}

fn augment(cps: &[Codepoint], is_letter: impl Fn(u32) -> bool, to_lower: impl Fn(u32) -> u32) -> Option<AugmentedWord> {
    if cps.is_empty() {
        return None;
    }
    let mut word = AugmentedWord { bytes: vec![b'.'], char_offsets: vec![0] };
    for cp in cps {
        if !is_letter(cp.value) || word.char_offsets.len() >= MAX_WORD_CHARS - 1 {
            return None;
        }
        word.char_offsets.push(word.bytes.len());
        let lower = char::from_u32(to_lower(cp.value))?;
        let mut buffer = [0; 4];
        let encoded = lower.encode_utf8(&mut buffer).as_bytes();
        if word.bytes.len() + encoded.len() > MAX_WORD_BYTES {
            return None;
        }
        word.bytes.extend_from_slice(encoded);
    }
    if word.char_offsets.len() >= MAX_WORD_CHARS || word.bytes.len() >= MAX_WORD_BYTES {
        return None;
    }
    word.char_offsets.push(word.bytes.len());
    word.bytes.push(b'.');
    Some(word)
}

/// Indexes of the code points before which a break is allowed.
pub fn break_indexes(
    cps: &[Codepoint],
    patterns: &Patterns,
    is_letter: impl Fn(u32) -> bool,
    to_lower: impl Fn(u32) -> u32,
    min_prefix: usize,
    min_suffix: usize,
) -> Vec<usize> {
    let Some(word) = augment(cps, is_letter, to_lower) else { return Vec::new() };
    let Some(root) = patterns.state(patterns.root) else { return Vec::new() };
    let char_count = word.char_offsets.len();

    // Character index of every byte that starts a character.
    let mut byte_to_char = vec![None; word.bytes.len()];
    for (index, offset) in word.char_offsets.iter().enumerate() {
        byte_to_char[*offset] = Some(index);
    }

    // Every pattern that matches at any position raises the levels between the letters it
    // covers; an odd final level allows a break.
    let mut scores = vec![0u8; char_count];
    for &byte_start in &word.char_offsets {
        let mut state = patterns.state(root.addr);
        for &letter in &word.bytes[byte_start..] {
            state = state.and_then(|current| patterns.transition(&current, letter));
            let Some(current) = &state else { break };
            let mut offset = 0;
            for packed in current.levels {
                offset += usize::from(packed / 10);
                let level = packed % 10;
                let Some(Some(boundary)) = byte_to_char.get(byte_start + offset) else { continue };
                if *boundary < 2 || boundary + 2 > char_count {
                    continue;
                }
                scores[*boundary] = scores[*boundary].max(level);
            }
        }
    }

    (1..cps.len())
        .filter(|index| *index >= min_prefix && cps.len() - index >= min_suffix)
        .take_while(|index| index + 1 < char_count)
        .filter(|index| scores[index + 1] & 1 != 0)
        .collect()
}
