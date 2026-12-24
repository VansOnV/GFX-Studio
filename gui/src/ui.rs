//! The window: ribbon, tree, tag info, status bar and the actions behind them.
use crate::doc::{Doc, Folder, Kind, SHAPES};
use crate::render::{Renderer, Tex};
use crate::script::{self, Scripts};
use crate::theme::{self, Icons};
use crate::tree::{self, Selection};
use crate::views::{self, Context, Request, View};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui};
use gfx_studio::info::{character_id, tag_name, u16_at};
use gfx_studio::{display, shape, svg, texture, ytd::Ytd, Movie, Tag};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod finder;
mod textures;
mod texts;
mod fonts;
mod exporter;
mod history;
mod compare;
mod folder;

#[derive(Clone, Copy)]
enum Action {
    TagList,
    Open,
    Save,
    SaveAll,
    SaveAs,
    Reload,
    ReloadAll,
    Close,
    CloseAll,
    ExportAll,
    ExportSelection,
    ExportCopy,
    BulkImport,
    LoadTextures,
    LoadFonts,
    Resources,
    Hex,
    Search,
    Compare,
    History,
    Undo,
    Redo,
    OpenFolder,
    FolderPanel,
    Usages,
    Rename,
    Animation,
    AllShapes,
    Texts,
    FontTools,
    Textures,
    Exit,
}

enum Value {
    Text(String),
    Links(Vec<u16>),
}

pub struct App {
    pub(crate) docs: Vec<Doc>,
    pub(crate) selected: Option<Selection>,
    pub(crate) clipboard: Vec<Tag>,
    pub(crate) prompt: Option<crate::commands::Prompt>,
    pub(crate) tag_list: bool,
    icons: Icons,
    renderer: Renderer,
    view: View,
    pub(crate) scripts: Scripts,
    ytds: Vec<(PathBuf, Ytd)>,
    tex_editor: Option<textures::TexEditor>,
    usages: Option<finder::Usages>,
    rename: Option<finder::Rename>,
    animation: Option<exporter::Animation>,
    texts: Option<texts::TextEditor>,
    fonts_open: Option<fonts::FontTools>,
    /// Loose .dds or .png textures by lower-case file stem.
    loose: HashMap<String, (usize, usize, Arc<Vec<u8>>)>,
    /// A font library found next to the opened file.
    library: Option<(PathBuf, Movie)>,
    generation: u64,
    tab: usize,
    pub(crate) hex: bool,
    show_tree: bool,
    status: String,
    failed: bool,
    search: Option<finder::Search>,
    about: bool,
    settings_open: bool,
    started: Option<std::time::Instant>,
    pub(crate) scroll_tree: bool,
    closing: bool,
    title: String,
    info: Option<((usize, usize, u64), Vec<(String, Value)>)>,
    run: crate::safety::Run,
    last_autosave: std::time::Instant,
    autosave_on: bool,
    restore: Option<(Vec<crate::safety::Recovered>, Vec<PathBuf>)>,
    history_open: bool,
    compare: Option<compare::Compare>,
    folder: Option<folder::FolderView>,
    show_folder: bool,
    /// A font file dropped on the window, used by the next Add or Replace in Font tools.
    pub(crate) pending_font: Option<PathBuf>,
}

fn stem(name: &str) -> String {
    Path::new(name).file_stem().map_or_else(String::new, |s| s.to_string_lossy().to_lowercase())
}

fn extension(path: &Path) -> String {
    path.extension().map_or_else(String::new, |s| s.to_string_lossy().to_lowercase())
}

fn safe_name(text: &str) -> String {
    text.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' }).collect::<String>().trim().to_string()
}

fn action_open_folder(app: &mut App) {
    if let Some(p) = rfd::FileDialog::new().set_title("Open a folder of .gfx files").pick_folder() {
        app.open_folder(p);
    }
}

fn confirm(title: &str, text: &str) -> bool {
    let answer = rfd::MessageDialog::new().set_title(title).set_description(text).set_buttons(rfd::MessageButtons::YesNo).show();
    answer == rfd::MessageDialogResult::Yes
}

/// Where a tag's header starts in the uncompressed file.
fn offset_of(movie: &Movie, path: &[usize]) -> usize {
    let size = |t: &Tag| {
        let mut out = Vec::new();
        t.write(&mut out);
        (out.len(), t.body.len())
    };
    let mut offset = 8 + movie.header.len();
    let mut tags: &[Tag] = &movie.tags;
    for (depth, &i) in path.iter().enumerate() {
        offset += tags.iter().take(i).map(|t| size(t).0).sum::<usize>();
        let Some(tag) = tags.get(i) else { break };
        if depth + 1 < path.len() {
            let (total, _) = size(tag);
            let inner: usize = tag.children.iter().map(|t| size(t).0).sum();
            offset += total - inner - tag.tail.len();
            tags = &tag.children;
        }
    }
    offset
}

impl App {
    pub fn new(ctx: &egui::Context, files: Vec<PathBuf>) -> Self {
        let mut app = App {
            docs: Vec::new(),
            selected: None,
            clipboard: Vec::new(),
            prompt: None,
            tag_list: false,
            icons: Icons::load(ctx),
            renderer: Renderer::new(),
            view: View::default(),
            scripts: Scripts::default(),
            ytds: Vec::new(),
            tex_editor: None,
            usages: None,
            rename: None,
            animation: None,
            texts: None,
            fonts_open: None,
            loose: HashMap::new(),
            library: None,
            generation: 1,
            tab: 0,
            hex: false,
            show_tree: true,
            status: "Open a .gfx file, or drop one on this window.".into(),
            failed: false,
            search: None,
            about: false,
            settings_open: false,
            started: None,
            scroll_tree: false,
            closing: false,
            title: String::new(),
            info: None,
            run: crate::safety::Run::start(),
            last_autosave: std::time::Instant::now(),
            autosave_on: true,
            restore: None,
            history_open: false,
            compare: None,
            folder: None,
            show_folder: false,
            pending_font: None,
        };
        if app.run.crashed && files.is_empty() {
            let lost = crate::safety::recovered();
            let session = crate::safety::read_session();
            if !lost.is_empty() || !session.is_empty() {
                app.restore = Some((lost, session));
            }
        } else if !app.run.crashed {
            crate::safety::clear_all_recovery();
        }
        app.handle_drop(files);
        app
    }

