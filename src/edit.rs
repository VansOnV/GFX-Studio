//! Changes to the tag list: removing, copying and moving tags, and keeping the
//! character ids that tie them together consistent.
use crate::info::{self, character_id, u16_at};
use crate::{display, font, shape, Movie, Tag};
use std::collections::{BTreeSet, HashMap};

const SPRITE: u16 = 39;

/// Whether a tag brings a character id into existence.
pub fn defines(tag: &Tag) -> Option<u16> {
    match tag.code {
        59 | 1003 => None,
        _ => character_id(tag),
    }
}

fn zero_end(b: &[u8], from: usize) -> Option<usize> {
    Some(from + b.get(from..)?.iter().position(|&c| c == 0)? + 1)
}

/// Positions of the entries of an ExportAssets or ImportAssets tag.
fn asset_entries(tag: &Tag) -> Vec<(usize, usize)> {
    let b = &tag.body;
    let start = match tag.code {
        56 => Some(0),
        57 => zero_end(b, 0),
        71 => zero_end(b, 0).map(|p| p + 2),
        _ => None,
    };
    let Some(start) = start else { return Vec::new() };
    let mut out = Vec::new();
    let mut p = start + 2;
    for _ in 0..u16_at(b, start).unwrap_or(0) {
        let Some(end) = zero_end(b, p + 2) else { break };
        out.push((p, end));
        p = end;
    }
    out
}

/// Where a tag's own body names other characters.
pub fn references(tag: &Tag) -> Vec<(usize, u16)> {
    let b = &tag.body;
    let mut at: Vec<usize> = Vec::new();
    match tag.code {
        4 | 59 | 73 | 74 | 78 => at.push(0),
        26 if b.first().is_some_and(|f| f & 2 != 0) => at.push(3),
        70 => {
            if info::target_id(tag).is_some() {
                let (flags, flags2) = (b[0], b[1]);
                let named = flags2 & 8 != 0 || (flags2 & 16 != 0 && flags & 2 != 0);
                at.extend(if named { zero_end(b, 4) } else { Some(4) });
            }
        }
        56 => at.extend(asset_entries(tag).iter().map(|e| e.0)),
        c if shape::SHAPE_CODES.contains(&c) => {
            if let Ok(s) = shape::parse(c, b) {
                at = s.bitmap_at;
            }
        }
        11 | 33 => at = display::text_font_positions(tag.code, b),
        37 => {
            // id, bounds, two flag bytes, then the font id when there is one.
            if let Some(&first) = b.get(2) {
                let flags = 2 + (5 + 4 * usize::from(first >> 3)).div_ceil(8);
                if b.get(flags).is_some_and(|f| f & 1 != 0) {
                    at.push(flags + 2);
                }
            }
        }
        _ => {}
    }
    at.into_iter().filter_map(|p| Some((p, u16_at(b, p)?))).filter(|&(_, id)| id != 65535).collect()
}

/// Every id a tag and its children name.
pub fn needs(tag: &Tag) -> BTreeSet<u16> {
    let mut out: BTreeSet<u16> = references(tag).into_iter().map(|r| r.1).collect();
    for child in &tag.children {
        out.extend(needs(child));
    }
    out
}

/// Rewrites character ids, both the one a tag defines and those it names.
pub fn remap(tag: &mut Tag, map: &HashMap<u16, u16>) {
    let mut at: Vec<(usize, u16)> = references(tag);
    if let Some(id) = defines(tag) {
        at.push((0, id));
    }
    for (p, id) in at {
        if let (Some(new), Some(slot)) = (map.get(&id), tag.body.get_mut(p..p + 2)) {
            slot.copy_from_slice(&new.to_le_bytes());
        }
    }
    for child in &mut tag.children {
        remap(child, map);
    }
}

fn used_ids(tags: &[Tag]) -> BTreeSet<u16> {
    let mut out = BTreeSet::new();
    for tag in tags {
        out.extend(defines(tag));
        if matches!(tag.code, 57 | 71) {
            out.extend(asset_entries(tag).iter().filter_map(|e| u16_at(&tag.body, e.0)));
        }
    }
    out
}

pub fn free_id(tags: &[Tag]) -> Result<u16, String> {
    let used = used_ids(tags);
    let next = used.iter().next_back().map_or(1, |&m| m.saturating_add(1));
    (next..65535).chain(1..next).find(|i| !used.contains(i)).ok_or_else(|| "there is no free character id left".into())
}

