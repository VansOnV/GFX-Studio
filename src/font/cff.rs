//! A CFF table (Type 2 charstrings) for the outlines of a font made of quadratic curves.
use super::ttf::Pt;

fn num(o: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => o.push((v + 139) as u8),
        108..=1131 => { let w = v - 108; o.push((w >> 8) as u8 + 247); o.push(w as u8); }
        -1131..=-108 => { let w = -v - 108; o.push((w >> 8) as u8 + 251); o.push(w as u8); }
        _ => { o.push(28); o.extend((v.clamp(-32768, 32767) as i16).to_be_bytes()); }
    }
}

/// A DICT operand that always takes five bytes, so offsets can be filled in afterwards.
fn long(o: &mut Vec<u8>, v: i32) {
    o.push(29);
    o.extend(v.to_be_bytes());
}

fn index(items: &[Vec<u8>]) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend((items.len() as u16).to_be_bytes());
    if items.is_empty() { return o; }
    o.push(4);
    let mut at = 1u32;
    o.extend(at.to_be_bytes());
    for i in items { at += i.len() as u32; o.extend(at.to_be_bytes()); }
    for i in items { o.extend(i); }
    o
}

fn charstring(outline: &[Vec<Pt>], advance: u16) -> Vec<u8> {
    let mut o = Vec::new();
    if advance != 0 { num(&mut o, i32::from(advance)); }
    let (mut cx, mut cy) = (0i32, 0i32);
    let mut first = true;
    for c in outline {
        let p0 = &c[0];
        num(&mut o, p0.x - cx);
        num(&mut o, p0.y - cy);
        o.push(21);
        let _ = first;
        first = false;
        (cx, cy) = (p0.x, p0.y);
        let n = c.len();
        let mut i = 1;
        while i < n {
            if c[i].on {
                num(&mut o, c[i].x - cx);
                num(&mut o, c[i].y - cy);
                o.push(5);
                (cx, cy) = (c[i].x, c[i].y);
                i += 1;
            } else {
                let q = &c[i];
                let e = &c[(i + 1) % n];
                // Quadratic to cubic: the controls sit two thirds of the way to the middle point.
                let c1 = (f64::from(cx) + 2.0 / 3.0 * f64::from(q.x - cx), f64::from(cy) + 2.0 / 3.0 * f64::from(q.y - cy));
                let c2 = (f64::from(e.x) + 2.0 / 3.0 * f64::from(q.x - e.x), f64::from(e.y) + 2.0 / 3.0 * f64::from(q.y - e.y));
                let (x1, y1) = (c1.0.round() as i32, c1.1.round() as i32);
                let (x2, y2) = (c2.0.round() as i32, c2.1.round() as i32);
                for v in [x1 - cx, y1 - cy, x2 - x1, y2 - y1, e.x - x2, e.y - y2] { num(&mut o, v); }
                o.push(8);
                (cx, cy) = (e.x, e.y);
                i += 2;
            }
        }
    }
    o.push(14);
    o
}

/// `glyphs[0]` is .notdef; `codes` pairs a character code with its glyph number.
pub(super) fn table(name: &str, codes: &[(u16, u16)], glyphs: &[(&[Vec<Pt>], u16)], bbox: [i16; 4]) -> Vec<u8> {
    let n = glyphs.len();
    let strings: Vec<Vec<u8>> = (1..n)
        .map(|g| {
            let code = codes.iter().find(|c| c.1 as usize == g).map_or(0, |c| c.0);
            format!("uni{code:04X}.{g}").into_bytes()
        })
        .collect();
    let mut charset = vec![0u8];
    for i in 0..n.saturating_sub(1) { charset.extend((391 + i as u16).to_be_bytes()); }
    let strs: Vec<Vec<u8>> = glyphs.iter().map(|(o, a)| charstring(o, *a)).collect();
    let private = {
        let mut p = Vec::new();
        num(&mut p, 0);
        p.push(20);
        p
    };
    let header = [1u8, 0, 4, 4];
    let name_index = index(&[name.as_bytes().to_vec()]);
    let string_index = index(&strings);
    let gsubr = index(&[]);
    let top = |charset_at: i32, cs_at: i32, priv_at: i32| {
        let mut t = Vec::new();
        for v in bbox { num(&mut t, i32::from(v)); }
        t.push(5);
        long(&mut t, charset_at);
        t.push(15);
        long(&mut t, cs_at);
        t.push(17);
        long(&mut t, private.len() as i32);
        long(&mut t, priv_at);
        t.extend([18]);
        index(&[t])
    };
    let top_len = top(0, 0, 0).len();
    let charset_at = header.len() + name_index.len() + top_len + string_index.len() + gsubr.len();
    let cs_at = charset_at + charset.len();
    let cs_index = index(&strs);
    let priv_at = cs_at + cs_index.len();
    let mut out = Vec::new();
    out.extend(header);
    out.extend(name_index);
    out.extend(top(charset_at as i32, cs_at as i32, priv_at as i32));
    out.extend(string_index);
    out.extend(gsubr);
    out.extend(charset);
    out.extend(cs_index);
    out.extend(private);
    out
}
