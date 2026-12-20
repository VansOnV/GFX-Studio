//! Sprite timelines and text fields rendered to SVG for preview.
use crate::bits::Reader;
use crate::font::{self, Font};
use crate::shape::{self, read_matrix, read_rect, Matrix, Rect, SHAPE_CODES};
use crate::{svg, Movie, Tag};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::rc::Rc;

const MAX_ITEMS: usize = 20_000;
const MAX_DEPTH: u32 = 24;

#[derive(Clone)]
pub struct Placed {
    pub id: u16,
    pub matrix: Matrix,
    /// Multipliers (256 = 1.0) then offsets, for r, g, b, a.
    pub color: Option<[i32; 8]>,
    pub clip_depth: u16,
    pub name: String,
    pub blend: u8,
    pub visible: bool,
}

const IDENTITY: Matrix = Matrix { a: 65536, b: 0, c: 0, d: 65536, x: 0, y: 0 };

fn cstring(r: &mut Reader) -> Result<String, String> {
    let mut bytes = Vec::new();
    loop {
        match r.u8()? {
            0 => return Ok(String::from_utf8_lossy(&bytes).into_owned()),
            b => bytes.push(b),
        }
    }
}

fn color_transform(r: &mut Reader) -> Result<[i32; 8], String> {
    r.align();
    let (add, mult, n) = (r.ub(1)? == 1, r.ub(1)? == 1, r.ub(4)?);
    let mut c = [256, 256, 256, 256, 0, 0, 0, 0];
    if mult {
        for v in &mut c[..4] { *v = r.sb(n)?; }
    }
    if add {
        for v in &mut c[4..] { *v = r.sb(n)?; }
    }
    r.align();
    Ok(c)
}

fn skip_filters(r: &mut Reader) -> Result<(), String> {
    for _ in 0..r.u8()? {
        let len = match r.u8()? {
            0 => 23,
            1 => 9,
            2 => 15,
            3 => 27,
            4 | 7 => usize::from(r.u8()?) * 5 + 19,
            5 => usize::from(r.u8()?) * usize::from(r.u8()?) * 4 + 13,
            6 => 80,
            k => return Err(format!("unknown filter {k}")),
        };
        for _ in 0..len { r.u8()?; }
    }
    Ok(())
}

/// Applies one PlaceObject2/3 tag to the display list.
fn place(tag: &Tag, list: &mut BTreeMap<u16, Placed>) -> Result<(), String> {
    let mut r = Reader::new(&tag.body);
    let flags = r.u8()?;
    let flags2 = if tag.code == 70 { r.u8()? } else { 0 };
    let depth = r.u16()?;
    if flags2 & 8 != 0 || (flags2 & 16 != 0 && flags & 2 != 0) {
        cstring(&mut r)?;
    }
    let new_id = if flags & 2 != 0 { Some(r.u16()?) } else { None };
    let mut item = match (flags & 1 != 0, list.get(&depth)) {
        (true, Some(old)) => old.clone(),
        _ => Placed { id: 0, matrix: IDENTITY, color: None, clip_depth: 0, name: String::new(), blend: 0, visible: true },
    };
    if let Some(id) = new_id { item.id = id; }
    if flags & 4 != 0 { item.matrix = read_matrix(&mut r)?; }
    if flags & 8 != 0 { item.color = Some(color_transform(&mut r)?); }
    if flags & 16 != 0 { r.u16()?; }
    if flags & 32 != 0 { item.name = cstring(&mut r)?; }
    if flags & 64 != 0 { item.clip_depth = r.u16()?; }
    if flags2 & 1 != 0 { skip_filters(&mut r)?; }
    if flags2 & 2 != 0 { item.blend = r.u8()?; }
    if flags2 & 4 != 0 { r.u8()?; }
    if flags2 & 32 != 0 { item.visible = r.u8()? != 0; }
    list.insert(depth, item);
    Ok(())
}

