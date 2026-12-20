//! DefineShape 1-4: parse, encode.
use crate::bits::{signed_bits, Reader, Writer};

pub const SHAPE_CODES: [u16; 4] = [2, 22, 32, 83];

#[derive(Clone, Copy, Default, Debug)]
pub struct Rect {
    pub x0: i32,
    pub x1: i32,
    pub y0: i32,
    pub y1: i32,
}

/// Scale and skew are 16.16 fixed point, translation is in twips.
#[derive(Clone, Copy)]
pub struct Matrix {
    pub a: i32,
    pub b: i32,
    pub c: i32,
    pub d: i32,
    pub x: i32,
    pub y: i32,
}

pub type Rgba = [u8; 4];

#[derive(Clone)]
pub enum Fill {
    Solid(Rgba),
    /// kind 0x10 linear, 0x12 radial, 0x13 focal. `mode` holds spread and interpolation.
    Gradient { kind: u8, matrix: Matrix, mode: u8, stops: Vec<(u8, Rgba)>, focal: i16 },
    Bitmap { kind: u8, id: u16, matrix: Matrix },
}

#[derive(Clone)]
pub struct Line {
    pub width: u16,
    /// DefineShape4 cap/join flags.
    pub flags: u16,
    pub miter: u16,
    pub fill: Fill,
}

#[derive(Clone, Copy)]
pub struct Edge {
    pub from: (i32, i32),
    pub control: Option<(i32, i32)>,
    pub to: (i32, i32),
}

/// Edges drawn with one set of styles. Indices are 1-based, 0 means none.
#[derive(Default)]
pub struct Layer {
    pub fills: Vec<Fill>,
    pub lines: Vec<Line>,
    pub edges: Vec<(Edge, usize, usize, usize)>, // edge, fill0, fill1, line
}

pub struct Shape {
    pub code: u16,
    pub id: u16,
    pub bounds: Rect,
    pub edge_bounds: Rect,
    pub flags: u8,
    pub layers: Vec<Layer>,
    /// Where in the tag body each bitmap fill stores its image id.
    pub bitmap_at: Vec<usize>,
}

pub(crate) fn read_rect(r: &mut Reader) -> Result<Rect, String> {
    r.align();
    let n = r.ub(5)?;
    Ok(Rect { x0: r.sb(n)?, x1: r.sb(n)?, y0: r.sb(n)?, y1: r.sb(n)? })
}

fn write_rect(w: &mut Writer, rect: Rect) {
    w.align();
    let v = [rect.x0, rect.x1, rect.y0, rect.y1];
    let n = signed_bits(&v);
    w.ub(5, n);
    for x in v {
        w.sb(n, x);
    }
}

pub(crate) fn read_matrix(r: &mut Reader) -> Result<Matrix, String> {
    r.align();
    let mut m = Matrix { a: 65536, b: 0, c: 0, d: 65536, x: 0, y: 0 };
    if r.ub(1)? == 1 {
        let n = r.ub(5)?;
        (m.a, m.d) = (r.sb(n)?, r.sb(n)?);
    }
    if r.ub(1)? == 1 {
        let n = r.ub(5)?;
        (m.b, m.c) = (r.sb(n)?, r.sb(n)?);
    }
    let n = r.ub(5)?;
    (m.x, m.y) = (r.sb(n)?, r.sb(n)?);
    r.align();
    Ok(m)
}

pub(crate) fn write_matrix(w: &mut Writer, m: Matrix) {
    w.align();
    for (on, v) in [(m.a != 65536 || m.d != 65536, [m.a, m.d]), (m.b != 0 || m.c != 0, [m.b, m.c])] {
        w.ub(1, u32::from(on));
        if on {
            let n = signed_bits(&v);
            w.ub(5, n);
            w.sb(n, v[0]);
            w.sb(n, v[1]);
        }
    }
    let n = signed_bits(&[m.x, m.y]);
    w.ub(5, n);
    w.sb(n, m.x);
    w.sb(n, m.y);
    w.align();
}

