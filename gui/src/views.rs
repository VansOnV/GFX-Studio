//! Right-hand side: previews, thumbnails, header, parameters and hex dump.
use crate::doc::{self, Doc, Folder, Kind, SHAPES};
use crate::render::Renderer;
use crate::theme::{self, Icons};
use crate::points::PointEdit;
use crate::transform::Transform;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui};
use gfx_studio::info::{self, character_id, u16_at};
use gfx_studio::{display, font, shape, svg, Movie, Tag};
use std::collections::HashMap;

pub enum Request {
    /// Change a font's glyphs from a file: id, whether to replace, extra characters.
    Font(u16, bool, String),
    None,
    Select(usize),
    Replace(u16, bool),
    Snapshot(u16),
    Jump(u16),
    Transform(u16, [f64; 6]),
    MovePoints(u16, Vec<(gfx_studio::shape::PointKey, (i32, i32))>),
    Error(String),
}

#[derive(Default)]
pub struct View {
    /// Selection the zoom and frame belong to.
    owner: Option<(usize, usize)>,
    pub zoom: f32,
    fit: bool,
    pan: egui::Vec2,
    pub frame: usize,
    playing: bool,
    looping: bool,
    clock: f64,
    grid: bool,
    backdrop: u8,
    picture: Option<(PictureKey, TextureHandle, [f64; 4])>,
    thumbs: HashMap<(usize, u16, u64), Option<TextureHandle>>,
    stale: u64,
    transform: Option<Transform>,
    points: Option<PointEdit>,
}

type PictureKey = (usize, u16, bool, usize, u32, u64);

/// SVG of a character and the box it covers, in movie pixels.
pub fn character_svg(doc: &Doc, id: Option<u16>, frame: usize, library: Option<&Movie>) -> Result<(String, [f64; 4]), String> {
    if let Some(tag) = id.and_then(|id| doc.character(id)) {
        if SHAPES.contains(&tag.code) {
            let s = shape::parse(tag.code, &tag.body)?;
            let b = s.bounds;
            let v = [f64::from(b.x0) / 20.0, f64::from(b.y0) / 20.0, f64::from(b.x1 - b.x0) / 20.0, f64::from(b.y1 - b.y0) / 20.0];
            return Ok((svg::export(&s), v));
        }
        if tag.code == 1009 {
            let id = character_id(tag).unwrap_or(0);
            let (w, h) = (u16_at(&tag.body, 6).unwrap_or(1), u16_at(&tag.body, 8).unwrap_or(1));
            if !doc.textures.contains_key(&id) {
                // Like FFDec, a texture that is not loaded shows as a red square.
                let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ff0000\"/></svg>");
                return Ok((svg, [0.0, 0.0, f64::from(w), f64::from(h)]));
            }
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><image width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" href=\"tex{id}\"/></svg>");
            return Ok((svg, [0.0, 0.0, f64::from(w), f64::from(h)]));
        }
    }
    let p = doc.movie.preview(id, frame, library)?;
    Ok((p.svg, p.view))
}

/// Moves a picture onto whole screen pixels; between them it looks blurred.
fn snap(area: Rect, ppp: f32) -> Rect {
    let min = pos2((area.min.x * ppp).round() / ppp, (area.min.y * ppp).round() / ppp);
    Rect::from_min_size(min, area.size())
}

fn frame_count(tags: &[Tag]) -> usize {
    tags.iter().filter(|t| t.code == 1).count().max(1)
}

fn frame_rate(movie: &Movie) -> f32 {
    let p = movie.header.len().saturating_sub(4);
    u16_at(&movie.header, p).map_or(30.0, |v| f32::from(v) / 256.0).max(1.0)
}

fn backdrop(n: u8) -> Color32 {
    [theme::bg(), Color32::WHITE, theme::rgb(0x808080), theme::rgb(0x202020)][usize::from(n % 4)]
}

pub struct Context<'a> {
    pub icons: &'a Icons,
    pub renderer: &'a Renderer,
    pub library: Option<&'a Movie>,
    pub doc: &'a Doc,
    pub doc_index: usize,
    pub node: usize,
    /// Bumped whenever the file or the textures change.
    pub generation: u64,
}

