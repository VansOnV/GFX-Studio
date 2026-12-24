//! Scaleform compacted fonts (tag 1005), decoded to SVG paths.
//! Port of FFDec's FontType, GlyphType, ContourType and EdgeType readers.
use std::fmt::Write;

mod cff;
mod ttf;
mod write;

#[derive(Clone, PartialEq, Debug)]
pub struct Glyph {
    pub code: u16,
    pub advance: i16,
    pub path: String,
    /// x0, y0, x1, y1.
    pub bounds: [i32; 4],
    pub contours: Vec<Contour>,
}

/// A closed outline: a start point and edges relative to the point before.
#[derive(Clone, PartialEq, Debug)]
pub struct Contour {
    pub x: i32,
    pub y: i32,
    pub edges: Vec<Edge>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Font {
    pub name: String,
    /// 1 is italic, 2 is bold; the other bits are Scaleform's.
    pub flags: u16,
    /// Units per em: glyph coordinates are relative to this.
    pub nominal: u16,
    pub ascent: i16,
    pub descent: i16,
    pub leading: i16,
    /// Sorted by character code.
    pub glyphs: Vec<Glyph>,
    /// Character codes in the order of the file, which DefineText indexes.
    pub order: Vec<u16>,
    /// Extra distance between two character codes.
    pub kerning: Vec<(u16, u16, i16)>,
    /// Whatever follows the font in the tag.
    pub rest: Vec<u8>,
}

impl Font {
    /// An SVG of `text` set in this font, `px` pixels per em, on one line.
    pub fn sample_svg(&self, text: &str, px: f64) -> String {
        let scale = px / f64::from(self.nominal);
        let mut body = String::new();
        let mut x = 0.0;
        for ch in text.chars().take(200) {
            let Some(g) = self.glyph(ch).or_else(|| self.glyph(' ')) else { continue };
            if !g.path.is_empty() {
                let _ = write!(body, "<path d=\"{}\" transform=\"matrix({scale} 0 0 {scale} {x} {})\"/>", g.path, f64::from(self.ascent) * scale);
            }
            x += f64::from(g.advance) * scale;
        }
        let h = f64::from(i32::from(self.ascent) + i32::from(self.descent)).max(1.0) * scale;
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\"><g fill=\"#000\">{body}</g></svg>", x.max(1.0).ceil() + 4.0, h.ceil() + 4.0)
    }

    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        let code = u16::try_from(u32::from(c)).ok()?;
        self.glyphs.binary_search_by_key(&code, |g| g.code).ok().map(|i| &self.glyphs[i])
    }
}

