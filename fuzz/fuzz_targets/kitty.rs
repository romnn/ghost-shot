//! Replays kitty graphics commands with arbitrary payloads and checks the images they leave.
//!
//! The input is terminal output whose kitty graphics commands, `ESC _ G <control> ; <payload>
//! ESC \`, carry their payloads as raw bytes instead of base64.
//! The fuzzer then mutates the pixels, PNG and zlib data themselves, and the target encodes each
//! payload before the terminal reads it.

#![no_main]

libfuzzer_sys::fuzz_target!(|input: &[u8]| {
    let _accepted = ghostshot::fuzz::kitty(&encode_payloads(input));
});

/// The start of a kitty graphics command.
const COMMAND: &[u8] = b"\x1b_G";

/// The string terminator that ends a command.
const TERMINATOR: &[u8] = b"\x1b\\";

/// `input` with every command's payload encoded as base64.
fn encode_payloads(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len() * 2);
    let mut rest = input;
    while let Some(start) = find(rest, COMMAND) {
        let (before, command) = rest.split_at(start);
        output.extend_from_slice(before);
        // A command runs to its terminator, or to the end of the input.
        let end = find(command, TERMINATOR).unwrap_or(command.len());
        let (command, after) = command.split_at(end);
        match command.iter().position(|&byte| byte == b';') {
            Some(semicolon) => {
                let (control, payload) = command.split_at(semicolon + 1);
                output.extend_from_slice(control);
                base64(payload, &mut output);
            }
            None => output.extend_from_slice(command),
        }
        rest = after;
    }
    output.extend_from_slice(rest);
    output
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Appends `bytes` as padded standard base64.
fn base64(bytes: &[u8], output: &mut Vec<u8>) {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for chunk in bytes.chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|at| chunk.get(at).copied().unwrap_or(0));
        let bits = u32::from_be_bytes([0, a, b, c]);
        let digits = [18, 12, 6, 0].map(|shift| ALPHABET[((bits >> shift) & 63) as usize]);
        // Three bytes make four digits, and a shorter chunk is padded with `=`.
        output.extend_from_slice(&digits[..=chunk.len()]);
        output.resize(output.len() + 3 - chunk.len(), b'=');
    }
}