impl View {
    fn follow(&mut self, c: &Context, start_frame: usize, playing: bool) {
        if self.owner != Some((c.doc_index, c.node)) {
            self.owner = Some((c.doc_index, c.node));
            self.zoom = 1.0;
            self.fit = true;
            self.pan = egui::Vec2::ZERO;
            self.frame = start_frame;
            self.playing = playing;
            self.looping = true;
            self.transform = None;
            self.points = None;
        }
    }

    fn zoom_by(&mut self, factor: f32) {
        self.fit = false;
        self.zoom = (self.zoom * factor).clamp(0.05, 64.0);
    }

    /// Draws character `id` (none: main timeline) with pan and zoom.
    fn canvas(&mut self, ui: &mut Ui, c: &Context, id: Option<u16>) {
        let (rect, r) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, backdrop(self.backdrop));
        if r.dragged() && self.transform.is_none() && !self.points.as_ref().is_some_and(PointEdit::holding) {
            self.pan += r.drag_delta();
        }
        if r.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.zoom_by((scroll / 200.0).exp());
            }
        }
        let ppp = ui.ctx().pixels_per_point();
        let key: PictureKey = (c.doc_index, id.unwrap_or(0), id.is_none(), self.frame, self.zoom.to_bits(), c.generation);
        if self.picture.as_ref().map(|p| p.0) != Some(key) {
            match character_svg(c.doc, id, self.frame, c.library) {
                Ok((svg, view)) => {
                    if self.fit {
                        let room = ((rect.width() - 20.0) / view[2] as f32).min((rect.height() - 30.0) / view[3] as f32);
                        self.zoom = room.clamp(0.05, 1.0);
                        self.fit = false;
                    }
                    let key = (key.0, key.1, key.2, key.3, self.zoom.to_bits(), key.5);
                    self.picture = c.renderer.render(&svg, &c.doc.textures, self.zoom * ppp, 4096).map(|image| {
                        (key, ui.ctx().load_texture("preview", image, TextureOptions::LINEAR), view)
                    });
                }
                Err(e) => {
                    self.picture = None;
                    painter.text(rect.center(), Align2::CENTER_CENTER, e, theme::font(13.0), theme::blue_text());
                }
            }
        }
        let mut origin = rect.center() + self.pan;
        if let Some((_, texture, view)) = &self.picture {
            let size = vec2(view[2] as f32, view[3] as f32) * self.zoom;
            // One picture pixel per screen pixel, unless it had to be rendered smaller.
            let pixels = texture.size_vec2() / ppp;
            let size = if (pixels - size).abs().max_elem() <= 2.0 { pixels } else { size };
            let area = snap(Rect::from_center_size(rect.center() + self.pan, size), ppp);
            origin = area.min - vec2(view[0] as f32, view[1] as f32) * self.zoom;
            match &mut self.transform {
                Some(t) => t.show(ui, &r, &painter, origin, self.zoom, *view, texture.id()),
                None => {
                    let tint = if self.points.is_some() { Color32::from_white_alpha(110) } else { Color32::WHITE };
                    painter.image(texture.id(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
                    if let Some(p) = &mut self.points {
                        p.show(ui, &r, &painter, origin, self.zoom);
                    }
                }
            }
        }
        if self.grid {
            let step = 20.0 * self.zoom.max(0.25);
            let line = Stroke::new(1.0, Color32::from_black_alpha(30));
            let mut x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
            while x < rect.right() {
                painter.vline(x, rect.y_range(), line);
                x += step;
            }
            let mut y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
            while y < rect.bottom() {
                painter.hline(rect.x_range(), y, line);
                y += step;
            }
        }
        if let Some(p) = r.hover_pos() {
            let at = (p - origin) / self.zoom;
            painter.text(rect.min + vec2(3.0, 3.0), Align2::LEFT_TOP, format!("[{:.1};{:.1}] : -", at.x, at.y), theme::font(12.0), theme::blue_text());
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, c: &Context, id: Option<u16>, request: &mut Request) {
        ui.horizontal(|ui| {
            theme::tool_button(ui, c.icons, "show16", "Preview", true, true);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::tool_button(ui, c.icons, "snapshot16", "Save picture as PNG", false, id.is_some()).clicked() {
                    *request = Request::Snapshot(id.unwrap_or(0));
                }
                if theme::tool_button(ui, c.icons, "color16", "Background colour", false, true).clicked() {
                    self.backdrop = (self.backdrop + 1) % 4;
                }
                ui.add_space(8.0);
                if theme::tool_button(ui, c.icons, "grid16", "Grid", self.grid, true).clicked() {
                    self.grid = !self.grid;
                }
                theme::tool_button(ui, c.icons, "ruler16", "Ruler", false, false);
                if theme::tool_button(ui, c.icons, "zoomfit16", "Zoom to fit", false, true).clicked() {
                    self.fit = true;
                    self.pan = egui::Vec2::ZERO;
                    self.picture = None;
                }
                if theme::tool_button(ui, c.icons, "zoomnone16", "Actual size", false, true).clicked() {
                    self.fit = false;
                    self.zoom = 1.0;
                    self.pan = egui::Vec2::ZERO;
                }
                if theme::tool_button(ui, c.icons, "zoomout16", "Zoom out", false, true).clicked() {
                    self.zoom_by(0.8);
                }
                if theme::tool_button(ui, c.icons, "zoomin16", "Zoom in", false, true).clicked() {
                    self.zoom_by(1.25);
                }
                ui.label(format!("{:.0}%", self.zoom * 100.0));
            });
        });
    }

    fn timeline(&mut self, ui: &mut Ui, c: &Context, frames: usize) {
        let fps = frame_rate(&c.doc.movie);
        let last = frames - 1;
        self.frame = self.frame.min(last);
        let now = ui.input(|i| i.time);
        if self.playing {
            let step = f64::from(1.0 / fps);
            if now - self.clock >= step {
                self.clock = now;
                if self.frame < last {
                    self.frame += 1;
                } else if self.looping {
                    self.frame = 0;
                } else {
                    self.playing = false;
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(step));
        }
        let (bar, r) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click_and_drag());
        theme::gradient(ui, bar, &[(0.0, theme::rgb(0xbfe3fd)), (1.0, theme::rgb(0x6fc0fd))]);
        let done = bar.width() * (self.frame as f32 + 1.0) / frames as f32;
        theme::gradient(ui, Rect::from_min_size(bar.min, vec2(done, bar.height())), &[(0.0, theme::rgb(0xfee3b0)), (1.0, theme::rgb(0xfdbd63))]);
        ui.painter().rect_stroke(bar, 0.0, Stroke::new(1.0, theme::edge()));
        if let Some(p) = r.interact_pointer_pos() {
            self.playing = false;
            self.frame = (((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * last as f32).round() as usize;
        }
        let clock = |n: usize| {
            let t = n as f32 / fps;
            format!("({:02}:{:05.2})", (t / 60.0) as u32, t % 60.0)
        };
        ui.horizontal(|ui| {
            if theme::tool_button(ui, c.icons, "prevframe16", "Previous frame", false, true).clicked() {
                self.playing = false;
                self.frame = self.frame.saturating_sub(1);
            }
            ui.add_sized(vec2(34.0, 20.0), egui::Label::new(format!("{}", self.frame + 1)));
            if theme::tool_button(ui, c.icons, "nextframe16", "Next frame", false, true).clicked() {
                self.playing = false;
                self.frame = (self.frame + 1).min(last);
            }
            ui.label(clock(self.frame + 1));
            ui.add_space((ui.available_width() / 2.0 - 120.0).max(8.0));
            let play = if self.playing { ("pause16", "Pause") } else { ("play16", "Play") };
            if theme::tool_button(ui, c.icons, play.0, play.1, false, true).clicked() {
                self.playing = !self.playing;
            }
            if theme::tool_button(ui, c.icons, "stop16", "Stop", false, true).clicked() {
                self.playing = false;
                self.frame = 0;
            }
            if theme::tool_button(ui, c.icons, "loopon16", "Loop", self.looping, true).clicked() {
                self.looping = !self.looping;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("{frames} {}", clock(frames)));
            });
        });
    }

    /// Preview of one character, a timeline frame, or the whole movie.
    pub fn preview(&mut self, ui: &mut Ui, c: &Context, id: Option<u16>, start_frame: usize) -> Request {
        let mut request = Request::None;
        let tag = id.and_then(|id| c.doc.character(id));
        let code = tag.map(|t| t.code);
        let frames = match tag {
            Some(t) if t.code == 39 => frame_count(&t.children),
            None => frame_count(&c.doc.movie.tags),
            _ => 1,
        };
        self.follow(c, start_frame, frames > 1 && code == Some(39) && start_frame == 0);
        let is_shape = code.is_some_and(|x| SHAPES.contains(&x));
        if is_shape || matches!(code, Some(11 | 33 | 37 | 1005)) {
            let width = (ui.available_width() * 0.3).clamp(220.0, 420.0);
            egui::SidePanel::right("side").resizable(true).default_width(width).width_range(180.0..=width * 1.8).show_inside(ui, |ui| {
                if let Some(t) = tag {
                    side_panel(ui, c, t, &mut request);
                }
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::none()).show_inside(ui, |ui| {
            theme::panel_header(ui, "SWF preview (Internal viewer)");
            egui::TopBottomPanel::bottom("controls").show_separator_line(false).show_inside(ui, |ui| {
                self.toolbar(ui, c, id, &mut request);
                if frames > 1 {
                    self.timeline(ui, c, frames);
                }
                if let Some(p) = &mut self.points {
                    if let Some(apply) = p.bar(ui) {
                        if apply {
                            request = Request::MovePoints(p.id, p.moves());
                        }
                        self.points = None;
                    }
                    return;
                }
                if let Some(t) = &mut self.transform {
                    let size = self.picture.as_ref().map_or([1.0, 1.0], |p| [p.2[2], p.2[3]]);
                    if let Some(apply) = t.bar(ui, size) {
                        let bounds = self.picture.as_ref().map(|p| p.2);
                        if let Some(b) = bounds.filter(|_| apply) {
                            request = Request::Transform(t.id, t.matrix(b));
                        }
                        self.transform = None;
                    }
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    let widths = if is_shape { 620.0 } else { 330.0 };
                    ui.add_space(((ui.available_width() - widths) / 2.0).max(0.0));
                    if is_shape {
                        if theme::text_button(ui, c.icons, "transformmove16", "Transform", true).clicked() {
                            self.transform = id.map(Transform::new);
                        }
                        if theme::text_button(ui, c.icons, "pointsedit16", "Edit points", true).clicked() {
                            match id.map(|id| PointEdit::new(id, &c.doc.movie)) {
                                Some(Ok(p)) => self.points = Some(p),
                                Some(Err(e)) => request = Request::Error(e),
                                None => {}
                            }
                        }
                        if theme::text_button(ui, c.icons, "replace16", "Replace...", true).clicked() {
                            request = Request::Replace(id.unwrap_or(0), false);
                        }
                        if theme::text_button(ui, c.icons, "importshapeupdatebounds16", "Replace - update bounds...", true).clicked() {
                            request = Request::Replace(id.unwrap_or(0), true);
                        }
                                    } else if code == Some(39) {
                        if theme::text_button(ui, c.icons, "transformmove16", "Transform", true).clicked() {
                            self.transform = id.map(Transform::new);
                        }
                                    }
                });
            });
            self.canvas(ui, c, id);
        });
        request
    }

    /// Grid of everything in a folder, a few pictures drawn per frame.
    pub fn folder(&mut self, ui: &mut Ui, c: &Context, folder: Folder) -> Request {
        if self.stale != c.generation {
            self.stale = c.generation;
            self.thumbs.clear();
        }
        let mut request = Request::None;
        let kids = &c.doc.nodes[c.node].kids;
        let cell = vec2(160.0, 180.0);
        let columns = ((ui.available_width() - 16.0) / cell.x).floor().max(1.0) as usize;
        let rows = kids.len().div_ceil(columns);
        let mut budget = 4;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("folder", c.doc_index, c.node)).show_rows(ui, cell.y, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    for &n in kids.iter().skip(row * columns).take(columns) {
                        let (rect, r) = ui.allocate_exact_size(cell, Sense::click());
                        let line = Stroke::new(1.0, theme::rgb(0x8f8a80));
                        if r.hovered() {
                            ui.painter().rect_filled(rect, 0.0, theme::select());
                        }
                        ui.painter().rect_stroke(rect, 0.0, line);
                        ui.painter().hline(rect.x_range(), rect.bottom() - 25.0, line);
                        let node = &c.doc.nodes[n];
                        let (id, frame) = match &node.kind {
                            Kind::Tag(path) => (c.doc.tag(path).and_then(character_id), 0),
                            Kind::Frame(id, f) => (*id, *f),
                            _ => (None, 0),
                        };
                        let picture = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 25.0)).shrink(5.0);
                        let icons_only = matches!(folder, Folder::Others | Folder::Scripts);
                        if !icons_only {
                            let key = (c.doc_index, id.unwrap_or(frame as u16), c.generation);
                            if !self.thumbs.contains_key(&key) {
                                if budget > 0 {
                                    budget -= 1;
                                    let made = character_svg(c.doc, id, frame, c.library).ok().and_then(|(svg, view)| {
                                        let fit = (picture.width() / view[2] as f32).min(picture.height() / view[3] as f32);
                                        let scale = if folder == Folder::Fonts { fit } else { fit.min(1.0) };
                                        c.renderer.render(&svg, &c.doc.textures, scale * ui.ctx().pixels_per_point(), 512)
                                    });
                                    let made = made.map(|i| ui.ctx().load_texture("thumb", i, TextureOptions::LINEAR));
                                    self.thumbs.insert(key, made);
                                } else {
                                    ui.ctx().request_repaint();
                                }
                            }
                            if let Some(Some(t)) = self.thumbs.get(&key) {
                                let size = t.size_vec2() / ui.ctx().pixels_per_point();
                                let area = snap(Rect::from_center_size(picture.center(), size), ui.ctx().pixels_per_point());
                                ui.painter().image(t.id(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                        } else {
                            c.icons.paint(ui, node.icon, picture.center(), 32.0, true);
                        }
                        let short = match (&node.kind, id) {
                            (Kind::Tag(path), Some(id)) if folder != Folder::Scripts => c.doc.tag(path).map_or_else(String::new, |t| format!("{} ({id})", gfx_studio::info::tag_name(t.code))),
                            _ => node.label.clone(),
                        };
                        theme::label(ui, pos2(rect.left() + 5.0, rect.bottom() - 9.0), Align2::LEFT_CENTER, &short, 11.0, theme::text());
                        if r.clicked() {
                            request = Request::Select(n);
                        }
                    }
                });
            }
        });
        request
    }
}

