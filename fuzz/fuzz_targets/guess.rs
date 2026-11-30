//! Guesses the size of arbitrary output, and replays what it accepts at that size and larger.

#![no_main]

libfuzzer_sys::fuzz_target!(|output: &[u8]| {
    let _accepted = ghostshot::fuzz::guess(output);
});
