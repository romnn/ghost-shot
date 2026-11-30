# Fuzzing ghostshot

Coverage-guided fuzzing with [`cargo-fuzz`](https://github.com/rust-fuzz/cargo-fuzz) and
libFuzzer, for the places where ghostshot reads untrusted bytes. This directory is its own Cargo
workspace (see the empty `[workspace]` table in `Cargo.toml`), with its own nightly toolchain and
lockfile, so neither reaches the repository's build.

The targets call `ghostshot::fuzz`, a module the library compiles only for cargo-fuzz's
`--cfg fuzzing` and for its own tests, so the command line stays ghostshot's only interface. Its
checks double as oracles of the property tests in `crates/ghostshot/src`, which run with
`task test`.

## Targets

| Target     | Input                                                    | Oracle                                                                                                                                                                                                                                                         |
| ---------- | -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `replay`   | Recorded terminal output                                 | Replayed on a 20x6 screen, the screen has that many rows and columns, every wide character is followed by its spacer, every image holds all its pixels and all of them fit in ghostshot's pixel budget, and the screen draws with the built-in fonts.          |
| `kitty`    | Output whose kitty graphics payloads are raw, not base64 | The same screen checks on a 40x12 screen, without drawing. The target encodes each payload, so the fuzzer mutates pixels, PNG and zlib data directly. Placements may lie partly off the screen, as negative origins are legal, so they are not checked for it. |
| `guess`    | Recorded terminal output                                 | Whenever ghostshot guesses a size, the screen at that size equals the same cells of a screen three columns wider and a row taller, and the larger screen is blank beyond them, so the guess cut nothing off and the right margin never took part.              |
| `config`   | UTF-8 text                                               | Parsing a freeze JSON config never panics.                                                                                                                                                                                                                     |
| `theme`    | UTF-8 text                                               | Parsing a Ghostty theme file never panics.                                                                                                                                                                                                                     |
| `scenario` | UTF-8 text                                               | Parsing a scenario never panics.                                                                                                                                                                                                                               |

## Prerequisites

`cargo-fuzz` comes from mise (`cargo:cargo-fuzz` in the repository's `mise.toml`), and Zig builds
libghostty-vt as for any build. This directory's `rust-toolchain.toml` selects nightly, which
cargo-fuzz needs, and rustup installs it on first use.

The targets run without AddressSanitizer. ghostshot has no unsafe code, and libghostty-vt is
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

A crashing input is written to `artifacts/<target>/`. Reproduce it from this directory, where the
toolchain file selects nightly:

```bash
cargo fuzz run --sanitizer none --target "$(rustc -vV | sed -n 's/^host: //p')" \
  replay artifacts/replay/crash-<hash>
```

Minimize it with `cargo fuzz tmin`, keep the minimized input as an ordinary regression test in the
crate, and fix the cause; a corpus entry alone is not a regression test.

## Seeds and corpus

`seeds/<target>/` holds the committed seeds: the golden outputs of `crates/ghostshot/tests/golden`,
small kitty streams of every payload format with placements, placeholders and chunks (their
payloads raw), the size guess's test cases, the presets and test configs, a built-in theme, and
the scenarios of the tests and the README. libFuzzer reads them and grows its own corpus in the
git-ignored `corpus/<target>/`.
