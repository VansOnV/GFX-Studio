//! What the right-click menu and the editing keys do.
use crate::doc::Kind;
use crate::tree::{self, Command, NewTag, Selection};
use crate::ui::App;
use eframe::egui;
use gfx_studio::edit::{font_tag, defines, free_id, new_tag, place_tag, shape_tag, sprite_tag};
use gfx_studio::{Movie, Tag};

const SQUARE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"100\"><rect width=\"100\" height=\"100\" fill=\"#ff0000\"/></svg>";

/// Where a new or pasted tag goes.
#[derive(Clone)]
pub enum Place {
    Before(Vec<usize>),
    After(Vec<usize>),
    /// The end of the main timeline.
    End,
}

pub enum Ask {
    Linkage(u16),
    ReplaceWith(Vec<usize>),
    ReplaceReferences(u16),
    Object(Place),
    RemoveObject(Place),
    Label(Place),
    Raw(Vec<usize>),
}

/// A small window asking for one value.
pub struct Prompt {
    pub doc: usize,
    pub ask: Ask,
    pub text: String,
    pub error: String,
}

impl Ask {
    fn words(&self) -> (&'static str, &'static str) {
        match self {
            Ask::Linkage(_) => ("Set AS linkage", "Class name the character is exported as (empty removes it):"),
            Ask::ReplaceWith(_) => ("Replace with other character tag", "Character id to copy the content from:"),
            Ask::ReplaceReferences(_) => ("Replace references", "Character id that should be used instead:"),
            Ask::Object(_) => ("New PlaceObject2", "character id, depth, x, y  (x and y in pixels):"),
            Ask::RemoveObject(_) => ("New RemoveObject2", "Depth to clear:"),
            Ask::Label(_) => ("New FrameLabel", "Frame name:"),
            Ask::Raw(_) => ("Raw edit", "Bytes of the tag body, in hexadecimal:"),
        }
    }
}

fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if digits.len() % 2 != 0 {
        return Err("there is half a byte left over".into());
    }
    digits.chunks(2).map(|c| std::str::from_utf8(c).ok().and_then(|c| u8::from_str_radix(c, 16).ok()).ok_or_else(|| "only 0-9 and a-f are allowed".to_string())).collect()
}

fn number(text: &str) -> Result<u16, String> {
    text.trim().parse().map_err(|_| format!("`{}` is not a character id or depth", text.trim()))
}

fn put(movie: &mut Movie, place: &Place, tags: Vec<Tag>) -> Result<Vec<usize>, String> {
    let inside = matches!(place, Place::Before(p) | Place::After(p) if p.len() > 1);
    if inside && tags.iter().any(|t| defines(t).is_some() || matches!(t.code, 56 | 59)) {
        return Err("a sprite's timeline cannot hold character definitions; paste on the main timeline".into());
    }
    match place {
        Place::Before(p) => movie.insert(p, false, tags),
        Place::After(p) => movie.insert(p, true, tags),
        Place::End => Ok(vec![movie.append(tags)]),
    }
}

impl App {
    pub(crate) fn path_of(&self, s: Selection) -> Option<Vec<usize>> {
        match &self.docs.get(s.doc)?.nodes.get(s.node)?.kind {
            Kind::Tag(path) => Some(path.clone()),
            _ => None,
        }
    }

    /// Applies a change and selects the tag it returns.
    fn apply(&mut self, i: usize, what: &str, change: impl FnOnce(&mut Movie) -> Result<Option<Vec<usize>>, String>) -> Result<(), String> {
        let selected = self.selected.filter(|s| s.doc == i).and_then(|s| self.path_of(s));
        let target = selected.as_ref().and_then(|p| self.docs[i].tag(p)).map(|t| self.docs[i].tag_label(t));
        let label = match target {
            Some(t) if !what.contains(&t) => format!("{what} - {t}"),
            _ => what.to_string(),
        };
        let shown = self.docs[i].edit_as(&label, change);
        match shown {
            Ok(shown) => {
                self.after_edit(i, shown.or(selected));
                self.say(format!("{what}. Ctrl+Z undoes it; Save keeps it."));
                Ok(())
            }
            Err(e) => {
                self.fail(format!("{what} failed: {e}"));
                Err(e)
            }
        }
    }

