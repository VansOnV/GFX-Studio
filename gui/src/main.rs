//! GFX Studio: a native editor for GTA V Scaleform files, laid out like FFDec.
// Stroke widths are written as plain float literals.
#![allow(float_literal_f32_fallback)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod commands;
mod doc;
mod points;
mod safety;
mod render;
mod script;
mod theme;
mod transform;
mod tree;
mod ui;
mod views;

use eframe::egui;

fn main() -> eframe::Result {
    let files: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GFX Studio")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 560.0])
            .with_icon(theme::app_icon())
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("GFX Studio", options, Box::new(|cc| {
        theme::load_settings();
        theme::install(&cc.egui_ctx);
        if let Some(scale) = std::env::var("GFXSTUDIO_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
            cc.egui_ctx.set_pixels_per_point(scale.clamp(0.5, 4.0));
        }
        Ok(Box::new(ui::App::new(&cc.egui_ctx, files)))
    }))
}
