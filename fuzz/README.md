# Fuzzing ghost-shot

Coverage-guided fuzzing with [`cargo-fuzz`](https://github.com/rust-fuzz/cargo-fuzz) and
libFuzzer, for the places where ghost-shot reads untrusted bytes. This directory is its own Cargo
workspace (see the empty `[workspace]` table in `Cargo.toml`), with its own nightly toolchain and
lockfile, so neither reaches the repository's build.

The targets call `ghost_shot::fuzz`, a module the library compiles only for cargo-fuzz's
`--cfg fuzzing` and for its own tests, so the command line stays ghost-shot's only interface. Its
checks double as oracles of the property tests in `crates/ghost-shot/src`, which run with
`task test`.

## Targets

- **`replay`**, recorded terminal output: replayed on a 20x6 screen, the screen has that many rows
  and columns, every wide character is followed by its spacer, every image holds all its pixels
  and all of them fit in ghost-shot's pixel budget, and the screen draws as PNG and SVG with the
  built-in fonts.
- **`kitty`**, kitty graphics: the same screen checks on a 40x12 screen, without drawing. Input
  that starts with ESC is terminal output, kitty commands and all; any other input is one payload
  of any bytes, `ESC \` included, in a PNG, zlib RGB or zlib RGBA command its first byte picks,
  so the fuzzer mutates pixels, PNG and zlib data directly. Placements may lie partly off the
  screen, as negative origins are legal. A unit test checks that every committed seed but the
  query draws an image, one partly off the screen included.
- **`guess`**, recorded terminal output up to 128 bytes: whenever ghost-shot guesses a size, it has
  a row for each line, and every prefix of the output that ends between characters or control
  sequences, written at once as the command line writes it, leaves the cursor in the same place
  as on a screen of the same height and room for any column the output reaches (a cursor waiting
  at the right margin counts as past it), and the same cells, the wider screen blank beyond them.
  So the guess cut nothing off and the right margin never took part. The screens are compared
  directly, without the pixel budget of a drawn image.
- **`config`**, **`theme`**, **`scenario`**, UTF-8 text: parsing a freeze JSON config, a Ghostty
  theme file or a scenario never panics.

## Prerequisites

`cargo-fuzz` comes from mise (`cargo:cargo-fuzz` in the repository's `mise.toml`), and Zig builds
libghostty-vt as for any build. This directory's `rust-toolchain.toml` selects nightly, which
cargo-fuzz needs, and rustup installs it on first use.

The targets run without AddressSanitizer. ghost-shot has no unsafe code, and libghostty-vt is
built by Zig without sanitizer or coverage instrumentation, so the sanitizer has little to check,
while it slows the renderer about tenfold and its memory grows with every terminal until libFuzzer
stops for running out of it. A crash in libghostty-vt still surfaces as one, but its branches give
the fuzzer no coverage feedback.

## Run

From the repository root:

```bash
task fuzz:replay
task fuzz:guess -- -max_total_time=300   # libFuzzer's options after --
task fuzz:build                          # builds every target, as CI does
```

CI only builds the targets, so they keep compiling; fuzzing runs locally.

A crashing input is written to `artifacts/<target>/`. Reproduce and minimize it from this
directory, where the toolchain file selects nightly, with the tasks' sanitizer and target:

```bash
host="$(rustc -vV | sed -n 's/^host: //p')"
cargo fuzz run --sanitizer none --target "$host" replay artifacts/replay/crash-<hash>
cargo fuzz tmin --sanitizer none --target "$host" replay artifacts/replay/crash-<hash>
```

Keep the minimized input as an ordinary regression test in the crate, and fix the cause; a corpus
entry alone is not a regression test.

## Seeds and corpus

`seeds/<target>/` holds the committed seeds: the golden outputs of `crates/ghost-shot/tests/golden`,
small kitty streams of every payload format, grayscale PNG images included, with placements,
an image partly off the screen, placeholders, chunks and a query, whole payloads for the
envelopes, the size guess's test cases, the presets and test configs, a built-in theme, and
the scenarios of the tests and the README. libFuzzer reads them and grows its own corpus in the
git-ignored `corpus/<target>/`.