    /// Selection and caches after the tags changed.
    pub(crate) fn after_edit(&mut self, i: usize, show: Option<Vec<usize>>) {
        self.scripts = Default::default();
        let node = show.and_then(|p| self.docs[i].node_of(&p)).unwrap_or(0);
        self.docs[i].open_parents(node);
        self.selected = Some(Selection { doc: i, node });
        self.link();
    }

    pub(crate) fn undo(&mut self, i: usize, redo: bool) {
        let path = self.selected.filter(|s| s.doc == i).and_then(|s| self.path_of(s));
        match self.docs[i].undo(redo) {
            Ok(Some(label)) => {
                self.after_edit(i, path);
                self.say(format!("{} {}", if redo { "Redone:" } else { "Undone:" }, label));
            }
            Ok(None) => self.say(if redo { "Nothing to redo" } else { "Nothing to undo" }),
            Err(e) => self.fail(e),
        }
    }

    pub(crate) fn set_tag_list(&mut self, on: bool) {
        let paths: Vec<Option<Vec<usize>>> = (0..self.docs.len()).map(|i| self.selected.filter(|s| s.doc == i).and_then(|s| self.path_of(s))).collect();
        let current = self.current();
        for doc in &mut self.docs {
            doc.tag_list = on;
            doc.refresh();
        }
        self.tag_list = on;
        if let Some(i) = current {
            let node = paths[i].as_ref().and_then(|p| self.docs[i].node_of(p)).unwrap_or(0);
            self.docs[i].open_parents(node);
            self.selected = Some(Selection { doc: i, node });
            self.scroll_tree = true;
        }
    }

    fn add_tag(&mut self, i: usize, kind: NewTag, place: Place) {
        let ask = match kind {
            NewTag::Place => Some(Ask::Object(place.clone())),
            NewTag::Remove => Some(Ask::RemoveObject(place.clone())),
            NewTag::FrameLabel => Some(Ask::Label(place.clone())),
            _ => None,
        };
        if let Some(ask) = ask {
            let text = if matches!(ask, Ask::Object(_)) { "1, 1, 0, 0".into() } else { String::new() };
            self.prompt = Some(Prompt { doc: i, ask, text, error: String::new() });
            return;
        }
        if kind == NewTag::Font {
            let Some(file) = crate::ui::font_dialog("New font from") else { return };
            let ttf = match std::fs::read(&file) {
                Ok(data) => data,
                Err(e) => return self.fail(e.to_string()),
            };
            let _ = self.apply(i, "Font added", |m| {
                let tag = font_tag(free_id(&m.tags)?, &ttf, "")?;
                put(m, &place, vec![tag]).map(Some)
            });
            return;
        }
        let svg = if kind == NewTag::ShapeFromSvg {
            let Some(file) = rfd::FileDialog::new().add_filter("SVG drawing", &["svg"]).set_title("New shape from").pick_file() else { return };
            match std::fs::read_to_string(&file) {
                Ok(text) => text,
                Err(e) => return self.fail(e.to_string()),
            }
        } else {
            SQUARE.to_string()
        };
        let _ = self.apply(i, "Tag added", |m| {
            let id = free_id(&m.tags)?;
            let tag = match kind {
                NewTag::Shape | NewTag::ShapeFromSvg => shape_tag(id, &svg)?,
                NewTag::Sprite => sprite_tag(id),
                NewTag::ShowFrame => new_tag(1, Vec::new()),
                // One zero byte is the End instruction.
                _ => new_tag(12, vec![0]),
            };
            put(m, &place, vec![tag]).map(Some)
        });
    }