fn read_color(r: &mut Reader, alpha: bool) -> Result<Rgba, String> {
    Ok([r.u8()?, r.u8()?, r.u8()?, if alpha { r.u8()? } else { 255 }])
}

fn write_color(w: &mut Writer, c: Rgba, alpha: bool) {
    for &v in &c[..if alpha { 4 } else { 3 }] {
        w.u8(v);
    }
}

fn read_fill(r: &mut Reader, alpha: bool) -> Result<Fill, String> {
    let kind = r.u8()?;
    Ok(match kind {
        0 => Fill::Solid(read_color(r, alpha)?),
        0x10 | 0x12 | 0x13 => {
            let matrix = read_matrix(r)?;
            let head = r.u8()?;
            let mut stops = Vec::new();
            for _ in 0..head & 15 {
                stops.push((r.u8()?, read_color(r, alpha)?));
            }
            let focal = if kind == 0x13 { r.u16()? as i16 } else { 0 };
            Fill::Gradient { kind, matrix, mode: head & 0xf0, stops, focal }
        }
        0x40..=0x43 => {
            r.align();
            r.marks.push(r.byte_pos());
            Fill::Bitmap { kind, id: r.u16()?, matrix: read_matrix(r)? }
        }
        k => return Err(format!("unknown fill type {k:#x}")),
    })
}

fn write_fill(w: &mut Writer, f: &Fill, alpha: bool) {
    match f {
        Fill::Solid(c) => {
            w.u8(0);
            write_color(w, *c, alpha);
        }
        Fill::Gradient { kind, matrix, mode, stops, focal } => {
            w.u8(*kind);
            write_matrix(w, *matrix);
            w.u8(mode | stops.len() as u8);
            for (ratio, c) in stops {
                w.u8(*ratio);
                write_color(w, *c, alpha);
            }
            if *kind == 0x13 {
                w.u16(*focal as u16);
            }
        }
        Fill::Bitmap { kind, id, matrix } => {
            w.u8(*kind);
            w.u16(*id);
            write_matrix(w, *matrix);
        }
    }
}

fn read_count(r: &mut Reader, code: u16) -> Result<usize, String> {
    let n = r.u8()?;
    Ok(if n == 255 && code != 2 { usize::from(r.u16()?) } else { usize::from(n) })
}

fn write_count(w: &mut Writer, n: usize) {
    if n >= 255 {
        w.u8(255);
        w.u16(n as u16);
    } else {
        w.u8(n as u8);
    }
}

fn read_styles(r: &mut Reader, code: u16) -> Result<(Layer, u32, u32), String> {
    let alpha = code >= 32;
    let mut layer = Layer::default();
    for _ in 0..read_count(r, code)? {
        layer.fills.push(read_fill(r, alpha)?);
    }
    for _ in 0..read_count(r, code)? {
        let width = r.u16()?;
        let (mut flags, mut miter) = (0, 0);
        let fill = if code == 83 {
            r.align();
            flags = r.ub(16)? as u16;
            if (flags >> 12) & 3 == 2 {
                miter = r.u16()?;
            }
            if flags & 0x0800 != 0 { read_fill(r, true)? } else { Fill::Solid(read_color(r, true)?) }
        } else {
            Fill::Solid(read_color(r, alpha)?)
        };
        layer.lines.push(Line { width, flags, miter, fill });
    }
    r.align();
    let (fill_bits, line_bits) = (r.ub(4)?, r.ub(4)?);
    Ok((layer, fill_bits, line_bits))
}

