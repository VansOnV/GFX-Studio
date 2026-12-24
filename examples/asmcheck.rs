//! Assembles FFDec's own P-code text and compares the bytes with the original scripts.
use gfx_studio::{pcode, Movie, Tag};
fn fix(t: &str) -> String {
    let mut out = String::new();
    for l in t.replace("\r\n", "\n").lines() {
        let tr = l.trim_start();
        let b = tr.as_bytes();
        if b.len() > 7 && tr.starts_with("loc") && b[7] == b':' && b.len() > 8 {
            out.push_str(&tr[..8]); out.push('\n'); out.push_str(&tr[8..]);
        } else { out.push_str(l); }
        out.push('\n');
    }
    out + "End\n"
}
fn walk(tags: &[Tag], dir: &str, n: &mut usize, st: &mut (usize, usize)) {
    for t in tags {
        walk(&t.children, dir, n, st);
        if t.code != 12 && t.code != 59 { continue; }
        let skip = if t.code == 59 { 2 } else { 0 };
        let want = &t.body[skip..];
        let text = std::fs::read_to_string(format!("{dir}/{:04}.pcode", *n)).unwrap();
        st.0 += 1;
        match pcode::assemble(&fix(&text)) {
            Ok(b) if b == want => {}
            Ok(b) => { st.1 += 1; println!("script {n}: bytes differ ({} vs {})", b.len(), want.len()); }
            Err(e) => { st.1 += 1; println!("script {n}: {e}"); }
        }
        *n += 1;
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    let (mut n, mut st) = (0, (0, 0));
    walk(&m.tags, &a[2], &mut n, &mut st);
    println!("{} scripts from FFDec text, {} differ", st.0, st.1);
}
