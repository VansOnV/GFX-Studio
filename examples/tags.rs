use gfx_studio::{Movie, Tag};
fn walk(tags: &[Tag], path: &str, only: &[u16]) {
    for (i, t) in tags.iter().enumerate() {
        let p = if path.is_empty() { i.to_string() } else { format!("{path}.{i}") };
        if only.is_empty() || only.contains(&t.code) { println!("{p} code {} len {}", t.code, t.body.len()); }
        walk(&t.children, &p, only);
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let only: Vec<u16> = a[2..].iter().filter_map(|s| s.parse().ok()).collect();
    let m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    walk(&m.tags, "", &only);
}
