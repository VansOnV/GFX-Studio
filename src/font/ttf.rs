//! Writes a Scaleform font as a TrueType (.ttf) file. Outlines are already quadratic, so they map directly.
use super::{Contour, Edge, Font};
use std::collections::HashMap;

pub(super) struct Pt {
    pub x: i32,
    pub y: i32,
    pub on: bool,
}

/// Points of one contour, y flipped to point up. The first point is always on the curve.
fn points(c: &Contour, k: f64) -> Vec<Pt> {
    let s = |v: i32| (f64::from(v) * k).round() as i32;
    let (mut x, mut y) = (c.x, c.y);
    let mut v = vec![Pt { x: s(x), y: -s(y), on: true }];
    for e in &c.edges {
        match *e {
            Edge::Horizontal(dx) => { x += dx; v.push(Pt { x: s(x), y: -s(y), on: true }); }
            Edge::Vertical(dy) => { y += dy; v.push(Pt { x: s(x), y: -s(y), on: true }); }
            Edge::Line(dx, dy) => { x += dx; y += dy; v.push(Pt { x: s(x), y: -s(y), on: true }); }
            Edge::Quad(cx, cy, ax, ay) => {
                let (qx, qy) = (x + cx, y + cy);
                v.push(Pt { x: s(qx), y: -s(qy), on: false });
                (x, y) = (qx + ax, qy + ay);
                v.push(Pt { x: s(x), y: -s(y), on: true });
            }
        }
    }
    // A contour that ends where it began closes by itself.
    if v.len() > 1 && v.last().is_some_and(|l| l.on && l.x == v[0].x && l.y == v[0].y) {
        v.pop();
    }
    v
}

fn area(p: &[Pt]) -> i64 {
    let n = p.len();
    (0..n).map(|i| { let (a, b) = (&p[i], &p[(i + 1) % n]); i64::from(a.x) * i64::from(b.y) - i64::from(b.x) * i64::from(a.y) }).sum()
}

fn u16b(o: &mut Vec<u8>, v: u16) { o.extend(v.to_be_bytes()); }
fn i16b(o: &mut Vec<u8>, v: i16) { o.extend(v.to_be_bytes()); }
fn u32b(o: &mut Vec<u8>, v: u32) { o.extend(v.to_be_bytes()); }
fn clamp16(v: i32) -> i16 { v.clamp(-32768, 32767) as i16 }

struct G {
    data: Vec<u8>,
    outline: Vec<Vec<Pt>>,
    bbox: [i16; 4],
    points: usize,
    contours: usize,
    advance: u16,
}

fn checksum(d: &[u8]) -> u32 {
    d.chunks(4).fold(0u32, |a, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        a.wrapping_add(u32::from_be_bytes(w))
    })
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// A .ttf file for `font`. Characters without a glyph are left out; the file always has an empty .notdef.
pub fn to_ttf(font: &Font) -> Vec<u8> {
    build(font, false)
}

/// An OpenType file with CFF outlines (.otf) for `font`.
pub fn to_otf(font: &Font) -> Vec<u8> {
    build(font, true)
}

