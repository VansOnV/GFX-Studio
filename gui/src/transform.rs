//! Moving, scaling and turning a shape with handles on the preview.
use crate::theme;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2};

/// Which part of the box is being dragged. The pair is the handle's side on
/// each axis: -1, 0 or 1.
#[derive(Clone, Copy)]
enum Grip {
    Move,
    Scale(f32, f32),
    Turn,
}

pub struct Transform {
    pub id: u16,
    offset: Vec2,
    scale: Vec2,
    /// Degrees, clockwise.
    angle: f32,
    /// What is held, the values when it was picked up and where the pointer was.
    drag: Option<(Grip, Vec2, f32, Pos2)>,
}

const HANDLES: [(f32, f32); 8] = [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0), (-1.0, 0.0)];

impl Transform {
    pub fn new(id: u16) -> Self {
        Transform { id, offset: Vec2::ZERO, scale: vec2(1.0, 1.0), angle: 0.0, drag: None }
    }

    fn turn(&self, v: Vec2, angle: f32) -> Vec2 {
        let (s, c) = angle.to_radians().sin_cos();
        vec2(c * v.x - s * v.y, s * v.x + c * v.y)
    }

    /// The SVG-style matrix, in movie pixels, turning and scaling about the
    /// middle of `bounds`.
    pub fn matrix(&self, bounds: [f64; 4]) -> [f64; 6] {
        let (s, c) = f64::from(self.angle).to_radians().sin_cos();
        let (sx, sy) = (f64::from(self.scale.x), f64::from(self.scale.y));
        let (a, b, c1, d) = (c * sx, s * sx, -s * sy, c * sy);
        let (px, py) = (bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0);
        let x = px + f64::from(self.offset.x) - (a * px + c1 * py);
        let y = py + f64::from(self.offset.y) - (b * px + d * py);
        [a, b, c1, d, x, y]
    }

    /// Draws the shape's picture as it would look, with its handles, and
    /// follows the mouse. `origin` is where movie point 0,0 is on screen.
    pub fn show(&mut self, ui: &Ui, r: &egui::Response, painter: &egui::Painter, origin: Pos2, zoom: f32, bounds: [f64; 4], texture: egui::TextureId) {
        let half = vec2(bounds[2] as f32, bounds[3] as f32) / 2.0;
        let pivot = vec2(bounds[0] as f32, bounds[1] as f32) + half;
        let place = |t: &Transform, side: (f32, f32)| {
            let local = vec2(side.0 * half.x * t.scale.x, side.1 * half.y * t.scale.y);
            origin + (pivot + t.offset + t.turn(local, t.angle)) * zoom
        };

        if r.drag_started() {
            // Where the button went down, before the drag threshold.
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let near = HANDLES.iter().find(|&&h| place(self, h).distance(p) <= 8.0);
                let middle = origin + (pivot + self.offset) * zoom;
                let local = self.turn(p - middle, -self.angle) / zoom;
                let inside = local.x.abs() <= half.x * self.scale.x.abs() && local.y.abs() <= half.y * self.scale.y.abs();
                let grip = match near {
                    Some(&(x, y)) => Grip::Scale(x, y),
                    None if inside => Grip::Move,
                    None => Grip::Turn,
                };
                self.drag = Some((grip, if matches!(grip, Grip::Move) { self.offset } else { self.scale }, self.angle, p));
            }
        }
        if let (Some((grip, start, angle, from)), Some(p)) = (self.drag, r.interact_pointer_pos()) {
            let middle = origin + (pivot + self.offset) * zoom;
            match grip {
                Grip::Move => self.offset = start + (p - from) / zoom,
                Grip::Turn => {
                    let (a, b) = (from - middle, p - middle);
                    let turned = angle + (b.y.atan2(b.x) - a.y.atan2(a.x)).to_degrees();
                    // Shift turns in steps of 15 degrees.
                    self.angle = if ui.input(|i| i.modifiers.shift) { (turned / 15.0).round() * 15.0 } else { turned };
                }
                Grip::Scale(x, y) => {
                    let local = self.turn(p - middle, -self.angle) / zoom;
                    if x != 0.0 && half.x > 0.0 {
                        self.scale.x = local.x / (x * half.x);
                    }
                    if y != 0.0 && half.y > 0.0 {
                        self.scale.y = local.y / (y * half.y);
                    }
                    // Shift keeps the proportions.
                    if x != 0.0 && y != 0.0 && ui.input(|i| i.modifiers.shift) {
                        let factor = (self.scale.x / start.x).abs().max((self.scale.y / start.y).abs());
                        self.scale = vec2(start.x.abs() * factor * self.scale.x.signum(), start.y.abs() * factor * self.scale.y.signum());
                    }
                }
            }
        }
        if r.drag_stopped() {
            self.drag = None;
        }

        let mut mesh = egui::Mesh::with_texture(texture);
        for (side, uv) in [((-1.0, -1.0), pos2(0.0, 0.0)), ((1.0, -1.0), pos2(1.0, 0.0)), ((1.0, 1.0), pos2(1.0, 1.0)), ((-1.0, 1.0), pos2(0.0, 1.0))] {
            mesh.vertices.push(egui::epaint::Vertex { pos: place(self, side), uv, color: Color32::WHITE });
        }
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        painter.add(Shape::mesh(mesh));
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|h| place(self, h));
        painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, theme::rgb(0x000000))));
        for h in HANDLES {
            let square = Rect::from_center_size(place(self, h), vec2(7.0, 7.0));
            painter.rect(square, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::BLACK));
        }
        painter.circle_stroke(origin + (pivot + self.offset) * zoom, 4.0, Stroke::new(1.0, Color32::BLACK));
    }

    /// The number boxes. Returns `Some(true)` to apply, `Some(false)` to cancel.
    pub fn bar(&mut self, ui: &mut Ui, size: [f64; 2]) -> Option<bool> {
        let mut done = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("Move X");
            ui.add(egui::DragValue::new(&mut self.offset.x).speed(0.5).suffix(" px"));
            ui.label("Y");
            ui.add(egui::DragValue::new(&mut self.offset.y).speed(0.5).suffix(" px"));
            // The size it will have, in movie pixels; a flip keeps its sign.
            for (name, value, original) in [("Width", &mut self.scale.x, size[0] as f32), ("Height", &mut self.scale.y, size[1] as f32)] {
                ui.label(name);
                let original = original.max(0.01);
                let mut pixels = value.abs() * original;
                if ui.add(egui::DragValue::new(&mut pixels).speed(0.5).range(0.05..=100_000.0).max_decimals(2).suffix(" px")).changed() {
                    *value = pixels / original * if *value < 0.0 { -1.0 } else { 1.0 };
                }
            }
            ui.label("Rotate");
            ui.add(egui::DragValue::new(&mut self.angle).speed(0.5).suffix("°"));
            if ui.button("Flip H").clicked() {
                self.scale.x = -self.scale.x;
            }
            if ui.button("Flip V").clicked() {
                self.scale.y = -self.scale.y;
            }
            if ui.button("✔ Apply").clicked() {
                done = Some(true);
            }
            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = Some(false);
            }
        });
        done
    }
}
