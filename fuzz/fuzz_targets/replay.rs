//! Replays arbitrary output on a small screen and draws it with the built-in fonts.

#![no_main]

libfuzzer_sys::fuzz_target!(|output: &[u8]| {
    ghost_shot::fuzz::replay(output);
});
