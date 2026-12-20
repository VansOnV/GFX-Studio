//! The two script panels: ActionScript source on the left, P-code on the right.
use crate::theme::{self, Icons};
use eframe::egui::{self, text::LayoutJob, Color32, TextFormat, Ui};

const KEYWORDS: &[&str] = &["var", "function", "if", "else", "for", "while", "do", "return", "new", "this", "in", "break", "continue", "class", "true", "false", "null", "undefined", "with", "try", "catch", "finally", "throw", "switch", "case", "default", "typeof", "delete", "instanceof", "static", "public", "private", "extends"];

/// The line a compiler or assembler message points at ("line 12: ...").
fn error_line(message: &str) -> Option<usize> {
    let at = message.find("line ")? + 5;
    let digits: String = message[at..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn highlight(text: &str, pcode: bool, wrap: f32, bad: Option<usize>) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let font = theme::mono(12.0);
    let put = |job: &mut LayoutJob, s: &str, color: Color32, wavy: bool| {
        let underline = if wavy { egui::Stroke::new(1.5, theme::danger()) } else { egui::Stroke::NONE };
        job.append(s, 0.0, TextFormat { font_id: font.clone(), color, underline, ..Default::default() });
    };
    for (n, line) in text.split_inclusive('\n').enumerate() {
        let wavy = bad == Some(n + 1);
        let mut rest = line;
        let mut first = true;
        while let Some(c) = rest.chars().next() {
            let (len, color) = if rest.starts_with("//") {
                (rest.trim_end_matches('\n').len().max(1), theme::code_green())
            } else if c == '"' || c == '\'' {
                let mut end = rest.len();
                let mut escaped = false;
                for (i, ch) in rest.char_indices().skip(1) {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == c {
                        end = i + 1;
                        break;
                    }
                }
                (end, theme::code_orange())
            } else if c.is_ascii_digit() {
                (rest.find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '.').unwrap_or(rest.len()), theme::code_olive())
            } else if c.is_alphabetic() || c == '_' || c == '$' {
                let len = rest.find(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '$').unwrap_or(rest.len());
                let word = &rest[..len];
                let blue = if pcode { first } else { KEYWORDS.contains(&word) };
                first = false;
                (len, if blue { theme::code_blue() } else { theme::code_plain() })
            } else {
                (c.len_utf8(), theme::code_plain())
            };
            put(&mut job, &rest[..len], color, wavy && !rest[..len].trim().is_empty());
            rest = &rest[len..];
        }
    }
    job
}

/// A white code box with a line-number gutter. Read-only unless `edit` is given.
pub fn code(ui: &mut Ui, id: &str, text: &str, edit: Option<&mut String>, pcode: bool, error: Option<&str>) {
    let bad = error.and_then(error_line);
    egui::Frame::none().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::edge())).show(ui, |ui| {
        egui::ScrollArea::both().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let lines = edit.as_deref().map_or(text, String::as_str).split('\n').count();
                let digits = lines.to_string().len().max(3);
                let numbers: Vec<String> = (1..=lines).map(|n| format!("{}{n:>digits$}", if bad == Some(n) { "!" } else { " " })).collect();
                egui::Frame::none().fill(theme::gutter()).inner_margin(egui::Margin { left: 6.0, right: 4.0, top: 2.0, bottom: 2.0 }).show(ui, |ui| {
                    ui.label(egui::RichText::new(numbers.join("\n")).font(theme::mono(12.0)).color(theme::blue_text()));
                });
                let mut layouter = |ui: &Ui, s: &str, _: f32| ui.fonts(|f| f.layout_job(highlight(s, pcode, f32::INFINITY, bad)));
                let show = |ui: &mut Ui, buffer: &mut dyn egui::TextBuffer, layouter: &mut dyn FnMut(&Ui, &str, f32) -> std::sync::Arc<egui::Galley>| {
                    ui.add(egui::TextEdit::multiline(buffer).frame(false).desired_width(f32::INFINITY).code_editor().layouter(layouter));
                };
                match edit {
                    Some(buffer) => show(ui, buffer, &mut layouter),
                    None => {
                        let mut read_only: &str = text;
                        show(ui, &mut read_only, &mut layouter);
                    }
                }
            });
        });
    });
}

