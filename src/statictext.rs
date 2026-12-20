//! Reading and rewriting the characters of static text (DefineText and DefineText2).
use crate::display::{parse_static_text, StaticText};
use crate::{font, Movie, Tag};

impl Movie {
    fn static_text_tag(&self, id: u16) -> Result<&Tag, String> {
        self.tags
            .iter()
            .find(|t| matches!(t.code, 11 | 33) && t.body.starts_with(&id.to_le_bytes()))
            .ok_or_else(|| format!("there is no static text with id {id}"))
    }

    fn compacted_font(&self, id: u16) -> Result<font::Font, String> {
        let tag = self
            .tags
            .iter()
            .find(|t| t.code == 1005 && t.body.starts_with(&id.to_le_bytes()))
            .ok_or_else(|| format!("font {id} is not in this file (it may come from a font library)"))?;
        font::parse(&tag.body)
    }

    /// The text of each record of a static text, one string per record.
    pub fn static_text_lines(&self, id: u16) -> Result<Vec<String>, String> {
        let tag = self.static_text_tag(id)?;
        let text: StaticText = parse_static_text(tag.code, &tag.body)?;
        let mut fonts = std::collections::HashMap::new();
        let mut out = Vec::new();
        for r in &text.records {
            let font_id = r.font.ok_or("a record has no font")?;
            if !fonts.contains_key(&font_id) {
                fonts.insert(font_id, self.compacted_font(font_id)?);
            }
            let f = &fonts[&font_id];
            out.push(r.glyphs.iter().map(|g| f.order.get(g.0 as usize).and_then(|c| char::from_u32(u32::from(*c))).unwrap_or('?')).collect());
        }
        Ok(out)
    }

    /// Replaces the text of every record. Characters the font does not have are an error.
    pub fn set_static_text_lines(&mut self, id: u16, lines: &[String]) -> Result<(), String> {
        let (code, body) = {
            let tag = self.static_text_tag(id)?;
            (tag.code, tag.body.clone())
        };
        let text = parse_static_text(code, &body)?;
        if lines.len() != text.records.len() {
            return Err(format!("expected {} lines, got {}", text.records.len(), lines.len()));
        }
        let old = self.static_text_lines(id)?;
        if old == lines {
            return Ok(());
        }
        let mut rebuilt: Vec<Vec<(u32, i32)>> = Vec::new();
        for ((r, line), before) in text.records.iter().zip(lines).zip(&old) {
            // A record left alone keeps its glyphs and spacing exactly.
            if line == before {
                rebuilt.push(r.glyphs.clone());
                continue;
            }
            let f = self.compacted_font(r.font.ok_or("a record has no font")?)?;
            let mut glyphs = Vec::new();
            let mut missing = String::new();
            let chars: Vec<char> = line.chars().collect();
            for (n, &ch) in chars.iter().enumerate() {
                let code = u16::try_from(u32::from(ch)).ok();
                let index = code.and_then(|c| f.order.iter().position(|&o| o == c));
                match (index, code.and_then(|c| f.glyphs.binary_search_by_key(&c, |g| g.code).ok())) {
                    (Some(i), Some(g)) => {
                        // The font's kerning against the next character is part of the distance.
                        let next = chars.get(n + 1).and_then(|c| u16::try_from(u32::from(*c)).ok());
                        let kern = next.and_then(|b| f.kerning.iter().find(|k| Some(k.0) == code && k.1 == b)).map_or(0, |k| i32::from(k.2));
                        let advance = (f64::from(i32::from(f.glyphs[g].advance) + kern) * f64::from(r.height) / f64::from(f.nominal)).round() as i32;
                        glyphs.push((i as u32, advance));
                    }
                    _ => {
                        if !missing.contains(ch) {
                            missing.push(ch);
                        }
                    }
                }
            }
            if !missing.is_empty() {
                return Err(format!("font {} has no \"{missing}\". Add it in Font tools first.", r.font.unwrap_or(0)));
            }
            if glyphs.len() > 255 {
                return Err("a record can hold up to 255 characters".into());
            }
            rebuilt.push(glyphs);
        }
        let first = text.records.first().ok_or("this text has no records")?;
        let header = first.style.0;
        let largest = rebuilt.iter().flatten().map(|g| g.0).max().unwrap_or(0);
        let widest = rebuilt.iter().flatten().map(|g| g.1.unsigned_abs()).max().unwrap_or(0);
        let glyph_bits = (32 - largest.leading_zeros()).max(1);
        let advance_bits = (33 - widest.leading_zeros()).max(2);
        let mut out = body[..header - 2].to_vec();
        out.extend([glyph_bits as u8, advance_bits as u8]);
        for (r, glyphs) in text.records.iter().zip(&rebuilt) {
            out.extend(&body[r.style.0..r.style.1]);
            out.push(glyphs.len() as u8);
            let mut w = crate::bits::Writer::default();
            for &(g, advance) in glyphs {
                w.ub(glyph_bits, g);
                w.sb(advance_bits, advance);
            }
            out.extend(w.data);
        }
        out.push(0);
        let tag = self.tags.iter_mut().find(|t| matches!(t.code, 11 | 33) && t.body.starts_with(&id.to_le_bytes())).ok_or("the text vanished")?;
        tag.body = out;
        self.update_length();
        Ok(())
    }

    /// Ids of every static text.
    pub fn static_text_ids(&self) -> Vec<u16> {
        self.tags.iter().filter(|t| matches!(t.code, 11 | 33)).filter_map(|t| Some(u16::from_le_bytes([*t.body.first()?, *t.body.get(1)?]))).collect()
    }

    /// Gives a compacted font another name.
    pub fn rename_font(&mut self, id: u16, name: &str) -> Result<(), String> {
        if name.trim().is_empty() || name.contains('\0') {
            return Err("type a font name".into());
        }
        let mut f = self.compacted_font(id)?;
        f.name = name.trim().to_string();
        let tag = self.tags.iter_mut().find(|t| t.code == 1005 && t.body.starts_with(&id.to_le_bytes())).ok_or("font not found")?;
        tag.body = font::encode(id, &f);
        self.update_length();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::Movie;

    #[test]
    fn static_text_can_be_read_changed_and_left_alone() {
        let Ok(file) = std::fs::read("/tmp/claude-0/t/font_lib_efigs.gfx") else { return };
        let mut m = Movie::open(&file).unwrap();
        let id = m.static_text_ids()[0];
        let lines = m.static_text_lines(id).unwrap();
        let before = m.save();
        m.set_static_text_lines(id, &lines).unwrap();
        assert!(m.save() == before, "an unchanged text keeps its bytes");
        let new: Vec<String> = lines.iter().map(|l| format!("{l}B")).collect();
        m.set_static_text_lines(id, &new).unwrap();
        let mut again = Movie::open(&m.save()).unwrap();
        assert_eq!(again.static_text_lines(id).unwrap(), new);
        assert!(again.set_static_text_lines(id, &lines.iter().map(|l| format!("{l}\u{4e2d}")).collect::<Vec<_>>()).is_err());
        again.rename_font(again.tags.iter().find(|t| t.code == 1005).map(|t| u16::from_le_bytes([t.body[0], t.body[1]])).unwrap(), "Renamed Font").unwrap();
        let reopened = Movie::open(&again.save()).unwrap();
        assert!(reopened.tags.iter().any(|t| t.code == 1005 && t.body[2..].starts_with(b"Renamed Font\0")));
    }
}