    pub(crate) fn run(&mut self, ctx: &egui::Context, s: Selection, command: Command) {
        let i = s.doc;
        let path = self.path_of(s);
        let tag = path.as_ref().and_then(|p| self.docs[i].movie.tag_ref(p));
        let id = tag.and_then(defines);
        match command {
            Command::ExpandAll => tree::set_open(&mut self.docs[i], s.node, true),
            Command::CollapseAll => {
                tree::set_open(&mut self.docs[i], s.node, false);
                self.docs[i].nodes[0].open = true;
            }
            Command::TagList => {
                self.select(s);
                self.set_tag_list(true);
            }
            Command::Hex => {
                self.select(s);
                self.hex = true;
            }
            Command::Export => self.export(s),
            Command::Undo => self.undo(i, false),
            Command::Redo => self.undo(i, true),
            Command::Close => self.close(i),
            Command::Jump(target) => {
                self.select(s);
                self.jump(target);
            }
            Command::Paste(after) => {
                let place = match (path, after) {
                    (Some(p), true) => Place::After(p),
                    (Some(p), false) => Place::Before(p),
                    (None, _) => Place::End,
                };
                let tags = self.clipboard.clone();
                let _ = self.apply(i, "Pasted", |m| {
                    let tags = m.adopt(tags)?;
                    put(m, &place, tags).map(Some)
                });
            }
            Command::Append(kind) => self.add_tag(i, kind, Place::End),
            command => {
                // The rest act on one tag.
                let (Some(path), Some(tag)) = (path, tag.cloned()) else { return };
                match command {
                    Command::RawEdit => {
                        let mut body = tag.clone();
                        let mut bytes = Vec::new();
                        if body.code == 39 {
                            for child in &body.children {
                                child.write(&mut bytes);
                            }
                            body.body.extend(bytes);
                        }
                        let rows: Vec<String> = body.body.chunks(16).map(|r| r.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")).collect();
                        if body.body.len() > 64 << 10 {
                            return self.fail("this tag is too large to edit by hand");
                        }
                        self.prompt = Some(Prompt { doc: i, ask: Ask::Raw(path), text: rows.join("\n"), error: String::new() });
                    }
                    Command::Replace(bounds) => {
                        if let Some(id) = id {
                            self.replace_shape(i, id, bounds);
                        }
                    }
                    Command::ReplaceFont => {
                        if let Some(id) = id {
                            self.change_font(i, id, true, "");
                        }
                    }
                    Command::ReplaceWithTag => self.prompt = Some(Prompt { doc: i, ask: Ask::ReplaceWith(path), text: String::new(), error: String::new() }),
                    Command::ReplaceReferences => {
                        if let Some(id) = id {
                            self.prompt = Some(Prompt { doc: i, ask: Ask::ReplaceReferences(id), text: String::new(), error: String::new() });
                        }
                    }
                    Command::Linkage => {
                        if let Some(id) = id {
                            let text = self.docs[i].movie.linkage(id);
                            self.prompt = Some(Prompt { doc: i, ask: Ask::Linkage(id), text, error: String::new() });
                        }
                    }
                    Command::Remove => {
                        let _ = self.apply(i, "Removed", |m| m.remove(&path).map(|()| None));
                    }
                    Command::RemoveDependents => {
                        let before = self.docs[i].movie.tag_count();
                        if self.apply(i, "Removed", |m| m.remove_with_dependents(&path).map(|_| None)).is_ok() {
                            let n = before - self.docs[i].movie.tag_count();
                            self.say(format!("Removed {n} tags: the tag and everything that used it. Ctrl+Z undoes it."));
                        }
                    }
                    Command::Add(kind, after) => self.add_tag(i, kind, if after { Place::After(path) } else { Place::Before(path) }),
                    Command::Clone => {
                        let _ = self.apply(i, "Cloned", |m| m.clone_tag(&path).map(Some));
                    }
                    Command::ConvertShape(code) => {
                        if let Some(id) = id {
                            let _ = self.apply(i, "Shape converted", |m| m.convert_shape(id, code).map(|_| None));
                        }
                    }
                    Command::Move(down) => {
                        let _ = self.apply(i, "Moved", |m| m.move_tag(&path, down).map(Some));
                    }
                    Command::Copy(deps) | Command::Cut(deps) => {
                        let movie = &self.docs[i].movie;
                        self.clipboard = if deps { movie.with_dependencies(&tag) } else { vec![tag.clone()] };
                        let n = self.clipboard.len();
                        // Cutting takes only the tag itself: what it needs may be shared.
                        if matches!(command, Command::Cut(_)) {
                            let _ = self.apply(i, "Cut to the tag clipboard", |m| m.remove(&path).map(|()| None));
                        } else {
                            self.say(format!("Copied {n} tag(s) to the tag clipboard"));
                        }
                    }
                    Command::CopyTo(other, deps) => {
                        let movie = &self.docs[i].movie;
                        let tags = if deps { movie.with_dependencies(&tag) } else { vec![tag] };
                        let n = tags.len();
                        let title = self.docs[other].title();
                        let result = self.docs[other].edit_as("Tags copied from another file", |m| {
                            let tags = m.adopt(tags)?;
                            put(m, &Place::End, tags)
                        });
                        match result {
                            Ok(_) => {
                                self.link();
                                self.selected = Some(Selection { doc: i, node: s.node });
                                self.say(format!("Copied {n} tag(s) to {title}"));
                            }
                            Err(e) => self.fail(format!("Not copied: {e}")),
                        }
                    }
                    _ => {}
                }
            }
        }
        ctx.request_repaint();
    }

    fn answer(&mut self, p: &Prompt) -> Result<(), String> {
        let (i, text) = (p.doc, p.text.trim().to_string());
        match &p.ask {
            Ask::Linkage(id) => {
                let id = *id;
                self.apply(i, "Linkage set", |m| m.set_linkage(id, &text).map(|()| None))
            }
            Ask::ReplaceWith(path) => {
                let other = number(&text)?;
                self.apply(i, "Character replaced", |m| m.replace_with(path, other).map(|()| None))
            }
            Ask::ReplaceReferences(from) => {
                let (from, to) = (*from, number(&text)?);
                if !self.docs[i].characters.contains_key(&to) {
                    return Err(format!("there is no character {to}"));
                }
                self.apply(i, "References replaced", |m| match m.replace_references(from, to) {
                    0 => Err(format!("nothing uses character {from}")),
                    _ => Ok(None),
                })
            }
            Ask::Object(place) => {
                let v: Vec<&str> = text.split(',').map(str::trim).collect();
                let &[id, depth, x, y] = v.as_slice() else { return Err("give four values, separated by commas".into()) };
                let (id, depth) = (number(id)?, number(depth)?);
                if !self.docs[i].characters.contains_key(&id) {
                    return Err(format!("there is no character {id} in this file"));
                }
                let coordinate = |v: &str| v.parse::<f64>().map_err(|_| format!("`{v}` is not a number"));
                let tag = place_tag(id, depth, coordinate(x)?, coordinate(y)?);
                self.apply(i, "Tag added", |m| put(m, place, vec![tag]).map(Some))
            }
            Ask::RemoveObject(place) => {
                let tag = new_tag(28, number(&text)?.to_le_bytes().to_vec());
                self.apply(i, "Tag added", |m| put(m, place, vec![tag]).map(Some))
            }
            Ask::Label(place) => {
                if text.is_empty() {
                    return Err("type a name".into());
                }
                let mut body = text.into_bytes();
                body.push(0);
                let tag = new_tag(43, body);
                self.apply(i, "Tag added", |m| put(m, place, vec![tag]).map(Some))
            }
            Ask::Raw(path) => {
                let body = parse_hex(&text)?;
                self.apply(i, "Tag edited", |m| m.set_body(path, body).map(|()| None))
            }
        }
    }

    pub(crate) fn prompt_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.prompt.take() else { return };
        if p.doc >= self.docs.len() {
            return;
        }
        let (title, label) = p.ask.words();
        let raw = matches!(p.ask, Ask::Raw(_));
        let (mut open, mut ok, mut cancel) = (true, false, false);
        egui::Window::new(title).id(egui::Id::new("prompt")).open(&mut open).collapsible(false).resizable(raw).default_width(420.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(label);
            if raw {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut p.text).code_editor().desired_width(f32::INFINITY).desired_rows(12));
                });
            } else {
                let r = ui.add(egui::TextEdit::singleline(&mut p.text).desired_width(f32::INFINITY));
                ok = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if !ok {
                    r.request_focus();
                }
            }
            if !p.error.is_empty() {
                ui.colored_label(egui::Color32::from_rgb(160, 0, 0), &p.error);
            }
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if ok {
            match self.answer(&p) {
                Ok(()) => return,
                Err(e) => p.error = e,
            }
        }
        if open && !cancel {
            self.prompt = Some(p);
        }
    }

    /// Delete, undo and cut, when no text box is being typed in.
    pub(crate) fn editing_keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) || self.prompt.is_some() {
            return;
        }
        let Some(s) = self.selected else { return };
        use egui::{Key, Modifiers};
        let command = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::SHIFT, Key::Delete) {
                Some(Command::RemoveDependents)
            } else if i.consume_key(Modifiers::NONE, Key::Delete) {
                Some(Command::Remove)
            } else if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y) {
                Some(Command::Redo)
            } else if i.consume_key(Modifiers::COMMAND, Key::Z) {
                Some(Command::Undo)
            } else if i.events.contains(&egui::Event::Cut) {
                Some(Command::Cut(i.modifiers.shift))
            } else {
                None
            }
        });
        if let Some(c) = command {
            self.run(ctx, s, c);
        }
    }
}