/// Find and replace above an editor, for the text being edited.
fn find_bar(ui: &mut Ui, id: &str, find: &mut String, replace: &mut String, note: &mut String, text: Option<&mut String>) {
    let Some(text) = text else { return };
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(find).hint_text("Find").desired_width(110.0));
            ui.add(egui::TextEdit::singleline(replace).hint_text("Replace with").desired_width(110.0));
            let count = if find.is_empty() { 0 } else { text.matches(find.as_str()).count() };
            if ui.button("Replace all").clicked() && count > 0 {
                *text = text.replace(find.as_str(), replace);
                *note = format!("{count} replaced");
            } else if !find.is_empty() {
                *note = format!("{count} found");
            } else {
                note.clear();
            }
            ui.weak(note.as_str());
        });
    });
}

/// What the panels currently show, kept until the selection or the file changes.
#[derive(Default)]
pub struct Scripts {
    pub find: String,
    pub replace: String,
    pub find_note: String,
    pub key: Option<(usize, Vec<usize>, u64)>,
    pub source: String,
    pub pcode: String,
    pub editing: Option<String>,
    /// ActionScript being edited, compiled when saved.
    pub editing_as: Option<String>,
    pub error: Option<String>,
    pub as_error: Option<String>,
}

pub enum Request {
    None,
    Save(String),
    SaveSource(String),
}

pub fn panels(ui: &mut Ui, icons: &Icons, s: &mut Scripts) -> Request {
    let mut request = Request::None;
    let half = ui.available_width() / 2.0;
    egui::SidePanel::right("pcode").resizable(true).default_width(half).width_range(200.0..=half * 1.6).show_inside(ui, |ui| {
        theme::panel_header(ui, "P-code source");
        egui::TopBottomPanel::bottom("pcode_buttons").show_separator_line(false).show_inside(ui, |ui| {
            if let Some(e) = &s.error {
                ui.colored_label(theme::danger(), e);
            }
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() / 2.0 - 70.0).max(0.0));
                    if s.editing.is_none() {
                        if theme::text_button(ui, icons, "edit16", "Edit P-code", true).clicked() {
                            s.editing = Some(s.pcode.clone());
                        }
                    } else {
                        if theme::text_button(ui, icons, "save16", "Save", true).clicked() {
                            request = Request::Save(s.editing.clone().unwrap_or_default());
                        }
                        if theme::text_button(ui, icons, "undo16", "Cancel", true).clicked() {
                            s.editing = None;
                            s.error = None;
                        }
                    }
                });
            });
        });
        if s.editing.is_some() {
            find_bar(ui, "pfind", &mut s.find, &mut s.replace, &mut s.find_note, s.editing.as_mut());
        }
        let err = s.error.clone();
        code(ui, "p", &s.pcode, s.editing.as_mut(), true, err.as_deref());
    });
    egui::CentralPanel::default().frame(egui::Frame::none()).show_inside(ui, |ui| {
        theme::panel_header(ui, "ActionScript source");
        egui::TopBottomPanel::bottom("as_buttons").show_separator_line(false).show_inside(ui, |ui| {
            if let Some(e) = &s.as_error {
                ui.colored_label(theme::danger(), e);
            }
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() / 2.0 - 70.0).max(0.0));
                if s.editing_as.is_none() {
                    let possible = !s.source.starts_with("// This script cannot");
                    if theme::text_button(ui, icons, "edit16", "Edit ActionScript", possible).clicked() {
                        s.editing_as = Some(s.source.clone());
                    }
                } else {
                    if theme::text_button(ui, icons, "save16", "Save", true).clicked() {
                        request = Request::SaveSource(s.editing_as.clone().unwrap_or_default());
                    }
                    if theme::text_button(ui, icons, "undo16", "Cancel", true).clicked() {
                        s.editing_as = None;
                        s.as_error = None;
                    }
                }
            });
        });
        if s.editing_as.is_some() {
            find_bar(ui, "afind", &mut s.find, &mut s.replace, &mut s.find_note, s.editing_as.as_mut());
        }
        let err = s.as_error.clone();
        code(ui, "a", &s.source, s.editing_as.as_mut(), false, err.as_deref());
    });
    request
}
