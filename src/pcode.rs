//! ActionScript 2 bytecode to editable text and back, byte for byte.
//!
//! One instruction per line. `locXXXX:` (hex offset, as in FFDec) marks a jump target; `loc_N:` and `reg:N` are still accepted. Function, with and try
//! bodies are written inline and closed with `}`.
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

const NAMES: &[(u8, &str)] = &[
    (0x00, "End"), (0x04, "NextFrame"), (0x05, "PreviousFrame"), (0x06, "Play"), (0x07, "Stop"),
    (0x08, "ToggleQuality"), (0x09, "StopSounds"), (0x0a, "Add"), (0x0b, "Subtract"),
    (0x0c, "Multiply"), (0x0d, "Divide"), (0x0e, "Equals"), (0x0f, "Less"), (0x10, "And"),
    (0x11, "Or"), (0x12, "Not"), (0x13, "StringEquals"), (0x14, "StringLength"),
    (0x15, "StringExtract"), (0x17, "Pop"), (0x18, "ToInteger"), (0x1c, "GetVariable"),
    (0x1d, "SetVariable"), (0x20, "SetTarget2"), (0x21, "StringAdd"), (0x22, "GetProperty"),
    (0x23, "SetProperty"), (0x24, "CloneSprite"), (0x25, "RemoveSprite"), (0x26, "Trace"),
    (0x27, "StartDrag"), (0x28, "EndDrag"), (0x29, "StringLess"), (0x2a, "Throw"),
    (0x2b, "CastOp"), (0x2c, "ImplementsOp"), (0x30, "RandomNumber"), (0x31, "MBStringLength"),
    (0x32, "CharToAscii"), (0x33, "AsciiToChar"), (0x34, "GetTime"), (0x35, "MBStringExtract"),
    (0x36, "MBCharToAscii"), (0x37, "MBAsciiToChar"), (0x3a, "Delete"), (0x3b, "Delete2"),
    (0x3c, "DefineLocal"), (0x3d, "CallFunction"), (0x3e, "Return"), (0x3f, "Modulo"),
    (0x40, "NewObject"), (0x41, "DefineLocal2"), (0x42, "InitArray"), (0x43, "InitObject"),
    (0x44, "TypeOf"), (0x45, "TargetPath"), (0x46, "Enumerate"), (0x47, "Add2"), (0x48, "Less2"),
    (0x49, "Equals2"), (0x4a, "ToNumber"), (0x4b, "ToString"), (0x4c, "PushDuplicate"),
    (0x4d, "StackSwap"), (0x4e, "GetMember"), (0x4f, "SetMember"), (0x50, "Increment"),
    (0x51, "Decrement"), (0x52, "CallMethod"), (0x53, "NewMethod"), (0x54, "InstanceOf"),
    (0x55, "Enumerate2"), (0x60, "BitAnd"), (0x61, "BitOr"), (0x62, "BitXor"),
    (0x63, "BitLShift"), (0x64, "BitRShift"), (0x65, "BitURShift"), (0x66, "StrictEquals"),
    (0x67, "Greater"), (0x68, "StringGreater"), (0x69, "Extends"), (0x81, "GotoFrame"),
    (0x83, "GetURL"), (0x87, "StoreRegister"), (0x88, "ConstantPool"), (0x8a, "WaitForFrame"),
    (0x8b, "SetTarget"), (0x8c, "GoToLabel"), (0x8d, "WaitForFrame2"), (0x8e, "DefineFunction2"),
    (0x8f, "Try"), (0x94, "With"), (0x96, "Push"), (0x99, "Jump"), (0x9a, "GetURL2"),
    (0x9b, "DefineFunction"), (0x9d, "If"), (0x9e, "Call"), (0x9f, "GotoFrame2"),
];

