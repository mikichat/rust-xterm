# Local patch to ssh2 0.9.7

This is the ssh2 0.9.7 source from crates.io, with one change in `src/util.rs`
(the Windows versions of `mkpath` and `path2bytes`). It is used through
`[patch.crates-io]` in `app/Cargo.toml`. The registry copy is not modified.
`tests/` and the other packaging files are left out, so `Cargo.toml` also drops
the `[[test]]` target and the `tempfile` dev-dependency. Nothing else in
`Cargo.toml` changed.

## Why

On Windows, `mkpath` called `str::from_utf8(bytes).unwrap()`. A server that
returns a file name in another encoding (for example EUC-KR / CP949 from an
old Solaris host) made that call panic, which killed the SFTP thread. The
file panel then waited forever for replies.

## What changed

- `mkpath`: each part between `/` is checked on its own. A part that is valid
  UTF-8 and has no escape character is kept as text. Any other part has every
  byte from 0x80 up replaced by the character U+F700 + byte (U+F780..=U+F7FF).
- `path2bytes`: an escape character (U+F780..=U+F7FF) becomes the raw byte it
  stands for; every other character is encoded as UTF-8. The old rule that
  turns `\` into `/` is kept.
- For every byte sequence `b`, `path2bytes(mkpath(b)) == b`, except that `\`
  becomes `/` (old rule) and NUL is still refused. The unit tests in
  `src/util.rs` check this (`cargo test --manifest-path vendor/ssh2/Cargo.toml --lib`).

The application decodes these names for display in `app/src/names.rs`.
If the escape range is changed, change both files.