/// An ExportAssets tag naming one character.
fn export_tag(id: u16, name: &str) -> Tag {
    let mut body = vec![1, 0];
    body.extend(id.to_le_bytes());
    body.extend(name.bytes().filter(|&b| b != 0));
    body.push(0);
    new_tag(56, body)
}

pub fn new_tag(code: u16, body: Vec<u8>) -> Tag {
    Tag { code, long: false, body, children: Vec::new(), tail: Vec::new() }
}

/// A new shape drawn from an SVG document.
pub fn shape_tag(id: u16, svg: &str) -> Result<Tag, String> {
    // An empty DefineShape3 for the importer to fill.
    let mut body = id.to_le_bytes().to_vec();
    body.extend([0, 0, 0, 0, 0]);
    let (code, body) = crate::import::replace(32, &body, svg, true)?;
    Ok(new_tag(code, body))
}

/// An empty sprite of one frame.
pub fn sprite_tag(id: u16) -> Tag {
    let mut body = id.to_le_bytes().to_vec();
    body.extend([1, 0]);
    let mut tag = new_tag(SPRITE, body);
    tag.children = vec![new_tag(1, Vec::new()), new_tag(0, Vec::new())];
    tag
}

/// PlaceObject2 putting character `id` at a position in pixels.
pub fn place_tag(id: u16, depth: u16, x: f64, y: f64) -> Tag {
    let mut body = vec![0x06];
    body.extend(depth.to_le_bytes());
    body.extend(id.to_le_bytes());
    let mut w = crate::bits::Writer::default();
    let twips = |v: f64| (v * 20.0).round().clamp(-8e6, 8e6) as i32;
    shape::write_matrix(&mut w, shape::Matrix { a: 65536, b: 0, c: 0, d: 65536, x: twips(x), y: twips(y) });
    body.extend(w.data);
    new_tag(26, body)
}

/// Applies `m` to the matrix of one PlaceObject/2/3. A placement that brings in
/// a new character without a matrix gets one; a move without a matrix keeps the
/// (already changed) matrix it inherits.
pub(crate) fn move_placement(tag: &mut Tag, m: [f64; 6]) -> Result<bool, String> {
    let short = || "placement is too short".to_string();
    let (start, has) = match tag.code {
        4 => (4, true),
        26 | 70 => {
            let b = &tag.body;
            let flags = *b.first().ok_or_else(short)?;
            let flags2 = if tag.code == 70 { *b.get(1).ok_or_else(short)? } else { 0 };
            let mut at = if tag.code == 70 { 4 } else { 3 };
            if flags2 & 8 != 0 || (flags2 & 16 != 0 && flags & 2 != 0) {
                at = zero_end(b, at).ok_or_else(short)?;
            }
            if flags & 2 != 0 {
                at += 2;
            }
            if flags & 4 == 0 && !(flags & 2 != 0 && flags & 1 == 0) {
                return Ok(false);
            }
            (at, flags & 4 != 0)
        }
        _ => return Ok(false),
    };
    if start > tag.body.len() {
        return Err(short());
    }
    let (old, end) = if has {
        let mut r = crate::bits::Reader::new(&tag.body[start..]);
        let old = shape::read_matrix(&mut r)?;
        (old, start + r.byte_pos())
    } else {
        (shape::Matrix { a: 65536, b: 0, c: 0, d: 65536, x: 0, y: 0 }, start)
    };
    let mut w = crate::bits::Writer::default();
    shape::write_matrix(&mut w, shape::compose(m, old));
    tag.body.splice(start..end, w.data);
    if !has {
        tag.body[0] |= 4;
    }
    Ok(true)
}

/// Removes matching entries from ExportAssets; returns false if none are left.
fn drop_exports(tag: &mut Tag, ids: &BTreeSet<u16>) -> bool {
    let kept: Vec<u8> = asset_entries(tag).iter()
        .filter(|e| u16_at(&tag.body, e.0).is_some_and(|id| !ids.contains(&id)))
        .flat_map(|&(a, b)| tag.body[a..b].to_vec())
        .collect();
    let count = asset_entries(tag).iter().filter(|e| u16_at(&tag.body, e.0).is_some_and(|id| !ids.contains(&id))).count();
    tag.body = [(count as u16).to_le_bytes().to_vec(), kept].concat();
    count > 0
}