/// Every character id these tags place, in any frame.
pub fn placed_ids(tags: &[Tag]) -> std::collections::BTreeSet<u16> {
    let mut list = BTreeMap::new();
    let mut ids = std::collections::BTreeSet::new();
    for tag in tags.iter().filter(|t| matches!(t.code, 26 | 70)) {
        if place(tag, &mut list).is_ok() {
            ids.extend(list.values().map(|p: &Placed| p.id).filter(|&id| id != 0));
        }
    }
    ids
}

/// The display list as it stands at `frame` (0-based).
pub fn frame_list(tags: &[Tag], frame: usize) -> BTreeMap<u16, Placed> {
    let mut list = BTreeMap::new();
    let mut current = 0;
    for tag in tags {
        match tag.code {
            // A damaged placement only drops that object from the preview.
            26 | 70 => { let _ = place(tag, &mut list); }
            28 if tag.body.len() >= 2 => { list.remove(&u16::from_le_bytes([tag.body[0], tag.body[1]])); }
            1 => {
                if current == frame { break; }
                current += 1;
            }
            _ => {}
        }
    }
    list
}

pub struct Text {
    pub bounds: Rect,
    pub size: u16,
    pub color: [u8; 4],
    pub align: u8,
    pub variable: String,
    pub text: String,
    pub font: Option<u16>,
    pub wrap: bool,
}

pub fn parse_text(body: &[u8]) -> Result<Text, String> {
    let mut r = Reader::new(body);
    r.u16()?;
    let bounds = read_rect(&mut r)?;
    r.align();
    let (f, g) = (r.u8()?, r.u8()?);
    let mut t = Text { bounds, size: 240, color: [0, 0, 0, 255], align: 0, variable: String::new(), text: String::new(), font: None, wrap: f & 0x40 != 0 };
    if f & 1 != 0 { t.font = Some(r.u16()?); }
    if g & 0x80 != 0 { cstring(&mut r)?; }
    if f & 1 != 0 || g & 0x80 != 0 { t.size = r.u16()?; }
    if f & 4 != 0 { t.color = [r.u8()?, r.u8()?, r.u8()?, r.u8()?]; }
    if f & 2 != 0 { r.u16()?; }
    if g & 0x20 != 0 {
        t.align = r.u8()?;
        for _ in 0..4 { r.u16()?; }
    }
    t.variable = cstring(&mut r)?;
    if f & 0x80 != 0 {
        let raw = cstring(&mut r)?;
        t.text = if g & 2 != 0 { strip_html(&raw) } else { raw };
    }
    Ok(t)
}