pub fn parse(code: u16, body: &[u8]) -> Result<Shape, String> {
    let mut r = Reader::new(body);
    let id = r.u16()?;
    let bounds = read_rect(&mut r)?;
    let (mut edge_bounds, mut flags) = (bounds, 0);
    if code == 83 {
        edge_bounds = read_rect(&mut r)?;
        flags = r.u8()?;
    }
    let (mut layer, mut fill_bits, mut line_bits) = read_styles(&mut r, code)?;
    let mut layers = Vec::new();
    let (mut pos, mut fill0, mut fill1, mut line) = ((0, 0), 0, 0, 0);
    loop {
        if r.ub(1)? == 0 {
            let state = r.ub(5)?;
            if state == 0 {
                break;
            }
            if state & 1 != 0 {
                let n = r.ub(5)?;
                pos = (r.sb(n)?, r.sb(n)?);
            }
            if state & 2 != 0 { fill0 = r.ub(fill_bits)? as usize; }
            if state & 4 != 0 { fill1 = r.ub(fill_bits)? as usize; }
            if state & 8 != 0 { line = r.ub(line_bits)? as usize; }
            if state & 16 != 0 {
                let next = read_styles(&mut r, code)?;
                layers.push(std::mem::replace(&mut layer, next.0));
                (fill_bits, line_bits) = (next.1, next.2);
                if state & 2 == 0 { fill0 = 0; }
                if state & 4 == 0 { fill1 = 0; }
                if state & 8 == 0 { line = 0; }
            }
        } else {
            let straight = r.ub(1)? == 1;
            let n = r.ub(4)? + 2;
            let from = pos;
            let mut control = None;
            if straight {
                let (mut dx, mut dy) = (0, 0);
                if r.ub(1)? == 1 {
                    (dx, dy) = (r.sb(n)?, r.sb(n)?);
                } else if r.ub(1)? == 1 {
                    dy = r.sb(n)?;
                } else {
                    dx = r.sb(n)?;
                }
                pos = (pos.0 + dx, pos.1 + dy);
            } else {
                let c = (pos.0 + r.sb(n)?, pos.1 + r.sb(n)?);
                control = Some(c);
                pos = (c.0 + r.sb(n)?, c.1 + r.sb(n)?);
            }
            layer.edges.push((Edge { from, control, to: pos }, fill0, fill1, line));
        }
    }
    layers.push(layer);
    Ok(Shape { code, id, bounds, edge_bounds, flags, layers, bitmap_at: r.marks })
}

fn write_styles(w: &mut Writer, code: u16, layer: &Layer) -> (u32, u32) {
    let alpha = code >= 32;
    write_count(w, layer.fills.len());
    for f in &layer.fills {
        write_fill(w, f, alpha);
    }
    write_count(w, layer.lines.len());
    for l in &layer.lines {
        w.u16(l.width);
        if code == 83 {
            w.ub(16, u32::from(l.flags));
            if (l.flags >> 12) & 3 == 2 {
                w.u16(l.miter);
            }
            match &l.fill {
                Fill::Solid(c) if l.flags & 0x0800 == 0 => write_color(w, *c, true),
                f => write_fill(w, f, true),
            }
        } else if let Fill::Solid(c) = l.fill {
            write_color(w, c, alpha);
        }
    }
    let bits = |n: usize| usize::BITS - n.leading_zeros();
    let (f, l) = (bits(layer.fills.len()), bits(layer.lines.len()));
    w.align();
    w.ub(4, f);
    w.ub(4, l);
    (f, l)
}

/// Edge deltas are limited to 17 signed bits, so long edges are halved.
fn write_edge(w: &mut Writer, e: Edge) {
    let mid = |a: (i32, i32), b: (i32, i32)| ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
    let c = e.control.unwrap_or(e.from);
    let d = [c.0 - e.from.0, c.1 - e.from.1, e.to.0 - c.0, e.to.1 - c.1];
    let line = [e.to.0 - e.from.0, e.to.1 - e.from.1];
    let n = if e.control.is_some() { signed_bits(&d) } else { signed_bits(&line) }.max(2);
    if n > 17 {
        let (a, b) = match e.control {
            None => {
                let m = mid(e.from, e.to);
                (Edge { to: m, ..e }, Edge { from: m, ..e })
            }
            Some(c) => {
                let (c0, c1) = (mid(e.from, c), mid(c, e.to));
                let m = mid(c0, c1);
                (Edge { from: e.from, control: Some(c0), to: m }, Edge { from: m, control: Some(c1), to: e.to })
            }
        };
        write_edge(w, a);
        return write_edge(w, b);
    }
    w.ub(1, 1);
    w.ub(1, u32::from(e.control.is_none()));
    w.ub(4, n - 2);
    if e.control.is_some() {
        for v in d {
            w.sb(n, v);
        }
    } else if line[0] != 0 && line[1] != 0 {
        w.ub(1, 1);
        w.sb(n, line[0]);
        w.sb(n, line[1]);
    } else {
        w.ub(1, 0);
        w.ub(1, u32::from(line[0] == 0));
        w.sb(n, if line[0] == 0 { line[1] } else { line[0] });
    }
}

