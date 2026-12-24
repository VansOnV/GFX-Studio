//! Compare two files: what a mod changed against the original, down to scripts, texts, fonts and textures.
use super::{extension, App};
use crate::tree::Selection;
use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions};
use gfx_studio::diff::{self, Area, Change, Line, Report, Status};
use gfx_studio::{texture, ytd::Ytd, Movie};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Default)]
pub enum Src {
    #[default]
    None,
    Doc(usize),
    Ytd(usize),
    File(PathBuf),
}

#[derive(Default, Clone)]
pub struct Slot {
    pub src: Src,
    pub label: String,
}

enum Loaded {
    Movie(Movie),
    Ytd(Ytd),
}

pub struct Compare {
    pub original: Slot,
    pub modified: Slot,
    report: Option<Report>,
    titles: (String, String),
    /// The modified side, when it is an open file, to jump into its tree.
    modified_doc: Option<usize>,
    show: [bool; 3],
    area: Option<Area>,
    filter: String,
    picked: Option<usize>,
    pictures: std::collections::HashMap<usize, [Option<TextureHandle>; 2]>,
    ytds: Option<(Ytd, Ytd)>,
    error: String,
}

impl Compare {
    pub fn new(original: Slot, modified: Slot) -> Self {
        Compare { original, modified, report: None, titles: Default::default(), modified_doc: None, show: [true; 3], area: None, filter: String::new(), picked: None, pictures: Default::default(), ytds: None, error: String::new() }
    }
}

fn status_color(s: Status) -> Color32 {
    match s {
        Status::Added => Color32::from_rgb(46, 160, 67),
        Status::Removed => Color32::from_rgb(218, 54, 51),
        Status::Changed => Color32::from_rgb(210, 153, 34),
    }
}

fn mark(s: Status) -> &'static str {
    match s {
        Status::Added => "+",
        Status::Removed => "-",
        Status::Changed => "~",
    }
}

fn detail_lines(ui: &mut egui::Ui, lines: &[Line]) {
    egui::Frame::none().inner_margin(4.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for l in lines {
            let (text, color, bg) = match l {
                Line::Add(t) => (format!("+ {t}"), None, Some(Color32::from_rgba_unmultiplied(46, 160, 67, 48))),
                Line::Del(t) => (format!("- {t}"), None, Some(Color32::from_rgba_unmultiplied(218, 54, 51, 48))),
                Line::Same(t) => (format!("  {t}"), Some(ui.visuals().weak_text_color()), None),
                Line::Info(t) => (t.clone(), None, None),
                Line::Gap(n) => (format!("  ... {n} unchanged lines"), Some(ui.visuals().weak_text_color()), None),
            };
            let mut rt = RichText::new(text).monospace().size(12.0);
            if let Some(c) = color {
                rt = rt.color(c);
            }
            if let Some(bg) = bg {
                rt = rt.background_color(bg);
            }
            ui.add(egui::Label::new(rt).wrap_mode(egui::TextWrapMode::Extend));
        }
    });
}