    /// Every minute, keeps a copy of each unsaved document and the list of open files.
    fn autosave(&mut self, ctx: &egui::Context) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(60);
        ctx.request_repaint_after(EVERY);
        if !self.autosave_on || self.restore.is_some() || self.last_autosave.elapsed() < EVERY {
            return;
        }
        self.last_autosave = std::time::Instant::now();
        let open: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        crate::safety::write_session(&open);
        for d in &self.docs {
            if d.modified {
                crate::safety::write_recovery(&d.path, &d.movie.save());
            } else {
                crate::safety::clear_recovery(&d.path);
            }
        }
    }

    /// Offered after a crash: unsaved work first, then the files that were open.
    fn restore_window(&mut self, ctx: &egui::Context) {
        let Some((lost, session)) = self.restore.take() else { return };
        let mut keep = true;
        let mut open: Vec<PathBuf> = Vec::new();
        let mut recover: Vec<usize> = Vec::new();
        egui::Window::new("GFX Studio did not close properly").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            if !lost.is_empty() {
                ui.label("Unsaved changes were found:");
                for (i, r) in lost.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}  (autosaved {} UTC)", r.original.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), crate::safety::stamp(r.saved)));
                        if ui.button("Restore").clicked() {
                            recover.push(i);
                        }
                    });
                }
                ui.add_space(6.0);
            }
            let others: Vec<&PathBuf> = session.iter().filter(|p| !lost.iter().any(|r| &r.original == *p)).collect();
            if !others.is_empty() {
                ui.label("Files that were open:");
                for p in &others {
                    ui.label(p.display().to_string());
                }
                if ui.button("Reopen them").clicked() {
                    open.extend(others.iter().map(|p| (*p).clone()));
                    keep = false;
                }
            }
            ui.add_space(6.0);
            if ui.button("Discard").clicked() {
                crate::safety::clear_all_recovery();
                keep = false;
            }
        });
        let lost_paths: Vec<PathBuf> = lost.iter().map(|r| r.original.clone()).collect();
        for i in &recover {
            let r = &lost[*i];
            match Doc::open(r.file.clone()) {
                Ok(mut doc) => {
                    doc.path = r.original.clone();
                    doc.modified = true;
                    doc.refresh();
                    self.docs.push(doc);
                    let n = self.docs.len() - 1;
                    self.select(Selection { doc: n, node: 0 });
                    self.say(format!("Restored the autosaved copy of {}. Save to keep it.", r.original.display()));
                }
                Err(e) => self.fail(format!("Could not restore: {e}")),
            }
        }
        if !open.is_empty() {
            self.open_files(open);
        }
        if keep {
            let remaining: Vec<_> = lost.into_iter().enumerate().filter(|(i, _)| !recover.contains(i)).map(|(_, r)| r).collect();
            let restored: Vec<&PathBuf> = recover.iter().map(|i| &lost_paths[*i]).collect();
            let session = session.into_iter().filter(|p| !restored.contains(&p)).collect();
            self.restore = Some((remaining, session));
        }
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.status = text.into();
        self.failed = false;
    }

    pub(crate) fn fail(&mut self, text: impl Into<String>) {
        self.status = text.into();
        self.failed = true;
    }

    // ---- files -------------------------------------------------------------

    fn open_files(&mut self, mut files: Vec<PathBuf>) {
        // Textures first, so movies opened in the same go find them.
        files.sort_by_key(|f| matches!(extension(f).as_str(), "gfx" | "swf"));
        for file in files {
            let result = match extension(&file).as_str() {
                "ytd" => self.load_ytd(&file),
                "dds" | "png" => self.load_picture(&file),
                _ => self.open_movie(&file),
            };
            if let Err(e) = result {
                self.fail(format!("{}: {e}", file.display()));
            }
        }
    }

    fn open_movie(&mut self, path: &Path) -> Result<(), String> {
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.select(Selection { doc: i, node: 0 });
            return Ok(());
        }
        let mut doc = Doc::open(path.to_path_buf())?;
        if self.tag_list {
            doc.tag_list = true;
            doc.refresh();
        }
        self.load_neighbours(path);
        self.docs.push(doc);
        self.link();
        let i = self.docs.len() - 1;
        self.select(Selection { doc: i, node: 0 });
        let d = &self.docs[i];
        let images = d.movie.tags.iter().filter(|t| t.code == 1009).count();
        let mut text = format!("Opened {}", d.title());
        if images > 0 {
            text += &format!(" - textures found for {} of {images} images", d.textures.len());
        }
        self.say(text);
        Ok(())
    }

    /// Picks up `name.ytd` and a `font_lib*.gfx` lying in the same folder.
    fn load_neighbours(&mut self, path: &Path) {
        let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        let mine = stem(&path.to_string_lossy());
        for entry in entries.flatten() {
            let other = entry.path();
            let name = stem(&other.to_string_lossy());
            if extension(&other) == "ytd" && name == mine && !self.ytds.iter().any(|(p, _)| *p == other) {
                // A damaged neighbour is simply not used.
                let _ = self.load_ytd(&other);
            } else if extension(&other) == "gfx" && name.starts_with("font_lib") && name != mine && self.library.is_none() {
                self.library = std::fs::read(&other).ok().and_then(|d| Movie::open(&d).ok()).map(|m| (other, m));
            }
        }
    }

    fn load_ytd(&mut self, path: &Path) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let ytd = Ytd::open(&data)?;
        let count = ytd.textures.len();
        self.ytds.retain(|(p, _)| p != path);
        self.ytds.push((path.to_path_buf(), ytd));
        self.link();
        self.say(format!("Loaded {count} textures from {}", path.file_name().unwrap_or_default().to_string_lossy()));
        Ok(())
    }

    fn load_picture(&mut self, path: &Path) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let image = if extension(path) == "png" {
            texture::read_png(&data)?
        } else {
            let d = texture::read_dds(&data)?;
            d.kind.decode(&d.data, d.width, d.height)
        };
        let png = texture::write_png(&image)?;
        let name = stem(&path.to_string_lossy());
        self.loose.insert(name.clone(), (image.width, image.height, Arc::new(png)));
        self.link();
        let used = self.docs.iter().map(|d| d.textures.values().filter(|t| t.from == name).count()).sum::<usize>();
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if used > 0 {
            self.say(format!("Loaded {file} - used by {used} external image{}", if used == 1 { "" } else { "s" }));
        } else if self.docs.is_empty() {
            self.say(format!("Loaded {file} - it will show once a movie that uses \"{name}\" is open"));
        } else {
            self.say(format!("Loaded {file} - no external image in the open files is named \"{name}\""));
        }
        Ok(())
    }

    /// Gives every external image the picture its file name points to.
    pub(crate) fn link(&mut self) {
        for doc in &mut self.docs {
            doc.textures.clear();
            for tag in doc.movie.tags.iter().filter(|t| t.code == 1009) {
                let (Some(id), Some(w), Some(h)) = (character_id(tag), u16_at(&tag.body, 6), u16_at(&tag.body, 8)) else { continue };
                let (export, file) = crate::doc::image_names(tag);
                let wanted: Vec<String> = [file, export].into_iter().flatten().map(|n| stem(&n)).collect();
                let from_loose = wanted.iter().find_map(|n| self.loose.get(n).map(|x| (x.2.clone(), n.clone())));
                let found = from_loose.or_else(|| {
                    self.ytds.iter().rev().find_map(|(path, ytd)| {
                        let i = wanted.iter().find_map(|n| ytd.textures.iter().position(|t| t.name.to_lowercase() == *n))?;
                        let from = path.file_name()?.to_string_lossy().into_owned();
                        Some((Arc::new(ytd.png(i).ok()?), from))
                    })
                });
                if let Some((png, from)) = found {
                    doc.textures.insert(id, Tex { png, w, h, from });
                }
            }
        }
        self.generation += 1;
    }

    pub(crate) fn current(&self) -> Option<usize> {
        self.selected.map(|s| s.doc)
    }

    fn save(&mut self, i: usize, path: Option<PathBuf>) {
        let path = path.unwrap_or_else(|| self.docs[i].path.clone());
        match self.docs[i].save(path.clone()) {
            Ok(()) => self.say(format!("Saved {}", path.display())),
            Err(e) => self.fail(format!("Not saved: {e}")),
        }
    }

    fn save_as(&mut self, i: usize) {
        let dialog = rfd::FileDialog::new().add_filter("Scaleform GFX", &["gfx", "swf"]).set_file_name(self.docs[i].title());
        if let Some(path) = dialog.save_file() {
            self.save(i, Some(path));
        }
    }

    fn may_discard(&self, i: usize) -> bool {
        !self.docs[i].modified || confirm("Unsaved changes", &format!("{} has changes that are not saved. Discard them?", self.docs[i].title()))
    }

    pub(crate) fn close(&mut self, i: usize) {
        if !self.may_discard(i) {
            return;
        }
        self.docs.remove(i);
        self.scripts = Scripts::default();
        self.view = View::default();
        self.generation += 1;
        self.selected = (!self.docs.is_empty()).then_some(Selection { doc: 0, node: 0 });
    }

    fn reload(&mut self, i: usize) {
        if !self.may_discard(i) {
            return;
        }
        match Doc::open(self.docs[i].path.clone()) {
            Ok(doc) => {
                self.docs[i] = doc;
                self.scripts = Scripts::default();
                self.view = View::default();
                self.selected = Some(Selection { doc: i, node: 0 });
                self.link();
                self.say("Reloaded");
            }
            Err(e) => self.fail(e),
        }
    }

    // ---- editing -----------------------------------------------------------

    pub(crate) fn replace_shape(&mut self, i: usize, id: u16, update_bounds: bool) {
        let dialog = rfd::FileDialog::new().add_filter("SVG drawing", &["svg"]).set_title("Replace shape with");
        let Some(path) = dialog.pick_file() else { return };
        let result = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|svg| self.docs[i].edit_as("Shape replaced", |m| m.replace_shape(id, &svg, update_bounds)));
        match result {
            Ok(()) => {
                let path = self.selected.and_then(|s| self.path_of(s));
                self.after_edit(i, path);
                self.say(format!("Shape {id} replaced. Save to keep it."));
            }
            Err(e) => self.fail(format!("Shape {id} not replaced: {e}")),
        }
    }

    pub(crate) fn change_font(&mut self, i: usize, id: u16, replace: bool, extra: &str) {
        let picked = self.pending_font.take().or_else(|| font_dialog(if replace { "Replace font with" } else { "Take the new characters from" }));
        let Some(file) = picked else { return };
        let path = self.selected.and_then(|s| self.path_of(s));
        let result = std::fs::read(&file)
            .map_err(|e| e.to_string())
            .and_then(|ttf| self.docs[i].edit_as(if replace { "Font replaced" } else { "Font extended" }, |m| m.change_font(id, &ttf, replace, extra)));
        match result {
            Ok(change) => {
                self.after_edit(i, path);
                let missing = match change.missing.len() {
                    0 => String::new(),
                    n => format!(" The file lacks {n}: {}", change.missing.iter().take(20).collect::<String>()),
                };
                self.say(format!("Font {id}: {} characters taken from the file.{missing}", change.taken));
            }
            Err(e) => self.fail(format!("Font {id} not changed: {e}")),
        }
    }

    fn bulk_import(&mut self, i: usize) {
        let dialog = rfd::FileDialog::new().set_title("Folder with SVG files named like shape_12.svg");
        let Some(folder) = dialog.pick_folder() else { return };
        let shapes: Vec<u16> = self.docs[i].movie.tags.iter().filter(|t| SHAPES.contains(&t.code)).filter_map(character_id).collect();
        let (mut done, mut failed) = (0, 0);
        let result = self.docs[i].edit_as("Bulk import", |movie| {
            for id in shapes {
                let file = [format!("shape_{id}.svg"), format!("{id}.svg")].iter().map(|n| folder.join(n)).find(|p| p.exists());
                let Some(file) = file else { continue };
                let result = std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|svg| {
                    // Unchanged exports are left alone, so their original bytes survive.
                    if movie.shape_svg(id).is_ok_and(|old| old == svg) {
                        return Ok(false);
                    }
                    movie.replace_shape(id, &svg, false).map(|()| true)
                });
                match result {
                    Ok(true) => done += 1,
                    Ok(false) => {}
                    Err(_) => failed += 1,
                }
            }
            if done == 0 { Err("nothing to change".to_string()) } else { Ok(()) }
        });
        if result.is_ok() {
            self.after_edit(i, None);
        }
        self.say(format!("Bulk import: {done} shapes replaced, {failed} failed"));
    }

    // ---- export ------------------------------------------------------------

    pub(crate) fn export(&mut self, sel: Selection) {
        let Some(folder) = rfd::FileDialog::new().set_title("Export to folder").pick_folder() else { return };
        self.export_to(sel, &folder);
    }

    fn export_to(&mut self, sel: Selection, folder: &Path) {
        let library = library_for(&self.docs, &self.library, sel.doc);
        let doc = &self.docs[sel.doc];
        let mut tags: BTreeSet<Vec<usize>> = BTreeSet::new();
        let mut stack = vec![sel.node];
        while let Some(n) = stack.pop() {
            let node = &doc.nodes[n];
            match &node.kind {
                // A sprite or script is one item; its children are not exported again.
                Kind::Tag(path) => {
                    tags.insert(path.clone());
                }
                _ => stack.extend(node.kids.iter().copied()),
            }
        }
        let class_names: HashMap<Vec<usize>, String> = doc.nodes.iter().filter(|n| n.icon == "asclass16").filter_map(|n| {
            let Kind::Tag(path) = &n.kind else { return None };
            Some((path.clone(), format!("{}.{}", doc.nodes[n.parent?].label, n.label)))
        }).collect();
        let (mut written, mut skipped, mut failure) = (0, 0, None);
        for path in tags {
            let Some(tag) = doc.tag(&path) else { continue };
            let id = character_id(tag).unwrap_or(0);
            let mut files: Vec<(String, Vec<u8>)> = Vec::new();
            match tag.code {
                c if SHAPES.contains(&c) => {
                    if let Ok(s) = shape::parse(c, &tag.body) {
                        files.push((format!("shape_{id}.svg"), svg::export(&s).into_bytes()));
                    }
                }
                37 => {
                    if let Ok((params, text)) = display::text_params(&tag.body) {
                        let lines: Vec<String> = params.iter().map(|(k, v)| format!("{k} {v}")).collect();
                        files.push((format!("text_{id}.txt"), format!("[\n{}\n]{text}", lines.join("\n")).into_bytes()));
                    }
                }
                1005 => {
                    if let Ok(p) = doc.movie.preview(Some(id), 0, library) {
                        files.push((format!("font_{id}.svg"), p.svg.into_bytes()));
                    }
                }
                39 | 1009 => {
                    let name = if tag.code == 39 { format!("sprite_{id}") } else { safe_name(&stem(&crate::doc::image_names(tag).1.unwrap_or_else(|| format!("image_{id}")))) };
                    if tag.code == 39 || doc.textures.contains_key(&id) {
                        let picture = views::character_svg(doc, Some(id), 0, library).ok()
                            .and_then(|(svg, _)| self.renderer.render(&svg, &doc.textures, 1.0, 4096));
                        if let Some(png) = picture.and_then(|i| png_of(&i)) {
                            files.push((format!("{name}.png"), png));
                        }
                    }
                }
                12 | 59 => {
                    let script = Doc::script_path(&path);
                    let name = class_names.get(&path).map_or_else(|| format!("script_{script}"), |n| safe_name(n));
                    let skip = if tag.code == 59 { 2 } else { 0 };
                    if let Some(code) = tag.body.get(skip..) {
                        if let Ok(source) = gfx_studio::decompile::source(code) {
                            files.push((format!("{name}.as"), source.into_bytes()));
                        }
                        if let Ok(pcode) = gfx_studio::pcode::disassemble(code) {
                            files.push((format!("{name}.pcode"), pcode.into_bytes()));
                        }
                    }
                }
                _ => {}
            }
            if files.is_empty() {
                skipped += 1;
            }
            for (name, data) in files {
                match std::fs::write(folder.join(&name), data) {
                    Ok(()) => written += 1,
                    Err(e) => failure = Some(format!("{name}: {e}")),
                }
            }
        }
        match failure {
            Some(e) => self.fail(format!("Export problem: {e}")),
            None => self.say(format!("Exported {written} files to {} ({skipped} tags had nothing to export)", folder.display())),
        }
    }

    fn snapshot(&mut self, i: usize, id: u16) {
        let dialog = rfd::FileDialog::new().add_filter("PNG picture", &["png"]).set_file_name(format!("{id}.png"));
        let Some(path) = dialog.save_file() else { return };
        let library = library_for(&self.docs, &self.library, i);
        let doc = &self.docs[i];
        let result = views::character_svg(doc, Some(id), self.view.frame, library).and_then(|(svg, _)| {
            let image = self.renderer.render(&svg, &doc.textures, self.view.zoom, 4096).ok_or("nothing to draw")?;
            std::fs::write(&path, png_of(&image).ok_or("could not make a PNG")?).map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => self.say(format!("Saved {}", path.display())),
            Err(e) => self.fail(e),
        }
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        let current = self.current();
        match (action, current) {
            (Action::Open, _) => {
                let dialog = rfd::FileDialog::new()
                    .add_filter("GFX, SWF and textures", &["gfx", "swf", "ytd", "dds", "png"])
                    .add_filter("All files", &["*"]);
                if let Some(files) = dialog.pick_files() {
                    self.open_files(files);
                }
            }
            (Action::LoadTextures, _) => {
                let dialog = rfd::FileDialog::new().add_filter("Textures (.ytd, .dds, .png)", &["ytd", "dds", "png"]).set_title("Load textures: .ytd, .dds or .png");
                if let Some(files) = dialog.pick_files() {
                    self.open_files(files);
                }
            }
            (Action::LoadFonts, _) => {
                let dialog = rfd::FileDialog::new().add_filter("Font library", &["gfx"]).set_title("Load font library");
                if let Some(path) = dialog.pick_file() {
                    match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| Movie::open(&d)) {
                        Ok(m) => {
                            self.say(format!("Fonts loaded from {}", path.display()));
                            self.library = Some((path, m));
                            self.generation += 1;
                        }
                        Err(e) => self.fail(e),
                    }
                }
            }
            (Action::Save, Some(i)) => self.save(i, None),
            (Action::SaveAs, Some(i)) => self.save_as(i),
            (Action::SaveAll, _) => {
                for i in 0..self.docs.len() {
                    if self.docs[i].modified {
                        self.save(i, None);
                    }
                }
            }
            (Action::Reload, Some(i)) => self.reload(i),
            (Action::ReloadAll, _) => {
                for i in 0..self.docs.len() {
                    self.reload(i);
                }
            }
            (Action::Close, Some(i)) => self.close(i),
            (Action::CloseAll, _) => {
                for i in (0..self.docs.len()).rev() {
                    self.close(i);
                }
            }
            (Action::ExportAll, Some(i)) => self.export(Selection { doc: i, node: 0 }),
            (Action::ExportSelection, Some(_)) => {
                if let Some(s) = self.selected {
                    self.export(s);
                }
            }
            (Action::ExportCopy, Some(i)) => {
                let dialog = rfd::FileDialog::new().add_filter("Scaleform GFX", &["gfx", "swf"]).set_file_name(format!("copy_{}", self.docs[i].title()));
                if let Some(path) = dialog.save_file() {
                    match std::fs::write(&path, self.docs[i].movie.save()) {
                        Ok(()) => self.say(format!("Copy written to {}", path.display())),
                        Err(e) => self.fail(e.to_string()),
                    }
                }
            }
            (Action::BulkImport, Some(i)) => self.bulk_import(i),
            (Action::Resources, _) => self.show_tree = !self.show_tree,
            (Action::Hex, _) => self.hex = !self.hex,
            (Action::TagList, _) => self.set_tag_list(!self.tag_list),
            (Action::Search, _) => self.search = Some(finder::Search::default()),
            (Action::Compare, _) => self.start_compare(None),
            (Action::History, _) => self.history_open = !self.history_open,
            (Action::Undo, Some(i)) => self.undo(i, false),
            (Action::Redo, Some(i)) => self.undo(i, true),
            (Action::OpenFolder, _) => {
                if let Some(p) = rfd::FileDialog::new().set_title("Open a folder of .gfx files").pick_folder() {
                    self.open_folder(p);
                }
            }
            (Action::FolderPanel, _) => {
                if self.folder.is_some() {
                    self.show_folder = !self.show_folder;
                } else {
                    action_open_folder(self);
                }
            }
            (Action::Usages, _) => self.start_usages(),
            (Action::Rename, _) => self.start_rename(),
            (Action::Animation, _) => self.start_animation(),
            (Action::AllShapes, _) => self.export_all_shapes(),
            (Action::Texts, _) => self.texts = Some(texts::TextEditor::default()),
            (Action::FontTools, _) => self.fonts_open = Some(fonts::FontTools::default()),
            (Action::Textures, _) => self.tex_editor = Some(textures::TexEditor::new()),
            (Action::Exit, _) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
    }

    /// Moves the selection, asking first if a script edit would be lost.
    pub(crate) fn select(&mut self, sel: Selection) {
        if self.selected == Some(sel) {
            return;
        }
        let unsaved = self.scripts.editing.as_ref().is_some_and(|t| *t != self.scripts.pcode)
            || self.scripts.editing_as.as_ref().is_some_and(|t| *t != self.scripts.source);
        if unsaved && !confirm("Script not saved", "Leave this script and lose your changes?") {
            return;
        }
        self.scripts = Scripts::default();
        self.selected = Some(sel);
    }

    pub(crate) fn jump(&mut self, id: u16) {
        let Some(doc) = self.current() else { return };
        match self.docs[doc].reveal(id) {
            Some(node) => {
                self.select(Selection { doc, node });
                self.scroll_tree = true;
            }
            None => self.say(format!("Character {id} is not in this file (it may be imported)")),
        }
    }

    // ---- chrome ------------------------------------------------------------

    fn ribbon(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        let full = ui.max_rect();
        let modern = theme::modern();
        let top = if modern { 36.0 } else { 24.0 };
        let side = if modern { 10.0 } else { 4.0 };
        let body = Rect::from_min_max(pos2(full.left() + side, full.top() + top), pos2(full.right() - side, full.bottom() - if modern { 6.0 } else { 2.0 }));
        if modern {
            ui.painter().rect_filled(full, 0.0, theme::bg());
            ui.painter().rect(body, 16.0, theme::ribbon_top(), Stroke::new(1.0, theme::edge()));
        } else {
            theme::gradient(ui, Rect::from_min_size(full.min, vec2(full.width(), 24.0)), &[(0.0, theme::title_top()), (1.0, theme::tab_row())]);
            theme::gradient(ui, body, &[(0.0, theme::ribbon_top()), (0.55, theme::ribbon_mid()), (1.0, theme::ribbon_low())]);
            ui.painter().rect_stroke(body, 3.0, Stroke::new(1.0, theme::edge()));
        }

        // Round button and tabs.
        let orb = if modern { Rect::from_min_size(full.min + vec2(10.0, 5.0), vec2(40.0, 26.0)) } else { Rect::from_min_size(full.min + vec2(5.0, 1.0), vec2(34.0, 22.0)) };
        let r = ui.interact(orb, ui.id().with("orb"), Sense::click());
        if modern {
            let h = theme::anim(ui, r.id.with("h"), r.hovered());
            let fill = theme::alpha(theme::accent(), 0.88 + 0.12 * h);
            ui.painter().rect_filled(orb.expand(h), 13.0, fill);
            theme::label(ui, orb.center(), Align2::CENTER_CENTER, "GFX", 11.0, theme::on_accent());
        } else {
            ui.painter().rect(orb, 11.0, if r.hovered() { theme::orange() } else { theme::rgb(0xe8f4ff) }, Stroke::new(1.0, theme::edge()));
            theme::label(ui, orb.center(), Align2::CENTER_CENTER, "GFX", 11.0, theme::rgb(0x0b5aa0));
        }
        let popup = ui.id().with("orbmenu");
        if r.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        egui::popup_below_widget(ui, popup, &r, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(180.0);
            for (icon, text, a) in [("open16", "Open...   Ctrl+O", Action::Open), ("save16", "Save   Ctrl+S", Action::Save), ("saveas16", "Save as...", Action::SaveAs), ("close16", "Close", Action::Close), ("closeall16", "Exit", Action::Exit)] {
                if theme::small_button(ui, &self.icons, icon, text, 180.0, true, false).clicked() {
                    action = Some(a);
                }
            }
            ui.separator();
            ui.weak("Recent files");
            let recent = crate::safety::recent();
            if recent.is_empty() {
                ui.weak("  none yet");
            }
            for p in recent.iter().take(8) {
                let name = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                if ui.button(name).on_hover_text(p.display().to_string()).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("open_recent"), p.clone()));
                }
            }
            ui.separator();
            if ui.button("Open folder...").clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("orb_folder"), true));
            }
            if ui.button("Open backups folder").clicked() {
                crate::safety::open_folder(&crate::safety::backups_dir());
            }
        });
        let mut x = full.left() + if modern { 62.0 } else { 56.0 };
        let tab_w = if modern { 84.0 } else { 72.0 };
        let tab_gap = if modern { 0.0 } else { 6.0 };
        if modern {
            // The track and the pill that slides to the selected tab.
            let track = Rect::from_min_size(pos2(x - 3.0, full.top() + 5.0), vec2(tab_w * 4.0 + 6.0, 26.0));
            ui.painter().rect_filled(track, 13.0, theme::chip());
            let target = x + tab_w * self.tab as f32;
            let at = if theme::settings().animations { ui.ctx().animate_value_with_time(ui.id().with("pill"), target, 0.22) } else { target };
            if (at - target).abs() > 0.5 {
                ui.ctx().request_repaint();
            }
            ui.painter().rect_filled(Rect::from_min_size(pos2(at, full.top() + 7.0), vec2(tab_w, 22.0)), 11.0, theme::pill());
        }
        for (i, name) in ["File", "Tools", "Settings", "Help"].iter().enumerate() {
            let tab = Rect::from_min_size(pos2(x, full.top() + if modern { 7.0 } else { 3.0 }), vec2(tab_w, 22.0));
            let r = ui.interact(tab, ui.id().with(("tab", i)), Sense::click());
            if modern {
                let col = if self.tab == i { theme::text() } else { theme::blue_text() };
                theme::label(ui, tab.center(), Align2::CENTER_CENTER, name, 12.0, col);
            } else {
                if self.tab == i {
                    ui.painter().rect_filled(tab, egui::Rounding { nw: 4.0, ne: 4.0, sw: 0.0, se: 0.0 }, theme::ribbon_top());
                } else if r.hovered() {
                    ui.painter().rect_filled(tab, 4.0, Color32::from_white_alpha(70));
                }
                theme::label(ui, tab.center(), Align2::CENTER_CENTER, name, 13.0, theme::blue_text());
            }
            if r.clicked() {
                self.tab = i;
            }
            x += tab_w + tab_gap;
        }

        {
            // One "Appearance" button opens the window with look, Dark/Light and accent.
            let w = 92.0;
            let pill = Rect::from_min_size(pos2(full.right() - w - 10.0, full.top() + if modern { 7.0 } else { 3.0 }), vec2(w, 22.0));
            let r = ui.interact(pill, ui.id().with("appearance"), Sense::click()).on_hover_text("Appearance: interface, Dark / Light, accent colour");
            if modern {
                let h = theme::anim(ui, r.id.with("h"), r.hovered());
                ui.painter().rect_filled(pill, 11.0, theme::alpha(theme::text(), 0.06 + 0.08 * h));
            } else {
                ui.painter().rect(pill, 9.0, theme::rgb(0xe8f4ff), Stroke::new(1.0, theme::edge()));
            }
            theme::label(ui, pill.center(), Align2::CENTER_CENTER, "Appearance", 11.0, theme::text());
            if r.clicked() {
                self.settings_open = true;
            }
        }
        let area = Rect::from_min_max(body.min + vec2(3.0, 2.0), body.max - vec2(3.0, 1.0));
        let mut ribbon = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Min)));
        egui::ScrollArea::horizontal().id_salt("ribbon").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut ribbon, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 1.0);
                let any = !self.docs.is_empty();
                let icons = &self.icons;
                let modified = self.current().is_some_and(|i| self.docs[i].modified);
                let big = |ui: &mut Ui, icon: &str, lines: &[&str], on: bool, a: Option<Action>, out: &mut Option<Action>| {
                    if theme::big_button(ui, icons, icon, lines, on).clicked() {
                        *out = a;
                    }
                };
                let column = |ui: &mut Ui, list: &[(&str, &str, bool, bool, Option<Action>)], out: &mut Option<Action>| {
                    let width = list.iter().map(|x| theme::small_width(ui, x.1)).fold(0.0, f32::max);
                    ui.vertical(|ui| {
                        for &(icon, text, on, lit, a) in list {
                            if theme::small_button(ui, icons, icon, text, width, on, lit).clicked() {
                                *out = a;
                            }
                        }
                    });
                };
                match self.tab {
                    0 => {
                        group(ui, "File", |ui| {
                            big(ui, "open32", &["Open..."], true, Some(Action::Open), &mut action);
                            big(ui, "new32", &["New", "empty"], false, None, &mut action);
                            big(ui, "save32", &["Save"], modified, Some(Action::Save), &mut action);
                            column(ui, &[("saveall16", "Save all", any, false, Some(Action::SaveAll)), ("saveas16", "Save as...", any, false, Some(Action::SaveAs)), ("reload16", "Reload", any, false, Some(Action::Reload))], &mut action);
                            column(ui, &[("reload16", "Reload all", any, false, Some(Action::ReloadAll)), ("close16", "Close", any, false, Some(Action::Close)), ("closeall16", "Close all", any, false, Some(Action::CloseAll))], &mut action);
                        });
                        group(ui, "Export", |ui| {
                            column(ui, &[("exportall16", "Export all parts", any, false, Some(Action::ExportAll)), ("exportsel16", "Export selection", any, false, Some(Action::ExportSelection)), ("export16", "Export file to...", any, false, Some(Action::ExportCopy))], &mut action);
                        });
                        group(ui, "Import", |ui| {
                            column(ui, &[("bulkimport16", "Bulk import...", any, false, Some(Action::BulkImport))], &mut action);
                        });
                        group(ui, "View", |ui| {
                            column(ui, &[("viewresources16", "Resources", true, self.show_tree, Some(Action::Resources)), ("taglist16", "Tag list", any, self.tag_list, Some(Action::TagList)), ("viewhex16", "Hex dump", true, self.hex, Some(Action::Hex))], &mut action);
                        });
                        group(ui, "Folder", |ui| {
                            big(ui, "open32", &["Open", "folder..."], true, Some(Action::OpenFolder), &mut action);
                            column(ui, &[("viewresources16", "Folder panel", true, self.show_folder, Some(Action::FolderPanel))], &mut action);
                        });
                        group(ui, "GTA V", |ui| {
                            column(ui, &[("image16", "Load textures...", true, !self.ytds.is_empty(), Some(Action::LoadTextures)), ("font16", "Load font library...", true, self.library.is_some(), Some(Action::LoadFonts))], &mut action);
                        });
                    }
                    1 => {
                        group(ui, "Find", |ui| {
                            big(ui, "search32", &["Search", "everywhere"], any, Some(Action::Search), &mut action);
                            big(ui, "replace32", &["Find", "usages"], any, Some(Action::Usages), &mut action);
                        });
                        group(ui, "Edit", |ui| {
                            big(ui, "abcexplorer32", &["Edit", "texts"], any, Some(Action::Texts), &mut action);
                            big(ui, "gotomainclass32", &["Font", "tools"], any, Some(Action::FontTools), &mut action);
                            big(ui, "replace32", &["Rename in", "scripts"], any, Some(Action::Rename), &mut action);
                        });
                        group(ui, "Export", |ui| {
                            big(ui, "play32", &["Animation", "GIF / PNG"], any, Some(Action::Animation), &mut action);
                            big(ui, "exportfla32", &["All shapes", "to SVG"], any, Some(Action::AllShapes), &mut action);
                        });
                        group(ui, "Textures", |ui| {
                            big(ui, "textures32", &["Texture", "editor"], true, Some(Action::Textures), &mut action);
                        });
                        group(ui, "Compare", |ui| {
                            big(ui, "replace32", &["Compare", "two files"], true, Some(Action::Compare), &mut action);
                        });
                        group(ui, "History", |ui| {
                            let (can_undo, can_redo) = self.current().map_or((false, false), |i| (self.docs[i].can_undo(), self.docs[i].can_redo()));
                            column(ui, &[("undo16", "Undo   Ctrl+Z", can_undo, false, Some(Action::Undo)), ("undo16", "Redo   Ctrl+Y", can_redo, false, Some(Action::Redo)), ("rawedit16", "Edit list...   Ctrl+H", any, self.history_open, Some(Action::History))], &mut action);
                        });
                    }
                    2 => group(ui, "Settings", |ui| {
                        if theme::big_button(ui, icons, "settings32", &["Appearance"], true).clicked() {
                            self.settings_open = true;
                        }
                    }),
                    _ => group(ui, "Help", |ui| {
                        if theme::big_button(ui, icons, "about32", &["About..."], true).clicked() {
                            self.about = true;
                        }
                    }),
                }
            });
        });
        action
    }

    fn info_rows(&self, sel: Selection) -> Vec<(String, Value)> {
        let doc = &self.docs[sel.doc];
        let Kind::Tag(path) = &doc.nodes[sel.node].kind else { return Vec::new() };
        let Some(tag) = doc.tag(path) else { return Vec::new() };
        let mut bytes = Vec::new();
        tag.write(&mut bytes);
        // FFDec counts the tag header in the length.
        let (offset, length) = (offset_of(&doc.movie, path), bytes.len());
        let mut rows = vec![("Tag Type".to_string(), Value::Text(format!("{} ({})", tag_name(tag.code), tag.code)))];
        let mut add = |k: &str, v: Value| rows.push((k.to_string(), v));
        if tag.code == 59 {
            add("Character Id", Value::Text(u16_at(&tag.body, 0).unwrap_or(0).to_string()));
        }
        let id = character_id(tag).filter(|_| tag.code != 59);
        if let Some(id) = id {
            add("Character Id", Value::Text(id.to_string()));
        }
        add("Offset", Value::Text(format!("{offset} (0x{offset:x})")));
        add("Length", Value::Text(format!("{length} (0x{length:x})")));
        let bounds = |x: f64, y: f64, w: f64, h: f64| Value::Text(format!("({x:.2}, {y:.2})[{w:.2} x {h:.2}]"));
        if SHAPES.contains(&tag.code) || tag.code == 37 {
            let b = if tag.code == 37 {
                display::parse_text(&tag.body).ok().map(|t| t.bounds)
            } else {
                shape::parse(tag.code, &tag.body).ok().map(|s| s.bounds)
            };
            if let Some(b) = b {
                add("Bounds", bounds(f64::from(b.x0) / 20.0, f64::from(b.y0) / 20.0, f64::from(b.x1 - b.x0) / 20.0, f64::from(b.y1 - b.y0) / 20.0));
            }
        }
        if let Some(id) = id {
            if tag.code == 39 {
                if let Ok(p) = doc.movie.preview(Some(id), 0, None) {
                    add("Bounds", bounds(p.view[0], p.view[1], p.view[2], p.view[3]));
                }
            }
            if tag.code == 1009 {
                let (export, file) = crate::doc::image_names(tag);
                let (w, h) = (u16_at(&tag.body, 6).unwrap_or(0), u16_at(&tag.body, 8).unwrap_or(0));
                add("Bounds", bounds(0.0, 0.0, f64::from(w), f64::from(h)));
                add("Width", Value::Text(format!("{:.1}", f64::from(w))));
                add("Height", Value::Text(format!("{:.1}", f64::from(h))));
                add("Export name", Value::Text(export.unwrap_or_default()));
                add("File name", Value::Text(file.unwrap_or_default()));
                let format = u16_at(&tag.body, 4).unwrap_or(0);
                let known = [(0, "DEFAULT"), (10, "JPEG"), (11, "PNG"), (12, "GIF"), (13, "TGA"), (14, "DDS"), (15, "HDR"), (16, "BMP"), (17, "DIB"), (18, "PFM"), (19, "TIFF"), (20, "WAVE"), (21, "PVR"), (22, "ETC"), (23, "SIF"), (24, "GXT"), (25, "GTX")];
                let format_name = known.iter().find(|k| k.0 == format).map_or_else(|| format!("0x{format:x}"), |k| format!("{} ({format})", k.1));
                add("Bitmap format", Value::Text(format_name));
                let kind = u16_at(&tag.body, 2).unwrap_or(0);
                let kind_name = match kind { 0 => "NONE", 1 => "INTERNALCONSTANT", 5 => "GRADIENTIMAGE", 9 => "DYNFONTIMAGE", 6 => "FONTIMAGE", _ => "UNKNOWN" };
                add("Type of the id", Value::Text(format!("{kind_name} ({kind})")));
                let from = doc.textures.get(&id).map_or_else(|| "not loaded".to_string(), |t| t.from.clone());
                add("Texture from", Value::Text(from));
            }
            // What this character draws with, including what those draw with.
            let mut needed = std::collections::BTreeSet::new();
            let mut todo = vec![id];
            while let Some(next) = todo.pop() {
                for &n in doc.needed.get(&next).into_iter().flatten() {
                    if needed.insert(n) {
                        todo.push(n);
                    }
                }
            }
            if !needed.is_empty() {
                add("Needed Characters", Value::Links(needed.into_iter().collect()));
            }
            // Everything that ends up using this character, through sprites and all.
            let mut all = std::collections::BTreeSet::new();
            let mut todo = vec![id];
            while let Some(next) = todo.pop() {
                for &d in doc.dependents.get(&next).into_iter().flatten() {
                    if all.insert(d) {
                        todo.push(d);
                    }
                }
            }
            if !all.is_empty() {
                add("Dependent Characters", Value::Links(all.into_iter().collect()));
            }
        }
        rows
    }

    fn tag_info(&mut self, ui: &mut Ui) {
        let Some(sel) = self.selected else { return };
        let key = (sel.doc, sel.node, self.generation);
        if self.info.as_ref().map(|i| i.0) != Some(key) {
            self.info = Some((key, self.info_rows(sel)));
        }
        let Some((_, rows)) = &self.info else { return };
        if rows.is_empty() {
            return;
        }
        let (tab, _) = ui.allocate_exact_size(vec2(96.0, 19.0), Sense::hover());
        ui.painter().rect(tab, egui::Rounding { nw: 4.0, ne: 4.0, sw: 0.0, se: 0.0 }, theme::tab_fill(), Stroke::new(1.0, theme::edge()));
        theme::label(ui, tab.center(), Align2::CENTER_CENTER, "Basic tag info", 12.0, theme::blue_text());
        let mut jump = None;
        egui::Frame::none().fill(theme::surface()).stroke(Stroke::new(1.0, theme::edge())).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("info").show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let half = (ui.available_width() / 2.0).floor();
                let line = Stroke::new(1.0, theme::line());
                let head = [("Name".to_string(), "Value".to_string())];
                for (name, value) in &head {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
                    theme::label(ui, pos2(rect.left() + half / 2.0, rect.center().y), Align2::CENTER_CENTER, name, 12.0, theme::text());
                    theme::label(ui, pos2(rect.left() + half * 1.5, rect.center().y), Align2::CENTER_CENTER, value, 12.0, theme::text());
                    ui.painter().hline(rect.x_range(), rect.bottom(), line);
                }
                for (name, value) in rows {
                    let row = ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (cell, _) = ui.allocate_exact_size(vec2(half + 4.0, 17.0), Sense::hover());
                        theme::label(ui, pos2(cell.left() + 4.0, cell.center().y), Align2::LEFT_CENTER, name, 12.0, theme::text());
                        ui.vertical(|ui| {
                            ui.set_width(half - 8.0);
                            match value {
                                Value::Text(t) => {
                                    ui.add(egui::Label::new(t).wrap().selectable(true));
                                }
                                Value::Links(ids) => {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        for (n, &id) in ids.iter().enumerate().take(300) {
                                            let comma = if n + 1 < ids.len() { "," } else { "" };
                                            let text = egui::RichText::new(format!("{id}{comma}")).color(theme::link()).underline();
                                            if ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                jump = Some(id);
                                            }
                                        }
                                    });
                                }
                            }
                        });
                    });
                    let r = row.response.rect;
                    ui.painter().hline(ui.max_rect().x_range(), r.bottom(), line);
                    ui.painter().vline(ui.max_rect().left() + half, r.y_range(), line);
                }
            });
        });
        if let Some(id) = jump {
            self.jump(id);
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        let Some(sel) = self.selected.filter(|s| s.doc < self.docs.len()) else {
            let at = ui.max_rect().center();
            theme::label(ui, at, Align2::CENTER_CENTER, "Open a .gfx file (Ctrl+O) or drop it here", 16.0, theme::blue_text());
            return;
        };
        // The tab naming what is shown.
        let doc = &self.docs[sel.doc];
        let node = &doc.nodes[sel.node];
        let name = node.label.clone();
        let icon = node.icon;
        let galley = ui.fonts(|f| f.layout_no_wrap(name, theme::font(12.0), theme::text()));
        let (tab, _) = ui.allocate_exact_size(vec2((galley.size().x + 60.0).max(160.0), 20.0), Sense::hover());
        ui.painter().rect(tab, egui::Rounding { nw: 4.0, ne: 4.0, sw: 0.0, se: 0.0 }, theme::tab_fill(), Stroke::new(1.0, theme::edge()));
        ui.painter().hline(tab.x_range(), tab.top() + 1.0, Stroke::new(2.0, theme::accent()));
        self.icons.paint(ui, icon, pos2(tab.left() + 16.0, tab.center().y), 16.0, true);
        ui.painter().galley(pos2(tab.left() + 30.0, tab.center().y - galley.size().y / 2.0), galley, theme::text());

        let kind = node.kind.clone();
        let script = match &kind {
            Kind::Tag(path) => doc.tag(path).filter(|t| matches!(t.code, 12 | 59)).map(|_| path.clone()),
            _ => None,
        };
        if let (Some(path), false) = (&script, self.hex) {
            self.script_view(ui, sel, path);
            return;
        }
        let library = library_for(&self.docs, &self.library, sel.doc);
        let doc = &self.docs[sel.doc];
        let c = Context { icons: &self.icons, renderer: &self.renderer, library, doc, doc_index: sel.doc, node: sel.node, generation: self.generation };
        let path = match &kind {
            Kind::Tag(path) => Some(path.as_slice()),
            _ => None,
        };
        if self.hex {
            views::hex(ui, &c, path);
            return;
        }
        let request = match &kind {
            Kind::Root => self.view.preview(ui, &c, None, 0),
            Kind::Header => {
                views::header(ui, &c);
                Request::None
            }
            Kind::Folder(Folder::Scripts) | Kind::Group => self.view.folder(ui, &c, Folder::Scripts),
            Kind::Folder(folder) => self.view.folder(ui, &c, *folder),
            Kind::Frame(id, frame) => self.view.preview(ui, &c, *id, *frame),
            Kind::Tag(path) => {
                let tag = doc.tag(path);
                let shown = tag.filter(|t| path.len() == 1 && (SHAPES.contains(&t.code) || matches!(t.code, 11 | 33 | 37 | 39 | 1005 | 1009)));
                match shown.and_then(character_id) {
                    Some(id) => self.view.preview(ui, &c, Some(id), 0),
                    None => {
                        let fields = tag.map(gfx_studio::info::details).unwrap_or_default();
                        if fields.is_empty() {
                            views::hex(ui, &c, Some(path));
                            Request::None
                        } else {
                            views::details(ui, &c, &fields)
                        }
                    }
                }
            }
        };
        match request {
            Request::None => {}
            Request::Select(node) => {
                self.select(Selection { doc: sel.doc, node });
                self.docs[sel.doc].open_parents(node);
                self.scroll_tree = true;
            }
            Request::Replace(id, bounds) => self.replace_shape(sel.doc, id, bounds),
            Request::Snapshot(id) => self.snapshot(sel.doc, id),
            Request::Font(id, replace, extra) => self.change_font(sel.doc, id, replace, &extra),
            Request::Jump(id) => self.jump(id),
            Request::Error(e) => self.fail(e),
            Request::MovePoints(id, moves) => {
                let path = self.path_of(sel);
                match self.docs[sel.doc].edit_as("Shape points moved", |m| m.move_shape_points(id, &moves)) {
                    Ok(()) => {
                        self.after_edit(sel.doc, path);
                        self.say(format!("Moved {} point{} of shape {id}. Ctrl+Z undoes it; Save keeps it.", moves.len(), if moves.len() == 1 { "" } else { "s" }));
                    }
                    Err(e) => self.fail(format!("Shape {id} not changed: {e}")),
                }
            }
            Request::Transform(id, matrix) => {
                let path = self.path_of(sel);
                let sprite = self.docs[sel.doc].movie.tags.iter().any(|t| t.code == 39 && t.body.starts_with(&id.to_le_bytes()));
                let (what, done) = if sprite {
                    ("Sprite", self.docs[sel.doc].edit_as("Sprite transformed", |m| m.transform_sprite(id, matrix)))
                } else {
                    ("Shape", self.docs[sel.doc].edit_as("Shape transformed", |m| m.transform_shape(id, matrix)))
                };
                match done {
                    Ok(()) => {
                        self.after_edit(sel.doc, path);
                        self.say(format!("{what} {id} transformed. Ctrl+Z undoes it; Save keeps it."));
                    }
                    Err(e) => self.fail(format!("{what} {id} not transformed: {e}")),
                }
            }
        }
    }

    fn script_view(&mut self, ui: &mut Ui, sel: Selection, path: &[usize]) {
        let key = (sel.doc, path.to_vec(), self.generation);
        if self.scripts.key.as_ref() != Some(&key) {
            let movie = &mut self.docs[sel.doc].movie;
            let at = Doc::script_path(path);
            let editing = self.scripts.editing.take();
            let editing_as = self.scripts.editing_as.take();
            self.scripts = Scripts {
                editing_as,
                as_error: None,
                source: movie.script_source(&at).unwrap_or_else(|e| format!("// This script cannot be shown as source: {e}")),
                pcode: movie.script_text(&at).unwrap_or_else(|e| format!("; {e}")),
                editing,
                error: None,
                key: Some(key),
                ..Scripts::default()
            };
        }
        let request = script::panels(ui, &self.icons, &mut self.scripts);
        if let script::Request::SaveSource(text) = &request {
            let at = Doc::script_path(path);
            match self.docs[sel.doc].edit_as("Script compiled from ActionScript", |m| m.set_script_source(&at, text)) {
                Ok(()) => {
                    self.scripts.editing_as = None;
                    self.scripts.editing = None;
                    self.after_edit(sel.doc, Some(path.to_vec()));
                    self.say("Script compiled. Save the file to keep it.");
                }
                Err(e) => self.scripts.as_error = Some(e),
            }
        }
        if let script::Request::Save(text) = request {
            let at = Doc::script_path(path);
            match self.docs[sel.doc].edit_as("Script saved (P-code)", |m| m.set_script(&at, &text)) {
                Ok(()) => {
                    let path = path.to_vec();
                    self.after_edit(sel.doc, Some(path));
                    self.say("Script assembled. Save the file to keep it.");
                }
                Err(e) => self.scripts.error = Some(e),
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Action> {
        use egui::{Key, Modifiers};
        ctx.input_mut(|i| {
            let ctrl = Modifiers::COMMAND;
            if i.consume_key(ctrl, Key::O) {
                Some(Action::Open)
            } else if i.consume_key(ctrl | Modifiers::SHIFT, Key::S) {
                Some(Action::SaveAs)
            } else if i.consume_key(ctrl, Key::S) {
                Some(Action::Save)
            } else if i.consume_key(ctrl, Key::F) {
                Some(Action::Search)
            } else if i.consume_key(ctrl, Key::H) {
                Some(Action::History)
            } else {
                None
            }
        })
    }
}

/// Fonts come from another open movie, else from the library found on disk.
fn library_for<'a>(docs: &'a [Doc], library: &'a Option<(PathBuf, Movie)>, doc: usize) -> Option<&'a Movie> {
    let other = docs.iter().enumerate().find(|(i, d)| *i != doc && views::has_font(d)).map(|(_, d)| &d.movie);
    other.or_else(|| library.as_ref().map(|l| &l.1))
}

fn png_of(image: &egui::ColorImage) -> Option<Vec<u8>> {
    let pixels = image.pixels.iter().map(|p| p.to_srgba_unmultiplied()).collect();
    texture::write_png(&texture::Image { width: image.size[0], height: image.size[1], pixels }).ok()
}

/// A ribbon group: its buttons, a title underneath and a divider on the right.
fn group(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    let top = ui.cursor().top();
    let inner = ui.vertical(|ui| {
        ui.set_height(76.0);
        ui.horizontal_top(content);
    });
    let width = inner.response.rect.width().max(56.0);
    let left = inner.response.rect.left();
    let bar = Rect::from_min_max(pos2(left - 1.0, top + 78.0), pos2(left + width + 1.0, top + 96.0));
    if theme::modern() {
        theme::label(ui, bar.center(), Align2::CENTER_CENTER, title, 10.0, theme::blue_text());
        ui.painter().vline(left + width + 2.0, top + 6.0..=top + 90.0, Stroke::new(1.0, theme::edge()));
    } else {
        ui.painter().rect_filled(bar, 0.0, theme::group_bar());
        theme::label(ui, bar.center(), Align2::CENTER_CENTER, title, 12.0, theme::blue_text());
        ui.painter().vline(left + width + 2.0, top..=top + 96.0, Stroke::new(1.0, theme::edge()));
    }
    ui.add_space(3.0);
}

impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        crate::safety::clear_all_recovery();
        crate::safety::write_session(&[]);
        self.run.finish();
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        theme::set_ppp(ctx);
        self.autosave(ctx);
        if let Some(p) = ctx.data_mut(|d| d.remove_temp::<PathBuf>(egui::Id::new("open_recent"))) {
            self.open_files(vec![p]);
        }
        self.restore_window(ctx);
        if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("orb_folder"))).unwrap_or(false) {
            action_open_folder(self);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() && self.compare.is_none() {
            self.handle_drop(dropped);
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop_overlay")));
            painter.rect_filled(screen, 0.0, theme::alpha(theme::bg(), 0.82));
            painter.rect_stroke(screen.shrink(14.0), 18.0, Stroke::new(2.5, theme::accent()));
            let lines = if self.compare.is_some() { "Drop to fill the Compare slots" } else { "Drop to open  -  .gfx  .ytd  .dds  .png  .ttf  .otf  or a folder" };
            painter.text(screen.center(), Align2::CENTER_CENTER, lines, egui::FontId::proportional(22.0), theme::text());
            ctx.request_repaint();
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.docs.iter().any(|d| d.modified) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if confirm("Unsaved changes", "Quit without saving your changes?") {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        let title = match self.current().and_then(|i| self.docs.get(i)) {
            Some(d) => format!("GFX Studio - {}{}", d.title(), if d.modified { " *" } else { "" }),
            None => "GFX Studio".into(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        let mut action = self.shortcuts(ctx);

        egui::TopBottomPanel::top("ribbon").exact_height(if theme::modern() { 142.0 } else { 126.0 }).frame(egui::Frame::none().fill(theme::bg())).show_separator_line(false).show(ctx, |ui| {
            if let Some(a) = self.ribbon(ui) {
                action = Some(a);
            }
        });
        let modern = theme::modern();
        let panel_gap = if modern { 10.0 } else { 0.0 };
        egui::TopBottomPanel::bottom("status").exact_height(28.0).frame(if modern { egui::Frame::none().fill(theme::bg()) } else { egui::Frame::side_top_panel(&ctx.style()) }).show(ctx, |ui| {
            let rect = ui.max_rect();
            theme::label(ui, pos2(rect.left() + if modern { 16.0 } else { 4.0 }, rect.center().y), Align2::LEFT_CENTER, &self.status, 12.0, if self.failed { theme::danger() } else { theme::text() });
            let dot = pos2(rect.right() - 12.0, rect.center().y);
            ui.painter().circle_filled(dot, 7.0, if self.failed { theme::rgb(0xd03030) } else { theme::ok() });
            theme::label(ui, dot, Align2::CENTER_CENTER, if self.failed { "!" } else { "✔" }, 10.0, Color32::WHITE);
        });
        self.folder_panel(ctx);
        if self.show_tree {
            let frame = if modern { egui::Frame::none().fill(theme::bg()).inner_margin(egui::Margin { left: panel_gap, right: 5.0, top: 0.0, bottom: 4.0 }) } else { egui::Frame::side_top_panel(&ctx.style()) };
            egui::SidePanel::left("tree").default_width(422.0).width_range(220.0..=700.0).resizable(true).frame(frame).show(ctx, |ui| {
                let info = self.selected.is_some_and(|s| matches!(self.docs.get(s.doc).map(|d| &d.nodes[s.node].kind), Some(Kind::Tag(_))));
                if info {
                    egui::TopBottomPanel::bottom("taginfo").resizable(true).default_height(236.0).height_range(80.0..=500.0).show_inside(ui, |ui| self.tag_info(ui));
                }
                let mut menu = None;
                let clipboard = !self.clipboard.is_empty();
                egui::Frame::none().fill(theme::surface()).stroke(Stroke::new(1.0, theme::edge())).rounding(if modern { 14.0 } else { 0.0 }).inner_margin(if modern { 6.0 } else { 0.0 }).show(ui, |ui| {
                    let (clicked, chosen) = tree::show(ui, &self.icons, &mut self.docs, self.selected, clipboard, &mut self.scroll_tree);
                    menu = chosen;
                    if let Some(s) = clicked {
                        self.select(s);
                    }
                });
                if let Some((s, command)) = menu {
                    self.run(ctx, s, command);
                }
            });
        }
        let frame = if modern { egui::Frame::none().fill(theme::bg()).inner_margin(egui::Margin { left: 5.0, right: panel_gap, top: 0.0, bottom: 4.0 }) } else { egui::Frame::central_panel(&ctx.style()) };
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if modern {
                egui::Frame::none().fill(theme::surface()).stroke(Stroke::new(1.0, theme::edge())).rounding(14.0).inner_margin(10.0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.content(ui);
                });
            } else {
                self.content(ui);
            }
        });
        self.editing_keys(ctx);
        self.search_window(ctx);
        self.prompt_window(ctx);
        if self.about {
            egui::Window::new("About GFX Studio").open(&mut self.about).resizable(false).show(ctx, |ui| {
                ui.label("GFX Studio 0.3.0 - a Scaleform (ActionScript 2) editor for GTA V.");
                ui.label("Written in Rust. Based on JPEXS Free Flash Decompiler (GPL-3.0).");
                ui.label("Icons from FFDec, including the Silk set by Mark James (CC BY).");
            });
        }
        self.usages_window(ctx);
        self.rename_window(ctx);
        self.animation_window(ctx);
        self.texts_window(ctx);
        self.fonts_window(ctx);
        self.texture_window(ctx);
        self.settings_window(ctx);
        self.history_window(ctx);
        self.compare_window(ctx);
        self.startup_fade(ctx);
        if let Some(a) = action {
            self.act(ctx, a);
        }
    }
}

