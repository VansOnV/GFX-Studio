//! Search everywhere, and "where is this used".
use super::App;
use crate::doc::Kind;
use crate::tree::Selection;
use eframe::egui;
use gfx_studio::display;
use gfx_studio::info::character_id;

pub struct Search {
    text: String,
    scripts: bool,
    texts: bool,
    names: bool,
    case: bool,
    results: Vec<(Selection, String, String)>,
    searched: bool,
    focused: bool,
}

impl Default for Search {
    fn default() -> Self {
        Search { text: String::new(), scripts: true, texts: true, names: true, case: false, results: Vec::new(), searched: false, focused: false }
    }
}

#[derive(Default)]
pub struct Rename {
    old: String,
    new: String,
    found: Option<Vec<(String, usize)>>,
    message: String,
}

pub struct Usages {
    id: u16,
    title: String,
    /// What to jump to: a character id, or an exact tag.
    entries: Vec<(Option<u16>, Option<Selection>, String)>,
}

fn matches(hay: &str, want: &str, case: bool) -> Option<String> {
    let (h, w) = if case { (hay.to_string(), want.to_string()) } else { (hay.to_lowercase(), want.to_lowercase()) };
    let at = h.find(&w)?;
    // The line holding the match, trimmed.
    let start = h[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = h[at..].find('\n').map_or(h.len(), |i| at + i);
    let line = hay.get(start..end).unwrap_or(hay).trim();
    Some(line.chars().take(110).collect())
}

impl App {
    fn find(&self, text: &str, o: &Search) -> Vec<(Selection, String, String)> {
        let mut out = Vec::new();
        for (d, doc) in self.docs.iter().enumerate() {
            for (n, node) in doc.nodes.iter().enumerate() {
                if out.len() >= 500 {
                    return out;
                }
                let parent = node.parent.map_or("", |p| doc.nodes[p].label.as_str());
                let here = format!("{parent} / {}", node.label);
                let sel = Selection { doc: d, node: n };
                if o.names {
                    if let Some(s) = matches(&node.label, text, o.case) {
                        out.push((sel, here.clone(), format!("name: {s}")));
                        continue;
                    }
                }
                let Kind::Tag(path) = &node.kind else { continue };
                let Some(tag) = doc.tag(path) else { continue };
                let hit = match tag.code {
                    12 | 59 if o.scripts => {
                        let code = tag.body.get(if tag.code == 59 { 2 } else { 0 }..).unwrap_or_default();
                        matches(&gfx_studio::decompile::source(code).unwrap_or_default(), text, o.case)
                    }
                    37 if o.texts && path.len() == 1 => display::parse_text(&tag.body).ok().and_then(|t| matches(&format!("{}\n{}", t.variable, t.text), text, o.case)),
                    _ => None,
                };
                if let Some(s) = hit {
                    out.push((sel, here, s));
                }
            }
        }
        out
    }

    pub(crate) fn search_window(&mut self, ctx: &egui::Context) {
        let Some(mut search) = self.search.take() else { return };
        let mut open = true;
        let mut picked = None;
        egui::Window::new("Search everywhere").open(&mut open).default_width(520.0).show(ctx, |ui| {
            let mut run = false;
            ui.horizontal(|ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut search.text).desired_width(360.0).hint_text("Text, variable, export name..."));
                if !search.focused {
                    field.request_focus();
                    search.focused = true;
                }
                run = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                run |= ui.button("Search").clicked();
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut search.scripts, "Scripts");
                ui.checkbox(&mut search.texts, "Texts");
                ui.checkbox(&mut search.names, "Names (tags, exports, labels)");
                ui.checkbox(&mut search.case, "Match case");
            });
            if run && !search.text.is_empty() {
                search.results = self.find(&search.text, &search);
                search.searched = true;
            }
            if search.searched {
                ui.label(format!("{} results{}", search.results.len(), if search.results.len() >= 500 { " (first 500)" } else { "" }));
            }
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for (sel, label, snippet) in &search.results {
                    if ui.link(label).clicked() {
                        picked = Some(*sel);
                    }
                    ui.label(egui::RichText::new(snippet).weak().small());
                }
            });
        });
        if open {
            self.search = Some(search);
        }
        if let Some(sel) = picked.filter(|s| s.doc < self.docs.len() && s.node < self.docs[s.doc].nodes.len()) {
            self.select(sel);
            self.docs[sel.doc].open_parents(sel.node);
            self.scroll_tree = true;
        }
    }

    pub(crate) fn start_usages(&mut self) {
        let Some(sel) = self.selected else { return self.say("Select a shape, sprite, text, font or image first") };
        let doc = &self.docs[sel.doc];
        let Some(id) = (match &doc.nodes[sel.node].kind {
            Kind::Tag(path) => doc.tag(path).and_then(character_id),
            _ => None,
        }) else {
            return self.say("Select a character (shape, sprite, text, font or image) first");
        };
        let mut entries = Vec::new();
        let export = doc.names.get(&id).cloned();
        let describe = |c: u16| doc.character(c).map_or_else(|| format!("character {c}"), |t| doc.tag_label(t));
        for &d in doc.dependents.get(&id).into_iter().flatten() {
            entries.push((Some(d), None, format!("Used by {}", describe(d))));
        }
        if let Some(name) = &export {
            // Scripts that mention the export name, such as attachMovie("name").
            let probe = Search { scripts: true, texts: false, names: false, case: true, ..Search::default() };
            for (s, label, snippet) in self.find(name, &probe) {
                if s.doc == sel.doc {
                    entries.push((None, Some(s), format!("Script {label}: {snippet}")));
                }
            }
        }
        let title = format!("{}{}", describe(id), export.map(|e| format!(" (exported as \"{e}\")")).unwrap_or_default());
        if entries.is_empty() {
            entries.push((None, None, "Nothing uses it. It can probably be removed.".into()));
        }
        self.usages = Some(Usages { id, title, entries });
    }

    pub(crate) fn usages_window(&mut self, ctx: &egui::Context) {
        let Some(u) = self.usages.take() else { return };
        let mut open = true;
        let mut jump = None;
        let mut pick = None;
        egui::Window::new(format!("Usages of {}", u.id)).open(&mut open).default_width(520.0).show(ctx, |ui| {
            ui.strong(&u.title);
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for (c, s, label) in &u.entries {
                    if c.is_none() && s.is_none() {
                        ui.label(label);
                    } else if ui.link(label).clicked() {
                        jump = *c;
                        pick = *s;
                    }
                }
            });
        });
        if open {
            self.usages = Some(u);
        }
        if let Some(id) = jump {
            self.jump(id);
        }
        if let Some(sel) = pick.filter(|s| s.doc < self.docs.len() && s.node < self.docs[s.doc].nodes.len()) {
            self.select(sel);
            self.docs[sel.doc].open_parents(sel.node);
            self.scroll_tree = true;
        }
    }

    pub(crate) fn start_rename(&mut self) {
        let mut r = Rename::default();
        // Start from a word the person has selected in a script, when there is one.
        if let Some(s) = self.selected {
            if let Some(path) = self.path_of(s) {
                r.message = format!("Works on every script of {}.", self.docs[s.doc].title());
                let _ = path;
            }
        }
        self.rename = Some(r);
    }

    pub(crate) fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.rename.take() else { return };
        let Some(doc) = self.selected.map(|s| s.doc).filter(|d| *d < self.docs.len()) else { return };
        let mut open = true;
        let (mut preview, mut apply) = (false, false);
        egui::Window::new("Rename in all scripts").open(&mut open).default_width(440.0).show(ctx, |ui| {
            ui.label("Renames a variable, function or member name everywhere it appears in this file's scripts. Strings that are exactly the same text are renamed too, so check the preview.");
            ui.add_space(6.0);
            egui::Grid::new("rename").num_columns(2).show(ui, |ui| {
                ui.label("Old name");
                if ui.text_edit_singleline(&mut r.old).changed() {
                    r.found = None;
                }
                ui.end_row();
                ui.label("New name");
                if ui.text_edit_singleline(&mut r.new).changed() {
                    r.found = None;
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                preview = ui.button("Preview").clicked();
                apply = ui.add_enabled(r.found.as_ref().is_some_and(|f| !f.is_empty()), egui::Button::new("Rename")).clicked();
            });
            if !r.message.is_empty() {
                ui.label(&r.message);
            }
            if let Some(found) = &r.found {
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for (path, n) in found {
                        ui.label(format!("Script {path}: {n} place{}", if *n == 1 { "" } else { "s" }));
                    }
                });
            }
        });
        if preview || apply {
            let (old, new) = (r.old.trim().to_string(), r.new.trim().to_string());
            let result = if apply { self.docs[doc].edit_as("Renamed in scripts", |m| m.rename_in_scripts(&old, &new, true)) } else { self.docs[doc].movie.clone().rename_in_scripts(&old, &new, false) };
            match result {
                Ok(found) if apply => {
                    let total: usize = found.iter().map(|f| f.1).sum();
                    r.message = format!("Renamed {total} place(s) in {} script(s). Save the file to keep it.", found.len());
                    r.found = None;
                    let path = self.selected.and_then(|s| self.path_of(s));
                    self.after_edit(doc, path);
                    self.say(r.message.clone());
                }
                Ok(found) => {
                    r.message = if found.is_empty() { format!("\"{old}\" is not in any script.") } else { String::new() };
                    r.found = Some(found);
                }
                Err(e) => r.message = e,
            }
        }
        if open {
            self.rename = Some(r);
        }
    }
}
