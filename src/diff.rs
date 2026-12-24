//! Compares two movies (or two texture dictionaries) and lists what a mod changed:
//! scripts, texts, shapes, images, fonts, sprites and exports.
use crate::info::{character_id, exports, external_file, tag_name, u16_at};
use crate::ytd::Ytd;
use crate::{display, font, texture, Movie, Tag};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Status {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Area {
    Scripts,
    Texts,
    Shapes,
    Sprites,
    Images,
    Fonts,
    Textures,
    Exports,
    Other,
}

impl Area {
    pub fn name(self) -> &'static str {
        match self {
            Area::Scripts => "Scripts",
            Area::Texts => "Texts",
            Area::Shapes => "Shapes",
            Area::Sprites => "Sprites",
            Area::Images => "Images",
            Area::Fonts => "Fonts",
            Area::Textures => "Textures",
            Area::Exports => "Exports",
            Area::Other => "Other",
        }
    }
}

/// One line of the detail of a change.
#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    Info(String),
    Add(String),
    Del(String),
    Same(String),
    /// Unchanged lines left out.
    Gap(usize),
}

#[derive(Clone, Debug)]
pub struct Change {
    pub area: Area,
    pub status: Status,
    pub name: String,
    pub summary: String,
    pub detail: Vec<Line>,
    /// Where it is in the first and the second file: a script path like "4.2", or a character id.
    pub script: Option<String>,
    pub id: Option<u16>,
    /// Texture numbers in the first and the second dictionary.
    pub texture: (Option<usize>, Option<usize>),
}

#[derive(Default, Debug)]
pub struct Report {
    pub changes: Vec<Change>,
    /// How many items were compared and found equal.
    pub same: usize,
}

impl Report {
    pub fn count(&self, status: Status) -> usize {
        self.changes.iter().filter(|c| c.status == status).count()
    }

    /// A plain-text report to save.
    pub fn text(&self, a: &str, b: &str) -> String {
        let mut out = format!("GFX Studio comparison\nOriginal: {a}\nModified: {b}\n");
        out += &format!("{} added, {} removed, {} changed, {} unchanged\n", self.count(Status::Added), self.count(Status::Removed), self.count(Status::Changed), self.same);
        let mut areas: Vec<Area> = self.changes.iter().map(|c| c.area).collect();
        areas.sort();
        areas.dedup();
        for area in areas {
            out += &format!("\n== {} ==\n", area.name());
            for c in self.changes.iter().filter(|c| c.area == area) {
                let mark = match c.status {
                    Status::Added => '+',
                    Status::Removed => '-',
                    Status::Changed => '~',
                };
                out += &format!("{mark} {}: {}\n", c.name, c.summary);
                for l in &c.detail {
                    match l {
                        Line::Info(t) => out += &format!("    {t}\n"),
                        Line::Add(t) => out += &format!("    + {t}\n"),
                        Line::Del(t) => out += &format!("    - {t}\n"),
                        Line::Same(t) => out += &format!("      {t}\n"),
                        Line::Gap(n) => out += &format!("      ... {n} unchanged lines\n"),
                    }
                }
            }
        }
        out
    }
}

fn change(area: Area, status: Status, name: impl Into<String>, summary: impl Into<String>) -> Change {
    Change { area, status, name: name.into(), summary: summary.into(), detail: Vec::new(), script: None, id: None, texture: (None, None) }
}