fn field(ui: &mut Ui, name: &str, value: impl std::fmt::Display) {
    ui.label(if name.is_empty() { String::new() } else { format!("{name}:") });
    ui.add(egui::Label::new(value.to_string()).wrap().selectable(true));
    ui.end_row();
}

pub fn header(ui: &mut Ui, c: &Context) {
    let m = &c.doc.movie;
    let data = &m.header;
    // The stage rectangle is bit-packed: a 5-bit width, then four signed fields.
    let bit = |i: usize| u32::from(data.get(i / 8).is_some_and(|b| b >> (7 - i % 8) & 1 == 1));
    let take = |from: usize, n: usize| (from..from + n).fold(0u32, |v, i| v << 1 | bit(i));
    let n = take(0, 5) as usize;
    let signed = |k: usize| {
        let v = take(5 + k * n, n) as i64;
        if n > 0 && v >= 1 << (n - 1) { v - (1 << n) } else { v }
    };
    let (x0, x1, y0, y1) = (signed(0), signed(1), signed(2), signed(3));
    let count = u16_at(data, data.len().saturating_sub(2)).unwrap_or(0);
    egui::Grid::new("header").num_columns(2).spacing([24.0, 14.0]).show(ui, |ui| {
        field(ui, "Signature", String::from_utf8_lossy(&m.signature));
        field(ui, "Compression", if m.compressed() { "ZLib" } else { "No compression" });
        field(ui, "SWF Version", m.version);
        field(ui, "Harman encrypted", "no");
        field(ui, "GFX", if m.signature.ends_with(b"X") || m.signature == *b"GFX" { "yes" } else { "no" });
        field(ui, "File size", m.declared_len);
        field(ui, "Frame rate", format!("{:.1}", frame_rate(m)));
        field(ui, "Frame count", count);
        field(ui, "Display rect", format!("{x0},{y0} => {x1},{y1} twips"));
        field(ui, "", format!("{},{} => {},{} pixels", x0 / 20, y0 / 20, x1 / 20, y1 / 20));
    });
}

