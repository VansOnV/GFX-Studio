//! Pixel formats: DXT1/3/5 and 32-bit, with DDS and PNG files.
//! Re-encoding keeps every block whose pixels did not change.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Dxt1,
    Dxt3,
    Dxt5,
    /// Stored blue, green, red, alpha.
    Bgra,
}

pub struct Format(u32);

impl Format {
    pub fn from_code(code: u32) -> Format {
        Format(code)
    }
    pub fn known(&self) -> Option<Kind> {
        match &self.0.to_le_bytes() {
            b"DXT1" => Some(Kind::Dxt1),
            b"DXT3" => Some(Kind::Dxt3),
            b"DXT5" => Some(Kind::Dxt5),
            [21, 0, 0, 0] => Some(Kind::Bgra),
            _ => None,
        }
    }
    pub fn name(&self) -> String {
        match self.0 {
            21 => "A8R8G8B8".into(),
            n if n < 256 => format!("D3DFMT {n}"),
            n => String::from_utf8_lossy(&n.to_le_bytes()).trim().to_string(),
        }
    }
}

/// RGBA pixels.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

/// Width and height of a block, and its size in bytes.
impl Kind {
    fn block(self) -> (usize, usize) {
        match self {
            Kind::Dxt1 => (4, 8),
            Kind::Dxt3 | Kind::Dxt5 => (4, 16),
            Kind::Bgra => (1, 4),
        }
    }

    pub fn level_size(self, width: usize, height: usize) -> usize {
        let (side, len) = self.block();
        width.max(1).div_ceil(side) * height.max(1).div_ceil(side) * len
    }

    pub fn decode(self, data: &[u8], width: usize, height: usize) -> Image {
        let (side, len) = self.block();
        let mut pixels = vec![[0; 4]; width * height];
        let across = width.div_ceil(side);
        for (n, block) in data.chunks_exact(len).enumerate() {
            let texels = self.decode_block(block);
            let (bx, by) = (n % across * side, n / across * side);
            for y in 0..side.min(height.saturating_sub(by)) {
                for x in 0..side.min(width - bx) {
                    pixels[(by + y) * width + bx + x] = texels[y * side + x];
                }
            }
        }
        Image { width, height, pixels }
    }

    fn decode_block(self, b: &[u8]) -> [[u8; 4]; 16] {
        let mut out = [[0; 4]; 16];
        if self == Kind::Bgra {
            out[0] = [b[2], b[1], b[0], b[3]];
            return out;
        }
        let color = &b[b.len() - 8..];
        let c0 = u16::from_le_bytes([color[0], color[1]]);
        let c1 = u16::from_le_bytes([color[2], color[3]]);
        let table = palette(c0, c1, self == Kind::Dxt1);
        let bits = u32::from_le_bytes([color[4], color[5], color[6], color[7]]);
        for (i, px) in out.iter_mut().enumerate() {
            *px = table[(bits >> (2 * i) & 3) as usize];
        }
        let mut alpha_bits = [0; 8];
        match self {
            Kind::Dxt3 => {
                alpha_bits.copy_from_slice(&b[..8]);
                let a = u64::from_le_bytes(alpha_bits);
                for (i, px) in out.iter_mut().enumerate() {
                    px[3] = (a >> (4 * i) & 15) as u8 * 17;
                }
            }
            Kind::Dxt5 => {
                let table = alphas(b[0], b[1]);
                alpha_bits[..6].copy_from_slice(&b[2..8]);
                let a = u64::from_le_bytes(alpha_bits);
                for (i, px) in out.iter_mut().enumerate() {
                    px[3] = table[(a >> (3 * i) & 7) as usize];
                }
            }
            _ => {}
        }
        out
    }

    fn encode_block(self, p: &[[u8; 4]; 16], out: &mut [u8]) {
        match self {
            Kind::Bgra => out.copy_from_slice(&[p[0][2], p[0][1], p[0][0], p[0][3]]),
            Kind::Dxt1 => out.copy_from_slice(&color_block(p, true)),
            Kind::Dxt3 => {
                let a = p.iter().enumerate().fold(0u64, |a, (i, px)| a | u64::from((u16::from(px[3]) + 8) / 17) << (4 * i));
                out[..8].copy_from_slice(&a.to_le_bytes());
                out[8..].copy_from_slice(&color_block(p, false));
            }
            Kind::Dxt5 => {
                out[..8].copy_from_slice(&alpha_block(p));
                out[8..].copy_from_slice(&color_block(p, false));
            }
        }
    }
}

