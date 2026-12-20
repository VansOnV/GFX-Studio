use gfx_studio::{decompile, info, Movie, Tag};
fn walk(tags: &[Tag], path: &str, names: &std::collections::HashMap<u16,String>, out: &str) {
    for (i, t) in tags.iter().enumerate() {
        let p = if path.is_empty() { i.to_string() } else { format!("{path}.{i}") };
        walk(&t.children, &p, names, out);
        if t.code != 12 && t.code != 59 { continue; }
        let skip = if t.code == 59 { 2 } else { 0 };
        let name = if t.code == 59 { let id = u16::from_le_bytes([t.body[0], t.body[1]]); names.get(&id).cloned().unwrap_or(format!("sprite{id}")) } else { format!("do_{p}") };
        std::fs::write(format!("{out}/{}.p", name.replace('.', "_")), gfx_studio::pcode::disassemble(&t.body[skip..]).unwrap_or_else(|e| e)).unwrap();
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::create_dir_all(&a[2]).unwrap();
    let m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    walk(&m.tags, "", &info::exports(&m.tags), &a[2]);
}
