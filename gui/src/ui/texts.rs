//! Edit the text fields (DefineEditText) of every open movie in one list.
use super::App;
use crate::theme;
use eframe::egui;
use gfx_studio::display;

struct Entry {
    doc: usize,
    path: Vec<usize>,
    id: u16,
    font: Option<u16>,
    variable: String,
    text: String,
    old: (String, String),
    /// A static text: one line per record, joined with newlines.
    is_static: bool,
}

#[derive(Default)]
pub struct TextEditor {
    entries: Vec<Entry>,
    loaded: bool,
    filter: String,
    font: Option<u16>,
}

impl App {
    fn load_texts(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        for (d, doc) in self.docs.iter().enumerate() {
            for (i, tag) in doc.movie.tags.iter().enumerate() {
                if tag.code != 37 {
                    continue;
                }
                let Ok(t) = display::parse_text(&tag.body) else { continue };
                let id = gfx_studio::info::character_id(tag).unwrap_or(0);
                out.push(Entry { doc: d, path: vec![i], id, font: t.font, variable: t.variable.clone(), text: t.text.clone(), old: (t.variable, t.text), is_static: false });
            }
        }
        for (d, doc) in self.docs.iter().enumerate() {
            for id in doc.movie.static_text_ids() {
                let Ok(lines) = doc.movie.static_text_lines(id) else { continue };
                let text = lines.join("\n");
                out.push(Entry { doc: d, path: Vec::new(), id, font: None, variable: String::new(), old: (String::new(), text.clone()), text, is_static: true });
            }
        }
        out
    }

    pub(crate) fn texts_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.texts.take() else { return };
        if !ed.loaded {
            ed.entries = self.load_texts();
            ed.loaded = true;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Edit texts").open(&mut open).default_size([620.0, 480.0]).show(ctx, |ui| {
            let changed = ed.entries.iter().filter(|e| (e.variable.as_str(), e.text.as_str()) != (e.old.0.as_str(), e.old.1.as_str())).count();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut ed.filter).desired_width(200.0).hint_text("Filter by text or variable"));
                let mut fonts: Vec<u16> = ed.entries.iter().filter_map(|e| e.font).collect();
                fonts.sort_unstable();
                fonts.dedup();
                egui::ComboBox::from_id_salt("textfont").selected_text(ed.font.map_or("Any font".to_string(), |f| format!("Font {f}"))).show_ui(ui, |ui| {
                    ui.selectable_value(&mut ed.font, None, "Any font");
                    for f in fonts {
                        ui.selectable_value(&mut ed.font, Some(f), format!("Font {f}"));
                    }
                });
                if ui.add_enabled(changed > 0, egui::Button::new(format!("Apply {changed} change{}", if changed == 1 { "" } else { "s" }))).clicked() {
                    apply = true;
                }
                if ui.button("Reload").clicked() {
                    ed.loaded = false;
                }
            });
            ui.separator();
            let want = ed.filter.to_lowercase();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut shown = 0;
                for e in &mut ed.entries {
                    if ed.font.is_some() && e.font != ed.font {
                        continue;
                    }
                    if !want.is_empty() && !e.text.to_lowercase().contains(&want) && !e.variable.to_lowercase().contains(&want) {
                        continue;
                    }
                    shown += 1;
                    let dirty = (e.variable.as_str(), e.text.as_str()) != (e.old.0.as_str(), e.old.1.as_str());
                    let doc = self.docs.get(e.doc).map_or(String::new(), |d| d.title());
                    let head = format!("{doc}  {} {}{}{}", if e.is_static { "static text" } else { "text" }, e.id, e.font.map_or(String::new(), |f| format!("  font {f}")), if dirty { "  (changed)" } else { "" });
                    ui.label(egui::RichText::new(head).small().color(if dirty { theme::accent() } else { theme::blue_text() }));
                    if !e.is_static {
                        ui.horizontal(|ui| {
                            ui.label("Variable");
                            ui.add(egui::TextEdit::singleline(&mut e.variable).desired_width(160.0));
                        });
                    }
                    ui.add(egui::TextEdit::multiline(&mut e.text).desired_rows(1).desired_width(f32::INFINITY));
                    ui.add_space(6.0);
                }
                if shown == 0 {
                    ui.label("No text fields match.");
                }
            });
        });
        if apply {
            let mut done = 0;
            for d in 0..self.docs.len() {
                let statics: Vec<(u16, String)> = ed.entries.iter().filter(|e| e.doc == d && e.is_static && e.text != e.old.1).map(|e| (e.id, e.text.clone())).collect();
                if !statics.is_empty() {
                    let selected = self.selected.filter(|s| s.doc == d).and_then(|s| self.path_of(s));
                    let result = self.docs[d].edit_as("Static text edited", |m| {
                        for (id, text) in &statics {
                            let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
                            m.set_static_text_lines(*id, &lines).map_err(|e| format!("static text {id}: {e}"))?;
                        }
                        Ok(statics.len())
                    });
                    match result {
                        Ok(n) => {
                            done += n;
                            self.after_edit(d, selected);
                        }
                        Err(e) => self.fail(format!("Texts not changed: {e}")),
                    }
                }
                let edits: Vec<(Vec<usize>, String, String)> = ed.entries.iter().filter(|e| e.doc == d && !e.is_static && (e.variable.as_str(), e.text.as_str()) != (e.old.0.as_str(), e.old.1.as_str())).map(|e| (e.path.clone(), e.variable.clone(), e.text.clone())).collect();
                if edits.is_empty() {
                    continue;
                }
                let selected = self.selected.filter(|s| s.doc == d).and_then(|s| self.path_of(s));
                let result = self.docs[d].edit_as("Texts edited", |m| {
                    for (path, var, text) in &edits {
                        let tag = m.tag_ref(path).ok_or("a text field is gone")?;
                        let body = display::set_edit_text(&tag.body, var, text)?;
                        m.set_body(path, body)?;
                    }
                    Ok(edits.len())
                });
                match result {
                    Ok(n) => {
                        done += n;
                        self.after_edit(d, selected);
                    }
                    Err(e) => self.fail(format!("Texts not changed: {e}")),
                }
            }
            if done > 0 {
                self.say(format!("Changed {done} text field{}", if done == 1 { "" } else { "s" }));
            }
            ed.loaded = false;
        }
        if open {
            self.texts = Some(ed);
        }
    }
}
