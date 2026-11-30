//! Replays kitty graphics commands with arbitrary payloads and checks the images they leave.
//!
//! An input that starts with ESC is terminal output whose kitty graphics commands carry raw
//! payloads; any other input is one payload in a command its first byte picks
//! (`ghostshot::fuzz::kitty`).

#![no_main]

libfuzzer_sys::fuzz_target!(|input: &[u8]| ghostshot::fuzz::kitty(input));
