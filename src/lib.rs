//! Lossless GFX/SWF container: every tag body is kept byte for byte.
mod bits;
pub mod font;
pub mod compile;
pub mod decompile;
pub mod texture;
pub mod ytd;
pub mod pcode;
pub mod display;
pub mod info;
pub mod shape;
pub mod svg;
pub mod import;
pub mod edit;
pub mod diff;
mod statictext;

const SPRITE: u16 = 39;
const MAX_DEPTH: u32 = 16;

#[derive(Clone)]
pub struct Tag {
    pub code: u16,
    /// The file used the 6-byte header even if the body would fit the short one.
    pub long: bool,
    /// Body bytes. For sprites: only the id and frame count; children are in `children`.
    pub body: Vec<u8>,
    pub children: Vec<Tag>,
    /// Bytes after a sprite's End tag, normally empty.
    pub tail: Vec<u8>,
}

#[derive(Clone)]
pub struct Movie {
    pub signature: [u8; 3],
    pub version: u8,
    pub declared_len: u32,
    /// Stage rectangle, frame rate and frame count.
    pub header: Vec<u8>,
    pub tags: Vec<Tag>,
    pub tail: Vec<u8>,
}

fn take<'a>(data: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8], String> {
    let end = pos.checked_add(n).filter(|&e| e <= data.len());
    let end = end.ok_or_else(|| format!("file is cut off at byte {}", *pos))?;
    let out = &data[*pos..end];
    *pos = end;
    Ok(out)
}

fn read_tags(data: &[u8], depth: u32) -> Result<(Vec<Tag>, Vec<u8>), String> {
    if depth > MAX_DEPTH {
        return Err("sprites are nested too deeply".into());
    }
    let (mut tags, mut pos) = (Vec::new(), 0);
    while pos < data.len() {
        let h = take(data, &mut pos, 2)?;
        let h = u16::from_le_bytes([h[0], h[1]]);
        let (code, mut len) = (h >> 6, usize::from(h & 63));
        let long = len == 63;
        if long {
            let l = take(data, &mut pos, 4)?;
            len = u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize;
        }
        let body = take(data, &mut pos, len)?;
        let mut tag = Tag { code, long, body: body.to_vec(), children: Vec::new(), tail: Vec::new() };
        if code == SPRITE && body.len() >= 4 {
            (tag.children, tag.tail) = read_tags(&body[4..], depth + 1)?;
            tag.body.truncate(4);
        }
        tags.push(tag);
        if code == 0 {
            break;
        }
    }
    Ok((tags, data[pos..].to_vec()))
}

impl Tag {
    pub fn write(&self, out: &mut Vec<u8>) {
        let mut body = self.body.clone();
        for child in &self.children {
            child.write(&mut body);
        }
        body.extend_from_slice(&self.tail);
        let long = self.long || body.len() >= 63;
        let short_len = if long { 63 } else { body.len() as u16 };
        out.extend_from_slice(&((self.code << 6) | short_len).to_le_bytes());
        if long {
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        }
        out.extend_from_slice(&body);
    }
}

impl Movie {
    pub fn compressed(&self) -> bool {
        matches!(&self.signature, b"CFX" | b"CWS")
    }

    pub fn open(file: &[u8]) -> Result<Movie, String> {
        if file.len() < 9 {
            return Err("not a GFX or SWF file".into());
        }
        let signature = [file[0], file[1], file[2]];
        if !matches!(&signature, b"GFX" | b"CFX" | b"FWS" | b"CWS") {
            return Err("not a GFX or SWF file (LZMA files are not supported yet)".into());
        }
        let declared_len = u32::from_le_bytes([file[4], file[5], file[6], file[7]]);
        let data = if matches!(&signature, b"CFX" | b"CWS") {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&file[8..], 256 << 20)
                .map_err(|_| "compressed data is damaged".to_string())?
        } else {
            file[8..].to_vec()
        };
        // RECT: 5 bits of field width, then four fields; then rate and count (2 + 2 bytes).
        let bits = usize::from(*data.first().ok_or("empty movie")? >> 3);
        let mut pos = 0;
        let header = take(&data, &mut pos, (5 + 4 * bits).div_ceil(8) + 4)?.to_vec();
        let (tags, tail) = read_tags(&data[pos..], 0)?;
        Ok(Movie { signature, version: file[3], declared_len, header, tags, tail })
    }

    /// Uncompressed files come back byte for byte. Compressed ones keep the same
    /// contents, but the zlib stream itself may differ.
    pub fn save(&self) -> Vec<u8> {
        let mut data = self.header.clone();
        for tag in &self.tags {
            tag.write(&mut data);
        }
        data.extend_from_slice(&self.tail);
        let mut out = self.signature.to_vec();
        out.push(self.version);
        out.extend_from_slice(&self.declared_len.to_le_bytes());
        if self.compressed() {
            out.extend(miniz_oxide::deflate::compress_to_vec_zlib(&data, 9));
        } else {
            out.extend(data);
        }
        out
    }
}