/// Removes everything that uses one of `gone`. Characters that needed one are
/// added to `gone`, so the caller repeats until nothing changes.
fn drop_users(tags: &mut Vec<Tag>, gone: &mut BTreeSet<u16>, top: bool) {
    tags.retain_mut(|tag| {
        if tag.code == 56 {
            return drop_exports(tag, gone);
        }
        if tag.code == SPRITE {
            drop_users(&mut tag.children, gone, false);
            return !defines(tag).is_some_and(|id| gone.contains(&id));
        }
        if defines(tag).is_some_and(|id| gone.contains(&id)) {
            return false;
        }
        let uses = references(tag).iter().any(|r| gone.contains(&r.1));
        if uses && top {
            gone.extend(defines(tag));
        }
        !uses
    });
}

fn list_of<'a>(tags: &'a mut Vec<Tag>, path: &[usize]) -> Result<&'a mut Vec<Tag>, String> {
    match path.split_first() {
        None => Ok(tags),
        Some((&i, rest)) => list_of(&mut tags.get_mut(i).ok_or("that tag is gone")?.children, rest),
    }
}

impl Movie {
    pub fn tag_ref(&self, path: &[usize]) -> Option<&Tag> {
        let mut tag = self.tags.get(*path.first()?)?;
        for &i in &path[1..] {
            tag = tag.children.get(i)?;
        }
        Some(tag)
    }

    /// The list that holds the tag at `path`, and its position there.
    fn holder(&mut self, path: &[usize]) -> Result<(&mut Vec<Tag>, usize), String> {
        let (&i, parent) = path.split_last().ok_or("no tag is selected")?;
        let list = list_of(&mut self.tags, parent)?;
        if i >= list.len() {
            return Err("that tag is gone".into());
        }
        Ok((list, i))
    }

    /// Sprites store how many frames they have; so does the file header.
    fn recount(&mut self) {
        fn frames(tags: &[Tag]) -> u16 {
            tags.iter().filter(|t| t.code == 1).count() as u16
        }
        for tag in self.tags.iter_mut().filter(|t| t.code == SPRITE) {
            let count = frames(&tag.children).to_le_bytes();
            if let Some(slot) = tag.body.get_mut(2..4) {
                slot.copy_from_slice(&count);
            }
        }
        let count = frames(&self.tags).to_le_bytes();
        let at = self.header.len().saturating_sub(2);
        if let Some(slot) = self.header.get_mut(at..) {
            slot.copy_from_slice(&count);
        }
        self.update_length();
    }

    pub fn remove(&mut self, path: &[usize]) -> Result<(), String> {
        let (list, i) = self.holder(path)?;
        if list[i].code == 0 {
            return Err("the End tag cannot be removed".into());
        }
        list.remove(i);
        self.recount();
        Ok(())
    }

    /// Also removes every tag that places or uses the removed character.
    pub fn remove_with_dependents(&mut self, path: &[usize]) -> Result<usize, String> {
        let id = self.tag_ref(path).and_then(defines);
        let before = self.tag_count();
        let Some(id) = id else {
            self.remove(path)?;
            return Ok(1);
        };
        let mut gone = BTreeSet::from([id]);
        loop {
            let size = gone.len();
            drop_users(&mut self.tags, &mut gone, true);
            if gone.len() == size {
                break;
            }
        }
        self.recount();
        Ok(before - self.tag_count())
    }

    pub fn tag_count(&self) -> usize {
        self.tags.iter().map(|t| 1 + t.children.len()).sum()
    }

    /// Puts tags before the one at `path`, or after it.
    pub fn insert(&mut self, path: &[usize], after: bool, tags: Vec<Tag>) -> Result<Vec<usize>, String> {
        let (list, i) = self.holder(path)?;
        // Nothing goes past an End tag.
        let at = if after && list[i].code != 0 { i + 1 } else { i };
        list.splice(at..at, tags);
        let mut out = path.to_vec();
        if let Some(last) = out.last_mut() {
            *last = at;
        }
        self.recount();
        Ok(out)
    }

