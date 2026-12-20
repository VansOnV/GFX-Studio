//! MSB-first bit fields, as used inside SWF shape records.
pub struct Reader<'a> {
    data: &'a [u8],
    bit: usize,
    /// Byte positions of the character ids met while reading.
    pub marks: Vec<usize>,
}

impl<'a> Reader<'a> {
    pub fn byte_pos(&self) -> usize {
        self.bit.div_ceil(8)
    }
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, bit: 0, marks: Vec::new() }
    }
    pub fn align(&mut self) {
        self.bit = self.bit.div_ceil(8) * 8;
    }
    pub fn ub(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0;
        for _ in 0..n {
            let byte = self.data.get(self.bit / 8).ok_or("shape data is cut off")?;
            v = (v << 1) | u32::from((byte >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }
        Ok(v)
    }
    pub fn sb(&mut self, n: u32) -> Result<i32, String> {
        let v = self.ub(n)?;
        Ok(if n == 0 { 0 } else { ((v << (32 - n)) as i32) >> (32 - n) })
    }
    pub fn u8(&mut self) -> Result<u8, String> {
        self.align();
        Ok(self.ub(8)? as u8)
    }
    pub fn u16(&mut self) -> Result<u16, String> {
        let lo = self.u8()?;
        Ok(u16::from_le_bytes([lo, self.u8()?]))
    }
}

#[derive(Default)]
pub struct Writer {
    pub data: Vec<u8>,
    used: u32,
}

impl Writer {
    pub fn align(&mut self) {
        self.used = 0;
    }
    pub fn ub(&mut self, n: u32, v: u32) {
        for i in (0..n).rev() {
            if self.used == 0 {
                self.data.push(0);
            }
            if let Some(last) = self.data.last_mut() {
                *last |= (((v >> i) & 1) as u8) << (7 - self.used);
            }
            self.used = (self.used + 1) % 8;
        }
    }
    pub fn sb(&mut self, n: u32, v: i32) {
        self.ub(n, v as u32);
    }
    pub fn u8(&mut self, v: u8) {
        self.align();
        self.data.push(v);
    }
    pub fn u16(&mut self, v: u16) {
        self.align();
        self.data.extend(v.to_le_bytes());
    }
}

/// Bits needed to hold every value as a signed field.
pub fn signed_bits(values: &[i32]) -> u32 {
    values.iter().map(|&v| 33 - if v < 0 { !v } else { v }.leading_zeros()).max().unwrap_or(0)
}
