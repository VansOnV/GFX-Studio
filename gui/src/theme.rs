//! Colours, fonts, icons and the few widgets that give the window FFDec's look.
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Mesh, Rect, Response, Rounding, Sense, Shape, Stroke, Ui};
use std::collections::HashMap;

pub const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

// ---- looks -------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// FFDec's blue ribbon window.
    Classic,
    /// A dark, rounded, animated look in the style of FiveM NUI menus.
    Modern,
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub look: Look,
    pub accent: usize,
    pub animations: bool,
    /// Modern look only: dark or light appearance.
    pub dark: bool,
}

/// Name, colour in dark mode, colour in light mode (Apple's system colours).
pub const ACCENTS: [(&str, u32, u32); 6] = [
    ("Blue", 0x0a84ff, 0x007aff),
    ("Indigo", 0x5e5ce6, 0x5856d6),
    ("Purple", 0xbf5af2, 0xaf52de),
    ("Pink", 0xff375f, 0xff2d55),
    ("Orange", 0xff9f0a, 0xff9500),
    ("Green", 0x30d158, 0x34c759),
];

const DEFAULT: Settings = Settings { look: Look::Classic, accent: 0, animations: true, dark: true };

static SETTINGS: std::sync::RwLock<Settings> = std::sync::RwLock::new(DEFAULT);

pub fn settings() -> Settings {
    SETTINGS.read().map_or(DEFAULT, |s| *s)
}

pub fn set_settings(new: Settings) {
    if let Ok(mut s) = SETTINGS.write() {
        *s = new;
    }
}

pub fn modern() -> bool {
    settings().look == Look::Modern
}

fn settings_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).or_else(|| std::env::current_exe().ok()?.parent().map(Into::into))?;
    Some(base.join("GFXStudio").join("settings.ini"))
}

pub fn load_settings() {
    let Some(text) = settings_path().and_then(|p| std::fs::read_to_string(p).ok()) else { return };
    let mut s = settings();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("look", v)) => s.look = if v.trim() == "modern" { Look::Modern } else { Look::Classic },
            Some(("accent", v)) => s.accent = v.trim().parse().ok().filter(|&a| a < ACCENTS.len()).unwrap_or(0),
            Some(("animations", v)) => s.animations = v.trim() != "0",
            Some(("appearance", v)) => s.dark = v.trim() != "light",
            _ => {}
        }
    }
    set_settings(s);
}

