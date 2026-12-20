//! Animation export (GIF or PNG sequence) and all shapes to SVG.
use super::{library_for, png_of, App};
use crate::doc::Kind;
use eframe::egui;
use gfx_studio::info::character_id;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Gif,
    Png,
}

pub struct Animation {
    doc: usize,
    /// `None` is the main timeline.
    id: Option<u16>,
    name: String,
    frames: usize,
    fps: u32,
    format: Format,
    scale: u32,
    message: String,
}

fn fps_of(header: &[u8]) -> u32 {
    // The frame size rectangle, then the frame rate as 8.8 fixed point.
    let bits = (header.first().copied().unwrap_or(0) >> 3) as usize;
    let rect = (5 + 4 * bits).div_ceil(8);
    header.get(rect + 1).copied().map_or(24, u32::from).clamp(1, 60)
}

impl App {
    pub(crate) fn start_animation(&mut self) {
        let Some(sel) = self.selected else { return self.say("Select a sprite, or the file itself for the main timeline") };
        let doc = &self.docs[sel.doc];
        let (id, tags): (Option<u16>, &[gfx_studio::Tag]) = match &doc.nodes[sel.node].kind {
            Kind::Root => (None, &doc.movie.tags),
            Kind::Frame(id, _) => (*id, match id.and_then(|i| doc.character(i)) {
                Some(t) => &t.children,
                None => &doc.movie.tags,
            }),
            Kind::Tag(path) => match doc.tag(path).filter(|t| t.code == 39) {
                Some(t) => (character_id(t), &t.children),
                None => return self.say("Select a sprite, or the file itself for the main timeline"),
            },
            _ => return self.say("Select a sprite, or the file itself for the main timeline"),
        };
        let frames = tags.iter().filter(|t| t.code == 1).count().max(1);
        let name = id.map_or_else(|| doc.title(), |i| doc.names.get(&i).cloned().unwrap_or_else(|| format!("sprite_{i}")));
        self.animation = Some(Animation { doc: sel.doc, id, name, frames, fps: fps_of(&doc.movie.header), format: Format::Gif, scale: 1, message: String::new() });
    }

    pub(crate) fn animation_window(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.animation.take() else { return };
        if a.doc >= self.docs.len() {
            return;
        }
        let mut open = true;
        let mut go = false;
        egui::Window::new(format!("Export animation: {}", a.name)).open(&mut open).resizable(false).show(ctx, |ui| {
            ui.label(format!("{} frame{}", a.frames, if a.frames == 1 { "" } else { "s" }));
            ui.horizontal(|ui| {
                ui.label("Format");
                ui.selectable_value(&mut a.format, Format::Gif, "Animated GIF");
                ui.selectable_value(&mut a.format, Format::Png, "PNG sequence");
            });
            ui.horizontal(|ui| {
                ui.label("Size");
                for s in [1, 2, 4] {
                    ui.selectable_value(&mut a.scale, s, format!("{s}x"));
                }
            });
            if a.format == Format::Gif {
                ui.horizontal(|ui| {
                    ui.label("Frames per second");
                    ui.add(egui::DragValue::new(&mut a.fps).range(1..=50));
                });
                ui.weak("GIF has 256 colours and no soft transparency. Use the PNG sequence for the best quality.");
            }
            go = ui.button("Export...").clicked();
            if !a.message.is_empty() {
                ui.label(&a.message);
            }
        });
        if go {
            a.message = self.run_animation(&a).unwrap_or_else(|e| e);
        }
        if open {
            self.animation = Some(a);
        }
    }

    fn run_animation(&mut self, a: &Animation) -> Result<String, String> {
        let safe: String = a.name.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        let target = match a.format {
            Format::Gif => rfd::FileDialog::new().set_title("Save GIF").set_file_name(format!("{safe}.gif")).save_file(),
            Format::Png => rfd::FileDialog::new().set_title("Folder for the PNG frames").pick_folder(),
        };
        let Some(target) = target else { return Ok(String::new()) };
        let library = library_for(&self.docs, &self.library, a.doc);
        let doc = &self.docs[a.doc];
        let mut images = Vec::new();
        for frame in 0..a.frames {
            let p = doc.movie.preview(a.id, frame, library)?;
            let image = self.renderer.render(&p.svg, &doc.textures, a.scale as f32, 4096).ok_or("a frame could not be drawn")?;
            images.push(image);
        }
        match a.format {
            Format::Png => {
                for (i, image) in images.iter().enumerate() {
                    let png = png_of(image).ok_or("could not write a PNG")?;
                    std::fs::write(target.join(format!("{safe}_{:04}.png", i + 1)), png).map_err(|e| e.to_string())?;
                }
                Ok(format!("Wrote {} PNG files to {}", images.len(), target.display()))
            }
            Format::Gif => {
                let (w, h) = (images[0].size[0], images[0].size[1]);
                let file = std::fs::File::create(&target).map_err(|e| e.to_string())?;
                let mut encoder = gif::Encoder::new(file, w as u16, h as u16, &[]).map_err(|e| e.to_string())?;
                encoder.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
                for image in &images {
                    let mut rgba: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                    let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 10);
                    frame.delay = (100.0 / a.fps as f32).round().max(2.0) as u16;
                    frame.dispose = gif::DisposalMethod::Background;
                    encoder.write_frame(&frame).map_err(|e| e.to_string())?;
                }
                Ok(format!("Saved {}", target.display()))
            }
        }
    }

    pub(crate) fn export_all_shapes(&mut self) {
        let Some(sel) = self.selected else { return self.say("Open a file first") };
        let Some(folder) = rfd::FileDialog::new().set_title("Folder for the SVG files").pick_folder() else { return };
        let ids: Vec<u16> = self.docs[sel.doc].movie.tags.iter().filter(|t| super::SHAPES.contains(&t.code)).filter_map(character_id).collect();
        let (mut done, mut failed) = (0, 0);
        for id in ids {
            let written = self.docs[sel.doc].movie.shape_svg(id).is_ok_and(|svg| std::fs::write(folder.join(format!("shape_{id}.svg")), svg).is_ok());
            if written {
                done += 1;
            } else {
                failed += 1;
            }
        }
        self.say(format!("Exported {done} shapes as shape_<id>.svg to {}{}. Bulk import reads them back.", folder.display(), if failed > 0 { format!(" ({failed} failed)") } else { String::new() }));
    }
}