/// A string literal. Bytes that are not valid UTF-8 are written as \xNN.
fn quote(bytes: &[u8], out: &mut String) {
    out.push('"');
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '"' | '\\' => { out.push('\\'); out.push(c) }
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 32 || c as u32 == 127 => { let _ = write!(out, "\\x{:02x}", c as u32); }
                c => out.push(c),
            }
        }
        for b in chunk.invalid() {
            let _ = write!(out, "\\x{b:02x}");
        }
    }
    out.push('"');
}

pub(crate) struct Cursor<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.data.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(out)
    }
    pub fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn cstr(&mut self) -> Option<&'a [u8]> {
        let n = self.data.get(self.pos..)?.iter().position(|&b| b == 0)?;
        let s = self.take(n)?;
        self.pos += 1;
        Some(s)
    }
    pub fn done(&self) -> bool {
        self.pos >= self.data.len()
    }
}

pub(crate) struct Op<'a> {
    pub at: usize,
    pub code: u8,
    pub data: &'a [u8],
    /// Position right after the header and data, where jumps are measured from.
    pub next: usize,
}

pub(crate) fn split(code: &[u8]) -> Result<Vec<Op<'_>>, String> {
    let mut c = Cursor { data: code, pos: 0 };
    let mut ops = Vec::new();
    while !c.done() {
        let at = c.pos;
        let cut = || format!("script is cut off at byte {at}");
        let op = c.u8().ok_or_else(cut)?;
        let data = if op >= 0x80 {
            let n = c.u16().ok_or_else(cut)?;
            c.take(usize::from(n)).ok_or_else(cut)?
        } else {
            &[]
        };
        ops.push(Op { at, code: op, data, next: c.pos });
    }
    Ok(ops)
}

/// Number of body bytes that follow a block instruction.
pub(crate) fn block_sizes(op: &Op) -> Option<Vec<usize>> {
    let d = op.data;
    let u16_at = |p: usize| Some(usize::from(u16::from_le_bytes([*d.get(p)?, *d.get(p + 1)?])));
    match op.code {
        0x8e | 0x9b | 0x94 => Some(vec![u16_at(d.len().checked_sub(2)?)?]),
        0x8f => Some(vec![u16_at(1)?, u16_at(3)?, u16_at(5)?]),
        _ => None,
    }
}

/// DefineFunction2 flag bits in the order FFDec writes them: preloadParent, preloadRoot,
/// suppressSuper, preloadSuper, suppressArguments, preloadArguments, suppressThis,
/// preloadThis, preloadGlobal.
const FLAG_BITS: [u16; 9] = [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01, 0x100];