fn expand(c: u16) -> [u8; 4] {
    let (r, g, b) = (c >> 11, c >> 5 & 63, c & 31);
    [(r << 3 | r >> 2) as u8, (g << 2 | g >> 4) as u8, (b << 3 | b >> 2) as u8, 255]
}

fn palette(c0: u16, c1: u16, dxt1: bool) -> [[u8; 4]; 4] {
    let (a, b) = (expand(c0), expand(c1));
    let mix = |wa: u16, wb: u16| {
        let ch = |i: usize| ((u16::from(a[i]) * wa + u16::from(b[i]) * wb) / (wa + wb)) as u8;
        [ch(0), ch(1), ch(2), 255]
    };
    if dxt1 && c0 <= c1 { [a, b, mix(1, 1), [0, 0, 0, 0]] } else { [a, b, mix(2, 1), mix(1, 2)] }
}

fn alphas(a0: u8, a1: u8) -> [u8; 8] {
    let (a, b) = (u16::from(a0), u16::from(a1));
    let mut t = [a0, a1, 0, 0, 0, 0, 0, 255];
    let steps: u16 = if a0 > a1 { 7 } else { 5 };
    for i in 1..steps {
        t[usize::from(i) + 1] = (((steps - i) * a + i * b) / steps) as u8;
    }
    t
}

fn distance(a: [u8; 4], b: [u8; 4]) -> u32 {
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i])).pow(2)).sum()
}

/// Tries the colours of the block as end points and keeps the closest pair.
fn color_block(p: &[[u8; 4]; 16], dxt1: bool) -> [u8; 8] {
    let punch = dxt1 && p.iter().any(|px| px[3] < 128);
    let to565 = |c: [u8; 4]| {
        let scale = |v: u8, max: u32| (u32::from(v) * max + 127) / 255;
        (scale(c[0], 31) << 11 | scale(c[1], 63) << 5 | scale(c[2], 31)) as u16
    };
    let mut ends: Vec<u16> = p.iter().filter(|px| px[3] > 0).map(|&px| to565(px)).collect();
    ends.sort_unstable();
    ends.dedup();
    if ends.is_empty() {
        ends.push(0);
    }
    let mut best = (u32::MAX, 0, 0, 0u32);
    for (i, &lo) in ends.iter().enumerate() {
        for &hi in &ends[i..] {
            // Order selects the mode: c0 > c1 has four colours.
            let (c0, c1) = if punch { (lo, hi) } else { (hi, lo) };
            let table = palette(c0, c1, dxt1);
            let usable = if dxt1 && c0 <= c1 { 3 } else { 4 };
            let (mut error, mut bits) = (0, 0);
            for (n, px) in p.iter().enumerate() {
                let (index, e) = if punch && px[3] < 128 {
                    (3, 0)
                } else {
                    (0..usable)
                        .map(|k| (k, distance(*px, table[k])))
                        .min_by_key(|x| x.1)
                        .unwrap_or((0, 0))
                };
                error += if px[3] == 0 { 0 } else { e };
                bits |= (index as u32) << (2 * n);
            }
            if error < best.0 {
                best = (error, c0, c1, bits);
            }
        }
    }
    let mut out = [0; 8];
    out[..2].copy_from_slice(&best.1.to_le_bytes());
    out[2..4].copy_from_slice(&best.2.to_le_bytes());
    out[4..].copy_from_slice(&best.3.to_le_bytes());
    out
}

