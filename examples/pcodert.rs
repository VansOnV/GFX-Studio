//! Disassembles every script and assembles it again: the bytes must be identical.
use gfx_studio::{pcode, Movie, Tag};
fn walk(tags: &[Tag], st: &mut (usize, usize)) {
    for t in tags {
        walk(&t.children, st);
        if t.code != 12 && t.code != 59 { continue; }
        let skip = if t.code == 59 { 2 } else { 0 };
        let code = &t.body[skip..];
        st.0 += 1;
        match pcode::disassemble(code).and_then(|txt| pcode::assemble(&txt)) {
            Ok(b) if b == code => {}
            Ok(_) => { st.1 += 1; println!("bytes differ"); }
            Err(e) => { st.1 += 1; println!("error {e}"); }
        }
    }
}
fn main() {
    for f in std::env::args().skip(1) {
        let m = Movie::open(&std::fs::read(&f).unwrap()).unwrap();
        let mut st = (0, 0);
        walk(&m.tags, &mut st);
        println!("{f}: {} scripts, {} failed", st.0, st.1);
    }
}
