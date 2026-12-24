<p align="center">
  <img src="docs/images/banner-icon-16x9.png" alt="GFX Studio" width="720">
</p>

<h1 align="center">GFX Studio</h1>
<p align="center"><b>The fast Scaleform editor for GTA V. Written in Rust.</b><br>
Decompile and edit ActionScript 2, swap textures from <code>.ytd</code>, fix fonts, in one portable <code>.exe</code>.</p>

<p align="center">
  <a href="../../releases/latest"><img alt="Download" src="https://img.shields.io/badge/Download-Windows%20x64-2f6bff?style=for-the-badge"></a>
  <img alt="License" src="https://img.shields.io/badge/license-GPL--3.0--or--later-green?style=for-the-badge">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2021-orange?style=for-the-badge">
</p>

<p align="center"><img src="docs/images/snap_01_textures.png" alt="Texture editor" width="900"></p>

## Why

GTA V's interface (minimap, HUD, phone, fonts) is made of Scaleform `.gfx` files, which are Flash movies with ActionScript 2. Editing them usually means a general Flash tool that is slow on big files and knows nothing about GTA's `.ytd` texture dictionaries. GFX Studio is built for exactly this job: open a `.gfx`, point it at the `.ytd`, and work on scripts, shapes, fonts and textures together.

## Features

- **ActionScript 2** - decompiler and compiler. Read source or P-code, edit, recompile.
- **Shapes and sprites** - live preview, Transform in pixels, point editing, Replace with an image or SVG, Jump to character.
- **Texture editor** - `.ytd`, `.dds` and `.png`. Shows the textures a `.gfx` expects, marks missing or wrong-size ones in red, lists which shapes use them.
- **Text and fonts** - edit dynamic and static text, preview glyphs, add characters, replace or rename fonts (TTF and OTF), and **export any font to `.ttf` or `.otf`**.
- **Search everywhere**, find usages, rename across all scripts.
- **Compare two files** - what a mod changed against the original: scripts (line diff), texts, shapes, fonts, images and textures (side by side).
- **Edit history** - a named list of every edit, click to go back or forward (Ctrl+H).
- **Folder panel and drag and drop** - browse a folder of `.gfx` files, drop files, folders or fonts on the window.
- **Export** - animations to GIF or PNG sequence, all shapes to SVG.
- **Safe** - backup on every save, autosave every minute, session restore after a crash.
- **Two looks** - Classic (FFDec-style) and Modern (iOS-style, Dark and Light, six accent colours).
- **Portable** - a single `.exe`, no installer, no runtime.

<table>
<tr>
<td><img src="docs/images/snap_02_actionscript.png"></td>
<td><img src="docs/images/snap_03_light.png"></td>
</tr>
<tr>
<td><img src="docs/images/snap_04_classic.png"></td>
<td><img src="docs/images/snap_05_appearance.png"></td>
</tr>
</table>

## Download

Get `GFXStudio-win64.zip` from the [Releases](../../releases/latest) page, extract it anywhere, and run `GFXStudio.exe`. Windows 10 or 11, 64-bit.

## Quick start

1. Run `GFXStudio.exe`, then press Ctrl+O or drag a `.gfx` onto the window (or drop it on the exe).
2. A `.ytd` with the same name and a `font_lib*.gfx` in the same folder are picked up automatically. Otherwise use **Load textures** and **Load font library** on the ribbon.
3. Edit, then save. The first save over a file keeps the original as `name.gfx.bak`.

You need your own `.gfx` and `.ytd` files, extracted from a copy of the game you own (for example with OpenIV or CodeWalker). **No game files are included in this repository.**

## Tools tab

- **Search everywhere** - scripts, text fields and names (tags, exports, labels), with match case.
- **Find usages** - everything that uses the selected character, and scripts that mention its export name.
- **Edit texts** - every text field (variable and initial text) of every open file in one list; filter by text or font; apply all changes at once.
- **Font tools** - which characters a font has, coverage of common sets (Latin Extended, Cyrillic, Greek...), check a text for missing characters, add characters or replace the whole font from a `.ttf` or `.otf` file.
- **Texture editor** - the textures in the loaded `.ytd` files: preview, replace from `.png` / `.dds` (a different size can be scaled to fit), export one or all, save the `.ytd` (the first original is kept as `.ytd.bak`). Textures whose size differs from what the GFX expects are marked in red.

Shapes also have **Edit points**: drag corners (white squares) and curve bends (blue dots) on the preview, then Apply.

## Compare, history and folders

