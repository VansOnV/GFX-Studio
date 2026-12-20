//! Writing compacted fonts, and taking glyphs from TrueType and OpenType files.
//! The byte layouts follow FFDec's FontType, ContourType and EdgeType writers.
use super::{path_of, Contour, Edge, Font, Glyph};
use std::collections::HashMap;
use ttf_parser::{Face, OutlineBuilder};

/// Largest coordinate a two byte number holds.
const LIMIT: i32 = 16383;

fn s15(out: &mut Vec<u8>, v: i32) {
    let v = v.clamp(-LIMIT - 1, LIMIT);
    if (-64..=63).contains(&v) {
        out.push((v << 1) as u8);
    } else {
        out.extend([((v << 1) | 1) as u8, (v >> 7) as u8]);
    }
}

fn u15(out: &mut Vec<u8>, v: usize) {
    let v = v.min(0x7fff);
    if v <= 127 {
        out.push((v << 1) as u8);
    } else {
        out.extend([((v << 1) | 1) as u8, (v >> 7) as u8]);
    }
}

fn u30(out: &mut Vec<u8>, v: usize) {
    let extra = match v {
        0..=0x3f => 0,
        0x40..=0x3fff => 1,
        0x4000..=0x3f_ffff => 2,
        _ => 3,
    };
    out.push(((v << 2) | extra) as u8);
    for i in 0..extra {
        out.push((v >> (6 + 8 * i)) as u8);
    }
}

/// Signed values of `bits` each, low bit first, after a 4 bit kind.
fn pack(out: &mut Vec<u8>, kind: u8, bits: u32, values: &[i32]) {
    let mut acc = u128::from(kind);
    let mut used = 4;
    for &v in values {
        acc |= (v as u128 & ((1 << bits) - 1)) << used;
        used += bits;
    }
    out.extend_from_slice(&acc.to_le_bytes()[..used.div_ceil(8) as usize]);
}

fn fits(values: &[i32], bits: u32) -> bool {
    let half = 1i32 << (bits - 1);
    values.iter().all(|v| (-half..half).contains(v))
}

/// The smallest form of one edge.
fn edge(out: &mut Vec<u8>, e: Edge) {
    match e {
        Edge::Horizontal(x) if fits(&[x], 12) => pack(out, 0, 12, &[x]),
        Edge::Horizontal(x) => pack(out, 1, 20, &[x]),
        Edge::Vertical(y) if fits(&[y], 12) => pack(out, 2, 12, &[y]),
        Edge::Vertical(y) => pack(out, 3, 20, &[y]),
        Edge::Line(x, y) => {
            let (kind, bits) = [(4, 6), (5, 10), (6, 14)].into_iter().find(|&(_, b)| fits(&[x, y], b)).unwrap_or((7, 18));
            pack(out, kind, bits, &[x, y]);
        }
        Edge::Quad(a, b, c, d) => {
            let v = [a, b, c, d];
            let (kind, bits) = (0..7u8).map(|i| (8 + i, 5 + 2 * u32::from(i))).find(|&(_, b)| fits(&v, b)).unwrap_or((15, 19));
            pack(out, kind, bits, &v);
        }
    }
}

/// Everything that makes up a glyph's outline, to find equal ones.
fn whole(g: &Glyph) -> Vec<u8> {
    let mut key = Vec::new();
    for v in g.bounds {
        s15(&mut key, v);
    }
    for c in &g.contours {
        s15(&mut key, c.x);
        s15(&mut key, c.y);
        u30(&mut key, c.edges.len());
        for &e in &c.edges {
            edge(&mut key, e);
        }
    }
    key
}

