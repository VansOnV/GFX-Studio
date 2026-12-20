# Contributing

Thanks for helping. GFX Studio is GPL-3.0-or-later; by sending a pull request you agree your work is released under the same license.

## Reporting a bug
Open an issue with: what you did, what you expected, what happened, your Windows version and display scale, and the file (or the exact tag/character id) if you can share it. **Do not upload game files you are not allowed to share**; a screenshot of the tag list and the character id is usually enough.

## Pull requests
- Keep changes small and focused. Run `cargo test` in the repo root and build the GUI (`cd gui && cargo build --release`).
- No game files, and no code or assets copied from projects whose license is not GPL-3.0-compatible.
- If you port code from FFDec, keep its notices and say so in the PR.
- Format with `cargo fmt`.

## Ideas that are welcome
BC7 textures, creating a new `.ytd`, font export to `.ttf`, AS2 interfaces, more decompiler cases, testing on more GTA V files.