impl App {
    /// Fades the window in from the background colour when the Modern look is on.
    fn startup_fade(&mut self, ctx: &egui::Context) {
        let t0 = *self.started.get_or_insert_with(std::time::Instant::now);
        let st = theme::settings();
        if !(st.animations && st.look == theme::Look::Modern) {
            return;
        }
        let t = t0.elapsed().as_secs_f32() / 0.45;
        if t < 1.0 {
            let a = (1.0 - t).powi(2);
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("fade"))).rect_filled(ctx.screen_rect(), 0.0, theme::alpha(theme::bg(), a));
            ctx.request_repaint();
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut st = theme::settings();
        let before = (st.look == theme::Look::Modern, st.accent, st.animations, st.dark);
        egui::Window::new("Appearance").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.set_min_width(320.0);
            ui.label("Interface");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.look, theme::Look::Classic, "Classic (FFDec)");
                ui.selectable_value(&mut st.look, theme::Look::Modern, "Modern (iOS style)");
            });
            ui.add_enabled_ui(st.look == theme::Look::Modern, |ui| {
                ui.label("Appearance");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut st.dark, true, "Dark");
                    ui.selectable_value(&mut st.dark, false, "Light");
                });
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(st.look == theme::Look::Modern, |ui| {
                ui.label("Accent colour");
                ui.horizontal(|ui| {
                    for (i, (name, dc, lc)) in theme::ACCENTS.iter().enumerate() {
                        let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        let h = theme::anim(ui, r.id.with("h"), r.hovered());
                        let col = theme::rgb(if st.dark { *dc } else { *lc });
                        ui.painter().rect_filled(rect.shrink(3.0 - 2.0 * h), 13.0, col);
                        if st.accent == i {
                            ui.painter().rect_stroke(rect, 13.0, Stroke::new(2.0, theme::text()));
                        }
                        if r.on_hover_text(*name).clicked() {
                            st.accent = i;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.checkbox(&mut st.animations, "Animations");
            });
        });
        if !open {
            self.settings_open = false;
        }
        if before != (st.look == theme::Look::Modern, st.accent, st.animations, st.dark) {
            theme::set_settings(st);
            theme::apply(ctx);
            theme::save_settings();
        }
    }
}

pub(crate) fn font_dialog(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter("TrueType or OpenType font", &["ttf", "otf", "ttc"]).set_title(title).pick_file()
}