/// Attributes of a shape, settings of a text field, or facts about a font.
fn side_panel(ui: &mut Ui, c: &Context, tag: &Tag, request: &mut Request) {
    let edit = |ui: &mut Ui| {
        egui::TopBottomPanel::bottom("side_edit").show_separator_line(false).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() / 2.0 - 30.0).max(0.0));
                theme::text_button(ui, c.icons, "edit16", "Edit", false);
            });
        });
    };
    if SHAPES.contains(&tag.code) {
        theme::panel_header(ui, "Attributes");
        edit(ui);
        white(ui, |ui| {
            let Ok(s) = shape::parse(tag.code, &tag.body) else {
                ui.label("This shape could not be read.");
                return;
            };
            ui.label(format!("shapeId : UI16 = {}", s.id));
            egui::CollapsingHeader::new("shapeBounds : RECT").show(ui, |ui| {
                for (name, v) in [("Xmin", s.bounds.x0), ("Xmax", s.bounds.x1), ("Ymin", s.bounds.y0), ("Ymax", s.bounds.y1)] {
                    ui.label(format!("{name} : SB = {v}"));
                }
            });
            egui::CollapsingHeader::new("shapes : SHAPEWITHSTYLE").show(ui, |ui| {
                for (n, layer) in s.layers.iter().enumerate() {
                    egui::CollapsingHeader::new(format!("style group {n}")).show(ui, |ui| {
                        ui.label(format!("fillStyles : {}", layer.fills.len()));
                        for f in &layer.fills {
                            match f {
                                shape::Fill::Solid(rgba) => ui.label(format!("  solid {rgba:?}")),
                                shape::Fill::Gradient { stops, .. } => ui.label(format!("  gradient, {} stops", stops.len())),
                                shape::Fill::Bitmap { id, .. } => {
                                    let link = ui.link(format!("  bitmap, image {id}"));
                                    if link.clicked() {
                                        *request = Request::Jump(*id);
                                    }
                                    link
                                }
                            };
                        }
                        ui.label(format!("lineStyles : {}", layer.lines.len()));
                        ui.label(format!("edges : {}", layer.edges.len()));
                    });
                }
            });
            ui.label(format!("forceWriteAsLong : boolean = {}", tag.long));
        });
    } else if matches!(tag.code, 11 | 33) {
        theme::panel_header(ui, "Text");
        edit(ui);
        let fonts = |id| c.doc.movie.font(id, c.library);
        let text = display::static_text_params(tag.code, &tag.body, &fonts).unwrap_or_else(|e| e);
        crate::script::code(ui, "text", &text, None, true, None);
    } else if tag.code == 37 {
        theme::panel_header(ui, "Parameters");
        edit(ui);
        let text = match display::text_params(&tag.body) {
            Ok((params, text)) => {
                let lines: Vec<String> = params.iter().map(|(k, v)| format!("{k} {v}")).collect();
                format!("[\n{}\n]{text}", lines.join("\n"))
            }
            Err(e) => e,
        };
        crate::script::code(ui, "text", &text, None, true, None);
    } else {
        theme::panel_header(ui, "Parameters");
        match font::parse(&tag.body) {
            Ok(f) => {
                if let Some(id) = character_id(tag) {
                    font_controls(ui, c, id, request);
                }
                let flags = tag.body.get(2 + f.name.len() + 1).copied().unwrap_or(0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("font").num_columns(2).spacing([10.0, 10.0]).show(ui, |ui| {
                        field(ui, "Font name", &f.name);
                        field(ui, "Is bold", if flags & 2 != 0 { "yes" } else { "no" });
                        field(ui, "Is italic", if flags & 1 != 0 { "yes" } else { "no" });
                        field(ui, "Ascent", f.ascent);
                        field(ui, "Descent", f.descent);
                        field(ui, "Leading", f.leading);
                        field(ui, "Glyphs", f.glyphs.len());
                    });
                    ui.add_space(8.0);
                    ui.label("Characters:");
                    let all: String = f.glyphs.iter().filter_map(|g| char::from_u32(u32::from(g.code))).collect();
                    ui.add(egui::Label::new(all).wrap().selectable(true));
                });
            }
            Err(e) => {
                ui.label(e);
            }
        }
    }
}