impl App {
    /// Opens the window with the open file as the modified side.
    pub(crate) fn start_compare(&mut self, original: Option<PathBuf>) {
        let mut modified = Slot::default();
        if let Some(i) = self.current() {
            modified = Slot { src: Src::Doc(i), label: self.docs[i].title() };
        }
        let original = original.map_or_else(Slot::default, |p| Slot { label: p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), src: Src::File(p) });
        let go = original.src != Src::None && modified.src != Src::None;
        self.compare = Some(Compare::new(original, modified));
        if go {
            self.run_compare();
        }
    }

    fn load_slot(&self, s: &Slot) -> Result<Loaded, String> {
        match &s.src {
            Src::None => Err("choose both files first".into()),
            Src::Doc(i) => self.docs.get(*i).map(|d| Loaded::Movie(d.movie.clone())).ok_or_else(|| "that file was closed".into()),
            Src::Ytd(i) => {
                let (_, y) = self.ytds.get(*i).ok_or("that texture file was unloaded")?;
                Ytd::open(&y.save()).map(Loaded::Ytd)
            }
            Src::File(p) => {
                let data = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
                if extension(p) == "ytd" {
                    Ytd::open(&data).map(Loaded::Ytd)
                } else {
                    Movie::open(&data).map(Loaded::Movie)
                }
            }
        }
    }

    pub(crate) fn run_compare(&mut self) {
        let Some(c) = self.compare.as_ref() else { return };
        let (a, b) = (self.load_slot(&c.original), self.load_slot(&c.modified));
        let titles = (c.original.label.clone(), c.modified.label.clone());
        let modified_doc = if let Src::Doc(i) = c.modified.src { Some(i) } else { None };
        let result = match (a, b) {
            (Ok(Loaded::Movie(x)), Ok(Loaded::Movie(y))) => Ok((diff::compare(&x, &y), None)),
            (Ok(Loaded::Ytd(x)), Ok(Loaded::Ytd(y))) => Ok((diff::compare_ytd(&x, &y), Some((x, y)))),
            (Ok(_), Ok(_)) => Err("compare two movies (.gfx) or two texture files (.ytd), not one of each".to_string()),
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        let c = self.compare.as_mut().expect("window is open");
        match result {
            Ok((report, ytds)) => {
                let text = format!("Compared: {} added, {} removed, {} changed", report.count(Status::Added), report.count(Status::Removed), report.count(Status::Changed));
                c.report = Some(report);
                c.ytds = ytds;
                c.titles = titles;
                c.modified_doc = modified_doc;
                c.picked = None;
                c.pictures.clear();
                c.error.clear();
                self.say(text);
            }
            Err(e) => {
                c.error = e.clone();
                c.report = None;
                self.fail(e);
            }
        }
    }

    fn slot_picker(&self, ui: &mut egui::Ui, id: &str, title: &str, slot: &mut Slot) {
        ui.horizontal(|ui| {
            ui.add_sized([70.0, 20.0], egui::Label::new(RichText::new(title).strong()));
            egui::ComboBox::from_id_salt(id).width(260.0).selected_text(if slot.label.is_empty() { "choose a file" } else { &slot.label }).show_ui(ui, |ui| {
                for (i, d) in self.docs.iter().enumerate() {
                    if ui.selectable_label(slot.src == Src::Doc(i), format!("{} (open)", d.title())).clicked() {
                        *slot = Slot { src: Src::Doc(i), label: d.title() };
                    }
                }
                for (i, (p, _)) in self.ytds.iter().enumerate() {
                    let name = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    if ui.selectable_label(slot.src == Src::Ytd(i), format!("{name} (loaded textures)")).clicked() {
                        *slot = Slot { src: Src::Ytd(i), label: name };
                    }
                }
            });
            if ui.button("Browse...").clicked() {
                let dialog = rfd::FileDialog::new().add_filter("GFX, SWF and textures", &["gfx", "swf", "ytd"]).set_title(format!("{title} file"));
                if let Some(p) = dialog.pick_file() {
                    *slot = Slot { label: p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), src: Src::File(p) };
                }
            }
        });
    }

    pub(crate) fn compare_window(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.compare.take() else { return };
        let mut open = true;
        let (mut run, mut jump, mut save) = (false, None, false);
        egui::Window::new("Compare files").open(&mut open).default_size([760.0, 560.0]).show(ctx, |ui| {
            self.slot_picker(ui, "cmp_a", "Original", &mut c.original);
            self.slot_picker(ui, "cmp_b", "Modified", &mut c.modified);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Compare").strong()).clicked() {
                    run = true;
                }
                if ui.add_enabled(c.report.is_some(), egui::Button::new("Save report...")).clicked() {
                    save = true;
                }
                ui.weak("Tip: drop two files onto this window to fill the slots.");
            });
            if !c.error.is_empty() {
                ui.colored_label(crate::theme::danger(), &c.error);
            }
            let Some(report) = &c.report else { return };
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (k, s) in [Status::Added, Status::Removed, Status::Changed].into_iter().enumerate() {
                    let n = report.count(s);
                    let mut text = RichText::new(format!("{} {n} {}", mark(s), format!("{s:?}").to_lowercase()));
                    if !c.show[k] {
                        text = text.color(status_color(s));
                    }
                    ui.toggle_value(&mut c.show[k], text);
                }
                ui.weak(format!("{} unchanged", report.same));
                ui.separator();
                let mut areas: Vec<Area> = report.changes.iter().map(|x| x.area).collect();
                areas.sort();
                areas.dedup();
                if ui.selectable_label(c.area.is_none(), "All").clicked() {
                    c.area = None;
                }
                for a in areas {
                    let n = report.changes.iter().filter(|x| x.area == a).count();
                    if ui.selectable_label(c.area == Some(a), format!("{} {n}", a.name())).clicked() {
                        c.area = Some(a);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Filter");
                ui.add(egui::TextEdit::singleline(&mut c.filter).hint_text("name or text").desired_width(200.0));
            });
            if report.changes.is_empty() {
                ui.add_space(8.0);
                ui.label("No differences found.");
                return;
            }
            let needle = c.filter.to_lowercase();
            let visible: Vec<usize> = report
                .changes
                .iter()
                .enumerate()
                .filter(|(_, x)| c.show[x.status as usize] && c.area.map_or(true, |a| a == x.area))
                .filter(|(_, x)| needle.is_empty() || x.name.to_lowercase().contains(&needle) || x.summary.to_lowercase().contains(&needle) || x.detail.iter().any(|l| matches!(l, Line::Add(t) | Line::Del(t) | Line::Info(t) if t.to_lowercase().contains(&needle))))
                .map(|(i, _)| i)
                .collect();
            let mut pick = None;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let mut last = None;
                for &i in &visible {
                    let x: &Change = &report.changes[i];
                    if last != Some(x.area) {
                        ui.add_space(4.0);
                        ui.label(RichText::new(x.area.name()).strong().size(14.0));
                        last = Some(x.area);
                    }
                    let title = RichText::new(format!("{}  {}", mark(x.status), x.name)).color(status_color(x.status));
                    let r = egui::CollapsingHeader::new(title).id_salt(("cmp", i)).show(ui, |ui| {
                        if !x.detail.iter().any(|l| matches!(l, Line::Info(t) if *t == x.summary)) {
                            ui.weak(&x.summary);
                        }
                        if x.texture != (None, None) {
                            if let Some(pics) = c.pictures.get(&i) {
                                ui.horizontal(|ui| {
                                    for (n, p) in pics.iter().enumerate() {
                                        ui.vertical(|ui| {
                                            ui.weak(if n == 0 { "Original" } else { "Modified" });
                                            match p {
                                                Some(t) => {
                                                    let s = t.size_vec2();
                                                    let k = (340.0 / s.x.max(s.y)).clamp(0.05, 16.0);
                                                    ui.image((t.id(), s * k));
                                                }
                                                None => {
                                                    ui.weak("(none)");
                                                }
                                            }
                                        });
                                    }
                                });
                            }
                        }
                        detail_lines(ui, &x.detail);
                        if c.modified_doc.is_some() && (x.script.is_some() || x.id.is_some()) && x.status != Status::Removed && ui.small_button("Show in tree").clicked() {
                            jump = Some((x.script.clone(), x.id));
                        }
                    });
                    if r.header_response.clicked() {
                        pick = Some(i);
                    }
                }
            });
            if let Some(i) = pick {
                if !c.pictures.contains_key(&i) {
                    c.picked = Some(i);
                    let ch = &report.changes[i];
                    if ch.texture != (None, None) {
                        if let Some((ya, yb)) = &c.ytds {
                            let make = |y: &Ytd, n: Option<usize>, tag: &str| {
                                let png = y.png(n?).ok()?;
                                let img = texture::read_png(&png).ok()?;
                                let rgba: Vec<u8> = img.pixels.iter().flatten().copied().collect();
                                Some(ctx.load_texture(format!("cmp_{tag}_{i}"), egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &rgba), TextureOptions::NEAREST))
                            };
                            c.pictures.insert(i, [make(ya, ch.texture.0, "a"), make(yb, ch.texture.1, "b")]);
                        }
                    }
                }
            }
        });
        // Files dropped on the window fill the slots.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped {
            let slot = if c.original.src == Src::None { &mut c.original } else { &mut c.modified };
            *slot = Slot { label: p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), src: Src::File(p) };
        }
        if save {
            if let Some(r) = &c.report {
                let dialog = rfd::FileDialog::new().add_filter("Text", &["txt"]).set_file_name("comparison.txt").set_title("Save the comparison");
                if let Some(path) = dialog.save_file() {
                    match std::fs::write(&path, r.text(&c.titles.0, &c.titles.1)) {
                        Ok(()) => self.say(format!("Report saved to {}", path.display())),
                        Err(e) => self.fail(e.to_string()),
                    }
                }
            }
        }
        if open {
            self.compare = Some(c);
        }
        if run {
            self.run_compare();
        }
        if let Some((script, id)) = jump {
            let doc = self.compare.as_ref().and_then(|c| c.modified_doc).filter(|&d| d < self.docs.len());
            if let Some(d) = doc {
                let node = script.and_then(|s| s.split('.').map(|n| n.parse::<usize>().ok()).collect::<Option<Vec<_>>>()).and_then(|p| self.docs[d].node_of(&p)).or_else(|| id.and_then(|id| self.docs[d].reveal(id)));
                if let Some(node) = node {
                    self.docs[d].open_parents(node);
                    self.select(Selection { doc: d, node });
                    self.scroll_tree = true;
                }
            }
        }
    }
}