impl Movie {
    fn shape_tag(&mut self, id: u16) -> Result<&mut Tag, String> {
        let want = id.to_le_bytes();
        self.tags.iter_mut()
            .find(|t| shape::SHAPE_CODES.contains(&t.code) && t.body.starts_with(&want))
            .ok_or_else(|| format!("no shape with character id {id}"))
    }

    pub fn shape_svg(&mut self, id: u16) -> Result<String, String> {
        let tag = self.shape_tag(id)?;
        Ok(svg::export(&shape::parse(tag.code, &tag.body)?))
    }

    /// Moves, scales or turns a shape; see [`shape::transform`].
    pub fn transform_shape(&mut self, id: u16, matrix: [f64; 6]) -> Result<(), String> {
        let tag = self.shape_tag(id)?;
        let mut s = shape::parse(tag.code, &tag.body)?;
        shape::transform(&mut s, matrix)?;
        tag.body = shape::encode(&s);
        self.update_length();
        Ok(())
    }

    /// The points of a shape, in twips, for editing.
    pub fn shape_points(&self, id: u16) -> Result<Vec<(shape::PointKey, (i32, i32))>, String> {
        let tag = self.tags.iter().find(|t| shape::SHAPE_CODES.contains(&t.code) && t.body.starts_with(&id.to_le_bytes())).ok_or_else(|| format!("no shape with character id {id}"))?;
        Ok(shape::points(&shape::parse(tag.code, &tag.body)?))
    }

    /// Every edge of a shape as (layer, index, edge), for drawing its outline.
    pub fn shape_edges(&self, id: u16) -> Result<Vec<(usize, usize, shape::Edge)>, String> {
        let tag = self.tags.iter().find(|t| shape::SHAPE_CODES.contains(&t.code) && t.body.starts_with(&id.to_le_bytes())).ok_or_else(|| format!("no shape with character id {id}"))?;
        let s = shape::parse(tag.code, &tag.body)?;
        Ok(s.layers.iter().enumerate().flat_map(|(l, layer)| layer.edges.iter().enumerate().map(move |(i, (e, ..))| (l, i, *e))).collect())
    }

    /// Moves points of a shape (twips) and rewrites it.
    pub fn move_shape_points(&mut self, id: u16, moves: &[(shape::PointKey, (i32, i32))]) -> Result<(), String> {
        let tag = self.shape_tag(id)?;
        let mut s = shape::parse(tag.code, &tag.body)?;
        for &(key, to) in moves {
            if to.0.unsigned_abs() >= 1 << 29 || to.1.unsigned_abs() >= 1 << 29 {
                return Err("a point is too far away for the file".into());
            }
            shape::move_point(&mut s, key, to);
        }
        tag.body = shape::encode(&s);
        self.update_length();
        Ok(())
    }

    /// Moves, scales or turns a sprite by changing every placement in it.
    pub fn transform_sprite(&mut self, id: u16, m: [f64; 6]) -> Result<(), String> {
        if m.iter().any(|v| !v.is_finite()) || (m[0] * m[3] - m[1] * m[2]).abs() < 1e-6 {
            return Err("that would flatten the sprite to nothing".into());
        }
        let want = id.to_le_bytes();
        let tag = self.tags.iter_mut()
            .find(|t| t.code == 39 && t.body.starts_with(&want))
            .ok_or_else(|| format!("no sprite with character id {id}"))?;
        let mut changed = false;
        for child in &mut tag.children {
            changed |= edit::move_placement(child, m)?;
        }
        if !changed {
            return Err("the sprite places nothing to move".into());
        }
        self.update_length();
        Ok(())
    }

    pub fn replace_shape(&mut self, id: u16, svg: &str, update_bounds: bool) -> Result<(), String> {
        let tag = self.shape_tag(id)?;
        let (code, body) = import::replace(tag.code, &tag.body, svg, update_bounds)?;
        (tag.code, tag.body) = (code, body);
        self.update_length();
        Ok(())
    }
}

/// Bytes of a script tag before the actions start (the sprite id of DoInitAction).
fn script_skip(code: u16) -> Result<usize, String> {
    match code {
        12 => Ok(0),
        59 => Ok(2),
        _ => Err("that tag is not a script".into()),
    }
}

impl Movie {
    /// The header stores the uncompressed size of the whole file.
    pub(crate) fn update_length(&mut self) {
        let tags: usize = self.tags.iter().map(|t| {
            let mut out = Vec::new();
            t.write(&mut out);
            out.len()
        }).sum();
        self.declared_len = (8 + self.header.len() + tags + self.tail.len()) as u32;
    }

    /// A tag by its position: "4" is top level, "4.2" is a child of sprite 4.
    fn tag_at(&mut self, path: &str) -> Result<&mut Tag, String> {
        let missing = || format!("no tag at {path}");
        let mut parts = path.split('.').map(|p| p.parse::<usize>().ok());
        let first = parts.next().flatten().ok_or_else(missing)?;
        let mut tag = self.tags.get_mut(first).ok_or_else(missing)?;
        for part in parts {
            tag = part.and_then(|i| tag.children.get_mut(i)).ok_or_else(missing)?;
        }
        Ok(tag)
    }