fn params(op: &Op, pool: &[&[u8]]) -> Option<String> {
    let mut c = Cursor { data: op.data, pos: 0 };
    let mut out = String::new();
    let sep = |out: &mut String| if !out.is_empty() { out.push_str(", ") };
    match op.code {
        0x96 => while !c.done() {
            sep(&mut out);
            match c.u8()? {
                0 => {
                    // FFDec shows pooled strings as plain text, so a literal that
                    // also sits in the pool is marked with a `$` to keep it a literal.
                    let s = c.cstr()?;
                    if pool.contains(&s) { out.push('$'); }
                    quote(s, &mut out);
                }
                1 => {
                    let bits = u32::from_le_bytes(c.take(4)?.try_into().ok()?);
                    let f = f32::from_bits(bits);
                    if f.is_nan() { let _ = write!(out, "fbits:{bits:08x}"); } else { let _ = write!(out, "{f}f"); }
                }
                2 => out.push_str("null"),
                3 => out.push_str("undefined"),
                4 => { let _ = write!(out, "register{}", c.u8()?); }
                5 => match c.u8()? {
                    0 => out.push_str("false"),
                    1 => out.push_str("true"),
                    n => { let _ = write!(out, "bool:{n}"); }
                },
                6 => {
                    // Stored as two little-endian words, high word first.
                    let b = c.take(8)?;
                    let hi = u64::from(u32::from_le_bytes(b[..4].try_into().ok()?));
                    let lo = u64::from(u32::from_le_bytes(b[4..].try_into().ok()?));
                    let bits = hi << 32 | lo;
                    let f = f64::from_bits(bits);
                    if f.is_nan() { let _ = write!(out, "dbits:{bits:016x}"); } else { let _ = write!(out, "{f:?}"); }
                }
                7 => { let _ = write!(out, "{}", i32::from_le_bytes(c.take(4)?.try_into().ok()?)); }
                t @ (8 | 9) => {
                    let i = if t == 8 { u16::from(c.u8()?) } else { c.u16()? };
                    let s = pool.get(usize::from(i));
                    // Show the string itself when writing it back would pick the same entry.
                    let first = s.and_then(|s| pool.iter().position(|x| x == s));
                    match s {
                        Some(s) if first == Some(usize::from(i)) && (t == 8) == (i < 256) => quote(s, &mut out),
                        _ => { let _ = write!(out, "c{t}:{i}"); }
                    }
                }
                _ => return None,
            }
        },
        0x88 => {
            for _ in 0..c.u16()? {
                sep(&mut out);
                quote(c.cstr()?, &mut out);
            }
        }
        0x8b | 0x8c => quote(c.cstr()?, &mut out),
        0x83 => {
            quote(c.cstr()?, &mut out);
            out.push_str(", ");
            quote(c.cstr()?, &mut out);
        }
        0x81 => { let _ = write!(out, "{}", c.u16()?); }
        0x87 => { let _ = write!(out, "{}", c.u8()?); }
        0x9a => {
            let b = c.u8()?;
            if b & 0x3c != 0 { return None; }
            let _ = write!(out, "{}, {}, {}", b & 0x80 != 0, b & 0x40 != 0, b & 3);
        }
        0x8a => { let _ = write!(out, "{}, {}", c.u16()?, c.u8()?); }
        0x8d => { let _ = write!(out, "{}", c.u8()?); }
        0x9f => {
            let b = c.u8()?;
            if b & 0xfc != 0 { return None; }
            let _ = write!(out, "{}, {}", b & 2 != 0, b & 1 != 0);
            if b & 2 != 0 { let _ = write!(out, ", {}", c.u16()?); }
        }
        0x9b => {
            quote(c.cstr()?, &mut out);
            let n = c.u16()?;
            let _ = write!(out, ", {n}");
            for _ in 0..n {
                out.push_str(", ");
                quote(c.cstr()?, &mut out);
            }
            c.u16()?;
        }
        0x8e => {
            quote(c.cstr()?, &mut out);
            let count = c.u16()?;
            let registers = c.u8()?;
            let flags = c.u16()?;
            if flags & 0xfe00 != 0 { return None; }
            let _ = write!(out, ", {count}, {registers}");
            for bit in FLAG_BITS {
                let _ = write!(out, ", {}", flags & bit != 0);
            }
            for _ in 0..count {
                let _ = write!(out, ", {}, ", c.u8()?);
                quote(c.cstr()?, &mut out);
            }
            c.u16()?;
        }
        0x8f => {
            let flags = c.u8()?;
            let sizes = c.take(6)?;
            let size = |i: usize| u16::from_le_bytes([sizes[i], sizes[i + 1]]);
            if flags & 0xf8 != 0 || (flags & 1 == 0 && size(2) != 0) || (flags & 2 == 0 && size(4) != 0) {
                return None;
            }
            if flags & 1 != 0 {
                if flags & 4 != 0 {
                    let _ = write!(out, "register{}", c.u8()?);
                } else {
                    quote(c.cstr()?, &mut out);
                }
            } else if flags & 4 != 0 || !c.cstr()?.is_empty() {
                return None;
            }
        }
        0x94 => { c.u16()?; }
        _ => return None,
    }
    c.done().then_some(out)
}

/// Text for an instruction the reader does not understand, or whose data is unusual.
fn raw(op: &Op) -> String {
    let mut out = format!("raw {:#04x}", op.code);
    for b in op.data {
        let _ = write!(out, " {b:02x}");
    }
    out
}

