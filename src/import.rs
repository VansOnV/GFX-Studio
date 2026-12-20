//! SVG to shape, replacing the contents of an existing DefineShape tag.
use crate::shape::{self, Edge, Fill, Layer, Line, Matrix, Rect, Rgba, Shape};
use usvg::tiny_skia_path::{PathSegment, Point, Transform};
use usvg::{Node, Paint};

fn twips(p: Point) -> (i32, i32) {
    ((p.x * 20.0).round() as i32, (p.y * 20.0).round() as i32)
}

/// Splits a cubic until a quadratic is within 0.05 px of it.
fn cubic(p: [Point; 4], depth: u32, out: &mut Vec<Edge>) {
    let mix = |a: Point, b: Point| Point::from_xy((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let ex = p[3].x - 3.0 * p[2].x + 3.0 * p[1].x - p[0].x;
    let ey = p[3].y - 3.0 * p[2].y + 3.0 * p[1].y - p[0].y;
    if depth >= 10 || ex.hypot(ey) * 0.0481 <= 0.05 {
        let c = Point::from_xy(
            (3.0 * (p[1].x + p[2].x) - p[0].x - p[3].x) / 4.0,
            (3.0 * (p[1].y + p[2].y) - p[0].y - p[3].y) / 4.0,
        );
        out.push(Edge { from: twips(p[0]), control: Some(twips(c)), to: twips(p[3]) });
        return;
    }
    let (a, b, c) = (mix(p[0], p[1]), mix(p[1], p[2]), mix(p[2], p[3]));
    let (d, e) = (mix(a, b), mix(b, c));
    let m = mix(d, e);
    cubic([p[0], a, d, m], depth + 1, out);
    cubic([m, e, c, p[3]], depth + 1, out);
}

fn edges(path: &usvg::Path, t: Transform, close: bool) -> Vec<Edge> {
    let map = |mut p: Point| {
        t.map_point(&mut p);
        p
    };
    let mut out = Vec::new();
    let (mut start, mut at) = (Point::zero(), Point::zero());
    let line = |from: Point, to: Point, out: &mut Vec<Edge>| {
        if twips(from) != twips(to) {
            out.push(Edge { from: twips(from), control: None, to: twips(to) });
        }
    };
    for seg in path.data().segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                if close { line(at, start, &mut out); }
                start = map(p);
                at = start;
            }
            PathSegment::LineTo(p) => {
                let p = map(p);
                line(at, p, &mut out);
                at = p;
            }
            PathSegment::QuadTo(c, p) => {
                let p = map(p);
                out.push(Edge { from: twips(at), control: Some(twips(map(c))), to: twips(p) });
                at = p;
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let p = map(p);
                cubic([at, map(c1), map(c2), p], 0, &mut out);
                at = p;
            }
            PathSegment::Close => {
                line(at, start, &mut out);
                at = start;
            }
        }
    }
    if close { line(at, start, &mut out); }
    out
}

fn matrix(t: Transform, scale: f32) -> Matrix {
    let f = |v: f32| (f64::from(v / scale) * 65536.0).round() as i32;
    Matrix { a: f(t.sx), b: f(t.ky), c: f(t.kx), d: f(t.sy), x: (t.tx * 20.0).round() as i32, y: (t.ty * 20.0).round() as i32 }
}

fn rgba(c: usvg::Color, alpha: f32) -> Rgba {
    [c.red, c.green, c.blue, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8]
}

fn stops(list: &[usvg::Stop], alpha: f32) -> Result<Vec<(u8, Rgba)>, String> {
    if list.len() > 15 {
        return Err("a gradient has more than 15 stops".into());
    }
    Ok(list.iter().map(|s| ((s.offset().get() * 255.0).round() as u8, rgba(s.color(), s.opacity().get() * alpha))).collect())
}

fn spread(s: usvg::SpreadMethod) -> u8 {
    match s {
        usvg::SpreadMethod::Pad => 0,
        usvg::SpreadMethod::Reflect => 0x40,
        usvg::SpreadMethod::Repeat => 0x80,
    }
}

/// `t` maps the path's own units to shape pixels.
fn fill(paint: &Paint, alpha: f32, t: Transform) -> Result<Fill, String> {
    Ok(match paint {
        Paint::Color(c) => Fill::Solid(rgba(*c, alpha)),
        Paint::LinearGradient(g) => {
            let (dx, dy) = (g.x2() - g.x1(), g.y2() - g.y1());
            let k = dx.hypot(dy) / 1638.4;
            let angle = dy.atan2(dx);
            let local = Transform::from_row(angle.cos() * k, angle.sin() * k, -angle.sin() * k, angle.cos() * k, (g.x1() + g.x2()) / 2.0, (g.y1() + g.y2()) / 2.0);
            let m = t.pre_concat(g.transform()).pre_concat(local);
            Fill::Gradient { kind: 0x10, matrix: matrix(m, 1.0), mode: spread(g.spread_method()), stops: stops(g.stops(), alpha)?, focal: 0 }
        }
        Paint::RadialGradient(g) => {
            let k = g.r().get() / 819.2;
            let m = t.pre_concat(g.transform()).pre_concat(Transform::from_row(k, 0.0, 0.0, k, g.cx(), g.cy()));
            let focal = ((g.fx() - g.cx()) / g.r().get() * 256.0).round() as i16;
            let kind = if focal == 0 { 0x12 } else { 0x13 };
            Fill::Gradient { kind, matrix: matrix(m, 1.0), mode: spread(g.spread_method()), stops: stops(g.stops(), alpha)?, focal }
        }
        Paint::Pattern(p) => {
            let mut parts = p.id().split('_');
            let (tag, id, kind) = (parts.next(), parts.next(), parts.next());
            match (tag, id.and_then(|v| v.parse().ok()), kind.and_then(|v| v.parse().ok())) {
                (Some("bitmap"), Some(id), Some(kind @ 0x40..=0x43)) => {
                    Fill::Bitmap { kind, id, matrix: matrix(t.pre_concat(p.transform()), 0.05) }
                }
                _ => return Err("SVG patterns are not supported, only the texture fills from an exported shape".into()),
            }
        }
    })
}

