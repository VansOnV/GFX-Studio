# GitHub setup (copy-paste)

**Repository name:** GFX-Studio
**Description:** Fast, portable Scaleform (.gfx) editor for GTA V. ActionScript 2 decompiler/compiler, .ytd texture editor, fonts. Written in Rust.
**Website:** (your Vans Workshop page)
**Topics:** gta5, gtav, scaleform, gfx, actionscript, ytd, modding, gta-modding, rust, egui, windows, flash, swf, decompiler, fivem
**Social preview image:** docs/images/snap_00_hero.png (Settings > Social preview)

## Steps
1. Create an empty repo (no README, no license, they are already here).
2. In this folder: `git init && git add . && git commit -m "GFX Studio 0.2.0" && git branch -M main`
3. `git remote add origin https://github.com/VansOnV/GFX-Studio.git && git push -u origin main`
4. Releases > Draft a new release > tag `v0.2.0` > paste RELEASE_NOTES_v0.2.0.md > attach GFXStudio-win64.zip > Publish.
   (Or push the tag `v0.2.0` and the workflow in .github/workflows/build.yml builds and attaches the zip itself.)
5. Replace `VansOnV` anywhere you add links. The README's "Download" badge uses relative links and works as is.