pub fn disassemble(code: &[u8]) -> Result<String, String> {
    let ops = split(code)?;
    let starts: BTreeSet<usize> = ops.iter().map(|o| o.at).chain([code.len()]).collect();
    let mut targets = BTreeSet::new();
    let jump_target = |o: &Op| -> Option<usize> {
        let d: [u8; 2] = o.data.try_into().ok()?;
        usize::try_from(o.next as isize + isize::from(i16::from_le_bytes(d))).ok()
    };
    for o in ops.iter().filter(|o| matches!(o.code, 0x99 | 0x9d)) {
        if let Some(t) = jump_target(o).filter(|t| starts.contains(t)) {
            targets.insert(t);
        }
    }
    let mut pool: Vec<&[u8]> = Vec::new();
    let mut out = String::new();
    // Open blocks, innermost last. A Try keeps its Catch and Finally parts in `rest`.
    struct Open {
        end: usize,
        rest: Vec<(usize, &'static str)>,
    }
    let mut blocks: Vec<Open> = Vec::new();
    let line = |out: &mut String, depth: usize, text: &str| {
        let _ = writeln!(out, "{:width$}{text}", "", width = depth * 2);
    };
    for o in &ops {
        if targets.contains(&o.at) {
            line(&mut out, blocks.len(), &format!("loc{:04x}:", o.at));
        }
        if o.code == 0x88 {
            let mut c = Cursor { data: o.data, pos: 0 };
            if let Some(n) = c.u16() {
                pool = (0..n).map_while(|_| c.cstr()).collect();
            }
        }
        let name = NAMES.iter().find(|n| n.0 == o.code).map(|n| n.1);
        let mut sizes = None;
        let text = match (name, o.code) {
            (Some(name), 0x99 | 0x9d) => match jump_target(o) {
                Some(t) if targets.contains(&t) => format!("{name} loc{t:04x}"),
                _ => raw(o),
            },
            (Some(name), c) if c < 0x80 => name.to_string(),
            (Some(name), _) => match params(o, &pool) {
                Some(p) => {
                    // A block only opens if its end falls on an instruction inside the parent.
                    let limit = blocks.last().map_or(code.len(), |b| b.end);
                    let ends = block_sizes(o).map(|s| {
                        let keep: Vec<(usize, &str)> = if o.code == 0x8f {
                            let f = o.data[0];
                            [(s[0], ""), (s[1], "Catch"), (s[2], "Finally")]
                                .into_iter()
                                .zip([true, f & 1 != 0, f & 2 != 0])
                                .filter_map(|(p, on)| on.then_some(p))
                                .collect()
                        } else {
                            vec![(s[0], "")]
                        };
                        keep.iter()
                            .scan(o.next, |at, (n, name)| { *at += n; Some((*at, *name)) })
                            .collect::<Vec<_>>()
                    });
                    match ends {
                        Some(ends) if !ends.iter().all(|(e, _)| starts.contains(e) && *e <= limit) => raw(o),
                        ends => {
                            sizes = ends;
                            let head = if p.is_empty() { name.to_string() } else { format!("{name} {p}") };
                            if sizes.is_some() { head + " {" } else { head }
                        }
                    }
                }
                None => raw(o),
            },
            (None, _) => raw(o),
        };
        line(&mut out, blocks.len(), &text);
        if let Some(ends) = sizes {
            let mut ends = ends.into_iter();
            if let Some((end, _)) = ends.next() {
                blocks.push(Open { end, rest: ends.collect() });
            }
        }
        while blocks.last().is_some_and(|b| b.end == o.next) {
            let b = blocks.pop().unwrap_or(Open { end: 0, rest: Vec::new() });
            line(&mut out, blocks.len(), "}");
            let mut rest = b.rest.into_iter();
            if let Some((end, name)) = rest.next() {
                line(&mut out, blocks.len(), &format!("{name} {{"));
                blocks.push(Open { end, rest: rest.collect() });
            }
        }
    }
    if targets.contains(&code.len()) {
        line(&mut out, 0, &format!("loc{:04x}:", code.len()));
    }
    Ok(out)
}

#[derive(Debug, PartialEq)]
enum Token {
    Str(Vec<u8>),
    Pooled(Vec<u8>),
    Word(String),
}

fn tokens(line: &str) -> Result<Vec<Token>, String> {
    let b = line.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b',' | b'\r' => i += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => break,
            b'"' | b'$' => {
                let pooled = b[i] == b'$';
                i += usize::from(pooled) + 1;
                if pooled && b.get(i - 1) != Some(&b'"') {
                    return Err("expected a string after $".into());
                }
                let mut s = Vec::new();
                loop {
                    match b.get(i).ok_or("string is missing its closing quote")? {
                        b'"' => break,
                        b'\\' => {
                            i += 1;
                            match b.get(i).ok_or("string ends with a backslash")? {
                                b'n' => s.push(b'\n'),
                                b'r' => s.push(b'\r'),
                                b't' => s.push(b'\t'),
                                b'x' => {
                                    let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
                                    s.push(hex.and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or("bad \\x escape")?);
                                    i += 2;
                                }
                                &c => s.push(c),
                            }
                        }
                        &c => s.push(c),
                    }
                    i += 1;
                }
                i += 1;
                if s.contains(&0) {
                    return Err("strings cannot contain a zero byte".into());
                }
                out.push(if pooled { Token::Pooled(s) } else { Token::Str(s) });
            }
            _ => {
                let start = i;
                // A word may run into a quoted register name, as in 2:"name".
                while i < b.len() && !matches!(b[i], b' ' | b'\t' | b',' | b'\r' | b'"') {
                    i += 1;
                }
                out.push(Token::Word(line[start..i].to_string()));
            }
        }
    }
    Ok(out)
}

