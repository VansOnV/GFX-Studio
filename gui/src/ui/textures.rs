//! The texture editor: look at, replace, export and save the pictures inside loaded .ytd files.
use super::{extension, stem, App};
use crate::theme;
use eframe::egui::{self, vec2, Color32, TextureHandle, TextureOptions};
use gfx_studio::info::{character_id, u16_at};
use gfx_studio::texture;
use std::collections::HashMap;

#[derive(Default)]
pub struct TexEditor {
    ytd: usize,
    sel: usize,
    previews: HashMap<(usize, usize), TextureHandle>,
    fit: bool,
}

impl TexEditor {
    pub fn new() -> Self {
        TexEditor { fit: true, ..Default::default() }
    }
}

impl App {
    /// The size each external image declares, by lower-case name.
    fn expected_sizes(&self) -> HashMap<String, (usize, usize)> {
        let mut out = HashMap::new();
        for doc in &self.docs {
            for tag in doc.movie.tags.iter().filter(|t| t.code == 1009) {
                if character_id(tag).is_none() {
                    continue;
                }
                let (Some(w), Some(h)) = (u16_at(&tag.body, 6), u16_at(&tag.body, 8)) else { continue };
                let (export, file) = crate::doc::image_names(tag);
                for n in [file, export].into_iter().flatten() {
                    out.insert(stem(&n), (usize::from(w), usize::from(h)));
                }
            }
        }
        out
    }