pub fn save_settings() {
    let s = settings();
    let text = format!("look={}\naccent={}\nanimations={}\nappearance={}\n", if s.look == Look::Modern { "modern" } else { "classic" }, s.accent, u8::from(s.animations), if s.dark { "dark" } else { "light" });
    if let Some(path) = settings_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

#[derive(Clone, Copy)]
struct Pal {
    bg: Color32,
    title_top: Color32,
    tab_row: Color32,
    ribbon_top: Color32,
    ribbon_mid: Color32,
    ribbon_low: Color32,
    group_bar: Color32,
    edge: Color32,
    text: Color32,
    blue_text: Color32,
    disabled: Color32,
    select: Color32,
    accent: Color32,
    orange: Color32,
    surface: Color32,
    gutter: Color32,
    tab_fill: Color32,
    line: Color32,
    code_plain: Color32,
    code_blue: Color32,
    code_green: Color32,
    code_orange: Color32,
    code_olive: Color32,
    danger: Color32,
    ok: Color32,
    link: Color32,
    /// Fill laid over a surface under the pointer.
    hover: Color32,
    /// A button's resting fill.
    chip: Color32,
    /// The pill behind the selected tab.
    pill: Color32,
    /// Text on an accent-filled row.
    on_accent: Color32,
}

fn pal() -> Pal {
    let s = settings();
    if s.look == Look::Classic {
        return Pal {
            bg: rgb(0xb1ddff), title_top: rgb(0x95d4fd), tab_row: rgb(0x6ec4fb), ribbon_top: rgb(0xcceafd), ribbon_mid: rgb(0x9bd5fd),
            ribbon_low: rgb(0xb4e0ff), group_bar: rgb(0xa2d9fd), edge: rgb(0x5a9fd6), text: rgb(0x14283c), blue_text: rgb(0x0b3a66),
            disabled: rgb(0x6f93b0), select: rgb(0xfdeb9f), accent: rgb(0xfeb60d), orange: rgb(0xfdcf90), surface: Color32::WHITE,
            gutter: rgb(0xcfe8ff), tab_fill: rgb(0xd8eeff), line: rgb(0x8a8f96), code_plain: Color32::BLACK, code_blue: rgb(0x1028c8),
            code_green: rgb(0x2e7d32), code_orange: rgb(0xc46a00), code_olive: rgb(0x8a7a00), danger: rgb(0xa00000), ok: rgb(0x3caa3c),
            link: rgb(0x0000ee), hover: Color32::TRANSPARENT, chip: Color32::TRANSPARENT, pill: Color32::TRANSPARENT, on_accent: Color32::BLACK,
        };
    }
    let (_, dark_c, light_c) = ACCENTS[s.accent.min(ACCENTS.len() - 1)];
    if !s.dark {
        let accent = rgb(light_c);
        return Pal {
            bg: rgb(0xe9e9ee), title_top: rgb(0xe9e9ee), tab_row: rgb(0xe9e9ee), ribbon_top: rgb(0xf8f8fb), ribbon_mid: rgb(0xf8f8fb),
            ribbon_low: rgb(0xf8f8fb), group_bar: rgb(0xf8f8fb), edge: rgb(0xd9d9de), text: rgb(0x1d1d1f), blue_text: rgb(0x6e6e73),
            disabled: rgb(0xaeaeb2), select: mix(Color32::WHITE, accent, 0.16), accent, orange: rgb(0xe3e3e8), surface: Color32::WHITE,
            gutter: rgb(0xf2f2f6), tab_fill: rgb(0xf2f2f6), line: rgb(0xe5e5ea), code_plain: rgb(0x1d1d1f), code_blue: rgb(0x0a5fd8),
            code_green: rgb(0x1f8a3b), code_orange: rgb(0xc25e00), code_olive: rgb(0x7a6a00), danger: rgb(0xd70015), ok: rgb(0x34c759),
            link: accent, hover: Color32::from_black_alpha(15), chip: rgb(0xeeeef3), pill: Color32::WHITE, on_accent: Color32::WHITE,
        };
    }
    let accent = rgb(dark_c);
    let surface = rgb(0x2a2a2d);
    return Pal {
        bg: rgb(0x1c1c1e), title_top: rgb(0x1c1c1e), tab_row: rgb(0x1c1c1e), ribbon_top: rgb(0x2a2a2d), ribbon_mid: rgb(0x2a2a2d),
        ribbon_low: rgb(0x2a2a2d), group_bar: rgb(0x2a2a2d), edge: rgb(0x3d3d41), text: rgb(0xf5f5f7), blue_text: rgb(0x9a9aa1),
        disabled: rgb(0x636366), select: mix(surface, accent, 0.30), accent, orange: rgb(0x3a3a3e), surface, gutter: rgb(0x303034),
        tab_fill: rgb(0x303034), line: rgb(0x3a3a3e), code_plain: rgb(0xf5f5f7), code_blue: rgb(0x7db7ff), code_green: rgb(0x63e07f),
        code_orange: rgb(0xffb24d), code_olive: rgb(0xe8cf74), danger: rgb(0xff6b6b), ok: rgb(0x30d158), link: accent,
        hover: Color32::from_white_alpha(20), chip: rgb(0x3a3a3e), pill: rgb(0x636366), on_accent: Color32::WHITE,
    };
}

macro_rules! colours {
    ($($name:ident),* $(,)?) => { $(pub fn $name() -> Color32 { pal().$name })* };
}
colours!(hover, chip, pill, on_accent, bg, title_top, tab_row, ribbon_top, ribbon_mid, ribbon_low, group_bar, edge, text, blue_text, disabled, select, accent, orange, surface, gutter, tab_fill, line, code_plain, code_blue, code_green, code_orange, code_olive, danger, ok, link);

/// 0.0 to 1.0 following `on`, easing over a short time when animations are enabled.
pub fn anim(ui: &Ui, id: egui::Id, on: bool) -> f32 {
    if settings().animations && modern() {
        ui.ctx().animate_bool_with_time_and_easing(id, on, 0.16, egui::emath::easing::cubic_out)
    } else if on {
        1.0
    } else {
        0.0
    }
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// The screen's pixels per point, kept so text sizes can land on whole pixels.
static PPP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// Records the scale; when it changed, puts every text style on whole pixels.
pub fn set_ppp(ctx: &egui::Context) {
    let ppp = ctx.pixels_per_point();
    if PPP.swap(ppp.to_bits(), std::sync::atomic::Ordering::Relaxed) != ppp.to_bits() {
        let base = egui::Style::default().text_styles;
        ctx.style_mut(|s| {
            for (style, f) in s.text_styles.iter_mut() {
                let size = base.get(style).map_or(12.0, |b| b.size).clamp(12.0, 13.0);
                f.size = crisp(size);
            }
        });
    }
}

/// A size in points whose pixel height is a whole number, which keeps glyph
/// edges sharp at scales like 125%.
pub fn crisp(size: f32) -> f32 {
    let ppp = f32::from_bits(PPP.load(std::sync::atomic::Ordering::Relaxed)).max(0.5);
    (size * ppp).round().max(1.0) / ppp
}

pub fn font(size: f32) -> FontId {
    let size = if modern() { size + 1.0 } else { size };
    FontId::new(crisp(size), FontFamily::Proportional)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(crisp(size), FontFamily::Monospace)
}

/// Uses the Windows fonts FFDec shows on Windows, when they are there.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    for (family, files) in [
        (FontFamily::Proportional, ["SegUIVar.ttf", "segoeui.ttf", "tahoma.ttf"]),
        (FontFamily::Monospace, ["consola.ttf", "cour.ttf", "cour.ttf"]),
    ] {
        for file in files {
            if let Ok(data) = std::fs::read(format!("{windows}\\Fonts\\{file}")) {
                fonts.font_data.insert(file.into(), FontData::from_owned(data));
                fonts.families.entry(family.clone()).or_default().insert(0, file.into());
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
    apply(ctx);
}

/// Sets the colours for the current look. Safe to call again whenever the look changes.
pub fn apply(ctx: &egui::Context) {
    let m = modern();
    let dark_ui = m && settings().dark;
    ctx.set_theme(if dark_ui { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if dark_ui { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.hyperlink_color = link();
    v.panel_fill = bg();
    v.extreme_bg_color = if modern() { chip() } else { surface() };
    v.override_text_color = Some(self::text());
    if m {
        let dark = settings().dark;
        let r = Rounding::same(9.0);
        v.window_fill = surface();
        v.window_stroke = Stroke::new(1.0, edge());
        v.window_rounding = Rounding::same(16.0);
        let shadow = Color32::from_black_alpha(if dark { 150 } else { 50 });
        v.window_shadow = egui::epaint::Shadow { offset: vec2(0.0, 10.0), blur: 30.0, spread: 0.0, color: shadow };
        v.popup_shadow = v.window_shadow;
        v.menu_rounding = Rounding::same(12.0);
        v.selection.bg_fill = alpha(accent(), 0.35);
        v.selection.stroke = Stroke::new(1.0, accent());
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, edge());
        v.widgets.noninteractive.rounding = r;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.rounding = r;
        }
        v.widgets.inactive.weak_bg_fill = chip();
        v.widgets.inactive.bg_fill = chip();
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.weak_bg_fill = mix(chip(), text(), 0.08);
        v.widgets.hovered.bg_fill = mix(chip(), text(), 0.08);
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.weak_bg_fill = alpha(accent(), 0.35);
        v.widgets.active.bg_fill = alpha(accent(), 0.35);
        v.widgets.active.bg_stroke = Stroke::NONE;
    } else {
        v.window_fill = rgb(0xeaf5ff);
        v.selection.bg_fill = rgb(0x9fcbf5);
        v.selection.stroke = Stroke::new(1.0, self::text());
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgb(0x86bfe8));
        v.widgets.inactive.weak_bg_fill = rgb(0x9ed3fc);
        v.widgets.inactive.bg_fill = rgb(0x9ed3fc);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, edge());
        v.widgets.hovered.weak_bg_fill = orange();
        v.widgets.hovered.bg_fill = orange();
        v.widgets.active.weak_bg_fill = accent();
        v.widgets.active.bg_fill = accent();
        v.menu_rounding = Rounding::same(2.0);
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(4.0, 2.0);
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.interaction.selectable_labels = false;
        for (_, f) in s.text_styles.iter_mut() {
            f.size = f.size.min(13.0).max(12.0);
        }
    });
}

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../icons/", $name, ".png")))),*];
    };
}