fn alpha_block(p: &[[u8; 4]; 16]) -> [u8; 8] {
    let all = p.iter().map(|x| x[3]);
    let inner = p.iter().map(|x| x[3]).filter(|&a| a != 0 && a != 255);
    // Eight interpolated values, or six plus exact 0 and 255.
    let wide = (all.clone().max().unwrap_or(0), all.min().unwrap_or(0));
    let narrow = (inner.clone().min().unwrap_or(0), inner.max().unwrap_or(0));
    let fit = |(a0, a1): (u8, u8)| {
        let table = alphas(a0, a1);
        let (mut error, mut bits) = (0u32, 0u64);
        for (i, px) in p.iter().enumerate() {
            let (k, e) = (0..8).map(|k| (k, u32::from(table[k].abs_diff(px[3])).pow(2))).min_by_key(|x| x.1).unwrap_or((0, 0));
            error += e;
            bits |= (k as u64) << (3 * i);
        }
        let mut out = [0; 8];
        (out[0], out[1]) = (a0, a1);
        out[2..].copy_from_slice(&bits.to_le_bytes()[..6]);
        (error, out)
    };
    let (a, b) = (fit(wide), fit(narrow));
    if a.0 <= b.0 { a.1 } else { b.1 }
}

/// Half size, weighting colour by alpha so empty pixels do not darken edges.
fn halve(img: &Image) -> Image {
    let (width, height) = ((img.width / 2).max(1), (img.height / 2).max(1));
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.pixels[(y * 2 + dy).min(img.height - 1) * img.width + (x * 2 + dx).min(img.width - 1)];
                for i in 0..3 {
                    sum[i] += u32::from(p[i]) * u32::from(p[3]);
                }
                sum[3] += u32::from(p[3]);
            }
            let ch = |i: usize| (sum[i] + sum[3] / 2).checked_div(sum[3]).unwrap_or(0) as u8;
            pixels.push([ch(0), ch(1), ch(2), ((sum[3] + 2) / 4) as u8]);
        }
    }
    Image { width, height, pixels }
}

/// New data for all mip levels. Blocks outside the edited area keep their bytes.
pub fn update(kind: Kind, old: &[u8], image: &Image, mips: usize) -> Vec<u8> {
    let (side, len) = kind.block();
    let mut out = old.to_vec();
    let before = kind.decode(&old[..kind.level_size(image.width, image.height)], image.width, image.height);
    let mut changed: Vec<bool> = before.pixels.iter().zip(&image.pixels).map(|(a, b)| a != b).collect();
    let mut level = Image { width: image.width, height: image.height, pixels: image.pixels.clone() };
    let mut start = 0;
    for mip in 0..mips {
        let (w, h) = (level.width, level.height);
        for by in 0..h.div_ceil(side) {
            for bx in 0..w.div_ceil(side) {
                let index = |i: usize| (by * side + i / side).min(h - 1) * w + (bx * side + i % side).min(w - 1);
                if !(0..side * side).any(|i| changed[index(i)]) {
                    continue;
                }
                let mut texels = [[0; 4]; 16];
                for (i, t) in texels.iter_mut().enumerate().take(side * side) {
                    *t = level.pixels[index(i)];
                }
                let at = start + (by * w.div_ceil(side) + bx) * len;
                if let Some(block) = out.get_mut(at..at + len) {
                    kind.encode_block(&texels, block);
                }
            }
        }
        start += kind.level_size(w, h);
        if mip + 1 < mips {
            let next = halve(&level);
            changed = (0..next.width * next.height)
                .map(|i| {
                    let (x, y) = (i % next.width * 2, i / next.width * 2);
                    [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(dx, dy)| changed[(y + dy).min(h - 1) * w + (x + dx).min(w - 1)])
                })
                .collect();
            level = next;
        }
    }
    out
}

pub fn write_dds(kind: Kind, width: usize, height: usize, mips: usize, data: &[u8]) -> Vec<u8> {
    let mut head = [0u32; 32];
    head[0] = u32::from_le_bytes(*b"DDS ");
    head[1] = 124;
    head[2] = 0x1007 | if mips > 1 { 0x2_0000 } else { 0 };
    head[3] = height as u32;
    head[4] = width as u32;
    head[7] = mips as u32;
    head[19] = 32;
    if kind == Kind::Bgra {
        head[20] = 0x41;
        head[22] = 32;
        head[23..27].copy_from_slice(&[0x00ff_0000, 0xff00, 0xff, 0xff00_0000]);
    } else {
        head[20] = 4;
        head[21] = u32::from_le_bytes(match kind {
            Kind::Dxt1 => *b"DXT1",
            Kind::Dxt3 => *b"DXT3",
            _ => *b"DXT5",
        });
    }
    head[27] = 0x1000 | if mips > 1 { 0x40_0008 } else { 0 };
    let mut out: Vec<u8> = head.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend_from_slice(data);
    out
}