struct Args {
    list: std::vec::IntoIter<Token>,
}

impl Args {
    fn next(&mut self) -> Result<Token, String> {
        self.list.next().ok_or_else(|| "a value is missing".into())
    }
    fn word(&mut self) -> Result<String, String> {
        match self.next()? {
            Token::Word(w) => Ok(w),
            _ => Err("expected a number or name".into()),
        }
    }
    fn string(&mut self) -> Result<Vec<u8>, String> {
        match self.next()? {
            Token::Str(s) => Ok(s),
            _ => Err("expected a quoted string".into()),
        }
    }
    fn number<T: std::str::FromStr>(&mut self) -> Result<T, String> {
        let w = self.word()?;
        w.parse().map_err(|_| format!("`{w}` is not a valid number here"))
    }
    fn is_empty(&self) -> bool {
        self.list.len() == 0
    }
    fn peek_word(&self) -> Option<&str> {
        match self.list.as_slice().first() {
            Some(Token::Word(w)) => Some(w),
            _ => None,
        }
    }
    fn flag(&mut self) -> Result<bool, String> {
        match self.word()?.to_ascii_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            w => Err(format!("`{w}` should be true or false")),
        }
    }
    fn is_flag_next(&self) -> bool {
        self.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("true") || w.eq_ignore_ascii_case("false"))
    }
}

fn zstr(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(s);
    out.push(0);
}