icons!(
    "open32", "new32", "save32", "saveall16", "saveas16", "reload16", "close16", "closeall16", "exportfla32",
    "exportall16", "exportsel16", "export16", "importxml16", "addtag16", "bulkimport16", "play32", "stop32",
    "debug16", "pcode16", "listen16", "easy32", "viewresources16", "taglist16", "viewhex16", "flash16",
    "header16", "foldershapes16", "foldersprites16", "foldertexts16", "folderimages16", "folderfonts16",
    "folderframes16", "folderothers16", "folderscripts16", "folder16", "package16", "shape16", "sprite16",
    "text16", "image16", "font16", "frame16", "othertag16", "as16", "asclass16", "zoomin16", "zoomout16",
    "zoomfit16", "zoomnone16", "grid16", "ruler16", "snapshot16", "color16", "show16", "pause16",
    "prevframe16", "nextframe16", "gotoframe16", "loopon16", "play16", "stop16", "transformmove16",
    "pointsedit16", "replace16", "importshapeupdatebounds16", "edit16", "expand16", "collapse16",
    "rawedit16", "undo16", "remove16", "search32", "replace32", "abcexplorer32", "gotomainclass32",
    "cookie32", "medkit16", "setlanguage32", "settings32", "clearrecent16", "about32", "homepage32",
    "save16", "open16", "importfont16", "textures32",
);