/// Rewrites the variable name and the initial text of a DefineEditText body.
pub fn set_edit_text(body: &[u8], variable: &str, text: &str) -> Result<Vec<u8>, String> {
    let mut r = Reader::new(body);
    r.u16()?;
    read_rect(&mut r)?;
    r.align();
    let flag_at = r.byte_pos();
    let (f, g) = (r.u8()?, r.u8()?);
    if f & 1 != 0 { r.u16()?; }
    if g & 0x80 != 0 { cstring(&mut r)?; }
    if f & 1 != 0 || g & 0x80 != 0 { r.u16()?; }
    if f & 4 != 0 { for _ in 0..4 { r.u8()?; } }
    if f & 2 != 0 { r.u16()?; }
    if g & 0x20 != 0 {
        r.u8()?;
        for _ in 0..4 { r.u16()?; }
    }
    let var_at = r.byte_pos();
    cstring(&mut r)?;
    let mut end = r.byte_pos();
    if f & 0x80 != 0 {
        cstring(&mut r)?;
        end = r.byte_pos();
    }
    let stored = if g & 2 != 0 {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace("\r\n", "\n").replace('\n', "<br>")
    } else {
        text.to_string()
    };
    let mut out = body[..var_at].to_vec();
    if !text.is_empty() || f & 0x80 != 0 {
        out[flag_at] |= 0x80;
    }
    out.extend_from_slice(variable.as_bytes());
    out.push(0);
    if !text.is_empty() || f & 0x80 != 0 {
        out.extend_from_slice(stored.as_bytes());
        out.push(0);
    }
    out.extend_from_slice(&body[end..]);
    Ok(out)
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    let s = s.replace("</p>", "\n").replace("</P>", "\n").replace("<br>", "\n").replace("<br/>", "\n").replace("<BR>", "\n");
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.trim_end_matches('\n').replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// A run of glyphs in a DefineText tag, in one style.
pub struct TextRecord {
    pub font: Option<u16>,
    pub height: u16,
    pub color: [u8; 4],
    pub x: i32,
    pub y: i32,
    /// Glyph number in the font and the distance to the next one, in twips.
    pub glyphs: Vec<(u32, i32)>,
    /// Bytes of the tag body holding the style, up to the glyph count.
    pub style: (usize, usize),
}

pub struct StaticText {
    pub id: u16,
    pub bounds: Rect,
    pub matrix: Matrix,
    pub records: Vec<TextRecord>,
    /// Where each font id is stored in the tag body.
    pub font_at: Vec<usize>,
}

/// DefineText (11) and DefineText2 (33, with alpha).
pub fn parse_static_text(code: u16, body: &[u8]) -> Result<StaticText, String> {
    let mut r = Reader::new(body);
    let id = r.u16()?;
    let bounds = read_rect(&mut r)?;
    r.align();
    let matrix = read_matrix(&mut r)?;
    r.align();
    let (glyph_bits, advance_bits) = (u32::from(r.u8()?), u32::from(r.u8()?));
    if glyph_bits > 32 || advance_bits > 32 {
        return Err("this text is damaged".into());
    }
    let mut records = Vec::new();
    // A record keeps the style of the one before it unless it says otherwise.
    let (mut font, mut height, mut color, mut x, mut y) = (None, 0, [0, 0, 0, 255], 0, 0);
    loop {
        r.align();
        let start = r.byte_pos();
        let flags = r.u8()?;
        if flags == 0 || records.len() >= MAX_ITEMS {
            break;
        }
        if flags & 8 != 0 {
            r.marks.push(r.byte_pos());
            font = Some(r.u16()?);
        }
        if flags & 4 != 0 {
            color = [r.u8()?, r.u8()?, r.u8()?, if code == 33 { r.u8()? } else { 255 }];
        }
        if flags & 1 != 0 {
            x = i32::from(r.u16()? as i16);
        }
        if flags & 2 != 0 {
            y = i32::from(r.u16()? as i16);
        }
        if flags & 8 != 0 {
            height = r.u16()?;
        }
        let style = (start, r.byte_pos());
        let count = r.u8()?;
        let mut glyphs = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            glyphs.push((r.ub(glyph_bits)?, r.sb(advance_bits)?));
        }
        let width: i32 = glyphs.iter().map(|g| g.1).fold(0, i32::saturating_add);
        records.push(TextRecord { font, height, color, x, y, glyphs, style });
        x = x.saturating_add(width);
    }
    Ok(StaticText { id, bounds, matrix, records, font_at: r.marks })
}

/// Renumbers the glyphs a static text takes from one font. Returns `None` when
/// the text does not use it.
pub(crate) fn renumber_glyphs(code: u16, body: &[u8], font: u16, map: &[u32]) -> Result<Option<Vec<u8>>, String> {
    let t = parse_static_text(code, body)?;
    if !t.records.iter().any(|r| r.font == Some(font)) {
        return Ok(None);
    }
    let number = |r: &TextRecord, g: u32| if r.font == Some(font) { map.get(g as usize).copied().unwrap_or(g) } else { g };
    let largest = t.records.iter().flat_map(|r| r.glyphs.iter().map(move |g| number(r, g.0))).max().unwrap_or(0);
    let Some(first) = t.records.first() else { return Ok(None) };
    let header = first.style.0;
    let advance_bits = u32::from(body[header - 1]);
    let glyph_bits = (32 - largest.leading_zeros()).max(u32::from(body[header - 2]));
    let mut out = body[..header - 2].to_vec();
    out.extend([glyph_bits as u8, advance_bits as u8]);
    for r in &t.records {
        out.extend(&body[r.style.0..r.style.1]);
        out.push(r.glyphs.len() as u8);
        let mut w = crate::bits::Writer::default();
        for &(g, advance) in &r.glyphs {
            w.ub(glyph_bits, number(r, g));
            w.sb(advance_bits, advance);
        }
        out.extend(w.data);
    }
    out.push(0);
    Ok(Some(out))
}

