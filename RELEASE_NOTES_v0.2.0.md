## GFX Studio 0.2.0

A fast, portable editor for GTA V Scaleform `.gfx` files, written in Rust.

**Download:** `GFXStudio-win64.zip`, extract and run `GFXStudio.exe` (Windows 10/11, 64-bit).

### Highlights
- ActionScript 2 decompiler and compiler (source or P-code)
- Texture editor for `.ytd`, `.dds` and `.png`, with missing and wrong-size textures marked
- Shapes, sprites, text and fonts (TTF and OTF), Transform in pixels, point editing
- Search everywhere, find usages, rename across scripts
- Export animations to GIF or PNG sequence, all shapes to SVG
- Backup on every save, autosave, crash recovery
- Classic (FFDec-style) and Modern (iOS-style) UI, Dark and Light, six accents

### Known limits
AS2 only. No BC7, no creating a new `.ytd`, no font export to `.ttf`. Tested on a few real GTA V files, mostly under Wine; not tested in-game. Keep a copy of your originals.

You need your own `.gfx` and `.ytd` files. No game files are included. License: GPL-3.0-or-later. See `THIRD_PARTY_NOTICES.md`.
