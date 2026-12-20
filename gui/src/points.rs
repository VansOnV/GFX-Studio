//! Moving the points of a shape on the preview.
use crate::theme;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Stroke, Ui};
use gfx_studio::shape::PointKey;
use gfx_studio::Movie;

pub struct PointEdit {
    pub id: u16,
    /// The point, where it was in twips, and where it is now in movie pixels.
    points: Vec<(PointKey, (i32, i32), Pos2)>,
    /// (layer, edge, from, control, to), as the shape had them.
    edges: Vec<(usize, usize, (i32, i32), Option<(i32, i32)>, (i32, i32))>,
    held: Option<usize>,
    armed: bool,
    last_hover: Option<Pos2>,
    pub snap: bool,
}

impl PointEdit {
    pub fn new(id: u16, movie: &Movie) -> Result<Self, String> {
        let points = movie.shape_points(id)?.into_iter().map(|(k, p)| (k, p, pos2(p.0 as f32 / 20.0, p.1 as f32 / 20.0))).collect();
        let edges = movie.shape_edges(id)?.into_iter().map(|(l, i, e)| (l, i, e.from, e.control, e.to)).collect();
        Ok(PointEdit { id, points, edges, held: None, armed: true, last_hover: None, snap: false })
    }

    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    fn now(&self, key: PointKey) -> Option<Pos2> {
        self.points.iter().find(|p| p.0 == key).map(|p| p.2)
    }

    /// What changed, in twips.
    pub fn moves(&self) -> Vec<(PointKey, (i32, i32))> {
        self.points.iter().filter_map(|&(k, old, now)| {
            let to = ((now.x * 20.0).round() as i32, (now.y * 20.0).round() as i32);
            (to != old).then_some((k, to))
        }).collect()
    }

    pub fn show(&mut self, ui: &Ui, r: &egui::Response, painter: &egui::Painter, origin: Pos2, zoom: f32) {
        let at = |p: Pos2| origin + p.to_vec2() * zoom;
        let hover_now = ui.input(|i| i.pointer.hover_pos());
        // Pressing is often already a few pixels into the drag by the time egui reports it, so start from where the pointer was resting.
        let pressed = r.is_pointer_button_down_on() || r.dragged();
        if r.drag_started() || (pressed && self.held.is_none() && self.armed) {
            let press = ui.input(|i| i.pointer.press_origin()).or(self.last_hover);
            if let Some(press) = press {
                self.held = self.points.iter().enumerate().map(|(i, p)| (i, at(p.2).distance(press))).filter(|(_, d)| *d <= 12.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
            }
            self.armed = false;
        }
        if !pressed {
            self.armed = true;
            self.last_hover = hover_now;
        }
        if let (Some(i), Some(p)) = (self.held, r.interact_pointer_pos()) {
            let mut m = (p - origin) / zoom;
            if self.snap || ui.input(|i| i.modifiers.shift) {
                m = vec2(m.x.round(), m.y.round());
            }
            self.points[i].2 = m.to_pos2();
        }
        if r.drag_stopped() {
            self.held = None;
        }
        // The outline as it is now.
        let anchor_now = |p: (i32, i32)| {
            self.now(PointKey::Anchor(p.0, p.1)).unwrap_or(pos2(p.0 as f32 / 20.0, p.1 as f32 / 20.0))
        };
        let line = Stroke::new(1.5, theme::accent());
        let guide = Stroke::new(1.0, theme::alpha(theme::accent(), 0.45));
        for &(l, i, from, control, to) in &self.edges {
            let (a, b) = (at(anchor_now(from)), at(anchor_now(to)));
            match control.and_then(|_| self.now(PointKey::Control(l, i))) {
                Some(c) => {
                    let c = at(c);
                    painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke([a, c, b], false, Color32::TRANSPARENT, line));
                    painter.line_segment([a, c], guide);
                    painter.line_segment([c, b], guide);
                }
                None => {
                    painter.line_segment([a, b], line);
                }
            }
        }
        let hover = ui.input(|i| i.pointer.hover_pos());
        for (n, &(key, _, now)) in self.points.iter().enumerate() {
            let c = at(now);
            let hot = self.held == Some(n) || (self.held.is_none() && hover.is_some_and(|h| h.distance(c) <= 9.0));
            let size = if hot { 4.5 } else { 3.5 };
            match key {
                PointKey::Anchor(..) => {
                    painter.rect(egui::Rect::from_center_size(c, vec2(size * 2.0, size * 2.0)), 1.0, if hot { theme::accent() } else { Color32::WHITE }, Stroke::new(1.0, Color32::BLACK));
                }
                PointKey::Control(..) => {
                    painter.circle(c, size, if hot { theme::accent() } else { Color32::from_rgb(120, 190, 255) }, Stroke::new(1.0, Color32::BLACK));
                }
            }
        }
    }

    /// Returns `Some(true)` to apply, `Some(false)` to cancel.
    pub fn bar(&mut self, ui: &mut Ui) -> Option<bool> {
        let mut done = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("Drag the white squares (corners) and blue dots (curve bends).");
            ui.checkbox(&mut self.snap, "Snap to whole pixels").on_hover_text("Holding Shift does the same");
            let n = self.moves().len();
            ui.label(format!("{n} point{} moved", if n == 1 { "" } else { "s" }));
            if ui.add_enabled(n > 0, egui::Button::new("✔ Apply")).clicked() {
                done = Some(true);
            }
            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = Some(false);
            }
        });
        done
    }
}