pub(crate) fn text_font_positions(code: u16, body: &[u8]) -> Vec<usize> {
    parse_static_text(code, body).map(|t| t.font_at).unwrap_or_default()
}

/// A static text's settings and characters, the way FFDec lists them.
pub fn static_text_params(code: u16, body: &[u8], fonts: &dyn Fn(u16) -> Option<Rc<Font>>) -> Result<String, String> {
    let t = parse_static_text(code, body)?;
    let b = t.bounds;
    let mut out = format!("[\nxmin {}\nymin {}\nxmax {}\nymax {}\n]", b.x0, b.y0, b.x1, b.y1);
    for r in &t.records {
        out.push_str("[\n");
        if let Some(f) = r.font {
            let _ = writeln!(out, "font {f}\nheight {}", r.height);
        }
        let c = r.color;
        let _ = writeln!(out, "color #{:02x}{:02x}{:02x}{:02x}\nx {}\ny {}", c[3], c[0], c[1], c[2], r.x, r.y);
        out.push(']');
        let font = r.font.and_then(fonts);
        for &(glyph, _) in &r.glyphs {
            let c = font.as_ref().and_then(|f| f.order.get(glyph as usize)).and_then(|&c| char::from_u32(u32::from(c)));
            out.push(c.unwrap_or('\u{fffd}'));
        }
    }
    Ok(out)
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|&c| c >= ' ')
        .map(|c| match c {
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '&' => "&amp;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}

/// Axis-aligned box in pixels: x0, y0, x1, y1.
type Box4 = [f64; 4];

fn union(a: Option<Box4>, b: Box4) -> Option<Box4> {
    Some(a.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]))
}

fn px_box(r: Rect) -> Box4 {
    [f64::from(r.x0) / 20.0, f64::from(r.y0) / 20.0, f64::from(r.x1) / 20.0, f64::from(r.y1) / 20.0]
}

fn transform(m: Matrix, b: Box4) -> Box4 {
    let f = |v: i32| f64::from(v) / 65536.0;
    let mut out = None;
    for (x, y) in [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])] {
        let p = (f(m.a) * x + f(m.c) * y + f64::from(m.x) / 20.0, f(m.b) * x + f(m.d) * y + f64::from(m.y) / 20.0);
        out = union(out, [p.0, p.1, p.0, p.1]);
    }
    out.unwrap_or(b)
}

struct Scene<'a> {
    characters: HashMap<u16, &'a Tag>,
    defs: String,
    /// Characters already written to `defs`, with their bounds.
    done: HashMap<u16, Option<Box4>>,
    items: usize,
    serial: u32,
    /// Fonts by the character id this movie uses for them.
    fonts: HashMap<u16, Rc<Font>>,
    /// Glyph outlines already written to `defs`.
    glyphs: std::collections::HashSet<(u16, u16)>,
}