    /// Adds tags just before the last ShowFrame, where placed things still show.
    pub fn append(&mut self, tags: Vec<Tag>) -> usize {
        let at = self.tags.iter().rposition(|t| t.code == 1).unwrap_or_else(|| self.tags.len().saturating_sub(1));
        self.tags.splice(at..at, tags);
        self.recount();
        at
    }

    /// A copy right after the tag; a character gets a new id.
    pub fn clone_tag(&mut self, path: &[usize]) -> Result<Vec<usize>, String> {
        let mut copy = self.tag_ref(path).ok_or("that tag is gone")?.clone();
        if defines(&copy).is_some() {
            let new = free_id(&self.tags)?;
            if let Some(slot) = copy.body.get_mut(0..2) {
                slot.copy_from_slice(&new.to_le_bytes());
            }
        }
        self.insert(path, true, vec![copy])
    }

    /// Swaps a tag with its neighbour.
    pub fn move_tag(&mut self, path: &[usize], down: bool) -> Result<Vec<usize>, String> {
        let (list, i) = self.holder(path)?;
        let other = if down { i + 1 } else { i.checked_sub(1).ok_or("it is already first")? };
        if other >= list.len() || list[other].code == 0 || list[i].code == 0 {
            return Err("it cannot move past the end".into());
        }
        list.swap(i, other);
        let mut out = path.to_vec();
        if let Some(last) = out.last_mut() {
            *last = other;
        }
        self.recount();
        Ok(out)
    }

    /// Top-level characters `tag` needs, deepest first, then `tag` itself,
    /// each followed by its export name and class script.
    pub fn with_dependencies(&self, tag: &Tag) -> Vec<Tag> {
        fn walk<'a>(m: &'a Movie, tag: &'a Tag, seen: &mut BTreeSet<u16>, out: &mut Vec<&'a Tag>) {
            if let Some(id) = defines(tag) {
                if !seen.insert(id) {
                    return;
                }
            }
            for id in needs(tag) {
                if let Some(other) = m.tags.iter().find(|t| defines(t) == Some(id)) {
                    walk(m, other, seen, out);
                }
            }
            out.push(tag);
        }
        let (mut seen, mut found) = (BTreeSet::new(), Vec::new());
        walk(self, tag, &mut seen, &mut found);
        let names = info::exports(&self.tags);
        let mut out = Vec::new();
        for t in found {
            out.push(t.clone());
            let Some(id) = defines(t) else { continue };
            if let Some(name) = names.get(&id) {
                out.push(export_tag(id, name));
            }
            out.extend(self.tags.iter().filter(|x| x.code == 59 && u16_at(&x.body, 0) == Some(id)).cloned());
        }
        out
    }

    /// Makes pasted or copied tags fit this movie: ids already taken get new ones.
    pub fn adopt(&self, mut tags: Vec<Tag>) -> Result<Vec<Tag>, String> {
        let mut used = used_ids(&self.tags);
        let mut map = HashMap::new();
        let mut next = used.iter().next_back().map_or(1, |&m| m.saturating_add(1));
        for id in tags.iter().filter_map(defines) {
            if used.insert(id) {
                continue;
            }
            while next < 65535 && used.contains(&next) {
                next += 1;
            }
            if next == 65535 {
                return Err("there is no free character id left".into());
            }
            used.insert(next);
            map.insert(id, next);
        }
        for tag in &mut tags {
            remap(tag, &map);
        }
        Ok(tags)
    }

    /// Points every use of character `from` at character `to`.
    pub fn replace_references(&mut self, from: u16, to: u16) -> usize {
        fn walk(tags: &mut [Tag], from: u16, to: u16, changed: &mut usize) {
            for tag in tags {
                // Names and class scripts stay with the character they describe.
                if !matches!(tag.code, 56 | 59) {
                    for (p, id) in references(tag) {
                        if id == from {
                            tag.body[p..p + 2].copy_from_slice(&to.to_le_bytes());
                            *changed += 1;
                        }
                    }
                }
                walk(&mut tag.children, from, to, changed);
            }
        }
        let mut changed = 0;
        walk(&mut self.tags, from, to, &mut changed);
        changed
    }

    /// Gives a character the content of another one of the same kind, keeping its id.
    pub fn replace_with(&mut self, path: &[usize], other: u16) -> Result<(), String> {
        let source = self.tags.iter().find(|t| defines(t) == Some(other)).ok_or(format!("there is no character {other}"))?.clone();
        let (list, i) = self.holder(path)?;
        let target = &mut list[i];
        let id = defines(target).ok_or("that tag is not a character")?;
        let family = |c: u16| if shape::SHAPE_CODES.contains(&c) { 2 } else if matches!(c, 11 | 33) { 11 } else { c };
        if family(source.code) != family(target.code) {
            return Err(format!("character {other} is a {}, not a {}", info::tag_name(source.code), info::tag_name(target.code)));
        }
        let mut copy = source;
        if let Some(slot) = copy.body.get_mut(0..2) {
            slot.copy_from_slice(&id.to_le_bytes());
        }
        *target = copy;
        self.recount();
        Ok(())
    }

    /// Sets the export name of a character (AS linkage); empty removes it.
    pub fn set_linkage(&mut self, id: u16, name: &str) -> Result<(), String> {
        let at = self.tags.iter().position(|t| defines(t) == Some(id)).ok_or(format!("there is no character {id}"))?;
        let only = BTreeSet::from([id]);
        let mut slot = None;
        let mut i = 0;
        while i < self.tags.len() {
            let tag = &mut self.tags[i];
            let has = tag.code == 56 && asset_entries(tag).iter().any(|e| u16_at(&tag.body, e.0) == Some(id));
            if has {
                slot.get_or_insert(i);
                if !drop_exports(tag, &only) {
                    self.tags.remove(i);
                    continue;
                }
            }
            i += 1;
        }
        if !name.is_empty() {
            let at = slot.unwrap_or(at + 1).min(self.tags.len());
            self.tags.insert(at, export_tag(id, name));
        }
        self.recount();
        Ok(())
    }

    /// Overwrites a tag's bytes (raw edit). Sprites are read again.
    pub fn set_body(&mut self, path: &[usize], body: Vec<u8>) -> Result<(), String> {
        let (list, i) = self.holder(path)?;
        let tag = &mut list[i];
        if tag.code == SPRITE {
            if body.len() < 4 {
                return Err("a sprite needs at least 4 bytes".into());
            }
            let (children, tail) = crate::read_tags(&body[4..], 1)?;
            (tag.children, tag.tail, tag.body) = (children, tail, body[..4].to_vec());
        } else {
            tag.body = body;
        }
        self.recount();
        Ok(())
    }

    /// The export name of a character.
    pub fn linkage(&self, id: u16) -> String {
        info::exports(&self.tags).remove(&id).unwrap_or_default()
    }
}

