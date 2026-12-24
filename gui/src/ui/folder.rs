//! The folder panel: every .gfx in a folder, one click to open.
use super::{extension, App};
use crate::tree::Selection;
use crate::theme;
use eframe::egui;
use std::path::{Path, PathBuf};

struct Entry {
    path: PathBuf,
    name: String,
    size: u64,
    dir: bool,
    ytd: bool,
}

pub struct FolderView {
    pub path: PathBuf,
    entries: Vec<Entry>,
    filter: String,
}

impl FolderView {
    pub fn new(path: PathBuf) -> Self {
        let mut v = FolderView { path, entries: Vec::new(), filter: String::new() };
        v.refresh();
        v
    }

    pub fn refresh(&mut self) {
        let mut entries = Vec::new();
        if let Ok(read) = std::fs::read_dir(&self.path) {
            let files: Vec<(PathBuf, std::fs::Metadata)> = read.flatten().filter_map(|e| Some((e.path(), e.metadata().ok()?))).collect();
            for (path, meta) in &files {
                let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                if name.starts_with('.') {
                    continue;
                }
                let ext = extension(path);
                if meta.is_dir() {
                    entries.push(Entry { path: path.clone(), name, size: 0, dir: true, ytd: false });
                } else if matches!(ext.as_str(), "gfx" | "swf" | "ytd") {
                    let ytd = ext != "ytd" && files.iter().any(|(p, _)| extension(p) == "ytd" && p.file_stem() == path.file_stem());
                    entries.push(Entry { path: path.clone(), name, size: meta.len(), dir: false, ytd });
                }
            }
        }
        entries.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
        self.entries = entries;
    }
}

fn kb(n: u64) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / f64::from(1u32 << 20)) } else { format!("{} KB", n.div_ceil(1024)) }
}

impl App {
    pub(crate) fn open_folder(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.fail(format!("{} is not a folder", path.display()));
            return;
        }
        let n = FolderView::new(path.clone());
        let count = n.entries.iter().filter(|e| !e.dir && extension(&e.path) != "ytd").count();
        self.folder = Some(n);
        self.show_folder = true;
        self.say(format!("Folder {} - {count} movie{}", path.display(), if count == 1 { "" } else { "s" }));
    }

    pub(crate) fn folder_panel(&mut self, ctx: &egui::Context) {
        if !self.show_folder || self.folder.is_none() {
            return;
        }
        let modern = theme::modern();
        let frame = if modern { egui::Frame::none().fill(theme::bg()).inner_margin(egui::Margin { left: 10.0, right: 0.0, top: 0.0, bottom: 4.0 }) } else { egui::Frame::side_top_panel(&ctx.style()) };
        let mut view = self.folder.take().expect("checked above");
        let (mut open, mut navigate, mut compare, mut close, mut other) = (None::<PathBuf>, None::<PathBuf>, None::<PathBuf>, false, false);
        egui::SidePanel::left("folder").default_width(230.0).width_range(150.0..=420.0).resizable(true).frame(frame).show(ctx, |ui| {
            egui::Frame::none().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::edge())).rounding(if modern { 14.0 } else { 0.0 }).inner_margin(8.0).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.strong(view.path.file_name().map_or_else(|| view.path.display().to_string(), |n| n.to_string_lossy().into_owned())).on_hover_text(view.path.display().to_string());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").on_hover_text("Close the folder panel").clicked() {
                            close = true;
                        }
                        if ui.small_button("R").on_hover_text("Refresh the list").clicked() {
                            view.refresh();
                        }
                        if ui.small_button("...").on_hover_text("Open another folder").clicked() {
                            other = true;
                        }
                    });
                });
                ui.add(egui::TextEdit::singleline(&mut view.filter).hint_text("Filter").desired_width(f32::INFINITY));
                ui.separator();
                let needle = view.filter.to_lowercase();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if let Some(parent) = view.path.parent() {
                        if ui.selectable_label(false, "..  (up)").clicked() {
                            navigate = Some(parent.to_path_buf());
                        }
                    }
                    for e in view.entries.iter().filter(|e| e.dir || needle.is_empty() || e.name.to_lowercase().contains(&needle)) {
                        if e.dir {
                            if ui.selectable_label(false, format!("[ ] {}", e.name)).clicked() {
                                navigate = Some(e.path.clone());
                            }
                            continue;
                        }
                        let doc = self.docs.iter().position(|d| d.path == e.path);
                        let current = doc.is_some() && doc == self.current();
                        let dirty = doc.is_some_and(|i| self.docs[i].modified);
                        let mut job = egui::text::LayoutJob::default();
                        job.wrap.max_width = f32::INFINITY;
                        let font = egui::FontId::proportional(13.0);
                        let color = ui.visuals().text_color();
                        let weak = ui.visuals().weak_text_color();
                        job.append(&format!("{}{}", e.name, if dirty { " *" } else { "" }), 0.0, egui::TextFormat { font_id: font, color: if doc.is_some() { ui.visuals().strong_text_color() } else { color }, ..Default::default() });
                        job.append(&format!("   {}{}", if e.ytd { "+tex  " } else { "" }, kb(e.size)), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(10.5), color: weak, ..Default::default() });
                        let r = ui.selectable_label(current, job).on_hover_text(format!("{}  {}{}", e.path.display(), kb(e.size), if e.ytd { "  (has a .ytd next to it)" } else { "" }));
                        if r.clicked() {
                            open = Some(e.path.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                open = Some(e.path.clone());
                                ui.close_menu();
                            }
                            if extension(&e.path) != "ytd" && ui.button("Compare: this is the original, the open file is modified").clicked() {
                                compare = Some(e.path.clone());
                                ui.close_menu();
                            }
                            if ui.button("Show in file manager").clicked() {
                                crate::safety::open_folder(&view.path);
                                ui.close_menu();
                            }
                        });
                    }
                    if view.entries.is_empty() {
                        ui.weak("No .gfx, .swf or .ytd files here.");
                    }
                });
            });
        });
        if let Some(p) = navigate {
            view = FolderView::new(p);
        }
        self.folder = Some(view);
        if close {
            self.show_folder = false;
        }
        if other {
            if let Some(p) = rfd::FileDialog::new().set_title("Open a folder").pick_folder() {
                self.open_folder(p);
            }
        }
        if let Some(p) = open {
            if extension(&p) == "ytd" {
                self.open_files(vec![p]);
            } else {
                self.open_files(vec![p.clone()]);
                if let Some(i) = self.docs.iter().position(|d| d.path == p) {
                    self.select(Selection { doc: i, node: 0 });
                }
            }
        }
        if let Some(p) = compare {
            self.start_compare(Some(p));
        }
    }

    /// What dropped files do: folders open as a folder, fonts wait for Font tools, the rest opens.
    pub(crate) fn handle_drop(&mut self, files: Vec<PathBuf>) {
        let (mut rest, mut fonts) = (Vec::new(), Vec::new());
        for f in files {
            if f.is_dir() {
                self.open_folder(f);
            } else if matches!(extension(&f).as_str(), "ttf" | "otf" | "ttc") {
                fonts.push(f);
            } else {
                rest.push(f);
            }
        }
        if !rest.is_empty() {
            self.open_files(rest);
        }
        if let Some(f) = fonts.pop() {
            let name = Path::new(&f).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            self.pending_font = Some(f);
            if self.fonts_open.is_none() {
                self.fonts_open = Some(Default::default());
            }
            self.say(format!("{name} is ready: in Font tools, \"Add\" or \"Replace\" now uses it without asking for a file."));
        }
    }
}