impl Scene<'_> {
    /// Real glyphs when the font is available, otherwise a system font.
    fn text(&mut self, t: &Text) -> String {
        let Some((id, font)) = t.font.and_then(|id| Some((id, self.fonts.get(&id)?.clone()))) else {
            return text_svg(t);
        };
        let b = px_box(t.bounds);
        let scale = f64::from(t.size) / 20.0 / f64::from(font.nominal);
        let advance = |c: char| f64::from(font.glyph(c).or_else(|| font.glyph(' ')).map_or(0, |g| g.advance)) * scale;
        let width = |s: &str| s.chars().map(advance).sum::<f64>();
        let room = b[2] - b[0] - 4.0;
        let mut lines: Vec<String> = Vec::new();
        for paragraph in t.text.split(['\n', '\r']) {
            let mut line = String::new();
            for word in paragraph.split_inclusive(' ') {
                if t.wrap && !line.is_empty() && width(&line) + width(word.trim_end()) > room {
                    lines.push(std::mem::take(&mut line));
                }
                line.push_str(word);
            }
            lines.push(line);
        }
        let height = f64::from(i32::from(font.ascent) + i32::from(font.descent) + i32::from(font.leading)) * scale;
        let c = t.color;
        let mut out = format!("<g fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{}\">", c[0], c[1], c[2], f64::from(c[3]) / 255.0);
        for (n, line) in lines.iter().take(500).enumerate() {
            let mut x = match t.align {
                1 => b[2] - 2.0 - width(line.trim_end()),
                2 => (b[0] + b[2] - width(line.trim_end())) / 2.0,
                _ => b[0] + 2.0,
            };
            let y = b[1] + 2.0 + f64::from(font.ascent) * scale + height * n as f64;
            for ch in line.chars().take(2000) {
                if let Some(g) = font.glyph(ch) {
                    if self.glyphs.insert((id, g.code)) {
                        let _ = write!(self.defs, "<path id=\"f{id}_{}\" d=\"{}\"/>", g.code, g.path);
                    }
                    let _ = write!(out, "<use href=\"#f{id}_{}\" transform=\"matrix({scale} 0 0 {scale} {x} {y})\"/>", g.code);
                }
                x += advance(ch);
            }
        }
        out + "</g>"
    }

    fn static_text(&mut self, t: &StaticText) -> String {
        let m = t.matrix;
        let f = |v: i32| f64::from(v) / 65536.0;
        let mut out = format!("<g transform=\"matrix({} {} {} {} {} {})\">", f(m.a), f(m.b), f(m.c), f(m.d), f64::from(m.x) / 20.0, f64::from(m.y) / 20.0);
        for r in &t.records {
            let Some((id, font)) = r.font.and_then(|id| Some((id, self.fonts.get(&id)?.clone()))) else { continue };
            let scale = f64::from(r.height) / 20.0 / f64::from(font.nominal);
            let c = r.color;
            let _ = write!(out, "<g fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{}\">", c[0], c[1], c[2], f64::from(c[3]) / 255.0);
            let mut x = f64::from(r.x);
            for &(glyph, advance) in &r.glyphs {
                if let Some(g) = font.order.get(glyph as usize).and_then(|&code| font.glyph(char::from_u32(u32::from(code))?)) {
                    if self.glyphs.insert((id, g.code)) {
                        let _ = write!(self.defs, "<path id=\"f{id}_{}\" d=\"{}\"/>", g.code, g.path);
                    }
                    let _ = write!(out, "<use href=\"#f{id}_{}\" transform=\"matrix({scale} 0 0 {scale} {} {})\"/>", g.code, x / 20.0, f64::from(r.y) / 20.0);
                }
                x += f64::from(advance);
            }
            out.push_str("</g>");
        }
        out + "</g>"
    }

    /// Writes `<g id="cN">` for a character once and returns its bounds.
    fn define(&mut self, id: u16, depth: u32) -> Option<Box4> {
        if let Some(b) = self.done.get(&id) {
            return *b;
        }
        let tag = *self.characters.get(&id)?;
        self.done.insert(id, None); // guards against a sprite that contains itself
        let (body, bounds) = if SHAPE_CODES.contains(&tag.code) {
            match shape::parse(tag.code, &tag.body) {
                Ok(s) => {
                    let (defs, body) = svg::fragments(&s, &format!("c{id}_"));
                    self.defs.push_str(&defs);
                    (body, Some(px_box(s.bounds)))
                }
                Err(_) => (String::new(), None),
            }
        } else if matches!(tag.code, 11 | 33) {
            match parse_static_text(tag.code, &tag.body) {
                Ok(t) => (self.static_text(&t), Some(px_box(t.bounds))),
                Err(_) => (String::new(), None),
            }
        } else if tag.code == 37 {
            match parse_text(&tag.body) {
                Ok(t) => (self.text(&t), Some(px_box(t.bounds))),
                Err(_) => (String::new(), None),
            }
        } else if tag.code == 39 && depth < MAX_DEPTH {
            self.render(&frame_list(&tag.children, 0), depth + 1)
        } else {
            (String::new(), None)
        };
        let _ = write!(self.defs, "<g id=\"c{id}\">{body}</g>");
        self.done.insert(id, bounds);
        bounds
    }

    fn render(&mut self, list: &BTreeMap<u16, Placed>, depth: u32) -> (String, Option<Box4>) {
        let (mut out, mut bounds) = (String::new(), None);
        // Open masked groups, as the depth where each one ends.
        let mut masks: Vec<u16> = Vec::new();
        for (&level, item) in list {
            while masks.last().is_some_and(|&end| level > end) {
                out.push_str("</g>");
                masks.pop();
            }
            self.items += 1;
            if self.items > MAX_ITEMS || !item.visible {
                continue;
            }
            let child = self.define(item.id, depth);
            let f = |v: i32| f64::from(v) / 65536.0;
            let m = item.matrix;
            let place = format!("matrix({} {} {} {} {} {})", f(m.a), f(m.b), f(m.c), f(m.d), f64::from(m.x) / 20.0, f64::from(m.y) / 20.0);
            let used = format!("<use href=\"#c{}\" transform=\"{place}\"/>", item.id);
            self.serial += 1;
            if item.clip_depth > 0 {
                let n = self.serial;
                let _ = write!(self.defs, "<mask id=\"m{n}\" style=\"mask-type:alpha\" maskUnits=\"userSpaceOnUse\" x=\"-8000\" y=\"-8000\" width=\"16000\" height=\"16000\">{used}</mask>");
                let _ = write!(out, "<g mask=\"url(#m{n})\">");
                masks.push(item.clip_depth);
                continue;
            }
            if let Some(b) = child {
                bounds = union(bounds, transform(m, b));
            }
            let mut wrap = String::new();
            if let Some(c) = item.color.filter(|c| *c != [256, 256, 256, 256, 0, 0, 0, 0]) {
                let n = self.serial;
                let v: Vec<f64> = c.iter().enumerate().map(|(i, &v)| f64::from(v) / if i < 4 { 256.0 } else { 255.0 }).collect();
                // An alpha offset must not paint pixels that were empty.
                let keep = if c[7] == 0 { "" } else { "<feComposite operator=\"in\" in2=\"SourceAlpha\"/>" };
                let _ = write!(self.defs, "<filter id=\"t{n}\" x=\"-20%\" y=\"-20%\" width=\"140%\" height=\"140%\" color-interpolation-filters=\"sRGB\"><feColorMatrix values=\"{} 0 0 0 {} 0 {} 0 0 {} 0 0 {} 0 {} 0 0 0 {} {}\"/>{keep}</filter>", v[0], v[4], v[1], v[5], v[2], v[6], v[3], v[7]);
                let _ = write!(wrap, " filter=\"url(#t{n})\"");
            }
            let blend = ["", "", "", "multiply", "screen", "lighten", "darken", "difference", "plus-lighter", "", "", "", "", "overlay", "hard-light"];
            if let Some(b) = blend.get(usize::from(item.blend)).filter(|b| !b.is_empty()) {
                let _ = write!(wrap, " style=\"mix-blend-mode:{b}\"");
            }
            if wrap.is_empty() {
                out.push_str(&used);
            } else {
                let _ = write!(out, "<g{wrap}>{used}</g>");
            }
        }
        for _ in masks {
            out.push_str("</g>");
        }
        (out, bounds)
    }
}