fn collect(group: &usvg::Group, root: Transform, opacity: f32, layers: &mut Vec<Layer>) -> Result<(), String> {
    if group.clip_path().is_some() || group.mask().is_some() || !group.filters().is_empty() {
        return Err("clip paths, masks and filters are not supported".into());
    }
    let opacity = opacity * group.opacity().get();
    for node in group.children() {
        match node {
            Node::Group(g) => collect(g, root, opacity, layers)?,
            Node::Path(p) if p.is_visible() => {
                let t = root.pre_concat(p.abs_transform());
                if let Some(f) = p.fill() {
                    let fills = vec![fill(f.paint(), f.opacity().get() * opacity, t)?];
                    let edges = edges(p, t, true).into_iter().map(|e| (e, 0, 1, 0)).collect();
                    layers.push(Layer { fills, lines: Vec::new(), edges });
                }
                if let Some(s) = p.stroke() {
                    let paint = fill(s.paint(), s.opacity().get() * opacity, t)?;
                    let scale = (t.sx * t.sy - t.kx * t.ky).abs().sqrt();
                    let cap: u16 = match s.linecap() { usvg::LineCap::Round => 0, usvg::LineCap::Butt => 1, usvg::LineCap::Square => 2 };
                    let join: u16 = match s.linejoin() { usvg::LineJoin::Round => 0, usvg::LineJoin::Bevel => 1, _ => 2 };
                    let has_fill = u16::from(!matches!(paint, Fill::Solid(_)));
                    let flags = cap << 14 | join << 12 | has_fill << 11 | cap;
                    let width = (s.width().get() * scale * 20.0).round().clamp(0.0, 65535.0) as u16;
                    let miter = (s.miterlimit().get() * 256.0) as u16;
                    let edges = edges(p, t, false).into_iter().map(|e| (e, 0, 0, 1)).collect();
                    layers.push(Layer { fills: Vec::new(), lines: vec![Line { width, flags, miter, fill: paint }], edges });
                }
            }
            Node::Path(_) => {}
            _ => return Err("text and embedded images are not supported; convert them to paths".into()),
        }
    }
    Ok(())
}

/// Undoes the viewBox mapping, so numbers in the SVG are shape pixels as written.
fn viewbox_undo(text: &str, size: usvg::Size) -> Result<Transform, String> {
    let doc = usvg::roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    if doc.descendants().any(|n| matches!(n.tag_name().name(), "text" | "image")) {
        return Err("text and embedded images are not supported; convert them to paths".into());
    }
    let v: Vec<f32> = doc.root_element().attribute("viewBox").unwrap_or("")
        .split([' ', ',']).filter_map(|x| x.parse().ok()).collect();
    let [x, y, w, h] = v[..] else { return Ok(Transform::identity()) };
    let s = (size.width() / w).min(size.height() / h);
    let tx = (size.width() - w * s) / 2.0 - x * s;
    let ty = (size.height() - h * s) / 2.0 - y * s;
    Ok(Transform::from_row(1.0 / s, 0.0, 0.0, 1.0 / s, -tx / s, -ty / s))
}

fn extent(layers: &[Layer], strokes: bool) -> Rect {
    let mut r: Option<Rect> = None;
    for layer in layers {
        let pad = if strokes { layer.lines.iter().map(|l| i32::from(l.width) / 2).max().unwrap_or(0) } else { 0 };
        for (e, ..) in &layer.edges {
            for p in [Some(e.from), e.control, Some(e.to)].into_iter().flatten() {
                let b = r.get_or_insert(Rect { x0: p.0, x1: p.0, y0: p.1, y1: p.1 });
                *b = Rect { x0: b.x0.min(p.0 - pad), x1: b.x1.max(p.0 + pad), y0: b.y0.min(p.1 - pad), y1: b.y1.max(p.1 + pad) };
            }
        }
    }
    r.unwrap_or_default()
}

/// Returns the new tag code and body. The character id stays the same.
pub fn replace(code: u16, body: &[u8], svg: &str, update_bounds: bool) -> Result<(u16, Vec<u8>), String> {
    let old = shape::parse(code, body)?;
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default()).map_err(|e| format!("could not read the SVG: {e}"))?;
    let root = viewbox_undo(svg, tree.size())?;
    let mut layers = Vec::new();
    collect(tree.root(), root, 1.0, &mut layers)?;
    if layers.iter().all(|l| l.edges.is_empty()) {
        return Err("the SVG has no drawable paths".into());
    }
    // DefineShape and DefineShape2 cannot store transparency or several style sets.
    let code = if code == 83 { 83 } else { 32 };
    let mut new = Shape { code, id: old.id, bounds: old.bounds, edge_bounds: old.edge_bounds, flags: old.flags, layers, bitmap_at: Vec::new() };
    if update_bounds {
        new.bounds = extent(&new.layers, true);
        new.edge_bounds = extent(&new.layers, false);
    }
    if code == 83 {
        // Keep the fill winding bit; recompute the stroke scaling bits for the new lines.
        new.flags = (old.flags & 0x04) | 0x01;
    }
    Ok((code, shape::encode(&new)))
}