fn push_value(token: Token, pool: &[Vec<u8>], out: &mut Vec<u8>) -> Result<(), String> {
    let word = match token {
        // `$"text"` is always a literal string.
        Token::Pooled(s) => {
            out.push(0);
            zstr(out, &s);
            return Ok(());
        }
        // A plain "text" is a ConstantPool entry when the pool has it, as FFDec reads it.
        Token::Str(s) => {
            match pool.iter().position(|x| *x == s) {
                Some(i) => match u8::try_from(i) {
                    Ok(i) => out.extend([8, i]),
                    Err(_) => {
                        out.push(9);
                        out.extend(u16::try_from(i).map_err(|_| "ConstantPool index is too large")?.to_le_bytes());
                    }
                },
                None => {
                    out.push(0);
                    zstr(out, &s);
                }
            }
            return Ok(());
        }
        Token::Word(w) => w,
    };
    let bad = || format!("`{word}` is not a value");
    let double = |bits: u64, out: &mut Vec<u8>| {
        out.push(6);
        out.extend(((bits >> 32) as u32).to_le_bytes());
        out.extend((bits as u32).to_le_bytes());
    };
    match word.as_str() {
        "null" => out.push(2),
        "undefined" => out.push(3),
        "false" => out.extend([5, 0]),
        "true" => out.extend([5, 1]),
        w => {
            if let Some(n) = w.strip_prefix("register").filter(|n| n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty()) {
                out.extend([4, n.parse().map_err(|_| bad())?]);
            } else if let Some(n) = w.strip_prefix("reg:") {
                out.extend([4, n.parse().map_err(|_| bad())?]);
            } else if let Some(n) = w.strip_prefix("bool:") {
                out.extend([5, n.parse().map_err(|_| bad())?]);
            } else if let Some(n) = w.strip_prefix("c8:") {
                out.extend([8, n.parse().map_err(|_| bad())?]);
            } else if let Some(n) = w.strip_prefix("c9:") {
                out.push(9);
                out.extend(n.parse::<u16>().map_err(|_| bad())?.to_le_bytes());
            } else if let Some(n) = w.strip_prefix("fbits:") {
                out.push(1);
                out.extend(u32::from_str_radix(n, 16).map_err(|_| bad())?.to_le_bytes());
            } else if let Some(n) = w.strip_prefix("dbits:") {
                double(u64::from_str_radix(n, 16).map_err(|_| bad())?, out);
            } else if let Some(n) = w.strip_suffix('f').filter(|n| *n != "in" && *n != "-in") {
                out.push(1);
                out.extend(n.parse::<f32>().map_err(|_| bad())?.to_le_bytes());
            } else if let Ok(n) = w.parse::<i32>() {
                out.push(7);
                out.extend(n.to_le_bytes());
            } else {
                double(w.parse::<f64>().map_err(|_| bad())?.to_bits(), out);
            }
        }
    }
    Ok(())
}

struct Block {
    /// Positions of the size fields to patch, one per part.
    sizes: Vec<usize>,
    /// The part being written.
    part: usize,
    start: usize,
    /// A Try: where its flag byte is, and whether a catch name was given.
    try_flags: Option<(usize, bool)>,
    /// A Try whose last part is closed; Catch or Finally may still follow.
    pending: bool,
    catch_seen: bool,
}

/// Ends a Try that no Catch or Finally follows.
fn finish_try(blocks: &mut Vec<Block>) -> Result<(), String> {
    if blocks.last().is_some_and(|b| b.pending) {
        let b = blocks.pop();
        if b.is_some_and(|b| b.try_flags.is_some_and(|f| f.1) && !b.catch_seen) {
            return Err("this Try names a catch variable but has no Catch block".into());
        }
    }
    Ok(())
}

