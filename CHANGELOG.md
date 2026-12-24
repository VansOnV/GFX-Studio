# Changelog

## 0.3.0
- **Compare two files** (Tools > Compare two files, or right-click a file in the folder panel). Works on two `.gfx` movies or two `.ytd` files and lists what was added, removed or changed: scripts (line diff of the ActionScript), texts, shapes, sprites, images, fonts (glyphs added, removed or redrawn), exports, and textures (with the share of changed pixels and a side-by-side picture). Filter by kind, search the changes, jump to the item in the tree, save the report as text.
- **Edit history** (Tools > Edit list, Ctrl+H): every edit has a name, and you can click any line to go back or forward to that point. Undo and Redo buttons added to the Tools tab. Keeps up to 200 steps.
- **Folder panel** (File > Open folder): every `.gfx`, `.swf` and `.ytd` in a folder, with filter, sub-folders, "has a .ytd" marker and a star on files with unsaved changes. Click to open.
- **Drag and drop**: `.gfx`, `.swf`, `.ytd`, `.dds`, `.png`, folders, and `.ttf` / `.otf` fonts (a dropped font is used by the next Add or Replace in Font tools without asking for a file). A drop overlay shows what can be dropped.

- **P-code now follows FFDec's format** (verified against its source): DefineFunction2 flags as nine true/false values with parameter count, DefineFunction parameter count, Try with separate Catch and Finally parts, pooled strings shown as plain text, `1f` floats, GetURL2 and GotoFrame2 flags, `GoToLabel`. Still byte-exact on all sample scripts. Added `tools/compare-with-ffdec` to re-check against a real FFDec build.

## 0.2.1
- Fonts: **Export as .otf** too. It writes a real OpenType font with CFF outlines (quadratic curves converted to cubic), next to the existing `.ttf` export.
- Fonts: **Export as .ttf** in Font tools. Every glyph is written as a TrueType outline (kerning, accents and metrics included), so a game font can be installed or edited in a font editor.
- P-code: labels are now `locXXXX:` and registers `registerN` like FFDec, and the old `loc_N` / `reg:N` are still accepted. All scripts of the sample files still round-trip byte for byte.

## 0.2.0
- Scripts: line numbers, colours, find and replace, error-line underline; Tools > Rename in scripts.
- Textures: Import folder, "Used by" list; texture editor icon.
- Text and fonts: static DefineText in Edit texts, glyph preview, Rename font, TTF and OTF.
- Export: animation to GIF or PNG sequence, all shapes to SVG.
- Safety: backup on every save (newest 20 kept), autosave every minute, crash recovery, recent files.
- Fixed: black code text in Dark mode; recovered files showing a hash as their name.

## 0.1.x
- ActionScript 2 decompiler and compiler, FFDec-style tree and tag list, jump to character.
- Shape, sprite and text rendering, Transform in pixels, point editing.
- Classic and Modern (iOS-style) UI with Dark and Light and accent colours.
- `.ytd`, `.dds` and `.png` texture preview and replace.
