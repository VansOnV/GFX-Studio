//! GTA V texture dictionary (.ytd, RSC7 version 13).
//! Textures are replaced in place, so size, format and mip count never change.
use crate::texture::{self, Format, Image};

const SYSTEM: u64 = 0x5000_0000;
const GRAPHICS: u64 = 0x6000_0000;

pub struct Texture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub mips: usize,
    pub format: Format,
    /// Position of level 0 in the unpacked resource.
    offset: usize,
}

pub struct Ytd {
    file: Vec<u8>,
    data: Vec<u8>,
    pub textures: Vec<Texture>,
    pub changed: bool,
}

/// Size in bytes of a resource segment, decoded from its header flags.
fn segment_size(flags: u32) -> usize {
    let part = |shift: u32, mask: u32, weight: u32| ((flags >> shift) & mask) << weight;
    let units = part(27, 1, 0) + part(26, 1, 1) + part(25, 1, 2) + part(24, 1, 3)
        + part(17, 0x7f, 4) + part(11, 0x3f, 5) + part(7, 0xf, 6) + part(5, 3, 7) + part(4, 1, 8);
    (0x200usize << (flags & 0xf)) * units as usize
}

fn bytes<const N: usize>(d: &[u8], at: usize) -> Result<[u8; N], String> {
    d.get(at..at.saturating_add(N))
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| "the texture dictionary is damaged".to_string())
}

impl Ytd {
    pub fn open(file: &[u8]) -> Result<Ytd, String> {
        if file.get(..4) != Some(b"RSC7") {
            return Err("not a YTD (no RSC7 header)".into());
        }
        let version = u32::from_le_bytes(bytes(file, 4)?);
        if version != 13 {
            return Err(format!("resource version {version} is not supported, only 13"));
        }
        let system = segment_size(u32::from_le_bytes(bytes(file, 8)?));
        let graphics = segment_size(u32::from_le_bytes(bytes(file, 12)?));
        let data = miniz_oxide::inflate::decompress_to_vec_with_limit(&file[16..], 512 << 20)
            .map_err(|_| "compressed data is damaged".to_string())?;
        if data.len() < system + graphics {
            return Err("the texture dictionary is cut off".into());
        }
        let u16_at = |at| bytes(&data, at).map(|b| usize::from(u16::from_le_bytes(b)));
        let pointer = |at: usize, base: u64| -> Result<usize, String> {
            let p = u64::from_le_bytes(bytes(&data, at)?);
            let offset = p.checked_sub(base).filter(|&o| o < 0x1000_0000).ok_or("bad pointer in the texture dictionary")?;
            Ok(offset as usize)
        };
        let list = pointer(0x30, SYSTEM)?;
        let mut textures = Vec::new();
        for i in 0..u16_at(0x38)? {
            let t = pointer(list + 8 * i, SYSTEM)?;
            let name_at = pointer(t + 0x28, SYSTEM)?;
            let name = data.get(name_at..).and_then(|s| s.split(|&b| b == 0).next()).ok_or("bad texture name")?;
            let name = String::from_utf8_lossy(name).into_owned();
            let format = Format::from_code(u32::from_le_bytes(bytes(&data, t + 0x58)?));
            let (width, height, depth) = (u16_at(t + 0x50)?, u16_at(t + 0x52)?, u16_at(t + 0x54)?);
            let mips = usize::from(bytes::<1>(&data, t + 0x5d)?[0]).max(1);
            let offset = system + pointer(t + 0x70, GRAPHICS)?;
            if depth > 1 || width == 0 || height == 0 || width > 8192 || height > 8192 || mips > 14 {
                return Err(format!("{name}: unusual texture layout"));
            }
            if let Some(f) = format.known() {
                let total: usize = (0..mips).map(|l| f.level_size(width >> l, height >> l)).sum();
                if offset + total > data.len() {
                    return Err(format!("{name}: pixel data is cut off"));
                }
            }
            textures.push(Texture { name, width, height, mips, format, offset });
        }
        Ok(Ytd { file: file.to_vec(), data, textures, changed: false })
    }

    /// The original bytes if nothing changed.
    pub fn save(&self) -> Vec<u8> {
        if !self.changed {
            return self.file.clone();
        }
        let mut out = self.file[..16].to_vec();
        out.extend(miniz_oxide::deflate::compress_to_vec(&self.data, 9));
        out
    }

    fn texture(&self, i: usize) -> Result<(&Texture, texture::Kind, usize), String> {
        let t = self.textures.get(i).ok_or("no such texture")?;
        let f = t.format.known().ok_or_else(|| format!("{}: format {} is not supported yet", t.name, t.format.name()))?;
        let total = (0..t.mips).map(|l| f.level_size(t.width >> l, t.height >> l)).sum();
        Ok((t, f, total))
    }

    pub fn dds(&self, i: usize) -> Result<Vec<u8>, String> {
        let (t, f, total) = self.texture(i)?;
        Ok(texture::write_dds(f, t.width, t.height, t.mips, &self.data[t.offset..t.offset + total]))
    }

    pub fn png(&self, i: usize) -> Result<Vec<u8>, String> {
        let (t, f, _) = self.texture(i)?;
        let level = &self.data[t.offset..t.offset + f.level_size(t.width, t.height)];
        texture::write_png(&f.decode(level, t.width, t.height))
    }

    /// Like `replace`, but a PNG or DDS of another size is scaled to this texture's size first.
    pub fn replace_fitted(&mut self, i: usize, file: &[u8]) -> Result<bool, String> {
        let (t, _, _) = self.texture(i)?;
        let (w, h) = (t.width, t.height);
        let image = if file.starts_with(b"DDS ") {
            let d = texture::read_dds(file)?;
            let top = d.data.get(..d.kind.level_size(d.width, d.height)).ok_or("the DDS is cut off")?;
            d.kind.decode(top, d.width, d.height)
        } else {
            texture::read_png(file)?
        };
        if (image.width, image.height) == (w, h) {
            self.replace(i, file)?;
            return Ok(false);
        }
        let fitted = texture::resize(&image, w, h);
        let png = texture::write_png(&fitted)?;
        self.replace(i, &png)?;
        Ok(true)
    }

    /// Replaces the pixels from a DDS or PNG of the same size.
    pub fn replace(&mut self, i: usize, file: &[u8]) -> Result<(), String> {
        let (t, f, total) = self.texture(i)?;
        let (width, height, mips, offset) = (t.width, t.height, t.mips, t.offset);
        let size_check = |w: usize, h: usize| {
            if (w, h) == (width, height) { Ok(()) } else { Err(format!("size is {w}x{h}, this texture is {width}x{height}")) }
        };
        let old = self.data[offset..offset + total].to_vec();
        let new = if file.starts_with(b"DDS ") {
            let dds = texture::read_dds(file)?;
            size_check(dds.width, dds.height)?;
            if dds.kind == f && dds.mips >= mips && dds.data.len() >= total {
                dds.data[..total].to_vec()
            } else {
                let top = dds.data.get(..dds.kind.level_size(width, height)).ok_or("the DDS is cut off")?;
                texture::update(f, &old, &dds.kind.decode(top, width, height), mips)
            }
        } else {
            let image: Image = texture::read_png(file)?;
            size_check(image.width, image.height)?;
            texture::update(f, &old, &image, mips)
        };
        if new != old {
            self.data[offset..offset + total].copy_from_slice(&new);
            self.changed = true;
        }
        Ok(())
    }
}