fn font_controls(ui: &mut Ui, c: &Context, id: u16, request: &mut Request) {
    egui::TopBottomPanel::bottom("font_edit").show_separator_line(false).show_inside(ui, |ui| {
        if theme::text_button(ui, c.icons, "replace16", "Replace font (TTF/OTF)...", true).clicked() {
            *request = Request::Font(id, true, String::new());
        }
        ui.add_space(4.0);
        // The characters typed so far stay with this font while the panel is closed.
        let key = egui::Id::new(("add_chars", id));
        let mut extra: String = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        ui.label("Characters to add:");
        ui.add(egui::TextEdit::singleline(&mut extra).desired_width(f32::INFINITY));
        ui.data_mut(|d| d.insert_temp(key, extra.clone()));
        if theme::text_button(ui, c.icons, "addtag16", "Embed from TTF/OTF...", !extra.is_empty()).clicked() {
            *request = Request::Font(id, false, extra);
        }
    });
}

/// A white scrolling box, the way Swing shows trees and tables.
fn white(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::none().fill(theme::surface()).stroke(Stroke::new(1.0, theme::edge())).inner_margin(4.0).show(ui, |ui| {
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, add);
    });
}

/// A tag's fields, with a button on each line that names a character.
pub fn details(ui: &mut Ui, c: &Context, fields: &[info::Field]) -> Request {
    let mut request = Request::None;
    theme::panel_header(ui, "Tag contents");
    egui::Frame::none().fill(theme::surface()).inner_margin(8.0).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 20.0, fields.len(), |ui, range| {
            for f in &fields[range] {
                ui.horizontal(|ui| {
                    ui.set_min_height(20.0);
                    ui.add_sized([130.0, 18.0], egui::Label::new(&f.name).halign(egui::Align::Min).truncate());
                    ui.add(egui::Label::new(&f.value).selectable(true).extend());
                    if let Some(id) = f.jump.filter(|id| c.doc.characters.contains_key(id)) {
                        if ui.small_button("Jump to character").clicked() {
                            request = Request::Jump(id);
                        }
                    }
                });
            }
        });
    });
    request
}

pub fn hex(ui: &mut Ui, c: &Context, path: Option<&[usize]>) {
    theme::panel_header(ui, "Hex dump");
    let bytes = match path.and_then(|p| c.doc.tag(p)) {
        Some(tag) => {
            let mut out = Vec::new();
            tag.write(&mut out);
            out
        }
        None => c.doc.movie.save(),
    };
    let lines = bytes.len().div_ceil(16);
    egui::Frame::none().fill(theme::surface()).show(ui, |ui| {
        egui::ScrollArea::both().auto_shrink([false, false]).show_rows(ui, 15.0, lines, |ui, range| {
            for i in range {
                let row = &bytes[i * 16..bytes.len().min(i * 16 + 16)];
                let hex: String = row.iter().map(|b| format!("{b:02x} ")).collect();
                let text: String = row.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
                ui.add(egui::Label::new(egui::RichText::new(format!("{:08x}  {hex:<48} {text}", i * 16)).font(theme::mono(12.0))).extend());
            }
        });
    });
}

pub fn has_font(doc: &Doc) -> bool {
    doc.movie.tags.iter().any(|t| doc::font_name(t).is_some())
}
