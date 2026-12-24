//! Font tools: see which characters a font has and add more from a .ttf or .otf file.
use super::App;
use crate::theme;
use eframe::egui;
use gfx_studio::font;

#[derive(Default)]
pub struct FontTools {
    doc: usize,
    font: Option<u16>,
    extra: String,
    check: String,
    sample: String,
    size: f32,
    rename: String,
    preview: Option<(String, egui::TextureHandle)>,
}

const PRESETS: [(&str, &str, std::ops::RangeInclusive<u32>); 6] = [
    ("Latin Extended-A", "Polish, Czech, Turkish...", 0x100..=0x17f),
    ("Cyrillic", "Russian, Ukrainian...", 0x410..=0x44f),
    ("Greek", "", 0x391..=0x3c9),
    ("Punctuation", "dashes, quotes, bullets", 0x2010..=0x2026),
    ("Currency", "euro, pound...", 0x20a0..=0x20bf),
    ("Arrows", "", 0x2190..=0x2199),
];

fn range_text(r: &std::ops::RangeInclusive<u32>) -> String {
    r.clone().filter_map(char::from_u32).collect()
}

impl App {
    pub(crate) fn fonts_window(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.fonts_open.take() else { return };
        let mut open = true;
        let mut run: Option<(usize, u16, bool, String)> = None;
        let mut rename: Option<(usize, u16, String)> = None;
        let mut export: Option<(String, Vec<u8>, bool)> = None;
        if t.sample.is_empty() {
            t.sample = "The quick brown fox 0123456789".into();
            t.size = 40.0;
        }
        let mut forget = false;
        egui::Window::new("Font tools").open(&mut open).default_width(560.0).show(ctx, |ui| {
            if let Some(p) = &self.pending_font {
                ui.horizontal(|ui| {
                    ui.colored_label(theme::ok(), format!("Font file ready: {}", p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
                    ui.weak("the next Add or Replace uses it.");
                    if ui.small_button("Forget it").clicked() {
                        forget = true;
                    }
                });
                ui.separator();
            }
            // Every compacted font of every open movie.
            let mut fonts = Vec::new();
            for (d, doc) in self.docs.iter().enumerate() {
                for tag in doc.movie.tags.iter().filter(|x| x.code == 1005) {
                    if let (Some(id), Ok(f)) = (gfx_studio::info::character_id(tag), font::parse(&tag.body)) {
                        fonts.push((d, id, f));
                    }
                }
            }
            if fonts.is_empty() {
                ui.label("No compacted fonts in the open files. Open a font library (.gfx) first.");
                return;
            }
            if !fonts.iter().any(|(d, id, _)| *d == t.doc && Some(*id) == t.font) {
                t.doc = fonts[0].0;
                t.font = Some(fonts[0].1);
            }
            let label = |d: usize, id: u16, f: &font::Font| format!("{}  (font {id}, {} - {} glyphs)", f.name, self.docs[d].title(), f.glyphs.len());
            let current = fonts.iter().find(|(d, id, _)| *d == t.doc && Some(*id) == t.font).map(|(d, id, f)| label(*d, *id, f)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("Font");
                egui::ComboBox::from_id_salt("fontpick").width(380.0).selected_text(current).show_ui(ui, |ui| {
                    for (d, id, f) in &fonts {
                        if ui.selectable_label(t.doc == *d && t.font == Some(*id), label(*d, *id, f)).clicked() {
                            t.doc = *d;
                            t.font = Some(*id);
                        }
                    }
                });
            });
            let Some((_, id, f)) = fonts.iter().find(|(d, id, _)| *d == t.doc && Some(*id) == t.font) else { return };
            ui.add_space(6.0);
            ui.strong("Preview");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut t.sample).desired_width(340.0));
                ui.add(egui::DragValue::new(&mut t.size).range(10.0..=120.0).suffix(" px"));
            });
            let key = format!("{}|{}|{}|{}|{}", t.doc, id, t.sample, t.size, f.glyphs.len());
            if t.preview.as_ref().is_none_or(|(k, _)| *k != key) {
                let image = self.renderer.render(&f.sample_svg(&t.sample, f64::from(t.size)), &Default::default(), 1.0, 2048);
                t.preview = image.map(|i| (key, ui.ctx().load_texture("fontsample", i, egui::TextureOptions::LINEAR)));
            }
            if let Some((_, tex)) = &t.preview {
                egui::Frame::none().fill(egui::Color32::WHITE).inner_margin(6.0).show(ui, |ui| {
                    ui.add(egui::Image::new(tex).fit_to_original_size(1.0 / ui.ctx().pixels_per_point().max(1.0) * ui.ctx().pixels_per_point()));
                });
            }
            ui.add_space(6.0);
            ui.strong("Name");
            ui.horizontal(|ui| {
                if t.rename.is_empty() {
                    t.rename.clone_from(&f.name);
                }
                ui.add(egui::TextEdit::singleline(&mut t.rename).desired_width(240.0));
                if ui.add_enabled(t.rename.trim() != f.name && !t.rename.trim().is_empty(), egui::Button::new("Rename font")).clicked() {
                    rename = Some((t.doc, *id, t.rename.trim().to_string()));
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Export as .ttf...").on_hover_text("Saves every glyph of this font as a TrueType file you can install or edit. Kerning is included.").clicked() {
                    export = Some((f.name.clone(), font::to_ttf(f), false));
                }
                if ui.button("Export as .otf...").on_hover_text("Saves the font as an OpenType (CFF) file with cubic outlines.").clicked() {
                    export = Some((f.name.clone(), font::to_otf(f), true));
                }
            });
            let have: std::collections::BTreeSet<u16> = f.order.iter().copied().collect();
            ui.add_space(6.0);
            ui.strong("Characters in this font");
            egui::ScrollArea::vertical().id_salt("have").max_height(110.0).show(ui, |ui| {
                let text: String = f.order.iter().filter(|&&c| c >= 0x20).filter_map(|&c| char::from_u32(u32::from(c))).collect();
                ui.label(egui::RichText::new(text).monospace());
            });
            ui.add_space(6.0);
            ui.strong("Coverage of common sets");
            for (name, note, range) in &PRESETS {
                let total = range.clone().count();
                let got = range.clone().filter(|&c| have.contains(&(c as u16))).count();
                ui.horizontal(|ui| {
                    let col = if got == total { theme::ok() } else if got == 0 { theme::danger() } else { theme::code_orange() };
                    ui.colored_label(col, format!("{got}/{total}"));
                    ui.label(format!("{name} {}", if note.is_empty() { String::new() } else { format!("({note})") }));
                    if got < total && ui.small_button("Add from a font file...").clicked() {
                        run = Some((t.doc, *id, false, range_text(range)));
                    }
                });
            }
            ui.add_space(6.0);
            ui.strong("Check characters");
            ui.add(egui::TextEdit::singleline(&mut t.check).desired_width(f32::INFINITY).hint_text("Type or paste text to see what is missing"));
            if !t.check.is_empty() {
                let missing: String = t.check.chars().filter(|c| !c.is_whitespace() && (u32::from(*c) > 0xffff || !have.contains(&(*c as u32 as u16)))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                if missing.is_empty() {
                    ui.colored_label(theme::ok(), "Every character is in the font.");
                } else {
                    ui.colored_label(theme::danger(), format!("Missing: {missing}"));
                }
            }
            ui.add_space(6.0);
            ui.strong("Add characters");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut t.extra).desired_width(300.0).hint_text("Characters to add"));
                if ui.add_enabled(!t.extra.is_empty(), egui::Button::new("Add from .ttf / .otf...")).clicked() {
                    run = Some((t.doc, *id, false, t.extra.clone()));
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Replace whole font from .ttf / .otf...").on_hover_text("Every character the font has is redrawn from the file. Id and name stay, so nothing breaks.").clicked() {
                    run = Some((t.doc, *id, true, String::new()));
                }
            });
        });
        if forget {
            self.pending_font = None;
        }
        if let Some((d, id, name)) = rename {
            let selected = self.selected.filter(|s| s.doc == d).and_then(|s| self.path_of(s));
            match self.docs[d].edit_as("Font renamed", |m| m.rename_font(id, &name)) {
                Ok(()) => {
                    self.after_edit(d, selected);
                    t.rename.clear();
                    t.preview = None;
                    self.say(format!("Font {id} is now called \"{name}\". Save the file to keep it."));
                }
                Err(e) => self.fail(e),
            }
        }
        if let Some((name, data, otf)) = export {
            let ext = if otf { "otf" } else { "ttf" };
            let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == ' ' { c } else { '_' }).collect();
            let safe = if safe.trim().is_empty() { "font".into() } else { safe.trim().to_string() };
            if let Some(path) = rfd::FileDialog::new().add_filter(if otf { "OpenType font" } else { "TrueType font" }, &[ext]).set_title("Export font").set_file_name(format!("{safe}.{ext}")).save_file() {
                match std::fs::write(&path, data) {
                    Ok(()) => self.say(format!("Saved {}.", path.display())),
                    Err(e) => self.fail(format!("Could not save the font: {e}")),
                }
            }
        }
        if let Some((d, id, replace, extra)) = run {
            self.change_font(d, id, replace, &extra);
        }
        if open {
            self.fonts_open = Some(t);
        }
    }
}