/// The body of a DefineCompactedFont tag. Glyphs are stored in the order given.
pub fn encode(id: u16, font: &Font) -> Vec<u8> {
    let mut out: Vec<u8> = font.name.bytes().filter(|&b| b != 0).collect();
    out.push(0);
    for v in [font.flags, font.nominal, font.ascent as u16, font.descent as u16, font.leading as u16] {
        out.extend(v.to_le_bytes());
    }
    out.extend((font.glyphs.len() as u32).to_le_bytes());
    let outlines_at = out.len() + 4;
    let mut outlines = Vec::new();
    let mut offsets = Vec::with_capacity(font.glyphs.len());
    // Where each edge list was written, so equal ones are stored once.
    let mut seen: HashMap<Vec<u8>, usize> = HashMap::new();
    // Glyphs that look the same share their data, as gfxexport does it.
    let mut same: HashMap<Vec<u8>, u32> = HashMap::new();
    for g in &font.glyphs {
        let at = (outlines_at + outlines.len()) as u32;
        let offset = *same.entry(whole(g)).or_insert(at);
        offsets.push(offset);
        if offset != at {
            continue;
        }
        for v in g.bounds {
            s15(&mut outlines, v);
        }
        u15(&mut outlines, g.contours.len());
        for c in g.contours.iter().take(0x7fff) {
            s15(&mut outlines, c.x);
            s15(&mut outlines, c.y);
            let mut list = Vec::new();
            u30(&mut list, c.edges.len() << 1);
            for &e in &c.edges {
                edge(&mut list, e);
            }
            match seen.get(&list) {
                Some(&at) if list.len() > 4 => u30(&mut outlines, (at << 1) | 1),
                _ => {
                    seen.insert(list.clone(), outlines_at + outlines.len());
                    outlines.extend(list);
                }
            }
        }
    }
    out.extend((outlines.len() as u32).to_le_bytes());
    out.extend(outlines);
    for (g, offset) in font.glyphs.iter().zip(offsets) {
        out.extend(g.code.to_le_bytes());
        out.extend(g.advance.to_le_bytes());
        out.extend(offset.to_le_bytes());
    }
    u30(&mut out, font.kerning.len());
    for &(a, b, advance) in &font.kerning {
        out.extend(a.to_le_bytes());
        out.extend(b.to_le_bytes());
        out.extend(advance.to_le_bytes());
    }
    out.extend(&font.rest);
    [id.to_le_bytes().to_vec(), out].concat()
}

/// Collects a TrueType outline as compacted font contours, y pointing down.
struct Outline {
    scale: f32,
    contours: Vec<Contour>,
    /// Where the pen is, in font units before rounding.
    at: (f32, f32),
    pen: (i32, i32),
    bounds: Option<[i32; 4]>,
}

impl Outline {
    fn point(&mut self, x: f32, y: f32) -> (i32, i32) {
        let to = |v: f32| ((v * self.scale).round() as i32).clamp(-LIMIT, LIMIT);
        let (x, y) = (to(x), to(-y));
        let b = self.bounds.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        (x, y)
    }

    fn push(&mut self, e: Edge) {
        if let Some(c) = self.contours.last_mut() {
            c.edges.push(e);
        }
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        self.pen = self.point(x, y);
        self.contours.push(Contour { x: self.pen.0, y: self.pen.1, edges: Vec::new() });
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        let p = self.point(x, y);
        let (dx, dy) = (p.0 - self.pen.0, p.1 - self.pen.1);
        match (dx, dy) {
            (0, 0) => return,
            (_, 0) => self.push(Edge::Horizontal(dx)),
            (0, _) => self.push(Edge::Vertical(dy)),
            _ => self.push(Edge::Line(dx, dy)),
        }
        self.pen = p;
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.at = (x, y);
        let c = self.point(cx, cy);
        let p = self.point(x, y);
        if p == self.pen && c == self.pen {
            return;
        }
        self.push(Edge::Quad(c.0 - self.pen.0, c.1 - self.pen.1, p.0 - c.0, p.1 - c.1));
        self.pen = p;
    }