    pub(crate) fn texture_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.tex_editor.take() else { return };
        let mut open = true;
        let expected = self.expected_sizes();
        let mut relink = false;
        let mut jump: Option<(usize, u16)> = None;
        egui::Window::new("Texture editor").open(&mut open).default_size([760.0, 480.0]).show(ctx, |ui| {
            if self.ytds.is_empty() {
                ui.label("No texture dictionary is loaded. Use File > Load textures to open a .ytd.");
                return;
            }
            ed.ytd = ed.ytd.min(self.ytds.len() - 1);
            ui.horizontal(|ui| {
                ui.label("Dictionary");
                let name = |p: &std::path::Path| p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                egui::ComboBox::from_id_salt("ytdpick").selected_text(name(&self.ytds[ed.ytd].0)).show_ui(ui, |ui| {
                    for i in 0..self.ytds.len() {
                        let label = format!("{}{}", name(&self.ytds[i].0), if self.ytds[i].1.changed { " *" } else { "" });
                        if ui.selectable_value(&mut ed.ytd, i, label).clicked() {
                            ed.sel = 0;
                        }
                    }
                });
                ui.checkbox(&mut ed.fit, "Scale pictures of another size to fit").on_hover_text("A .ytd texture keeps its size. With this on, a different-sized PNG or DDS is scaled to it.");
            });
            ui.separator();
            let count = self.ytds[ed.ytd].1.textures.len();
            ed.sel = ed.sel.min(count.saturating_sub(1));
            ui.columns(2, |cols| {
                // The list.
                egui::ScrollArea::vertical().id_salt("ytdlist").max_height(380.0).show(&mut cols[0], |ui| {
                    for i in 0..count {
                        let t = &self.ytds[ed.ytd].1.textures[i];
                        let want = expected.get(&t.name.to_lowercase());
                        let bad = want.is_some_and(|&(w, h)| (w, h) != (t.width, t.height));
                        let text = format!("{}  {}x{}{}", t.name, t.width, t.height, if bad { "  !" } else { "" });
                        let color = if bad { theme::danger() } else { theme::text() };
                        if ui.selectable_label(ed.sel == i, egui::RichText::new(text).color(color)).clicked() {
                            ed.sel = i;
                        }
                    }
                });
                let ui = &mut cols[1];
                if count == 0 {
                    ui.label("This dictionary has no textures.");
                    return;
                }
                let i = ed.sel;
                let key = (ed.ytd, i);
                if !ed.previews.contains_key(&key) {
                    let handle = self.ytds[ed.ytd].1.png(i).ok().and_then(|p| texture::read_png(&p).ok()).map(|img| {
                        let rgba: Vec<u8> = img.pixels.iter().flatten().copied().collect();
                        ui.ctx().load_texture(format!("ytd{}_{i}", ed.ytd), egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &rgba), TextureOptions::LINEAR)
                    });
                    if let Some(h) = handle {
                        ed.previews.insert(key, h);
                    }
                }
                let (name, w, h, mips, format) = {
                    let t = &self.ytds[ed.ytd].1.textures[i];
                    (t.name.clone(), t.width, t.height, t.mips, t.format.name())
                };
                ui.strong(&name);
                ui.label(format!("{w} x {h}, {format}, {mips} mip level{}", if mips == 1 { "" } else { "s" }));
                match expected.get(&name.to_lowercase()) {
                    Some(&(ew, eh)) if (ew, eh) != (w, h) => {
                        ui.colored_label(theme::danger(), format!("The GFX expects {ew} x {eh} here. A different size can look stretched in game."));
                    }
                    Some(_) => {
                        ui.colored_label(theme::ok(), "Size matches what the open GFX expects.");
                    }
                    None => {
                        ui.label("No open GFX uses this texture.");
                    }
                }
                if let Some(tex) = ed.previews.get(&key) {
                    let avail = vec2(ui.available_width().min(330.0), 220.0);
                    let scale = (avail.x / w as f32).min(avail.y / h as f32).min(4.0);
                    let size = vec2(w as f32 * scale, h as f32 * scale);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    // A checkerboard so transparency is visible.
                    let p = ui.painter();
                    let cell = 8.0;
                    let (nx, ny) = ((size.x / cell).ceil() as i32, (size.y / cell).ceil() as i32);
                    for cy in 0..ny {
                        for cx in 0..nx {
                            let c = if (cx + cy) % 2 == 0 { Color32::from_gray(200) } else { Color32::from_gray(150) };
                            let r = egui::Rect::from_min_size(rect.min + vec2(cx as f32 * cell, cy as f32 * cell), vec2(cell, cell)).intersect(rect);
                            p.rect_filled(r, 0.0, c);
                        }
                    }
                    p.image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                // Which shapes and sprites draw this picture.
                let mut users: Vec<(usize, u16, String)> = Vec::new();
                for (d, doc) in self.docs.iter().enumerate() {
                    for tag in doc.movie.tags.iter().filter(|t| t.code == 1009) {
                        let Some(image) = character_id(tag) else { continue };
                        let (export, file) = crate::doc::image_names(tag);
                        if ![file, export].into_iter().flatten().any(|n| stem(&n) == name.to_lowercase()) {
                            continue;
                        }
                        for &c in doc.dependents.get(&image).into_iter().flatten() {
                            users.push((d, c, doc.character(c).map_or_else(|| format!("character {c}"), |t| doc.tag_label(t))));
                        }
                    }
                }
                if !users.is_empty() {
                    ui.add_space(4.0);
                    ui.label(format!("Used by {} shape{}:", users.len(), if users.len() == 1 { "" } else { "s" }));
                    egui::ScrollArea::vertical().id_salt("texusers").max_height(70.0).show(ui, |ui| {
                        for (d, c, label) in users.iter().take(60) {
                            if ui.link(label).clicked() {
                                jump = Some((*d, *c));
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Replace...").clicked() {
                        let pick = rfd::FileDialog::new().add_filter("Picture", &["png", "dds"]).set_title(format!("Replace {name}")).pick_file();
                        if let Some(path) = pick {
                            let result = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|data| {
                                let ytd = &mut self.ytds[ed.ytd].1;
                                if ed.fit { ytd.replace_fitted(i, &data) } else { ytd.replace(i, &data).map(|()| false) }
                            });
                            match result {
                                Ok(scaled) => {
                                    ed.previews.remove(&key);
                                    relink = true;
                                    self.say(format!("Replaced {name}{} - save the .ytd to keep it", if scaled { " (scaled to fit)" } else { "" }));
                                }
                                Err(e) => self.fail(format!("{name}: {e}")),
                            }
                        }
                    }
                    if ui.button("Export PNG...").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{name}.png")).save_file() {
                            match self.ytds[ed.ytd].1.png(i).and_then(|d| std::fs::write(&path, d).map_err(|e| e.to_string())) {
                                Ok(()) => self.say(format!("Exported {}", path.display())),
                                Err(e) => self.fail(e),
                            }
                        }
                    }
                    if ui.button("Export DDS...").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("DDS", &["dds"]).set_file_name(format!("{name}.dds")).save_file() {
                            match self.ytds[ed.ytd].1.dds(i).and_then(|d| std::fs::write(&path, d).map_err(|e| e.to_string())) {
                                Ok(()) => self.say(format!("Exported {}", path.display())),
                                Err(e) => self.fail(e),
                            }
                        }
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Import folder...").on_hover_text("Every PNG or DDS in the folder named like a texture replaces it").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Folder with pictures named like the textures").pick_folder() {
                        let files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
                        let ytd = &mut self.ytds[ed.ytd].1;
                        let (mut done, mut scaled, mut failed) = (0, 0, Vec::new());
                        for i in 0..ytd.textures.len() {
                            let name = ytd.textures[i].name.to_lowercase();
                            // A PNG wins over a DDS when both exist.
                            let found = ["png", "dds"].iter().find_map(|e| files.iter().find(|f| extension(f) == *e && stem(&f.to_string_lossy()) == name));
                            let Some(file) = found else { continue };
                            let result = std::fs::read(file).map_err(|e| e.to_string()).and_then(|data| if ed.fit { ytd.replace_fitted(i, &data) } else { ytd.replace(i, &data).map(|()| false) });
                            match result {
                                Ok(s) => {
                                    done += 1;
                                    scaled += usize::from(s);
                                }
                                Err(e) => failed.push(format!("{name}: {e}")),
                            }
                        }
                        ed.previews.clear();
                        relink = true;
                        if failed.is_empty() {
                            self.say(format!("Imported {done} picture(s) from {}{}. Save the .ytd to keep them.", dir.display(), if scaled > 0 { format!(" ({scaled} scaled to fit)") } else { String::new() }));
                        } else {
                            self.fail(format!("Imported {done}, {} failed: {}", failed.len(), failed.join("; ")));
                        }
                    }
                }
                if ui.button("Export all...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Export every texture to a folder").pick_folder() {
                        let ytd = &self.ytds[ed.ytd].1;
                        let mut done = 0;
                        for (i, t) in ytd.textures.iter().enumerate() {
                            let base = dir.join(&t.name);
                            let ok = ytd.png(i).is_ok_and(|d| std::fs::write(base.with_extension("png"), d).is_ok()) && ytd.dds(i).is_ok_and(|d| std::fs::write(base.with_extension("dds"), d).is_ok());
                            done += usize::from(ok);
                        }
                        self.say(format!("Exported {done} textures (png and dds) to {}", dir.display()));
                    }
                }
                let changed = self.ytds[ed.ytd].1.changed;
                if ui.add_enabled(changed, egui::Button::new("Save .ytd")).clicked() {
                    let path = self.ytds[ed.ytd].0.clone();
                    // Keep the first original next to the file.
                    let backup = path.with_extension("ytd.bak");
                    if !backup.exists() {
                        let _ = std::fs::copy(&path, &backup);
                    }
                    match std::fs::write(&path, self.ytds[ed.ytd].1.save()) {
                        Ok(()) => {
                            self.ytds[ed.ytd].1.changed = false;
                            self.say(format!("Saved {} (original kept as {})", path.display(), backup.file_name().unwrap_or_default().to_string_lossy()));
                        }
                        Err(e) => self.fail(format!("Not saved: {e}")),
                    }
                }
                if ui.add_enabled(changed, egui::Button::new("Save .ytd as...")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Texture dictionary", &["ytd"]).save_file() {
                        match std::fs::write(&path, self.ytds[ed.ytd].1.save()) {
                            Ok(()) => self.say(format!("Saved {}", path.display())),
                            Err(e) => self.fail(format!("Not saved: {e}")),
                        }
                    }
                }
                if changed {
                    ui.colored_label(theme::danger(), "Unsaved changes");
                }
                let _ = extension;
            });
        });
        if relink {
            self.link();
        }
        if let Some((d, id)) = jump {
            self.select(crate::tree::Selection { doc: d, node: 0 });
            self.jump(id);
        }
        if open {
            self.tex_editor = Some(ed);
        }
    }
}
