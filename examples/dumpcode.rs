//! Writes every script's P-code (and decompiled source with `as`) to a folder, numbered in file order.
use gfx_studio::{pcode, Movie, Tag};
fn walk(tags: &[Tag], dir: &str, n: &mut usize) {
    for t in tags {
        walk(&t.children, dir, n);
        if t.code != 12 && t.code != 59 { continue; }
        let skip = if t.code == 59 { 2 } else { 0 };
        let text = pcode::disassemble(&t.body[skip..]).unwrap_or_else(|e| format!("ERROR {e}"));
        std::fs::write(format!("{dir}/{:04}.pcode", *n), text).unwrap();
        let src = gfx_studio::decompile::source(&t.body[skip..]).unwrap_or_else(|e| format!("ERROR {e}"));
        std::fs::write(format!("{dir}/{:04}.as", *n), src).unwrap();
        *n += 1;
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::create_dir_all(&a[2]).unwrap();
    let m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    let mut n = 0;
    walk(&m.tags, &a[2], &mut n);
    println!("{n} scripts");
}