/// Every glyph of a font in a grid.
fn glyph_sheet(font: &Font) -> Preview {
    // Few glyphs make a squarer, larger grid.
    let columns = ((font.glyphs.len() as f64).sqrt().ceil() as usize).clamp(1, 16);
    let cell = f64::from(font.nominal) * 1.25;
    let rows = font.glyphs.len().div_ceil(columns).max(1);
    let scale = if columns < 16 { 90.0 } else { 40.0 } / cell;
    let mut body = String::new();
    for (i, g) in font.glyphs.iter().enumerate() {
        let x = (i % columns) as f64 * cell;
        let y = (i / columns) as f64 * cell;
        let left = x + (cell - f64::from(g.advance)) / 2.0;
        let _ = write!(body, "<path fill=\"#000\" transform=\"translate({left} {})\" d=\"{}\"/>", y + f64::from(font.ascent), g.path);
    }
    let (w, h) = (columns as f64 * cell, rows as f64 * cell);
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {w} {h}\">{body}</svg>", w * scale, h * scale);
    Preview { svg, view: [0.0, 0.0, w * scale, h * scale], placed: Vec::new() }
}

/// Compacted fonts of a movie by character id, plus the ones it imports from `library`.
fn fonts_of(movie: &Movie, library: Option<&Movie>) -> HashMap<u16, Rc<Font>> {
    let local = |m: &Movie, id: u16| {
        m.tags.iter()
            .find(|t| t.code == 1005 && t.body.starts_with(&id.to_le_bytes()))
            .and_then(|t| font::parse(&t.body).ok())
            .map(Rc::new)
    };
    let mut fonts: HashMap<u16, Rc<Font>> = movie.tags.iter()
        .filter(|t| t.code == 1005)
        .filter_map(|t| Some((u16::from_le_bytes([*t.body.first()?, *t.body.get(1)?]), Rc::new(font::parse(&t.body).ok()?))))
        .collect();
    let Some(library) = library else { return fonts };
    let exported: HashMap<String, u16> = crate::info::exports(&library.tags).into_iter().map(|(id, name)| (name, id)).collect();
    for (id, name) in imports(&movie.tags) {
        if let Some(font) = exported.get(&name).and_then(|&e| local(library, e)) {
            fonts.insert(id, font);
        }
    }
    fonts
}