/// Encodes one instruction. Returns its size-field offsets within the data, if it opens a block.
fn encode(code: u8, a: &mut Args, pool: &mut Vec<Vec<u8>>, d: &mut Vec<u8>) -> Result<Vec<usize>, String> {
    match code {
        0x96 => while !a.is_empty() {
            push_value(a.next()?, pool, d)?;
        },
        0x88 => {
            pool.clear();
            while !a.is_empty() {
                pool.push(a.string()?);
            }
            d.extend(u16::try_from(pool.len()).map_err(|_| "too many constants")?.to_le_bytes());
            for s in pool.iter() {
                zstr(d, s);
            }
        }
        0x8b | 0x8c => zstr(d, &a.string()?),
        0x83 => {
            zstr(d, &a.string()?);
            zstr(d, &a.string()?);
        }
        0x81 => d.extend(a.number::<u16>()?.to_le_bytes()),
        0x87 | 0x8d => d.push(a.number()?),
        0x9a => {
            if a.is_flag_next() {
                let (vars, target) = (a.flag()?, a.flag()?);
                let method: u8 = a.number()?;
                if method > 3 { return Err("the send method is 0 to 3".into()); }
                d.push(u8::from(vars) << 7 | u8::from(target) << 6 | method);
            } else {
                d.push(a.number()?);
            }
        }
        0x8a => {
            d.extend(a.number::<u16>()?.to_le_bytes());
            d.push(a.number()?);
        }
        0x9f => {
            if a.is_flag_next() {
                let (bias, play) = (a.flag()?, a.flag()?);
                d.push(u8::from(bias) << 1 | u8::from(play));
                if bias { d.extend(a.number::<u16>()?.to_le_bytes()); }
            } else {
                while !a.is_empty() { d.push(a.number()?); }
            }
        }
        0x9b => {
            zstr(d, &a.string()?);
            let count = if a.peek_word().is_some() { Some(a.number::<usize>()?) } else { None };
            let mut names = Vec::new();
            while !a.is_empty() {
                names.push(a.string()?);
            }
            if count.is_some_and(|n| n != names.len()) {
                return Err(format!("the parameter count is {} but {} names follow", count.unwrap_or(0), names.len()));
            }
            d.extend(u16::try_from(names.len()).map_err(|_| "too many parameters")?.to_le_bytes());
            for n in &names {
                zstr(d, n);
            }
            d.extend([0, 0]);
            return Ok(vec![d.len() - 2]);
        }
        0x8e => {
            zstr(d, &a.string()?);
            let count: usize = a.number()?;
            let registers: u8 = a.number()?;
            let mut flags = 0u16;
            for bit in FLAG_BITS {
                if a.flag()? { flags |= bit; }
            }
            let mut list = Vec::new();
            while !a.is_empty() {
                let r: u8 = a.number()?;
                list.push((r, a.string()?));
            }
            if list.len() != count {
                return Err(format!("the parameter count is {count} but {} parameters follow", list.len()));
            }
            d.extend(u16::try_from(list.len()).map_err(|_| "too many parameters")?.to_le_bytes());
            d.push(registers);
            d.extend(flags.to_le_bytes());
            for (r, n) in &list {
                d.push(*r);
                zstr(d, n);
            }
            d.extend([0, 0]);
            return Ok(vec![d.len() - 2]);
        }
        0x8f => {
            // The flags are filled in when Catch and Finally parts follow.
            d.extend([0; 7]);
            if a.is_empty() {
                zstr(d, b"");
            } else {
                match a.next()? {
                    Token::Str(s) | Token::Pooled(s) => zstr(d, &s),
                    Token::Word(w) => {
                        d[0] = 4;
                        d.push(w.strip_prefix("register").or_else(|| w.strip_prefix("reg:")).and_then(|w| w.parse().ok()).ok_or("expected a quoted name or registerN")?);
                    }
                }
            }
            return Ok(vec![1, 3, 5]);
        }
        0x94 => {
            d.extend([0, 0]);
            return Ok(vec![0]);
        }
        _ => return Err("this instruction takes no values".into()),
    }
    Ok(Vec::new())
}

