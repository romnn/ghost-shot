//! Parses arbitrary text as a theme file.

#![no_main]

libfuzzer_sys::fuzz_target!(|input: &[u8]| {
    if let Ok(text) = std::str::from_utf8(input) {
        let _accepted = ghostshot::fuzz::theme(text);
    }
});