/// Character ids and names from ImportAssets2 tags.
pub fn imports(tags: &[Tag]) -> Vec<(u16, String)> {
    let mut out = Vec::new();
    for tag in tags.iter().filter(|t| t.code == 71) {
        let mut parts = || -> Result<(), String> {
            let mut r = Reader::new(&tag.body);
            cstring(&mut r)?;
            r.u16()?;
            for _ in 0..r.u16()? {
                let id = r.u16()?;
                out.push((id, cstring(&mut r)?));
            }
            Ok(())
        };
        // A damaged tag only loses its own imports.
        let _ = parts();
    }
    out
}

fn text_svg(t: &Text) -> String {
    let b = px_box(t.bounds);
    let size = f64::from(t.size) / 20.0;
    let (x, anchor) = match t.align {
        1 => (b[2] - 2.0, "end"),
        2 => ((b[0] + b[2]) / 2.0, "middle"),
        _ => (b[0] + 2.0, "start"),
    };
    let c = t.color;
    format!(
        "<text x=\"{x}\" y=\"{}\" font-family=\"Arial Narrow,Arial,sans-serif\" font-size=\"{size}\" text-anchor=\"{anchor}\" fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{}\">{}</text>",
        b[1] + 2.0 + size * 0.85, c[0], c[1], c[2], f64::from(c[3]) / 255.0, escape(&t.text)
    )
}

pub struct Preview {
    pub svg: String,
    /// x, y, width, height of the picture in movie pixels.
    pub view: [f64; 4],
    pub placed: Vec<(u16, Placed)>,
}

impl Movie {
    /// The font a character id stands for, whether defined here or imported.
    pub fn font(&self, id: u16, library: Option<&Movie>) -> Option<Rc<Font>> {
        fonts_of(self, library).remove(&id)
    }