fn decode_png(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha => data.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return None,
    };
    Some(egui::ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &rgba))
}

/// The icons as the files hold them, plus copies resampled to the exact pixel
/// size they are drawn at, so none is ever stretched by the graphics card.
pub struct Icons {
    original: HashMap<&'static str, egui::ColorImage>,
    sized: std::cell::RefCell<HashMap<(&'static str, usize), egui::TextureHandle>>,
}

/// Resamples with a smooth filter, in premultiplied alpha.
fn resample(image: &egui::ColorImage, to: usize) -> egui::ColorImage {
    use resvg::tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};
    let [w, h] = image.size;
    let data: Vec<u8> = image.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b(), p.a()]).collect();
    let (Some(src), Some(mut out)) = (Pixmap::from_vec(data, IntSize::from_wh(w as u32, h as u32).unwrap_or(IntSize::from_wh(1, 1).unwrap())), Pixmap::new(to as u32, to as u32)) else {
        return image.clone();
    };
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_scale(to as f32 / w as f32, to as f32 / h as f32), None);
    egui::ColorImage::from_rgba_premultiplied([to, to], out.data())
}

impl Icons {
    pub fn load(_ctx: &egui::Context) -> Self {
        Icons {
            original: ICONS.iter().filter_map(|(name, bytes)| Some((*name, decode_png(bytes)?))).collect(),
            sized: Default::default(),
        }
    }

    pub fn paint(&self, ui: &Ui, name: &str, center: egui::Pos2, size: f32, enabled: bool) {
        let Some((&key, image)) = self.original.get_key_value(name) else { return };
        let ppp = ui.ctx().pixels_per_point();
        let pixels = (size * ppp).round().max(1.0) as usize;
        let mut sized = self.sized.borrow_mut();
        let texture = sized.entry((key, pixels)).or_insert_with(|| {
            // A premultiplied copy from the file's own pixels when the size matches.
            let (picture, filter) = if image.size[0] == pixels {
                (image.clone(), egui::TextureOptions::NEAREST)
            } else {
                (resample(image, pixels), egui::TextureOptions::NEAREST)
            };
            ui.ctx().load_texture(format!("{key}@{pixels}"), picture, filter)
        });
        let tint = if enabled { Color32::WHITE } else if modern() { Color32::from_white_alpha(90) } else { Color32::from_rgba_unmultiplied(170, 190, 215, 130) };
        // Whole device pixels on both axes.
        let edge = pixels as f32 / ppp;
        let min = pos2(((center.x - edge / 2.0) * ppp).round() / ppp, ((center.y - edge / 2.0) * ppp).round() / ppp);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), Rect::from_min_size(min, vec2(edge, edge)), uv, tint);
    }
}

pub fn app_icon() -> egui::IconData {
    let image = decode_png(include_bytes!("../assets/icon256.png")).unwrap_or_else(|| egui::ColorImage::new([1, 1], Color32::TRANSPARENT));
    let [width, height] = image.size;
    egui::IconData { rgba: image.pixels.iter().flat_map(|c| c.to_array()).collect(), width: width as u32, height: height as u32 }
}

