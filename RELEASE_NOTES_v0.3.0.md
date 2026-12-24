## GFX Studio 0.3.0

**Compare two files.** Tools > Compare two files. Pick the original and the modified `.gfx` (or two `.ytd` files) and see what changed: scripts as a line diff, texts, shapes, fonts (which glyphs were added, removed or redrawn), exports and textures with a side-by-side picture and the share of changed pixels. Filter, search, jump to the item, save the report.

**Edit history.** Every edit now has a name. Tools > Edit list (Ctrl+H) shows them and you can click any line to go back or forward to it. Undo and Redo buttons added.

**Folder panel.** File > Open folder. Every `.gfx`, `.swf` and `.ytd` in the folder in a sidebar; click to open, right-click to compare.

**Drag and drop.** Drop `.gfx`, `.ytd`, `.dds`, `.png`, a folder, or a `.ttf` / `.otf` font on the window. A dropped font is used by the next Add or Replace in Font tools.

Also from 0.2.1: export fonts to `.ttf` and `.otf`, FFDec-style P-code names.

**Download:** `GFXStudio-win64.zip`, extract and run `GFXStudio.exe` (Windows 10/11, 64-bit).

### Known limits
AS2 only. No BC7, no creating a new `.ytd`. Compare matches characters by export name or id. P-code matches FFDec's conventions but not necessarily every character. Tested on a few real GTA V files, mostly under Wine; not tested in-game. Keep a copy of your originals.

You need your own `.gfx` and `.ytd` files. No game files are included. License: GPL-3.0-or-later.