impl Movie {
    /// Rewrites a shape as another DefineShape version (2, 22, 32 or 83).
    /// Going to an older version drops transparency, and to 2 or 22 the line caps and joins.
    pub fn convert_shape(&mut self, id: u16, code: u16) -> Result<(), String> {
        if !shape::SHAPE_CODES.contains(&code) {
            return Err("that is not a shape type".into());
        }
        let tag = self.shape_tag(id)?;
        if tag.code == code {
            return Err("the shape already has that type".into());
        }
        let mut s = shape::parse(tag.code, &tag.body)?;
        s.code = code;
        if code == 83 {
            s.edge_bounds = s.bounds;
        }
        tag.code = code;
        tag.body = shape::encode(&s);
        self.update_length();
        Ok(())
    }
}

/// Characters a new font gets unless others are asked for: Basic Latin and Latin-1.
pub fn latin() -> impl Iterator<Item = u16> {
    (0x20..0x7f).chain(0xa0..0x100)
}

/// A DefineCompactedFont made from a TrueType or OpenType file.
pub fn font_tag(id: u16, ttf: &[u8], extra: &str) -> Result<Tag, String> {
    const NOMINAL: u16 = 1024;
    let t = font::from_ttf(ttf, NOMINAL, latin().chain(extra.encode_utf16()))?;
    let order = t.glyphs.iter().map(|g| g.code).collect();
    let new = font::Font { name: t.name, flags: t.flags, nominal: NOMINAL, ascent: t.ascent, descent: t.descent, leading: t.leading, glyphs: t.glyphs, order, kerning: Vec::new(), rest: Vec::new() };
    Ok(new_tag(1005, font::encode(id, &new)))
}