    pub fn script_text(&mut self, path: &str) -> Result<String, String> {
        let tag = self.tag_at(path)?;
        let skip = script_skip(tag.code)?;
        pcode::disassemble(tag.body.get(skip..).ok_or("script tag is too short")?)
    }

    /// Readable ActionScript for a script tag. For reading only.
    pub fn script_source(&mut self, path: &str) -> Result<String, String> {
        let tag = self.tag_at(path)?;
        let skip = script_skip(tag.code)?;
        decompile::source(tag.body.get(skip..).ok_or("script tag is too short")?)
    }

    /// Compiles ActionScript source and stores it as the tag's script.
    pub fn set_script_source(&mut self, path: &str, source: &str) -> Result<(), String> {
        let text = compile::compile(source)?;
        self.set_script(path, &text).map_err(|e| format!("the compiler made code the assembler refused: {e}"))
    }

    pub fn set_script(&mut self, path: &str, text: &str) -> Result<(), String> {
        let tag = self.tag_at(path)?;
        let skip = script_skip(tag.code)?;
        let code = pcode::assemble(text)?;
        let mut body = tag.body.get(..skip).ok_or("script tag is too short")?.to_vec();
        body.extend(code);
        tag.body = body;
        self.update_length();
        Ok(())
    }
}

/// Replaces every string in P-code text that is exactly `old`. Returns the new text and how many were changed.
pub fn rename_strings(text: &str, old: &str, new: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c != '"' {
            continue;
        }
        // Read the string up to its closing quote, keeping escapes as they are.
        let mut inner = String::new();
        let mut closed = false;
        while let Some(d) = chars.next() {
            if d == '\\' {
                inner.push(d);
                if let Some(e) = chars.next() {
                    inner.push(e);
                }
            } else if d == '"' {
                closed = true;
                break;
            } else {
                inner.push(d);
            }
        }
        if inner == old {
            out.push_str(new);
            count += 1;
        } else {
            out.push_str(&inner);
        }
        if closed {
            out.push('"');
        }
    }
    (out, count)
}

fn script_paths(tags: &[Tag], prefix: &str, out: &mut Vec<String>) {
    for (i, t) in tags.iter().enumerate() {
        let p = if prefix.is_empty() { i.to_string() } else { format!("{prefix}.{i}") };
        if t.code == 12 || t.code == 59 {
            out.push(p.clone());
        }
        script_paths(&t.children, &p, out);
    }
}

impl Movie {
    /// Every script tag, as paths like "4" or "4.2".
    pub fn script_paths(&self) -> Vec<String> {
        let mut out = Vec::new();
        script_paths(&self.tags, "", &mut out);
        out
    }

    /// Renames a variable, member or function name in every script: each string equal to `old` in the P-code
    /// becomes `new`. With `apply` false nothing is changed. Returns the scripts that contain it with the count.
    pub fn rename_in_scripts(&mut self, old: &str, new: &str, apply: bool) -> Result<Vec<(String, usize)>, String> {
        if old.is_empty() || new.is_empty() {
            return Err("type the old and the new name".into());
        }
        if new.chars().any(|c| !(c.is_alphanumeric() || c == '_' || c == '$')) {
            return Err("a name can only have letters, digits, _ and $".into());
        }
        let mut found = Vec::new();
        let mut changes = Vec::new();
        for path in self.script_paths() {
            let Ok(text) = self.script_text(&path) else { continue };
            let (changed, n) = rename_strings(&text, old, new);
            if n > 0 {
                found.push((path.clone(), n));
                changes.push((path, changed));
            }
        }
        if apply {
            // Assemble everything first so a failure leaves the movie as it was.
            let mut staged = Vec::new();
            for (path, text) in &changes {
                let tag = self.tag_at(path)?;
                let skip = script_skip(tag.code)?;
                let code = pcode::assemble(text).map_err(|e| format!("script {path}: {e}"))?;
                staged.push((path.clone(), skip, code));
            }
            for (path, skip, code) in staged {
                let tag = self.tag_at(&path)?;
                let mut body = tag.body.get(..skip).ok_or("script tag is too short")?.to_vec();
                body.extend(code);
                tag.body = body;
            }
            self.update_length();
        }
        Ok(found)
    }
}

#[cfg(test)]
mod rename_tests {
    use super::rename_strings;

    #[test]
    fn only_whole_strings_are_renamed() {
        let text = "ConstantPool \"score\", \"scoreBoard\", \"a \\\"score\\\" b\"\nPush $\"score\"\nPush \"score\"";
        let (out, n) = rename_strings(text, "score", "points");
        assert_eq!(n, 3);
        assert!(out.contains("\"scoreBoard\""));
        assert!(out.contains("Push $\"points\""));
        assert!(out.contains("\"a \\\"score\\\" b\""));
    }
}