/// A line diff with a few lines of context around each change.
pub fn line_diff(a: &str, b: &str) -> Vec<Line> {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let pre = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
    let suf = x[pre..].iter().rev().zip(y[pre..].iter().rev()).take_while(|(p, q)| p == q).count();
    let (mx, my) = (&x[pre..x.len() - suf], &y[pre..y.len() - suf]);
    // (kind, text) with kind 0 same, 1 deleted, 2 added.
    let mut ops: Vec<(u8, &str)> = x[..pre].iter().map(|l| (0, *l)).collect();
    if mx.len().saturating_mul(my.len()) > 4_000_000 {
        ops.extend(mx.iter().map(|l| (1, *l)));
        ops.extend(my.iter().map(|l| (2, *l)));
    } else {
        let (n, m) = (mx.len(), my.len());
        let mut t = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i][j] = if mx[i] == my[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && mx[i] == my[j] {
                ops.push((0, mx[i]));
                i += 1;
                j += 1;
            } else if i < n && (j == m || t[i + 1][j] >= t[i][j + 1]) {
                ops.push((1, mx[i]));
                i += 1;
            } else {
                ops.push((2, my[j]));
                j += 1;
            }
        }
    }
    ops.extend(x[x.len() - suf..].iter().map(|l| (0, *l)));
    let near = |i: usize| ops[i.saturating_sub(3)..(i + 4).min(ops.len())].iter().any(|o| o.0 != 0);
    let mut out = Vec::new();
    let mut skipped = 0;
    for (i, (k, t)) in ops.iter().enumerate() {
        if *k == 0 && !near(i) {
            skipped += 1;
            continue;
        }
        if skipped > 0 {
            out.push(Line::Gap(skipped));
            skipped = 0;
        }
        out.push(match k {
            0 => Line::Same((*t).into()),
            1 => Line::Del((*t).into()),
            _ => Line::Add((*t).into()),
        });
    }
    if skipped > 0 {
        out.push(Line::Gap(skipped));
    }
    out
}

fn hash_tag(t: &Tag, h: &mut DefaultHasher) {
    t.code.hash(h);
    t.body.hash(h);
    t.tail.hash(h);
    for c in &t.children {
        hash_tag(c, h);
    }
}

fn digest(t: &Tag) -> u64 {
    let mut h = DefaultHasher::new();
    hash_tag(t, &mut h);
    h.finish()
}

/// What a character is called in the report, and the key it is matched by.
fn names(movie: &Movie) -> HashMap<u16, String> {
    exports(&movie.tags)
}

fn label(tag: &Tag, names: &HashMap<u16, String>) -> (String, String) {
    let id = character_id(tag).unwrap_or(0);
    let kind = tag_name(tag.code);
    match names.get(&id) {
        Some(n) => (format!("exp:{n}"), format!("{kind} {id} \"{n}\"")),
        None => (format!("id:{id}"), format!("{kind} {id}")),
    }
}

fn area_of(code: u16) -> Area {
    match code {
        2 | 22 | 32 | 83 => Area::Shapes,
        39 => Area::Sprites,
        11 | 33 | 37 => Area::Texts,
        6 | 20 | 21 | 35 | 36 | 1001 | 1009 | 1003 => Area::Images,
        10 | 48 | 75 | 1005 => Area::Fonts,
        _ => Area::Other,
    }
}