/// Tag body for a shape. Every layer after the first needs DefineShape2 or later.
pub fn encode(s: &Shape) -> Vec<u8> {
    let mut w = Writer::default();
    w.u16(s.id);
    write_rect(&mut w, s.bounds);
    if s.code == 83 {
        write_rect(&mut w, s.edge_bounds);
        w.u8(s.flags);
    }
    let empty = Layer::default();
    let (mut fill_bits, mut line_bits) = write_styles(&mut w, s.code, s.layers.first().unwrap_or(&empty));
    for (i, layer) in s.layers.iter().enumerate() {
        if i > 0 {
            // Clear the old indices before the new styles: some readers carry them over.
            w.ub(6, 0b01_1110);
            w.ub(fill_bits, 0);
            w.ub(fill_bits, 0);
            w.ub(line_bits, 0);
            (fill_bits, line_bits) = write_styles(&mut w, s.code, layer);
        }
        let (mut pos, mut style) = (None, (0, 0, 0));
        for &(e, f0, f1, l) in &layer.edges {
            let moved = pos != Some(e.from);
            let state = u32::from(moved)
                | u32::from(f0 != style.0) << 1
                | u32::from(f1 != style.1) << 2
                | u32::from(l != style.2) << 3;
            if state != 0 {
                w.ub(1, 0);
                w.ub(5, state);
                if moved {
                    let n = signed_bits(&[e.from.0, e.from.1]);
                    w.ub(5, n);
                    w.sb(n, e.from.0);
                    w.sb(n, e.from.1);
                }
                if f0 != style.0 { w.ub(fill_bits, f0 as u32); }
                if f1 != style.1 { w.ub(fill_bits, f1 as u32); }
                if l != style.2 { w.ub(line_bits, l as u32); }
                style = (f0, f1, l);
            }
            write_edge(&mut w, e);
            pos = Some(e.to);
        }
    }
    w.ub(6, 0);
    w.data
}

/// Moves, scales or turns a shape. `m` is [a, b, c, d, x, y] as in SVG's
/// `matrix()`, with x and y in pixels. Line widths are left as they are.
/// Puts `m` (pixels, SVG order) after a placement matrix, as a parent would.
pub fn compose(m: [f64; 6], old: Matrix) -> Matrix {
    let [a, b, c, d, x, y] = m;
    let (p, q, r, s) = (f64::from(old.a), f64::from(old.b), f64::from(old.c), f64::from(old.d));
    let (ox, oy) = (f64::from(old.x), f64::from(old.y));
    Matrix {
        a: (a * p + c * q).round() as i32,
        b: (b * p + d * q).round() as i32,
        c: (a * r + c * s).round() as i32,
        d: (b * r + d * s).round() as i32,
        x: (a * ox + c * oy + x * 20.0).round() as i32,
        y: (b * ox + d * oy + y * 20.0).round() as i32,
    }
}