fn renumber_texts(tags: &mut [Tag], id: u16, map: &[u32]) -> Result<(), String> {
    for tag in tags {
        if matches!(tag.code, 11 | 33) {
            if let Some(body) = display::renumber_glyphs(tag.code, &tag.body, id, map)? {
                tag.body = body;
            }
        }
        renumber_texts(&mut tag.children, id, map)?;
    }
    Ok(())
}

/// What a font change did.
pub struct FontChange {
    /// Characters taken from the new file.
    pub taken: usize,
    /// Characters it has no glyph for. Old glyphs stay as they were.
    pub missing: Vec<char>,
}

impl Movie {
    /// Changes the glyphs of a compacted font from a TrueType or OpenType file.
    /// With `replace`, every character of the font is taken from the file, as are
    /// its line metrics; `extra` adds characters. The id and name stay, so
    /// everything using the font keeps working.
    pub fn change_font(&mut self, id: u16, ttf: &[u8], replace: bool, extra: &str) -> Result<FontChange, String> {
        let tag = self.tags.iter_mut()
            .find(|t| t.code == 1005 && t.body.starts_with(&id.to_le_bytes()))
            .ok_or_else(|| format!("there is no compacted font with id {id}"))?;
        let mut f = font::parse(&tag.body)?;
        let old = f.order.clone();
        let mut wanted: Vec<u16> = extra.encode_utf16().filter(|&c| c >= 0x20).collect();
        if replace {
            wanted.extend(&old);
        }
        if wanted.is_empty() {
            return Err("type the characters to add first".into());
        }
        let t = font::from_ttf(ttf, f.nominal, wanted)?;
        if t.glyphs.is_empty() {
            return Err("the font file has none of these characters".into());
        }
        f.merge(&t.glyphs);
        if replace {
            (f.ascent, f.descent, f.leading, f.flags) = (t.ascent, t.descent, t.leading, (f.flags & !3) | t.flags);
            f.kerning.clear();
        }
        tag.body = font::encode(id, &f);
        // Static texts name glyphs by position, which new characters shift.
        let map: Vec<u32> = old.iter().map(|c| f.order.binary_search(c).unwrap_or(0) as u32).collect();
        if map.iter().enumerate().any(|(i, &n)| i as u32 != n) {
            renumber_texts(&mut self.tags, id, &map)?;
        }
        Ok(FontChange { taken: t.glyphs.len(), missing: t.missing })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One shape, placed once inside a sprite, both exported.
    fn movie() -> Movie {
        let shape = new_tag(2, vec![1, 0, 0, 0, 0, 0x10, 0]);
        let mut sprite = new_tag(39, vec![2, 0, 1, 0]);
        sprite.children = vec![new_tag(26, vec![2, 1, 0, 1, 0]), new_tag(1, vec![]), new_tag(0, vec![])];
        let tags = vec![shape, export_tag(1, "square"), sprite, export_tag(2, "holder"), new_tag(1, vec![]), new_tag(0, vec![])];
        Movie { signature: *b"GFX", version: 8, declared_len: 0, header: vec![0, 0, 30, 1, 0], tags, tail: Vec::new() }
    }

    #[test]
    fn copies_bring_dependencies_and_take_free_ids() {
        let mut m = movie();
        let tags = m.with_dependencies(&m.tags[2].clone());
        assert_eq!(tags.iter().map(|t| t.code).collect::<Vec<_>>(), [2, 56, 39, 56]);
        let tags = m.adopt(tags).unwrap();
        assert_eq!(defines(&tags[0]), Some(3));
        assert_eq!(defines(&tags[2]), Some(4));
        assert_eq!(needs(&tags[2]), BTreeSet::from([3]));
        m.append(tags);
        assert_eq!(info::exports(&m.tags)[&4], "holder");
    }

    #[test]
    fn removing_with_dependents_leaves_no_use_behind() {
        let mut m = movie();
        m.remove_with_dependents(&[0]).unwrap();
        assert!(m.tags.iter().all(|t| !needs(t).contains(&1) && defines(t) != Some(1)));
        assert_eq!(m.linkage(2), "holder");
    }

    #[test]
    fn transforming_a_shape_moves_its_edges_and_bounds() {
        let mut m = movie();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"><rect width="10" height="20" fill="#f00"/></svg>"##;
        m.tags[0] = shape_tag(1, svg).unwrap();
        m.transform_shape(1, [2.0, 0.0, 0.0, -1.0, 5.0, 0.0]).unwrap();
        let s = shape::parse(m.tags[0].code, &m.tags[0].body).unwrap();
        assert_eq!((s.bounds.x0, s.bounds.x1, s.bounds.y0, s.bounds.y1), (100, 500, -400, 0));
        // Mirroring swaps the sides, so the same area stays filled.
        assert!(s.layers[0].edges.iter().all(|e| (e.1 == 0) != (e.2 == 0)));
        assert!(m.transform_shape(1, [0.0; 6]).is_err());
    }

    #[test]
    fn transforming_a_sprite_moves_what_it_places() {
        let mut m = movie();
        let mut sprite = sprite_tag(9);
        sprite.children.insert(0, place_tag(1, 1, 10.0, 20.0));
        // A placement with no matrix gets one.
        let mut bare = place_tag(1, 2, 0.0, 0.0);
        bare.body = vec![0x02, 2, 0, 1, 0];
        sprite.children.insert(1, bare);
        m.tags.push(sprite);
        m.transform_sprite(9, [2.0, 0.0, 0.0, 2.0, 5.0, 0.0]).unwrap();
        let t = m.tags.last().unwrap();
        let mut r = crate::bits::Reader::new(&t.children[0].body[5..]);
        let mat = shape::read_matrix(&mut r).unwrap();
        assert_eq!((mat.a, mat.d, mat.x, mat.y), (131072, 131072, 500, 800));
        assert_eq!(t.children[1].body[0] & 4, 4);
        let mut r = crate::bits::Reader::new(&t.children[1].body[5..]);
        let mat = shape::read_matrix(&mut r).unwrap();
        assert_eq!((mat.x, mat.y), (100, 0));
        assert!(m.transform_sprite(9, [0.0; 6]).is_err());
        assert!(m.transform_sprite(77, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).is_err());
    }

    #[test]
    fn linkage_clone_and_move() {
        let mut m = movie();
        m.set_linkage(1, "box").unwrap();
        assert_eq!(m.linkage(1), "box");
        m.set_linkage(1, "").unwrap();
        assert_eq!(m.linkage(1), "");
        let copy = m.clone_tag(&[0]).unwrap();
        assert_eq!(defines(m.tag_ref(&copy).unwrap()), Some(3));
        assert_eq!(m.move_tag(&copy, true).unwrap(), [2]);
        assert_eq!(m.replace_references(1, 3), 1);
        assert_eq!(needs(m.tags.iter().find(|t| t.code == 39).unwrap()), BTreeSet::from([3]));
    }

    #[test]
    fn converts_shape_versions() {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'><rect width='20' height='20' fill='#f00'/></svg>";
        let mut m = movie();
        m.tags.clear();
        let tag = shape_tag(5, svg).unwrap();
        m.tags.insert(0, tag);
        for code in [83, 32, 22, 2] {
            m.convert_shape(5, code).unwrap();
            assert_eq!(m.tags[0].code, code);
            assert!(crate::shape::parse(code, &m.tags[0].body).is_ok());
        }
        assert!(m.convert_shape(5, 2).is_err());
    }
}

#[cfg(test)]
mod point_tests {
    use super::*;

    #[test]
    fn moving_a_corner_moves_every_edge_that_meets_there() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0 L10 0 L10 10 L0 10 Z" fill="#ff0000"/></svg>"##;
        let mut m = Movie { signature: *b"GFX", version: 8, declared_len: 0, header: vec![0, 0, 30, 1, 0], tags: vec![shape_tag(1, svg).unwrap(), new_tag(1, vec![]), new_tag(0, vec![])], tail: Vec::new() };
        let pts = m.shape_points(1).unwrap();
        let (key, at) = pts.iter().find(|(k, _)| matches!(k, shape::PointKey::Anchor(..))).copied().unwrap();
        let to = (at.0 + 400, at.1 + 200);
        m.move_shape_points(1, &[(key, to)]).unwrap();
        let after = m.shape_points(1).unwrap();
        assert!(after.iter().any(|(_, p)| *p == to));
        assert!(!after.iter().any(|(_, p)| *p == at));
        assert_eq!(after.len(), pts.len());
    }
}