/// Caps work on damaged files, where offsets can point anywhere.
const MAX_EDGES: usize = 2_000_000;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Result<u8, String> {
        let b = *self.data.get(self.pos).ok_or("font data is cut off")?;
        self.pos += 1;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes([self.u8()?, self.u8()?, self.u8()?, self.u8()?]))
    }
    /// One or two bytes, signed; the low bit says which.
    fn s15(&mut self) -> Result<i32, String> {
        let t = i32::from(self.u8()? as i8);
        if t & 1 == 0 {
            return Ok(t >> 1);
        }
        Ok(((t >> 1) & 0x7f) | (i32::from(self.u8()? as i8) << 7))
    }
    fn u15(&mut self) -> Result<u32, String> {
        let t = u32::from(self.u8()?);
        if t & 1 == 0 {
            return Ok(t >> 1);
        }
        Ok((t >> 1) | (u32::from(self.u8()?) << 7))
    }
    fn u30(&mut self) -> Result<usize, String> {
        let t = u32::from(self.u8()?);
        let mut v = t >> 2;
        let mut shift = 6;
        for _ in 0..t & 3 {
            v |= u32::from(self.u8()?) << shift;
            shift += 8;
        }
        Ok(v as usize)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge {
    Horizontal(i32),
    Vertical(i32),
    Line(i32, i32),
    Quad(i32, i32, i32, i32),
}

/// An edge is 2 to 10 bytes: the low nibble of the first gives the layout.
fn edge(r: &mut Reader) -> Result<Edge, String> {
    const LEN: [usize; 16] = [2, 3, 2, 3, 2, 3, 4, 5, 3, 4, 5, 6, 7, 8, 9, 10];
    let first = r.u8()?;
    let kind = usize::from(first & 0xf);
    let mut raw = [0i32; 10];
    for b in raw.iter_mut().take(LEN[kind]).skip(1) {
        *b = i32::from(r.u8()?);
    }
    let f = i32::from(first) >> 4;
    let [_, a, b, c, d, e, g, h, i, j] = raw;
    // Sign-extends the low byte.
    let s = |v: i32| i32::from(v as u8 as i8);
    Ok(match kind {
        0 => Edge::Horizontal(f | (s(a) << 4)),
        1 => Edge::Horizontal(f | (a << 4) | (s(b) << 12)),
        2 => Edge::Vertical(f | (s(a) << 4)),
        3 => Edge::Vertical(f | (a << 4) | (s(b) << 12)),
        4 => Edge::Line(f | (s(a << 6) >> 2), s(a) >> 2),
        5 => Edge::Line(f | (s(a << 2) << 2), (a >> 6) | (s(b) << 2)),
        6 => Edge::Line(f | (a << 4) | (s(b << 6) << 6), (b >> 2) | (s(c) << 6)),
        7 => Edge::Line(f | (a << 4) | (s(b << 2) << 10), (b >> 6) | (c << 2) | (s(d) << 10)),
        8 => Edge::Quad(f | (s(a << 7) >> 3), s(a << 2) >> 3, (a >> 6) | (s(b << 5) >> 3), s(b) >> 3),
        9 => Edge::Quad(f | (s(a << 5) >> 1), (a >> 3) | (s(b << 6) >> 1), (b >> 2) | (s(c << 7) >> 1), s(c) >> 1),
        10 => Edge::Quad(f | (s(a << 3) << 1), (a >> 5) | (s(b << 2) << 1), (b >> 6) | (s(c << 1) << 1), (c >> 7) | (s(d) << 1)),
        11 => Edge::Quad(f | (s(a << 1) << 3), (a >> 7) | (b << 1) | (s(c << 6) << 3), (c >> 2) | (s(d << 3) << 3), (d >> 5) | (s(e) << 3)),
        12 => Edge::Quad(f | (a << 4) | (s(b << 7) << 5), (b >> 1) | (s(c << 2) << 5), (c >> 6) | (d << 2) | (s(e << 5) << 5), (e >> 3) | (s(g) << 5)),
        13 => Edge::Quad(f | (a << 4) | (s(b << 5) << 7), (b >> 3) | (c << 5) | (s(d << 6) << 7), (d >> 2) | (e << 6) | (s(g << 7) << 7), (g >> 1) | (s(h) << 7)),
        14 => Edge::Quad(f | (a << 4) | (s(b << 3) << 9), (b >> 5) | (c << 3) | (s(d << 2) << 9), (d >> 6) | (e << 2) | (s(g << 1) << 9), (g >> 7) | (h << 1) | (s(i) << 9)),
        _ => Edge::Quad(f | (a << 4) | (s(b << 1) << 11), (b >> 7) | (c << 1) | (d << 9) | (s(e << 6) << 11), (e >> 2) | (g << 6) | (s(h << 3) << 11), (h >> 5) | (i << 3) | (s(j) << 11)),
    })
}

/// The glyph at `at`; `base` is where its font starts.
fn glyph(data: &[u8], base: usize, at: usize, budget: &mut usize) -> Result<([i32; 4], Vec<Contour>), String> {
    let mut r = Reader { data, pos: at };
    let bounds = [r.s15()?, r.s15()?, r.s15()?, r.s15()?];
    let mut contours = Vec::new();
    for _ in 0..r.u15()? {
        let (x, y) = (r.s15()?, r.s15()?);
        let head = r.u30()?;
        // Contours can reuse an edge list stored earlier in the font.
        let mut shared = Reader { data, pos: base + (head >> 1) };
        let (source, count) = if head & 1 == 1 {
            let n = shared.u30()? >> 1;
            (&mut shared, n)
        } else {
            (&mut r, head >> 1)
        };
        *budget = budget.checked_sub(count + 1).ok_or("font has too much outline data")?;
        let edges = (0..count).map(|_| edge(source)).collect::<Result<_, _>>()?;
        contours.push(Contour { x, y, edges });
    }
    Ok((bounds, contours))
}

/// SVG path data of an outline.
pub fn path_of(contours: &[Contour]) -> String {
    let mut path = String::new();
    for c in contours {
        let (mut x, mut y) = (c.x, c.y);
        let _ = write!(path, "M{x} {y}");
        for edge in &c.edges {
            match *edge {
                Edge::Horizontal(dx) => { x += dx; let _ = write!(path, "H{x}"); }
                Edge::Vertical(dy) => { y += dy; let _ = write!(path, "V{y}"); }
                Edge::Line(dx, dy) => { x += dx; y += dy; let _ = write!(path, "L{x} {y}"); }
                Edge::Quad(cx, cy, ax, ay) => {
                    let (cx, cy) = (x + cx, y + cy);
                    (x, y) = (cx + ax, cy + ay);
                    let _ = write!(path, "Q{cx} {cy} {x} {y}");
                }
            }
        }
        path.push('Z');
    }
    path
}

/// Parses the body of a DefineCompactedFont tag: a character id, then a font.
pub fn parse(body: &[u8]) -> Result<Font, String> {
    let base = 2;
    let mut r = Reader { data: body, pos: base };
    let mut name = Vec::new();
    loop {
        match r.u8()? {
            0 => break,
            b => name.push(b),
        }
    }
    let flags = r.u16()?;
    let nominal = r.u16()?.max(1);
    let (ascent, descent, leading) = (r.u16()? as i16, r.u16()? as i16, r.u16()? as i16);
    let count = r.u32()? as usize;
    let outline_bytes = r.u32()? as usize;
    r.pos = r.pos.checked_add(outline_bytes).ok_or("font data is cut off")?;
    let mut table = Vec::new();
    for _ in 0..count {
        table.push((r.u16()?, r.u16()? as i16, r.u32()? as usize));
    }
    let mut budget = MAX_EDGES;
    let order = table.iter().map(|g| g.0).collect();
    let mut glyphs = Vec::with_capacity(table.len());
    let table_end = r.pos;
    for (code, advance, offset) in table {
        let (bounds, contours) = glyph(body, base, base.saturating_add(offset), &mut budget)?;
        glyphs.push(Glyph { code, advance, path: path_of(&contours), bounds, contours });
    }
    glyphs.sort_by_key(|g| g.code);
    r.pos = table_end;
    let mut kerning = Vec::new();
    for _ in 0..r.u30().unwrap_or(0) {
        kerning.push((r.u16()?, r.u16()?, r.u16()? as i16));
    }
    let rest = body.get(r.pos..).unwrap_or_default().to_vec();
    Ok(Font { name: String::from_utf8_lossy(&name).into_owned(), flags, nominal, ascent, descent, leading, glyphs, order, kerning, rest })
}

pub use ttf::{to_otf, to_ttf};
pub use write::{encode, from_ttf, TtfFont};