pub fn assemble(text: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut pool: Vec<Vec<u8>> = Vec::new();
    let mut labels: HashMap<String, usize> = HashMap::new();
    let mut jumps: Vec<(usize, String, usize)> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    for (number, source) in text.lines().enumerate() {
        let at_line = |e: String| format!("line {}: {e}", number + 1);
        let mut list = tokens(source).map_err(at_line)?;
        if list.is_empty() {
            continue;
        }
        let opens = list.last() == Some(&Token::Word("{".into()));
        if opens {
            list.pop();
        }
        let mut args = Args { list: list.into_iter() };
        let head = args.word().map_err(at_line)?;
        let follows = ["catch", "finally"].iter().position(|n| head.eq_ignore_ascii_case(n));
        if follows.is_none() || !opens {
            finish_try(&mut blocks).map_err(|e| format!("line {}: {e}", number + 1))?;
        }
        if let Some(which) = follows.filter(|_| opens) {
            let part = which + 1;
            let block = blocks.last_mut().filter(|b| b.pending && b.part < part)
                .ok_or_else(|| at_line(format!("{head} must follow the closing `}}` of a Try{}", if which == 1 { " or Catch" } else { "" })))?;
            if !args.is_empty() {
                return Err(at_line("too many values".into()));
            }
            if let Some((flags_at, _)) = block.try_flags {
                out[flags_at] |= 1 << which;
            }
            block.catch_seen |= which == 0;
            block.part = part;
            block.pending = false;
            block.start = out.len();
            continue;
        }
        if head == "}" {
            let block = blocks.last_mut().ok_or_else(|| at_line("there is no block to close".into()))?;
            let size = u16::try_from(out.len() - block.start).map_err(|_| at_line("the block is longer than 65535 bytes".into()))?;
            let at = block.sizes[block.part];
            out[at..at + 2].copy_from_slice(&size.to_le_bytes());
            if block.try_flags.is_some() {
                block.pending = true;
            } else {
                blocks.pop();
            }
            continue;
        }
        if let Some(label) = head.strip_suffix(':') {
            if labels.insert(label.to_string(), out.len()).is_some() {
                return Err(at_line(format!("label {label} is used twice")));
            }
            continue;
        }
        let (code, data, sizes) = if head == "raw" {
            let mut parse = || -> Result<(u8, Vec<u8>), String> {
                let hex = |w: String| u8::from_str_radix(w.trim_start_matches("0x"), 16).map_err(|_| "bad raw byte".to_string());
                let code = hex(args.word()?)?;
                let mut data = Vec::new();
                while !args.is_empty() {
                    data.push(hex(args.word()?)?);
                }
                if code < 0x80 && !data.is_empty() {
                    return Err("instructions below 0x80 carry no data".into());
                }
                Ok((code, data))
            };
            let (code, data) = parse().map_err(at_line)?;
            (code, data, Vec::new())
        } else {
            let code = NAMES.iter().find(|n| n.1.eq_ignore_ascii_case(&head) || (n.0 == 0x8c && head == "GotoLabel")).map(|n| n.0)
                .ok_or_else(|| at_line(format!("unknown instruction `{head}`")))?;
            let mut data = Vec::new();
            let sizes = if matches!(code, 0x99 | 0x9d) {
                jumps.push((out.len() + 3, args.word().map_err(at_line)?, number));
                data.extend([0, 0]);
                Vec::new()
            } else if code >= 0x80 {
                encode(code, &mut args, &mut pool, &mut data).map_err(at_line)?
            } else {
                Vec::new()
            };
            if !args.is_empty() {
                return Err(at_line("too many values".into()));
            }
            (code, data, sizes)
        };
        if opens == sizes.is_empty() {
            return Err(at_line(if opens { "this instruction has no block" } else { "expected `{` at the end" }.into()));
        }
        out.push(code);
        if code >= 0x80 {
            let len = u16::try_from(data.len()).map_err(|_| at_line("instruction is too long".into()))?;
            out.extend(len.to_le_bytes());
            let base = out.len();
            out.extend(data);
            if !sizes.is_empty() {
                let try_flags = (code == 0x8f).then(|| {
                    let named = out[base] & 4 != 0 || out[base..].len() > 8;
                    (base, named)
                });
                blocks.push(Block { sizes: sizes.iter().map(|s| base + s).collect(), part: 0, start: out.len(), try_flags, pending: false, catch_seen: false });
            }
        }
    }
    finish_try(&mut blocks)?;
    if !blocks.is_empty() {
        return Err("a `{` block is never closed".into());
    }
    for (at, label, number) in jumps {
        let target = *labels.get(&label).ok_or_else(|| format!("line {}: no label called {label}", number + 1))?;
        let offset = i16::try_from(target as isize - (at + 2) as isize)
            .map_err(|_| format!("line {}: the jump is too far", number + 1))?;
        out[at..at + 2].copy_from_slice(&offset.to_le_bytes());
    }
    Ok(out)
}
