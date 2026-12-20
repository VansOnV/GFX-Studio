//! Tokens of ActionScript 2 source.

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(String),
    Id(String),
    Op(&'static str),
    End,
}

const OPS: &[&str] = &[
    ">>>=", "===", "!==", ">>=", "<<=", ">>>", "<<", ">>", "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=",
    "/=", "%=", "&=", "|=", "^=", "<>", "{", "}", "(", ")", "[", "]", ";", ",", ".", ":", "?", "=", "<", ">", "+", "-", "*",
    "/", "%", "!", "~", "&", "|", "^",
];

/// Every token with the line it starts on. Lines starting with `#` (`#include`, `#initclip`) are skipped.
pub fn lex(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let b: Vec<char> = src.chars().collect();
    let (mut i, mut line, mut out) = (0, 1, Vec::new());
    let mut line_start = true;
    while i < b.len() {
        let c = b[i];
        if c == '\n' {
            line += 1;
            line_start = true;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' && line_start {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        line_start = false;
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                line += usize::from(b[i] == '\n');
                i += 1;
            }
            if i + 1 >= b.len() {
                return Err(format!("line {line}: a comment is never closed"));
            }
            i += 2;
            continue;
        }
        let at = line;
        if c == '"' || c == '\'' {
            i += 1;
            let mut s = String::new();
            loop {
                let Some(&ch) = b.get(i) else { return Err(format!("line {at}: a string is never closed")) };
                i += 1;
                if ch == c {
                    break;
                }
                if ch == '\n' {
                    line += 1;
                }
                if ch != '\\' {
                    s.push(ch);
                    continue;
                }
                let e = *b.get(i).ok_or(format!("line {at}: a string is never closed"))?;
                i += 1;
                match e {
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'x' | 'u' => {
                        let n = if e == 'x' { 2 } else { 4 };
                        let hex: String = b.iter().skip(i).take(n).collect();
                        let v = u32::from_str_radix(&hex, 16).map_err(|_| format!("line {line}: bad \\{e} escape"))?;
                        s.push(char::from_u32(v).unwrap_or('\u{fffd}'));
                        i += n;
                    }
                    other => s.push(other),
                }
            }
            out.push((Tok::Str(s), at));
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && b.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let start = i;
            if c == '0' && matches!(b.get(i + 1), Some('x' | 'X')) {
                i += 2;
                while i < b.len() && b[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let t: String = b[start + 2..i].iter().collect();
                let v = u64::from_str_radix(&t, 16).map_err(|_| format!("line {line}: bad number"))?;
                out.push((Tok::Num(v as f64), at));
                continue;
            }
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
                i += 1;
            }
            if matches!(b.get(i), Some('e' | 'E')) {
                let mut j = i + 1;
                if matches!(b.get(j), Some('+' | '-')) {
                    j += 1;
                }
                if b.get(j).is_some_and(char::is_ascii_digit) {
                    i = j;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let t: String = b[start..i].iter().collect();
            out.push((Tok::Num(t.parse().map_err(|_| format!("line {line}: `{t}` is not a number"))?), at));
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = i;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_' || b[i] == '$') {
                i += 1;
            }
            out.push((Tok::Id(b[start..i].iter().collect()), at));
            continue;
        }
        let rest: String = b[i..(i + 4).min(b.len())].iter().collect();
        let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) else {
            return Err(format!("line {line}: unexpected `{c}`"));
        };
        i += op.len();
        out.push((Tok::Op(op), at));
    }
    out.push((Tok::End, line));
    Ok(out)
}
