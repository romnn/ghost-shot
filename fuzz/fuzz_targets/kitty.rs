//! Replays kitty graphics commands with arbitrary payloads and checks the images they leave.
//!
//! An input that starts with ESC is terminal output, commands and all; any other input is one
//! payload in a command its first byte picks (`ghost_shot::fuzz::kitty`).

#![no_main]

libfuzzer_sys::fuzz_target!(|input: &[u8]| ghost_shot::fuzz::kitty(input));
