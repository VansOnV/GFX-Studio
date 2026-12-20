//! Shape to SVG.
use crate::shape::{Edge, Fill, Matrix, Rgba, Shape};
use std::collections::HashMap;
use std::fmt::Write;

fn px(v: i32) -> f64 {
    f64::from(v) / 20.0
}

fn matrix(m: Matrix, scale: f64) -> String {
    let f = |v: i32| f64::from(v) / 65536.0 * scale;
    format!("matrix({} {} {} {} {} {})", f(m.a), f(m.b), f(m.c), f(m.d), px(m.x), px(m.y))
}

fn color(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn opacity(name: &str, c: Rgba) -> String {
    if c[3] == 255 { String::new() } else { format!(" {name}=\"{}\"", f64::from(c[3]) / 255.0) }
}

/// Returns the paint value, adding a definition for gradients and bitmaps.
fn paint(fill: &Fill, defs: &mut String, scope: &str, n: &mut u32, prop: &str) -> String {
    match fill {
        Fill::Solid(c) => format!("{prop}=\"{}\"{}", color(*c), opacity(&format!("{prop}-opacity"), *c)),
        Fill::Gradient { kind, matrix: m, mode, stops, focal } => {
            *n += 1;
            let tag = if *kind == 0x10 { "linearGradient" } else { "radialGradient" };
            let spread = ["pad", "reflect", "repeat", "pad"][usize::from(mode >> 6)];
            let geometry = match kind {
                0x10 => "x1=\"-819.2\" y1=\"0\" x2=\"819.2\" y2=\"0\"".to_string(),
                _ => format!("cx=\"0\" cy=\"0\" r=\"819.2\" fx=\"{}\" fy=\"0\"", f64::from(*focal) / 256.0 * 819.2),
            };
            let space = if mode & 0x30 == 0x10 { " color-interpolation=\"linearRGB\"" } else { "" };
            let _ = write!(defs, "<{tag} id=\"{scope}g{n}\" gradientUnits=\"userSpaceOnUse\" {geometry} spreadMethod=\"{spread}\"{space} gradientTransform=\"{}\">", matrix(*m, 1.0));
            for (ratio, c) in stops {
                let _ = write!(defs, "<stop offset=\"{}\" stop-color=\"{}\"{}/>", f64::from(*ratio) / 255.0, color(*c), opacity("stop-opacity", *c));
            }
            let _ = write!(defs, "</{tag}>");
            format!("{prop}=\"url(#{scope}g{n})\"")
        }
        Fill::Bitmap { id: 65535, .. } => format!("{prop}=\"none\""),
        Fill::Bitmap { kind, id, matrix: m } => {
            // The texture is external, so a checker stands in. The id keeps the link for import.
            *n += 1;
            let key = format!("bitmap_{id}_{kind}_{scope}{n}");
            let _ = write!(defs, "<pattern id=\"{key}\" patternUnits=\"userSpaceOnUse\" width=\"160\" height=\"160\" patternTransform=\"{}\"><rect width=\"160\" height=\"160\" fill=\"#f00\"/></pattern>", matrix(*m, 0.05));
            format!("{prop}=\"url(#{key})\"")
        }
    }
}

/// Chains edges end to start into SVG path data.
fn path_data(edges: &[Edge]) -> String {
    let mut starts: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate().rev() {
        starts.entry(e.from).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut d = String::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let mut i = first;
        let _ = write!(d, "M{} {}", px(edges[i].from.0), px(edges[i].from.1));
        loop {
            used[i] = true;
            let e = edges[i];
            match e.control {
                Some(c) => { let _ = write!(d, "Q{} {} {} {}", px(c.0), px(c.1), px(e.to.0), px(e.to.1)); }
                None => { let _ = write!(d, "L{} {}", px(e.to.0), px(e.to.1)); }
            }
            if e.to == edges[first].from {
                d.push('Z');
                break;
            }
            let next = starts.get_mut(&e.to).and_then(|v| {
                while let Some(j) = v.pop() {
                    if !used[j] { return Some(j); }
                }
                None
            });
            match next {
                Some(j) => i = j,
                None => break,
            }
        }
    }
    d
}

/// Definitions and paths of a shape; `scope` keeps ids unique inside a larger SVG.
pub fn fragments(s: &Shape, scope: &str) -> (String, String) {
    let (mut defs, mut body, mut n) = (String::new(), String::new(), 0);
    for layer in &s.layers {
        for (index, fill) in layer.fills.iter().enumerate() {
            let want = index + 1;
            let mut edges = Vec::new();
            for &(e, f0, f1, _) in &layer.edges {
                if f1 == want { edges.push(e); }
                if f0 == want { edges.push(Edge { from: e.to, control: e.control, to: e.from }); }
            }
            if !edges.is_empty() {
                let p = paint(fill, &mut defs, scope, &mut n, "fill");
                let _ = write!(body, "<path {p} fill-rule=\"evenodd\" d=\"{}\"/>", path_data(&edges));
            }
        }
        for (index, line) in layer.lines.iter().enumerate() {
            let edges: Vec<Edge> = layer.edges.iter().filter(|x| x.3 == index + 1).map(|x| x.0).collect();
            if edges.is_empty() {
                continue;
            }
            let p = paint(&line.fill, &mut defs, scope, &mut n, "stroke");
            let cap = ["round", "butt", "square", "round"][usize::from(line.flags >> 14)];
            let join = ["round", "bevel", "miter", "round"][usize::from((line.flags >> 12) & 3)];
            // Zero width is a hairline in Flash.
            let width = if line.width == 0 { 0.05 } else { f64::from(line.width) / 20.0 };
            let _ = write!(body, "<path fill=\"none\" {p} stroke-width=\"{width}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" d=\"{}\"/>", path_data(&edges));
        }
    }
    (defs, body)
}

pub fn export(s: &Shape) -> String {
    let (defs, body) = fragments(s, "");
    let b = s.bounds;
    let (w, h) = (px(b.x1 - b.x0).max(0.05), px(b.y1 - b.y0).max(0.05));
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\"><defs>{defs}</defs>{body}</svg>", px(b.x0), px(b.y0))
}
