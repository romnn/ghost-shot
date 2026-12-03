# 8. A config is read only when asked for, and flags override it option by option

**Status:** accepted · **Date:** 2026-11-30

## Context

freeze reads its JSON config through `-c`: a preset, `user` or a file.
ghost-shot keeps those keys so a freeze config carries over, and adds `variants`, options for one
theme variant's image, such as a lighter shadow for the light one.
Several sources then set the same option, and some choices span several keys: a font is a family
or files, and freeze lets a file win over a family.

## Decision

A config is read only when `-c` names it, `user` included, so output never depends on files the
command line does not mention.
Each image starts from ghost-shot's defaults, then takes the config's options, then its variant's,
then the flags given on the command line, each overriding the one before one option at a time.
The font is one option: a family or files set later replaces whatever was set before.
Flags have no defaults of their own, so an omitted flag never hides a config's value;
`--window=false` turns off a config's window.
Themes on the command line replace the config's.
freeze's keys for code and its own settings are accepted and ignored, its syntax theme `charm`
names no terminal theme, and any other unknown key is an error.

## Consequences

The presets keep freeze's look with ghost-shot's padding of 20, the theme's background, and an
automatic margin for the shadow.
A variant in the config that matches no theme variant is an error, as a misspelled one would
otherwise be ignored.
Every image loads its own fonts, since a variant may change the font or its size.

## References

- `crates/ghost-shot/src/config.rs`, `crates/ghost-shot/src/options.rs`
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §7