fn build(font: &Font, cff: bool) -> Vec<u8> {
    let nominal = f64::from(font.nominal.max(1));
    let upem: u16 = if (16.0..=16384.0).contains(&nominal) { font.nominal } else { 1024 };
    let k = f64::from(upem) / nominal;
    let sc = |v: i16| (f64::from(v) * k).round() as i32;

    let mut glyphs = vec![G { data: Vec::new(), outline: Vec::new(), bbox: [0; 4], points: 0, contours: 0, advance: (f64::from(upem) * 0.5) as u16 }];
    let mut codes: Vec<(u16, u16)> = Vec::new();
    for g in &font.glyphs {
        if g.code == 0xFFFF || codes.iter().any(|c| c.0 == g.code) { continue; }
        let mut cs: Vec<Vec<Pt>> = g.contours.iter().map(|c| points(c, k)).filter(|p| p.len() >= 2).collect();
        // Outer outlines run clockwise in TrueType and counter-clockwise in CFF; flipping y turned them around.
        let total: i64 = cs.iter().map(|p| area(p)).sum();
        if (!cff && total > 0) || (cff && total < 0) {
            for p in &mut cs { p[1..].reverse(); }
        }
        let mut d = Vec::new();
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let npts: usize = cs.iter().map(Vec::len).sum();
        if !cs.is_empty() {
            for p in cs.iter().flatten() { x0 = x0.min(p.x); y0 = y0.min(p.y); x1 = x1.max(p.x); y1 = y1.max(p.y); }
            i16b(&mut d, cs.len() as i16);
            for v in [x0, y0, x1, y1] { i16b(&mut d, clamp16(v)); }
            let mut end = 0usize;
            for p in &cs { end += p.len(); u16b(&mut d, (end - 1) as u16); }
            u16b(&mut d, 0);
            for p in cs.iter().flatten() { d.push(u8::from(p.on)); }
            let mut prev = 0;
            for p in cs.iter().flatten() { i16b(&mut d, clamp16(p.x - prev)); prev = p.x; }
            prev = 0;
            for p in cs.iter().flatten() { i16b(&mut d, clamp16(p.y - prev)); prev = p.y; }
            while d.len() % 4 != 0 { d.push(0); }
        } else {
            (x0, y0, x1, y1) = (0, 0, 0, 0);
        }
        codes.push((g.code, glyphs.len() as u16));
        let ncont = cs.len();
        glyphs.push(G { data: d, outline: cs, bbox: [clamp16(x0), clamp16(y0), clamp16(x1), clamp16(y1)], points: npts, contours: ncont, advance: sc(g.advance).max(0) as u16 });
    }
    codes.sort();
    let n = glyphs.len();

    // glyf and loca
    let (mut glyf, mut loca) = (Vec::new(), Vec::new());
    if !cff {
        for g in &glyphs {
            u32b(&mut loca, glyf.len() as u32);
            glyf.extend(&g.data);
        }
        u32b(&mut loca, glyf.len() as u32);
    }

    // hmtx
    let mut hmtx = Vec::new();
    for g in &glyphs {
        u16b(&mut hmtx, g.advance);
        i16b(&mut hmtx, if g.contours > 0 { g.bbox[0] } else { 0 });
    }

    let gb = glyphs.iter().filter(|g| g.contours > 0).fold([i16::MAX, i16::MAX, i16::MIN, i16::MIN], |b, g| [b[0].min(g.bbox[0]), b[1].min(g.bbox[1]), b[2].max(g.bbox[2]), b[3].max(g.bbox[3])]);
    let gb = if gb[0] > gb[2] { [0; 4] } else { gb };
    let adv_max = glyphs.iter().map(|g| g.advance).max().unwrap_or(0);
    let asc = sc(font.ascent) as i16;
    let desc = sc(font.descent) as i16;
    let gap = sc(font.leading) as i16;
    let bold = font.flags & 2 != 0;
    let italic = font.flags & 1 != 0;

    // head
    let mut head = Vec::new();
    u32b(&mut head, 0x0001_0000);
    u32b(&mut head, 0x0001_0000);
    u32b(&mut head, 0);
    u32b(&mut head, 0x5F0F_3CF5);
    u16b(&mut head, 0x000B);
    u16b(&mut head, upem);
    // created and modified: 2020-01-01, in seconds since 1904
    for _ in 0..2 { head.extend(3_786_825_600u64.to_be_bytes()); }
    for v in gb { i16b(&mut head, v); }
    u16b(&mut head, u16::from(bold) | u16::from(italic) << 1);
    u16b(&mut head, 8);
    i16b(&mut head, 2);
    i16b(&mut head, if cff { 0 } else { 1 });
    i16b(&mut head, 0);

    // hhea
    let mut hhea = Vec::new();
    u32b(&mut hhea, 0x0001_0000);
    for v in [asc, -desc.abs(), gap] { i16b(&mut hhea, v); }
    u16b(&mut hhea, adv_max);
    i16b(&mut hhea, gb[0]);
    i16b(&mut hhea, 0);
    i16b(&mut hhea, gb[2]);
    i16b(&mut hhea, 1);
    i16b(&mut hhea, 0);
    i16b(&mut hhea, 0);
    hhea.extend([0u8; 8]);
    i16b(&mut hhea, 0);
    u16b(&mut hhea, n as u16);

    // maxp
    let mut maxp = Vec::new();
    if cff {
        u32b(&mut maxp, 0x0000_5000);
        u16b(&mut maxp, n as u16);
    } else {
        u32b(&mut maxp, 0x0001_0000);
        u16b(&mut maxp, n as u16);
        u16b(&mut maxp, glyphs.iter().map(|g| g.points).max().unwrap_or(0) as u16);
        u16b(&mut maxp, glyphs.iter().map(|g| g.contours).max().unwrap_or(0) as u16);
        for v in [0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0] { u16b(&mut maxp, v); }
    }

    // cmap, format 4, one segment per character
    let mut cmap = Vec::new();
    u16b(&mut cmap, 0);
    u16b(&mut cmap, 1);
    u16b(&mut cmap, 3);
    u16b(&mut cmap, 1);
    u32b(&mut cmap, 12);
    let segs = codes.len() + 1;
    let (mut pow, mut ent) = (1usize, 0u16);
    while pow * 2 <= segs { pow *= 2; ent += 1; }
    u16b(&mut cmap, 4);
    u16b(&mut cmap, (16 + segs * 8) as u16);
    u16b(&mut cmap, 0);
    u16b(&mut cmap, (segs * 2) as u16);
    u16b(&mut cmap, (pow * 2) as u16);
    u16b(&mut cmap, ent);
    u16b(&mut cmap, (segs * 2 - pow * 2) as u16);
    for c in &codes { u16b(&mut cmap, c.0); }
    u16b(&mut cmap, 0xFFFF);
    u16b(&mut cmap, 0);
    for c in &codes { u16b(&mut cmap, c.0); }
    u16b(&mut cmap, 0xFFFF);
    for c in &codes { u16b(&mut cmap, c.1.wrapping_sub(c.0)); }
    u16b(&mut cmap, 1);
    for _ in 0..segs { u16b(&mut cmap, 0); }

    // name
    let family: String = if font.name.trim().is_empty() { "GFX Font".into() } else { font.name.trim().into() };
    let style = match (bold, italic) { (false, false) => "Regular", (true, false) => "Bold", (false, true) => "Italic", (true, true) => "Bold Italic" };
    let ps: String = format!("{}-{}", family, style).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    let recs: Vec<(u16, Vec<u8>)> = vec![
        (1, utf16(&family)),
        (2, utf16(style)),
        (3, utf16(&format!("{ps};GFXStudio"))),
        (4, utf16(&format!("{family} {style}"))),
        (5, utf16("Version 1.0")),
        (6, utf16(&ps)),
    ];
    let mut name = Vec::new();
    u16b(&mut name, 0);
    u16b(&mut name, recs.len() as u16);
    u16b(&mut name, (6 + recs.len() * 12) as u16);
    let mut off = 0usize;
    for (id, s) in &recs {
        for v in [3u16, 1, 0x409, *id, s.len() as u16, off as u16] { u16b(&mut name, v); }
        off += s.len();
    }
    for (_, s) in &recs { name.extend(s); }

    // OS/2 version 4
    let mut os2 = Vec::new();
    let first = codes.first().map_or(0, |c| c.0);
    let last = codes.last().map_or(0, |c| c.0);
    let avg = if n > 1 { (glyphs.iter().skip(1).map(|g| u32::from(g.advance)).sum::<u32>() / (n as u32 - 1)) as i16 } else { 0 };
    u16b(&mut os2, 4);
    i16b(&mut os2, avg);
    u16b(&mut os2, if bold { 700 } else { 400 });
    u16b(&mut os2, 5);
    u16b(&mut os2, 0);
    let u = i32::from(upem);
    for v in [u * 7 / 10, u * 7 / 10, 0, u / 7, u * 7 / 10, u * 7 / 10, 0, u * 14 / 100, u / 20, u * 26 / 100] { i16b(&mut os2, clamp16(v)); }
    i16b(&mut os2, 0);
    os2.extend([0u8; 10]);
    os2.extend([0u8; 16]);
    os2.extend(b"GFXS");
    u16b(&mut os2, u16::from(italic) | u16::from(bold) << 5 | u16::from(!bold && !italic) << 6 | 1 << 7);
    u16b(&mut os2, first);
    u16b(&mut os2, last);
    for v in [asc, -desc.abs(), gap] { i16b(&mut os2, v); }
    u16b(&mut os2, gb[3].max(asc).max(0) as u16);
    u16b(&mut os2, (-gb[1]).max(desc.abs()).max(0) as u16);
    u32b(&mut os2, 1);
    u32b(&mut os2, 0);
    for v in [u * 5 / 10, u * 7 / 10] { i16b(&mut os2, clamp16(v)); }
    u16b(&mut os2, 0);
    u16b(&mut os2, 32);
    u16b(&mut os2, 1);

    // post, format 3
    let mut post = Vec::new();
    u32b(&mut post, 0x0003_0000);
    u32b(&mut post, 0);
    i16b(&mut post, clamp16(-u / 10));
    i16b(&mut post, clamp16(u / 20));
    post.extend([0u8; 20]);

    // kern
    let by_code: HashMap<u16, u16> = codes.iter().copied().collect();
    let mut pairs: Vec<(u16, u16, i16)> = font.kerning.iter().filter_map(|&(a, b, v)| Some((*by_code.get(&a)?, *by_code.get(&b)?, clamp16(sc(v))))).filter(|p| p.2 != 0).collect();
    pairs.sort_by_key(|p| (p.0, p.1));
    pairs.dedup_by_key(|p| (p.0, p.1));
    pairs.truncate(10900);
    let kern = (!pairs.is_empty()).then(|| {
        let mut o = Vec::new();
        u16b(&mut o, 0);
        u16b(&mut o, 1);
        u16b(&mut o, 0);
        u16b(&mut o, (14 + pairs.len() * 6) as u16);
        u16b(&mut o, 1);
        let np = pairs.len();
        let (mut p2, mut e2) = (1usize, 0u16);
        while p2 * 2 <= np { p2 *= 2; e2 += 1; }
        u16b(&mut o, np as u16);
        u16b(&mut o, (p2 * 6) as u16);
        u16b(&mut o, e2);
        u16b(&mut o, ((np - p2) * 6) as u16);
        for p in &pairs { u16b(&mut o, p.0); u16b(&mut o, p.1); i16b(&mut o, p.2); }
        o
    });

    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
    if cff {
        tables.push((b"CFF ", super::cff::table(&ps, &codes, &glyphs.iter().map(|g| (&g.outline[..], g.advance)).collect::<Vec<_>>(), gb)));
    }
    tables.extend([(b"OS/2", os2), (b"cmap", cmap)]);
    if !cff { tables.push((b"glyf", glyf)); }
    tables.extend([(b"head", head), (b"hhea", hhea), (b"hmtx", hmtx)]);
    if let Some(k) = kern { tables.push((b"kern", k)); }
    if !cff { tables.push((b"loca", loca)); }
    tables.extend([(b"maxp", maxp), (b"name", name), (b"post", post)]);

    let nt = tables.len();
    let (mut p2, mut e2) = (1usize, 0u16);
    while p2 * 2 <= nt { p2 *= 2; e2 += 1; }
    let mut out = Vec::new();
    if cff { out.extend(b"OTTO"); } else { u32b(&mut out, 0x0001_0000); }
    u16b(&mut out, nt as u16);
    u16b(&mut out, (p2 * 16) as u16);
    u16b(&mut out, e2);
    u16b(&mut out, ((nt - p2) * 16) as u16);
    let mut offset = 12 + nt * 16;
    let mut body = Vec::new();
    let mut head_at = 0;
    for (tag, d) in &tables {
        out.extend(*tag);
        u32b(&mut out, checksum(d));
        u32b(&mut out, (offset + body.len()) as u32);
        u32b(&mut out, d.len() as u32);
        if *tag == b"head" { head_at = offset + body.len(); }
        body.extend(d);
        while body.len() % 4 != 0 { body.push(0); }
    }
    let _ = &mut offset;
    out.extend(body);
    let whole = checksum(&out);
    let adj = 0xB1B0_AFBAu32.wrapping_sub(whole);
    out[head_at + 8..head_at + 12].copy_from_slice(&adj.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Glyph;

    #[test]
    fn writes_a_font_that_reads_back() {
        // A 100x200 box, y down, with a curved top edge.
        let c = Contour { x: 0, y: 0, edges: vec![Edge::Horizontal(100), Edge::Vertical(-200), Edge::Quad(-50, -40, -50, 40), Edge::Vertical(200)] };
        let g = Glyph { code: 0x41, advance: 120, path: String::new(), bounds: [0, -200, 100, 0], contours: vec![c] };
        let f = Font { name: "Test".into(), flags: 0, nominal: 256, ascent: 200, descent: 50, leading: 0, glyphs: vec![g], order: vec![0x41], kerning: vec![], rest: vec![] };
        let data = to_ttf(&f);
        let face = ttf_parser::Face::parse(&data, 0).expect("valid ttf");
        let id = face.glyph_index('A').expect("A is mapped");
        assert_eq!(face.units_per_em(), 256);
        assert_eq!(face.glyph_hor_advance(id), Some(120));
        let bb = face.glyph_bounding_box(id).expect("box");
        // y is flipped: the box now stands above the baseline.
        assert_eq!((bb.x_min, bb.x_max), (0, 100));
        assert!(bb.y_min >= 0 && bb.y_max >= 150, "{bb:?}");
    }

    #[test]
    fn writes_an_opentype_font_that_reads_back() {
        let c = Contour { x: 0, y: 0, edges: vec![Edge::Horizontal(100), Edge::Vertical(-200), Edge::Quad(-50, -40, -50, 40), Edge::Vertical(200)] };
        let g = Glyph { code: 0x41, advance: 120, path: String::new(), bounds: [0, -200, 100, 0], contours: vec![c] };
        let f = Font { name: "Test".into(), flags: 0, nominal: 256, ascent: 200, descent: 50, leading: 0, glyphs: vec![g], order: vec![0x41], kerning: vec![], rest: vec![] };
        let data = to_otf(&f);
        assert_eq!(&data[..4], b"OTTO");
        let face = ttf_parser::Face::parse(&data, 0).expect("valid otf");
        let id = face.glyph_index('A').expect("A is mapped");
        assert_eq!(face.glyph_hor_advance(id), Some(120));
        let bb = face.glyph_bounding_box(id).expect("box");
        assert_eq!((bb.x_min, bb.x_max), (0, 100));
        assert!(bb.y_min >= 0 && bb.y_max >= 150, "{bb:?}");
    }
}
