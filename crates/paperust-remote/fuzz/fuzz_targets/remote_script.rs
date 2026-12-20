#![no_main]

use libfuzzer_sys::fuzz_target;
use paperust_remote::script::{MAX_REPEAT, parse, parse_at_most};

// The input script of the remote API (`POST /api/input`, `events=`): arbitrary bytes as the
// script, read as the server reads it. A script taken within a step limit has at most that many
// steps and the steps it has without the limit; a script refused within it has more steps than
// the limit, and no repeat expands past its bound.
fuzz_target!(|data: &[u8]| {
    let Some((&max, data)) = data.split_first() else { return };
    let max = usize::from(max);
    let script = String::from_utf8_lossy(data);
    let unbounded = parse(&script);
    match parse_at_most(&script, max) {
        Ok(steps) => {
            assert!(steps.len() <= max);
            assert_eq!(unbounded.as_ref(), Ok(&steps));
        }
        Err(_) => {
            if let Ok(steps) = &unbounded {
                assert!(steps.len() > max, "refused within the limit");
            }
        }
    }
    if let Ok(steps) = unbounded {
        let inputs = steps.iter().filter(|step| step.is_input()).count();
        let words = script.split(',').filter(|word| !word.trim().is_empty()).count();
        assert!(inputs <= words * (MAX_REPEAT as usize + 3), "{inputs} inputs from {words} steps");
    }
});