    /// Compacted fonts only have quadratic curves, so each cubic becomes four.
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let p = [self.at, (ax, ay), (bx, by), (x, y)];
        let on = |t: f32, i: fn((f32, f32)) -> f32| {
            let u = 1.0 - t;
            u * u * u * i(p[0]) + 3.0 * u * u * t * i(p[1]) + 3.0 * u * t * t * i(p[2]) + t * t * t * i(p[3])
        };
        let slope = |t: f32, i: fn((f32, f32)) -> f32| {
            let u = 1.0 - t;
            3.0 * u * u * (i(p[1]) - i(p[0])) + 6.0 * u * t * (i(p[2]) - i(p[1])) + 3.0 * t * t * (i(p[3]) - i(p[2]))
        };
        const PARTS: u8 = 4;
        let step = 1.0 / f32::from(PARTS);
        for n in 0..PARTS {
            let (t0, t1) = (f32::from(n) * step, f32::from(n + 1) * step);
            // Average of the control points the two ends of this piece suggest.
            let cx = (on(t0, |p| p.0) + slope(t0, |p| p.0) * step / 2.0 + on(t1, |p| p.0) - slope(t1, |p| p.0) * step / 2.0) / 2.0;
            let cy = (on(t0, |p| p.1) + slope(t0, |p| p.1) * step / 2.0 + on(t1, |p| p.1) - slope(t1, |p| p.1) * step / 2.0) / 2.0;
            self.quad_to(cx, cy, on(t1, |p| p.0), on(t1, |p| p.1));
        }
    }

    fn close(&mut self) {
        // The outline closes by itself, so a final line back to the start is not stored.
        let Some(c) = self.contours.last_mut() else { return };
        if self.pen == (c.x, c.y) && matches!(c.edges.last(), Some(Edge::Line(..) | Edge::Horizontal(_) | Edge::Vertical(_))) {
            c.edges.pop();
        }
        if c.edges.is_empty() {
            self.contours.pop();
        }
    }
}

/// Glyphs and metrics read from a TrueType or OpenType file.
pub struct TtfFont {
    pub name: String,
    pub flags: u16,
    pub ascent: i16,
    pub descent: i16,
    pub leading: i16,
    pub glyphs: Vec<Glyph>,
    /// Wanted characters the file has no glyph for.
    pub missing: Vec<char>,
}

/// Reads the wanted characters, scaled to `nominal` units per em.
pub fn from_ttf(data: &[u8], nominal: u16, wanted: impl IntoIterator<Item = u16>) -> Result<TtfFont, String> {
    let face = Face::parse(data, 0).map_err(|e| format!("this is not a TrueType or OpenType font: {e}"))?;
    let scale = f32::from(nominal) / f32::from(face.units_per_em());
    let units = |v: i16| (f32::from(v) * scale).round() as i16;
    let mut glyphs = Vec::new();
    let mut missing = Vec::new();
    let mut codes: Vec<u16> = wanted.into_iter().collect();
    codes.sort_unstable();
    codes.dedup();
    for code in codes {
        let Some(c) = char::from_u32(u32::from(code)) else { continue };
        let Some(id) = face.glyph_index(c) else {
            missing.push(c);
            continue;
        };
        let mut outline = Outline { scale, contours: Vec::new(), at: (0.0, 0.0), pen: (0, 0), bounds: None };
        face.outline_glyph(id, &mut outline);
        let advance = (f32::from(face.glyph_hor_advance(id).unwrap_or(0)) * scale).round() as i16;
        let bounds = outline.bounds.unwrap_or_default();
        glyphs.push(Glyph { code, advance, path: path_of(&outline.contours), bounds, contours: outline.contours });
    }
    let name = face.names().into_iter()
        .filter(|n| n.name_id == ttf_parser::name_id::FAMILY)
        .find_map(|n| n.to_string())
        .unwrap_or_else(|| "New font".into());
    Ok(TtfFont {
        name,
        flags: u16::from(face.is_italic()) | (u16::from(face.is_bold()) << 1),
        ascent: units(face.ascender()),
        descent: units(face.descender()).saturating_neg(),
        leading: units(face.line_gap()),
        glyphs,
        missing,
    })
}

impl Font {
    /// Takes the glyphs of `ttf`, keeping those it has no replacement for.
    pub(crate) fn merge(&mut self, ttf: &[Glyph]) {
        for new in ttf {
            match self.glyphs.binary_search_by_key(&new.code, |g| g.code) {
                Ok(i) => self.glyphs[i] = new.clone(),
                Err(i) => self.glyphs.insert(i, new.clone()),
            }
        }
        self.order = self.glyphs.iter().map(|g| g.code).collect();
    }
}