    /// SVG of a character at a frame. Id `None` is the main timeline.
    pub fn preview(&self, id: Option<u16>, frame: usize, library: Option<&Movie>) -> Result<Preview, String> {
        let font_tag = id.and_then(|id| self.tags.iter().find(|t| t.code == 1005 && t.body.starts_with(&id.to_le_bytes())));
        if let Some(tag) = font_tag {
            return Ok(glyph_sheet(&font::parse(&tag.body)?));
        }
        let characters = self.tags.iter()
            .filter(|t| SHAPE_CODES.contains(&t.code) || matches!(t.code, 11 | 33 | 37 | 39))
            .filter_map(|t| Some((u16::from_le_bytes([*t.body.first()?, *t.body.get(1)?]), t)))
            .collect();
        let mut scene = Scene { characters, defs: String::new(), done: HashMap::new(), items: 0, serial: 0, fonts: fonts_of(self, library), glyphs: Default::default() };
        let tags: Option<&[Tag]> = match id {
            None => Some(&self.tags),
            Some(id) => {
                let tag = *scene.characters.get(&id).ok_or("nothing to preview for this id")?;
                (tag.code == 39).then_some(tag.children.as_slice())
            }
        };
        let (body, bounds, placed) = match (tags, id) {
            (Some(tags), _) => {
                let list = frame_list(tags, frame);
                // Size the picture over every frame so it does not jump while stepping.
                let frames = tags.iter().filter(|t| t.code == 1).count().min(200);
                let mut all = None;
                for i in 0..frames {
                    if let (_, Some(b)) = scene.render(&frame_list(tags, i), 0) {
                        all = union(all, b);
                    }
                }
                scene.items = 0;
                let (body, own) = scene.render(&list, 0);
                (body, all.or(own), list.into_iter().collect())
            }
            (None, Some(id)) => {
                let b = scene.define(id, 0);
                (format!("<use href=\"#c{id}\"/>"), b, Vec::new())
            }
            (None, None) => return Err("nothing to preview".into()),
        };
        let b = bounds.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let (w, h) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\"><defs>{}</defs>{body}</svg>", b[0], b[1], scene.defs);
        Ok(Preview { svg, view: [b[0], b[1], w, h], placed })
    }
}

/// A text field's settings as the lines FFDec lists them in, then its initial text.
pub fn text_params(body: &[u8]) -> Result<(Vec<(&'static str, String)>, String), String> {
    let mut r = Reader::new(body);
    r.u16()?;
    let b = read_rect(&mut r)?;
    r.align();
    let (f, g) = (r.u8()?, r.u8()?);
    let mut p: Vec<(&'static str, String)> = vec![("xmin", b.x0.to_string()), ("ymin", b.y0.to_string()), ("xmax", b.x1.to_string()), ("ymax", b.y1.to_string())];
    for (bit, byte, name) in [(0x40, f, "wordwrap"), (0x20, f, "multiline"), (0x10, f, "password"), (0x08, f, "readonly"), (0x40, g, "autosize"), (0x10, g, "noselect"), (0x08, g, "border"), (0x04, g, "wasstatic"), (0x02, g, "html"), (0x01, g, "useoutlines")] {
        if byte & bit != 0 { p.push((name, "1".into())); }
    }
    if f & 1 != 0 { p.push(("font", r.u16()?.to_string())); }
    if g & 0x80 != 0 { p.push(("fontclass", cstring(&mut r)?)); }
    if f & 1 != 0 || g & 0x80 != 0 { p.push(("height", r.u16()?.to_string())); }
    if f & 4 != 0 {
        let c = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
        p.push(("color", format!("#{:02x}{:02x}{:02x}{:02x}", c[3], c[0], c[1], c[2])));
    }
    if f & 2 != 0 { p.push(("maxlength", r.u16()?.to_string())); }
    if g & 0x20 != 0 {
        let align = r.u8()?;
        p.push(("align", ["left", "right", "center", "justify"][usize::from(align.min(3))].into()));
        for name in ["leftmargin", "rightmargin", "indent"] { p.push((name, r.u16()?.to_string())); }
        p.push(("leading", (r.u16()? as i16).to_string()));
    }
    let variable = cstring(&mut r)?;
    if !variable.is_empty() { p.push(("variablename", variable)); }
    let text = if f & 0x80 != 0 { cstring(&mut r)? } else { String::new() };
    Ok((p, text))
}

#[cfg(test)]
mod edit_text_tests {
    use super::*;

    #[test]
    fn rewrites_the_text_and_variable_of_an_edit_text() {
        // Id 1, empty bounds, flags: has text; no font; variable "v", text "hi".
        let body = vec![1, 0, 0x08, 0, 0x80, 0, b'v', 0, b'h', b'i', 0];
        let parsed = parse_text(&body).unwrap();
        assert_eq!((parsed.variable.as_str(), parsed.text.as_str()), ("v", "hi"));
        let changed = set_edit_text(&body, "name", "Hello & bye").unwrap();
        let again = parse_text(&changed).unwrap();
        assert_eq!((again.variable.as_str(), again.text.as_str()), ("name", "Hello & bye"));
    }
}
