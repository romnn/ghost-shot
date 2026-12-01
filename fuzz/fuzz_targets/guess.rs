//! Guesses the size of arbitrary output, and replays what it accepts at that size and wider.

#![no_main]

/// The longest output checked; the oracle replays every prefix twice, so longer output only
/// slows the fuzzer down.
const MAX_LEN: usize = 128;

libfuzzer_sys::fuzz_target!(|output: &[u8]| {
    if output.len() <= MAX_LEN {
        let _guessed = ghost_shot::fuzz::guess(output);
    }
});