pub fn transform(shape: &mut Shape, m: [f64; 6]) -> Result<(), String> {
    let [a, b, c, d, x, y] = m;
    if m.iter().any(|v| !v.is_finite()) || (a * d - b * c).abs() < 1e-6 {
        return Err("that would flatten the shape to nothing".into());
    }
    let (x, y) = (x * 20.0, y * 20.0);
    let point = |p: (i32, i32)| {
        let (px, py) = (f64::from(p.0), f64::from(p.1));
        ((a * px + c * py + x).round() as i32, (b * px + d * py + y).round() as i32)
    };
    let fill = |f: &mut Fill| {
        let (Fill::Gradient { matrix, .. } | Fill::Bitmap { matrix, .. }) = f else { return };
        let (p, q, r, s) = (f64::from(matrix.a), f64::from(matrix.b), f64::from(matrix.c), f64::from(matrix.d));
        let moved = point((matrix.x, matrix.y));
        matrix.a = (a * p + c * q).round() as i32;
        matrix.b = (b * p + d * q).round() as i32;
        matrix.c = (a * r + c * s).round() as i32;
        matrix.d = (b * r + d * s).round() as i32;
        (matrix.x, matrix.y) = moved;
    };
    // A mirrored edge has its two sides the other way round.
    let mirrored = a * d - b * c < 0.0;
    for layer in &mut shape.layers {
        layer.fills.iter_mut().for_each(fill);
        layer.lines.iter_mut().for_each(|l| fill(&mut l.fill));
        for (edge, fill0, fill1, _) in &mut layer.edges {
            *edge = Edge { from: point(edge.from), control: edge.control.map(point), to: point(edge.to) };
            if mirrored {
                std::mem::swap(fill0, fill1);
            }
        }
    }
    for rect in [&mut shape.bounds, &mut shape.edge_bounds] {
        let corners = [(rect.x0, rect.y0), (rect.x1, rect.y0), (rect.x0, rect.y1), (rect.x1, rect.y1)].map(point);
        let low = corners.iter().fold((i32::MAX, i32::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
        let high = corners.iter().fold((i32::MIN, i32::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
        *rect = Rect { x0: low.0, x1: high.0, y0: low.1, y1: high.1 };
        if [rect.x0, rect.x1, rect.y0, rect.y1].iter().any(|v| v.unsigned_abs() >= 1 << 29) {
            return Err("the shape would be too large for the file".into());
        }
    }
    Ok(())
}

/// A point of a shape that can be moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PointKey {
    /// A corner. Every edge that starts or ends there moves with it.
    Anchor(i32, i32),
    /// The bend of a curved edge: layer, edge.
    Control(usize, usize),
}

/// Every corner (once) and every curve control of a shape, in twips.
pub fn points(s: &Shape) -> Vec<(PointKey, (i32, i32))> {
    let mut seen = std::collections::BTreeSet::new();
    let (mut anchors, mut controls) = (Vec::new(), Vec::new());
    for (l, layer) in s.layers.iter().enumerate() {
        for (i, (e, ..)) in layer.edges.iter().enumerate() {
            for p in [e.from, e.to] {
                if seen.insert(p) {
                    anchors.push((PointKey::Anchor(p.0, p.1), p));
                }
            }
            if let Some(c) = e.control {
                controls.push((PointKey::Control(l, i), c));
            }
        }
    }
    anchors.extend(controls);
    anchors
}

/// Moves one point, then makes the bounds cover the new outline.
pub fn move_point(s: &mut Shape, key: PointKey, to: (i32, i32)) {
    match key {
        PointKey::Anchor(x, y) => {
            for layer in &mut s.layers {
                for (e, ..) in &mut layer.edges {
                    if e.from == (x, y) {
                        e.from = to;
                    }
                    if e.to == (x, y) {
                        e.to = to;
                    }
                }
            }
        }
        PointKey::Control(l, i) => {
            if let Some((e, ..)) = s.layers.get_mut(l).and_then(|l| l.edges.get_mut(i)) {
                e.control = Some(to);
            }
        }
    }
    let mut low = (i32::MAX, i32::MAX);
    let mut high = (i32::MIN, i32::MIN);
    for (_, p) in points(s) {
        low = (low.0.min(p.0), low.1.min(p.1));
        high = (high.0.max(p.0), high.1.max(p.1));
    }
    if low.0 <= high.0 {
        let grow = |r: &mut Rect| {
            r.x0 = r.x0.min(low.0);
            r.y0 = r.y0.min(low.1);
            r.x1 = r.x1.max(high.0);
            r.y1 = r.y1.max(high.1);
        };
        grow(&mut s.bounds);
        grow(&mut s.edge_bounds);
    }
}