/// Scripts by a name that stays the same when other things around them change.
fn scripts(movie: &Movie) -> Vec<(String, String)> {
    let names = names(movie);
    let mut out = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut key = |base: String, path: String, out: &mut Vec<(String, String)>| {
        let n = seen.entry(base.clone()).or_insert(0);
        *n += 1;
        out.push((if *n > 1 { format!("{base} #{n}") } else { base }, path));
    };
    let mut frame = 0;
    for (i, t) in movie.tags.iter().enumerate() {
        match t.code {
            1 => frame += 1,
            12 => key(format!("frame {} DoAction", frame + 1), i.to_string(), &mut out),
            59 => {
                let id = u16_at(&t.body, 0).unwrap_or(0);
                let base = names.get(&id).map_or_else(|| format!("DoInitAction (sprite {id})"), |n| n.strip_prefix("__Packages.").unwrap_or(n).to_string());
                key(base, i.to_string(), &mut out);
            }
            39 => {
                let id = u16_at(&t.body, 0).unwrap_or(0);
                let who = names.get(&id).map_or_else(|| format!("sprite {id}"), |n| format!("sprite \"{n}\""));
                let mut f = 0;
                for (j, c) in t.children.iter().enumerate() {
                    match c.code {
                        1 => f += 1,
                        12 => key(format!("{who} frame {} DoAction", f + 1), format!("{i}.{j}"), &mut out),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn script_text(movie: &mut Movie, path: &str) -> (String, String) {
    let pcode = movie.script_text(path).unwrap_or_else(|e| format!("(unreadable: {e})"));
    let source = movie.script_source(path).unwrap_or_else(|_| pcode.clone());
    (pcode, source)
}

fn compare_scripts(a: &Movie, b: &Movie, r: &mut Report) {
    let (mut ma, mut mb) = (a.clone(), b.clone());
    let (sa, sb) = (scripts(a), scripts(b));
    let by_b: BTreeMap<&str, &str> = sb.iter().map(|(k, p)| (k.as_str(), p.as_str())).collect();
    let by_a: BTreeMap<&str, &str> = sa.iter().map(|(k, p)| (k.as_str(), p.as_str())).collect();
    for (k, pa) in &sa {
        match by_b.get(k.as_str()) {
            None => {
                let (_, src) = script_text(&mut ma, pa);
                let mut c = change(Area::Scripts, Status::Removed, k.clone(), format!("{} lines", src.lines().count()));
                c.detail = src.lines().take(60).map(|l| Line::Del(l.into())).collect();
                r.changes.push(c);
            }
            Some(pb) => {
                let (pc_a, src_a) = script_text(&mut ma, pa);
                let (pc_b, src_b) = script_text(&mut mb, pb);
                if pc_a == pc_b {
                    r.same += 1;
                    continue;
                }
                let detail = if src_a == src_b { line_diff(&pc_a, &pc_b) } else { line_diff(&src_a, &src_b) };
                let (add, del) = (detail.iter().filter(|l| matches!(l, Line::Add(_))).count(), detail.iter().filter(|l| matches!(l, Line::Del(_))).count());
                let mut c = change(Area::Scripts, Status::Changed, k.clone(), format!("+{add} -{del} lines"));
                c.detail = detail;
                c.script = Some((*pb).to_string());
                r.changes.push(c);
            }
        }
    }
    for (k, pb) in &sb {
        if !by_a.contains_key(k.as_str()) {
            let (_, src) = script_text(&mut mb, pb);
            let mut c = change(Area::Scripts, Status::Added, k.clone(), format!("{} lines", src.lines().count()));
            c.detail = src.lines().take(60).map(|l| Line::Add(l.into())).collect();
            c.script = Some(pb.clone());
            r.changes.push(c);
        }
    }
}

fn text_of(movie: &Movie, tag: &Tag) -> Option<String> {
    match tag.code {
        37 => {
            let t = display::parse_text(&tag.body).ok()?;
            Some(format!("variable: {}\ntext: {}", t.variable, t.text))
        }
        11 | 33 => {
            let id = u16_at(&tag.body, 0)?;
            movie.static_text_lines(id).ok().map(|l| l.join("\n"))
        }
        _ => None,
    }
}

fn describe_font(f: &font::Font) -> String {
    format!("{} ({} glyphs)", f.name, f.glyphs.len())
}

fn compare_fonts(fa: &font::Font, fb: &font::Font, detail: &mut Vec<Line>) {
    if fa.name != fb.name {
        detail.push(Line::Info(format!("name: {} -> {}", fa.name, fb.name)));
    }
    if (fa.nominal, fa.ascent, fa.descent, fa.leading, fa.flags) != (fb.nominal, fb.ascent, fb.descent, fb.leading, fb.flags) {
        detail.push(Line::Info(format!(
            "metrics: em {} ascent {} descent {} leading {} flags {} -> em {} ascent {} descent {} leading {} flags {}",
            fa.nominal, fa.ascent, fa.descent, fa.leading, fa.flags, fb.nominal, fb.ascent, fb.descent, fb.leading, fb.flags
        )));
    }
    let ga: HashMap<u16, &font::Glyph> = fa.glyphs.iter().map(|g| (g.code, g)).collect();
    let gb: HashMap<u16, &font::Glyph> = fb.glyphs.iter().map(|g| (g.code, g)).collect();
    let show = |c: u16| char::from_u32(u32::from(c)).filter(|c| !c.is_control()).map_or_else(|| format!("U+{c:04X}"), |ch| format!("'{ch}' U+{c:04X}"));
    let mut added: Vec<u16> = gb.keys().filter(|c| !ga.contains_key(c)).copied().collect();
    let mut removed: Vec<u16> = ga.keys().filter(|c| !gb.contains_key(c)).copied().collect();
    let mut changed: Vec<u16> = ga.iter().filter(|(c, g)| gb.get(c).is_some_and(|h| h.contours != g.contours || h.advance != g.advance)).map(|(c, _)| *c).collect();
    added.sort_unstable();
    removed.sort_unstable();
    changed.sort_unstable();
    let list = |v: &[u16]| v.iter().take(40).map(|c| show(*c)).collect::<Vec<_>>().join(", ") + if v.len() > 40 { ", ..." } else { "" };
    if !added.is_empty() {
        detail.push(Line::Add(format!("{} glyphs added: {}", added.len(), list(&added))));
    }
    if !removed.is_empty() {
        detail.push(Line::Del(format!("{} glyphs removed: {}", removed.len(), list(&removed))));
    }
    if !changed.is_empty() {
        detail.push(Line::Info(format!("{} glyphs redrawn or respaced: {}", changed.len(), list(&changed))));
    }
    if fa.kerning != fb.kerning {
        detail.push(Line::Info(format!("kerning pairs: {} -> {}", fa.kerning.len(), fb.kerning.len())));
    }
}

fn compare_character(a: &Movie, b: &Movie, ta: &Tag, tb: &Tag, name: &str, r: &mut Report) {
    if digest(ta) == digest(tb) {
        r.same += 1;
        return;
    }
    let area = area_of(tb.code);
    let id = character_id(tb);
    let mut c;
    if ta.code != tb.code {
        c = change(area, Status::Changed, name, format!("type {} -> {}", tag_name(ta.code), tag_name(tb.code)));
    } else {
        match tb.code {
            11 | 33 | 37 => {
                let (x, y) = (text_of(a, ta).unwrap_or_default(), text_of(b, tb).unwrap_or_default());
                if x != y {
                    c = change(area, Status::Changed, name, "text changed");
                    c.detail = line_diff(&x, &y);
                } else {
                    c = change(area, Status::Changed, name, "layout, colour or size changed (text is the same)");
                }
            }
            1005 => {
                let mut detail = Vec::new();
                match (font::parse(&ta.body), font::parse(&tb.body)) {
                    (Ok(fa), Ok(fb)) => {
                        compare_fonts(&fa, &fb, &mut detail);
                        c = change(area, Status::Changed, name, format!("{} -> {}", describe_font(&fa), describe_font(&fb)));
                    }
                    _ => c = change(area, Status::Changed, name, "font data changed"),
                }
                c.detail = detail;
            }
            39 => {
                let frames = |t: &Tag| t.children.iter().filter(|x| x.code == 1).count();
                let (ca, cb) = (digest_children(ta), digest_children(tb));
                let mut detail = vec![Line::Info(format!("frames {} -> {}, tags {} -> {}", frames(ta), frames(tb), ta.children.len(), tb.children.len()))];
                detail.extend(tag_counts(&ta.children, &tb.children));
                c = change(area, Status::Changed, name, if ca == cb { "header changed".to_string() } else { "contents changed (scripts are listed under Scripts)".to_string() });
                c.detail = detail;
            }
            2 | 22 | 32 | 83 => {
                c = change(area, Status::Changed, name, format!("outline or style changed ({} -> {} bytes)", ta.body.len(), tb.body.len()));
            }
            1009 | 1003 => {
                let (fa, fb) = (external_file(ta).unwrap_or_default(), external_file(tb).unwrap_or_default());
                c = change(area, Status::Changed, name, if fa == fb { "image settings changed".to_string() } else { format!("texture file {fa} -> {fb}") });
            }
            _ => c = change(area, Status::Changed, name, format!("{} -> {} bytes", ta.body.len(), tb.body.len())),
        }
    }
    c.id = id;
    r.changes.push(c);
}

fn digest_children(t: &Tag) -> u64 {
    let mut h = DefaultHasher::new();
    for c in &t.children {
        hash_tag(c, &mut h);
    }
    h.finish()
}

/// "PlaceObject2: 12 -> 14" for each kind of tag whose count differs.
fn tag_counts(a: &[Tag], b: &[Tag]) -> Vec<Line> {
    let count = |t: &[Tag]| {
        let mut m: BTreeMap<u16, usize> = BTreeMap::new();
        for x in t {
            *m.entry(x.code).or_default() += 1;
        }
        m
    };
    let (ca, cb) = (count(a), count(b));
    let mut keys: Vec<u16> = ca.keys().chain(cb.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .filter(|k| ca.get(k) != cb.get(k))
        .map(|k| Line::Info(format!("{}: {} -> {}", tag_name(k), ca.get(&k).unwrap_or(&0), cb.get(&k).unwrap_or(&0))))
        .collect()
}

pub fn compare(a: &Movie, b: &Movie) -> Report {
    let mut r = Report::default();
    let (na, nb) = (names(a), names(b));
    let chars = |m: &Movie, n: &HashMap<u16, String>| {
        let mut out: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for (i, t) in m.tags.iter().enumerate() {
            if t.code == 59 || character_id(t).is_none() {
                continue;
            }
            let (key, name) = label(t, n);
            out.entry(key).or_insert((name, i));
        }
        out
    };
    let (xa, xb) = (chars(a, &na), chars(b, &nb));
    for (key, (name, i)) in &xa {
        match xb.get(key) {
            None => {
                let mut c = change(area_of(a.tags[*i].code), Status::Removed, name.clone(), "removed");
                c.id = character_id(&a.tags[*i]);
                r.changes.push(c);
            }
            Some((nm, j)) => compare_character(a, b, &a.tags[*i], &b.tags[*j], nm, &mut r),
        }
    }
    for (key, (name, j)) in &xb {
        if !xa.contains_key(key) {
            let mut c = change(area_of(b.tags[*j].code), Status::Added, name.clone(), "added");
            c.id = character_id(&b.tags[*j]);
            r.changes.push(c);
        }
    }
    compare_scripts(a, b, &mut r);
    // Exported names.
    for (id, n) in &na {
        match nb.iter().find(|(_, m)| *m == n) {
            None => r.changes.push(change(Area::Exports, Status::Removed, n.clone(), format!("was character {id}"))),
            Some((j, _)) if j != id => r.changes.push(change(Area::Exports, Status::Changed, n.clone(), format!("character {id} -> {j}"))),
            _ => r.same += 1,
        }
    }
    for (id, n) in &nb {
        if !na.values().any(|m| m == n) {
            let mut c = change(Area::Exports, Status::Added, n.clone(), format!("character {id}"));
            c.id = Some(*id);
            r.changes.push(c);
        }
    }
    // The rest of the top level: header and timeline tags, compared by what each kind holds.
    if a.header != b.header {
        r.changes.push(change(Area::Other, Status::Changed, "Movie header", "stage size, frame rate or frame count changed"));
    }
    let rest = |m: &Movie| m.tags.iter().filter(|t| character_id(t).is_none() && !matches!(t.code, 12 | 56 | 0)).cloned().collect::<Vec<_>>();
    let (ra, rb) = (rest(a), rest(b));
    let sig = |t: &[Tag]| {
        let mut m: BTreeMap<u64, usize> = BTreeMap::new();
        for x in t {
            *m.entry(digest(x)).or_default() += 1;
        }
        m
    };
    if sig(&ra) != sig(&rb) {
        let mut c = change(Area::Other, Status::Changed, "Timeline and other tags", "placements, frames or other tags differ");
        c.detail = tag_counts(&ra, &rb);
        if c.detail.is_empty() {
            c.detail.push(Line::Info("same tag counts, but some tags hold different values (positions, depths, matrices...)".into()));
        }
        r.changes.push(c);
    }
    r.changes.sort_by_key(|c| (c.area, c.status));
    r
}

/// Two texture dictionaries, texture by texture.
pub fn compare_ytd(a: &Ytd, b: &Ytd) -> Report {
    let mut r = Report::default();
    let key = |n: &str| n.to_lowercase();
    let ia: HashMap<String, usize> = a.textures.iter().enumerate().map(|(i, t)| (key(&t.name), i)).collect();
    let ib: HashMap<String, usize> = b.textures.iter().enumerate().map(|(i, t)| (key(&t.name), i)).collect();
    for (i, t) in a.textures.iter().enumerate() {
        let Some(&j) = ib.get(&key(&t.name)) else {
            let mut c = change(Area::Textures, Status::Removed, t.name.clone(), format!("{}x{} {}", t.width, t.height, t.format.name()));
            c.texture = (Some(i), None);
            r.changes.push(c);
            continue;
        };
        let u = &b.textures[j];
        let mut detail = Vec::new();
        if (t.width, t.height) != (u.width, u.height) {
            detail.push(Line::Info(format!("size {}x{} -> {}x{}", t.width, t.height, u.width, u.height)));
        }
        if t.format.name() != u.format.name() {
            detail.push(Line::Info(format!("format {} -> {}", t.format.name(), u.format.name())));
        }
        if t.mips != u.mips {
            detail.push(Line::Info(format!("mip levels {} -> {}", t.mips, u.mips)));
        }
        let (da, db) = (a.dds(i), b.dds(j));
        let pixels_differ = da.is_ok() && db.is_ok() && da != db;
        if pixels_differ {
            let share = match (a.png(i).ok().and_then(|p| texture::read_png(&p).ok()), b.png(j).ok().and_then(|p| texture::read_png(&p).ok())) {
                (Some(p), Some(q)) if p.width == q.width && p.height == q.height && !p.pixels.is_empty() => {
                    let n = p.pixels.iter().zip(&q.pixels).filter(|(x, y)| x != y).count();
                    Some(n as f64 * 100.0 / p.pixels.len() as f64)
                }
                _ => None,
            };
            detail.push(Line::Info(match share {
                Some(s) => format!("pixels changed: {s:.1}% of the picture"),
                None => "pixels changed".into(),
            }));
        }
        if detail.is_empty() {
            r.same += 1;
            continue;
        }
        let mut c = change(Area::Textures, Status::Changed, t.name.clone(), detail.first().map_or_else(String::new, |l| if let Line::Info(s) = l { s.clone() } else { String::new() }));
        c.detail = detail;
        c.texture = (Some(i), Some(j));
        r.changes.push(c);
    }
    for (j, u) in b.textures.iter().enumerate() {
        if !ia.contains_key(&key(&u.name)) {
            let mut c = change(Area::Textures, Status::Added, u.name.clone(), format!("{}x{} {}", u.width, u.height, u.format.name()));
            c.texture = (None, Some(j));
            r.changes.push(c);
        }
    }
    r.changes.sort_by_key(|c| (c.area, c.status));
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_diff_marks_the_changed_lines_and_collapses_the_rest() {
        let a = (0..30).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let b = a.replace("line 15", "line fifteen");
        let d = line_diff(&a, &b);
        assert!(d.contains(&Line::Del("line 15".into())));
        assert!(d.contains(&Line::Add("line fifteen".into())));
        assert!(d.iter().any(|l| matches!(l, Line::Gap(_))));
        assert!(d.len() < 15);
        let del = d.iter().position(|l| matches!(l, Line::Del(_))).unwrap();
        let add = d.iter().position(|l| matches!(l, Line::Add(_))).unwrap();
        assert!(del < add, "removed lines come before added ones");
    }

    #[test]
    fn identical_text_has_no_difference() {
        assert!(line_diff("a\nb", "a\nb").iter().all(|l| matches!(l, Line::Gap(_) | Line::Same(_))));
    }
}