pub struct Dds {
    pub kind: Kind,
    pub width: usize,
    pub height: usize,
    pub mips: usize,
    pub data: Vec<u8>,
}

pub fn read_dds(file: &[u8]) -> Result<Dds, String> {
    if file.len() < 128 {
        return Err("the DDS is cut off".into());
    }
    let word = |i: usize| u32::from_le_bytes([file[i * 4], file[i * 4 + 1], file[i * 4 + 2], file[i * 4 + 3]]);
    let (height, width, mips) = (word(3) as usize, word(4) as usize, (word(7) as usize).max(1));
    let mut data = file[128..].to_vec();
    let kind = if word(20) & 4 != 0 {
        Format::from_code(word(21)).known().filter(|&k| k != Kind::Bgra)
    } else if word(22) == 32 && word(24) == 0xff00 && word(26) == 0xff00_0000 {
        if word(23) == 0xff {
            data.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        }
        matches!(word(23), 0xff | 0x00ff_0000).then_some(Kind::Bgra)
    } else {
        None
    };
    let kind = kind.ok_or("this DDS format is not supported; use DXT1, DXT3, DXT5, 32-bit or a PNG")?;
    Ok(Dds { kind, width, height, mips, data })
}

pub fn write_png(img: &Image) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, img.width as u32, img.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(img.pixels.as_flattened()).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn read_png(file: &[u8]) -> Result<Image, String> {
    let bad = |e: png::DecodingError| format!("could not read the PNG: {e}");
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(bad)?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    if width > 8192 || height > 8192 {
        return Err("the PNG is too large".into());
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(bad)?;
    let pixels = match info.color_type {
        png::ColorType::Rgba => buf[..width * height * 4].chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..width * height * 2].chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return Err("unsupported PNG colour type".into()),
    };
    Ok(Image { width, height, pixels })
}

/// Scales a picture to `width` x `height` with bilinear sampling, treating the colour of transparent pixels fairly (alpha-weighted).
pub fn resize(image: &Image, width: usize, height: usize) -> Image {
    if (image.width, image.height) == (width, height) || image.width == 0 || image.height == 0 || width == 0 || height == 0 {
        return Image { width, height, pixels: if (image.width, image.height) == (width, height) { image.pixels.clone() } else { vec![[0; 4]; width * height] } };
    }
    let (sx, sy) = (image.width as f32 / width as f32, image.height as f32 / height as f32);
    let at = |x: usize, y: usize| image.pixels[y.min(image.height - 1) * image.width + x.min(image.width - 1)];
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let fy = ((y as f32 + 0.5) * sy - 0.5).max(0.0);
        let (y0, ty) = (fy.floor() as usize, fy.fract());
        for x in 0..width {
            let fx = ((x as f32 + 0.5) * sx - 0.5).max(0.0);
            let (x0, tx) = (fx.floor() as usize, fx.fract());
            let taps = [(at(x0, y0), (1.0 - tx) * (1.0 - ty)), (at(x0 + 1, y0), tx * (1.0 - ty)), (at(x0, y0 + 1), (1.0 - tx) * ty), (at(x0 + 1, y0 + 1), tx * ty)];
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for (p, w) in taps {
                let pa = f32::from(p[3]) / 255.0 * w;
                r += f32::from(p[0]) * pa;
                g += f32::from(p[1]) * pa;
                b += f32::from(p[2]) * pa;
                a += pa;
            }
            pixels.push(if a <= 0.0 { [0; 4] } else { [(r / a).round() as u8, (g / a).round() as u8, (b / a).round() as u8, (a * 255.0).round().min(255.0) as u8] });
        }
    }
    Image { width, height, pixels }
}