/// Vertical gradient through the given (position, colour) stops.
pub fn gradient(ui: &Ui, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (i, (at, color)) in stops.iter().enumerate() {
        let y = rect.top() + rect.height() * at;
        mesh.colored_vertex(pos2(rect.left(), y), *color);
        mesh.colored_vertex(pos2(rect.right(), y), *color);
        if i > 0 {
            let n = (i as u32 - 1) * 2;
            mesh.add_triangle(n, n + 1, n + 2);
            mesh.add_triangle(n + 1, n + 3, n + 2);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

pub fn label(ui: &Ui, pos: egui::Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    ui.painter().text(pos, align, text, font(size), color);
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(text.into(), font(size), self::text()).size().x)
}

fn hover_frame(ui: &Ui, rect: Rect, r: &Response, on: bool) {
    if modern() {
        let h = anim(ui, r.id.with("h"), r.hovered());
        let o = anim(ui, r.id.with("o"), on);
        let base = alpha(self::text(), 0.08 * h);
        let fill = if r.is_pointer_button_down_on() { alpha(accent(), 0.30) } else if o > 0.0 { alpha(accent(), 0.18 * o) } else { base };
        let fill = if h > 0.0 && o > 0.0 && !r.is_pointer_button_down_on() { alpha(accent(), 0.18 + 0.06 * h) } else { fill };
        ui.painter().rect_filled(rect, 10.0, fill);
        return;
    }
    let fill = if r.is_pointer_button_down_on() { Some(accent()) } else if on || r.hovered() { Some(orange()) } else { None };
    if let Some(fill) = fill {
        ui.painter().rect(rect, 2.0, fill, Stroke::new(1.0, rgb(0xd9a14a)));
    }
}

/// A tall ribbon button: icon above one or two lines of text.
pub fn big_button(ui: &mut Ui, icons: &Icons, icon: &str, lines: &[&str], enabled: bool) -> Response {
    let width = lines.iter().map(|l| text_width(ui, l, 12.0)).fold(32.0, f32::max) + 12.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 76.0), sense);
    if enabled {
        hover_frame(ui, rect, &r, false);
    }
    icons.paint(ui, icon, pos2(rect.center().x, rect.top() + 20.0), 32.0, enabled);
    for (i, line) in lines.iter().enumerate() {
        let color = if enabled { self::text() } else { disabled() };
        label(ui, pos2(rect.center().x, rect.top() + 45.0 + 15.0 * i as f32), Align2::CENTER_CENTER, line, 12.0, color);
    }
    if enabled { r } else { r.on_hover_text("Not built yet") }
}

pub fn small_width(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, 12.0) + 28.0
}

/// A short ribbon button: icon then text, three of which stack in a column.
pub fn small_button(ui: &mut Ui, icons: &Icons, icon: &str, text: &str, width: f32, enabled: bool, on: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 24.0), sense);
    if enabled {
        hover_frame(ui, rect, &r, on);
    }
    icons.paint(ui, icon, pos2(rect.left() + 12.0, rect.center().y), 16.0, enabled);
    label(ui, pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, text, 12.0, if enabled { self::text() } else { disabled() });
    if enabled { r } else { r.on_hover_text("Not built yet") }
}

fn raised(ui: &Ui, rect: Rect, r: &Response, on: bool, enabled: bool) {
    if modern() {
        let h = if enabled { anim(ui, r.id.with("h"), r.hovered()) } else { 0.0 };
        let o = anim(ui, r.id.with("o"), on);
        let base = mix(chip(), text(), 0.07 * h);
        let fill = if r.is_pointer_button_down_on() && enabled { mix(chip(), accent(), 0.4) } else { mix(base, accent(), 0.28 * o) };
        ui.painter().rect_filled(rect, 9.0, fill);
        return;
    }
    let (top, bottom) = if on || (enabled && r.hovered()) {
        (rgb(0xfee3b0), rgb(0xfdc16a))
    } else {
        (rgb(0xc4e6fd), rgb(0x6fc0fd))
    };
    gradient(ui, rect.shrink(1.0), &[(0.0, top), (1.0, bottom)]);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, edge()));
}

/// The square toolbar buttons under the preview.
pub fn tool_button(ui: &mut Ui, icons: &Icons, icon: &str, tip: &str, on: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(28.0, 22.0), sense);
    raised(ui, rect, &r, on, enabled);
    icons.paint(ui, icon, rect.center(), 16.0, enabled);
    r.on_hover_text(if enabled { tip.to_string() } else { format!("{tip} (not built yet)") })
}

/// A push button with an icon, like "Replace..." or "Edit".
pub fn text_button(ui: &mut Ui, icons: &Icons, icon: &str, text: &str, enabled: bool) -> Response {
    let width = text_width(ui, text, 12.0) + 36.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 22.0), sense);
    raised(ui, rect, &r, false, enabled);
    icons.paint(ui, icon, pos2(rect.left() + 16.0, rect.center().y), 16.0, enabled);
    label(ui, pos2(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, text, 12.0, if enabled { self::text() } else { disabled() });
    if enabled { r } else { r.on_hover_text("Not built yet") }
}

/// The centred title bar above a panel.
pub fn panel_header(ui: &mut Ui, title: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    if modern() {
        label(ui, pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, title, 12.0, blue_text());
        return;
    }
    gradient(ui, rect, &[(0.0, rgb(0xcde9fd)), (1.0, rgb(0x9bd3fc))]);
    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, edge()));
    label(ui, rect.center(), Align2::CENTER_CENTER, title, 12.0, blue_text());
}