- **Compare two files** (Tools tab, or right-click a file in the folder panel) - pick an original and a modified `.gfx` (or two `.ytd` files). Characters are matched by export name, else by id, so a mod that renumbers many characters will show many changes. Scripts are compared as decompiled ActionScript, falling back to P-code when the source is identical but the bytecode is not.
- **History** (Ctrl+H) - lists the edits made to the open file by name. Click a line to go to that point; a new edit drops the lines you went back past. Whole-file snapshots, so very large files keep fewer steps (400 MB cap).
- **Folder panel** (File > Open folder) - lists `.gfx`, `.swf` and `.ytd` files in the folder. Right-click for Compare.
- **Drag and drop** - `.gfx`, `.ytd`, `.dds`, `.png`, a folder, or a `.ttf` / `.otf` font.

## Interface: Classic or Modern

The Appearance button at the top right (or Settings > Appearance) switches the look at any time.

- **Classic** matches FFDec.
- **Modern** is an iOS 26 style look with rounded cards, a sliding tab bar and accent-filled selection. It comes in Dark and Light with six accent colours and optional animations.

The choice is saved to `%APPDATA%\GFXStudio\settings.ini`.

## Safety
- Every save first copies the old file to `%APPDATA%\GFXStudio\backups\<name>\` (newest 20 kept). GFX menu > Open backups folder.
- Every minute, unsaved files are autosaved to `%APPDATA%\GFXStudio\recovery`. After a crash, the next start offers Restore, Reopen or Discard.
- GFX menu > Recent files.

## Scripts, textures, text, export (new)
- Script editors: line numbers, colours, red underline on the line a compile error names, find and replace.
- Tools > Rename in scripts: renames a name everywhere in a file's scripts (P-code strings that match exactly), with a preview.
- Texture editor: Import folder (PNG or DDS named like the textures) and a Used-by list that jumps to the shapes.
- Edit texts also lists static DefineText; Font tools has a preview, and Rename font.
- Tools > Animation: animated GIF or PNG sequence of a sprite or the main timeline. Tools > All shapes to SVG.

## Limits (please read)

- ActionScript 2 only, which is what GTA V's Scaleform movies use. AS3 and ActionScript interfaces are not supported.
- Flash Player, run and debug are left out on purpose: GTA V Scaleform movies do not run in a normal Flash Player.
- The texture editor reads and writes the formats GTA V UI textures use. Not built: BC7, creating a new `.ytd`, adding a texture to one (the resource layout is too risky to write without in-game testing).
- P-code uses FFDec's own text format, checked against FFDec's source: `DefineFunction`/`DefineFunction2` with parameter count and the nine true/false flags, `Try` / `Catch {` / `Finally {` parts, pooled strings as plain `"text"` (a literal that also sits in the pool is written `$"text"`), `1f` / `2.0` number suffixes, `GetURL2` and `GotoFrame2` with true/false flags, `GoToLabel`. Untested against FFDec itself: huge or negative whole doubles and exponent formatting may print differently. Edits round-trip byte for byte in GFX Studio. The old forms (`reg:N`, `loc_N`, numeric flags for `GetURL2`/`GotoFrame2`, `GotoLabel`) are still read; the old `Try flags, ...` and `$"text"`-means-pooled forms are not.
- Previews ignore filters and do not run scripts. SVG replace reads coordinates as shape pixels, so start from an exported SVG; text, images, clips, masks and filters are refused.
- **Testing:** developed and tested against `minimap.gfx`, `font_lib_efigs_pc.gfx` and `minimap.ytd`, mostly under Wine. It has **not** been tested on every game file or in-game. Keep a copy of your originals.

## Build from source

You need [Rust](https://rustup.rs) (stable).

    cd gui
    cargo build --release

The binary is `gui/target/release/gfxstudio.exe` on Windows. Cross-compiling from Linux works with the `x86_64-pc-windows-gnu` target and mingw-w64:

    rustup target add x86_64-pc-windows-gnu
    cd gui && cargo build --release --target x86_64-pc-windows-gnu

Core tests: `cargo test` in the repo root. File checks: `cargo run --release --bin gfx-check -- file.gfx`.

Layout: `src/` is the core library (SWF/GFX parsing, AS2 decompiler and compiler, shapes, fonts, `.ytd`), `gui/` is the egui application, `examples/` are small command-line helpers, `tests/` are round-trip tests.

## Contributing

Bug reports with a sample file (or the tag that fails) are the most useful thing. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License and credits

GFX Studio is free software: **GPL-3.0-or-later**, see [LICENSE](LICENSE).

It is laid out like, and partly ported from, [JPEXS Free Flash Decompiler](https://github.com/jindrapetrik/jpexs-decompiler) (GPL-3.0). The toolbar and tree icons are FFDec's, including the Silk set by Mark James (CC BY 2.5). Full list in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Made by **Vans**. Not affiliated with JPEXS, Rockstar Games, Take-Two Interactive, Autodesk or Adobe. Grand Theft Auto and Scaleform are trademarks of their owners. You are responsible for following the game's terms when you modify its files.
