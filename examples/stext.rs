use gfx_studio::Movie;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    let ids = m.static_text_ids();
    println!("{} static texts", ids.len());
    let (mut same, mut changed, mut skipped) = (0, 0, 0);
    for id in ids {
        let Ok(lines) = m.static_text_lines(id) else { skipped += 1; continue };
        let before = m.tags.iter().find(|t| matches!(t.code, 11 | 33) && t.body.starts_with(&id.to_le_bytes())).unwrap().body.clone();
        if m.set_static_text_lines(id, &lines).is_err() { skipped += 1; continue }
        let after = m.tags.iter().find(|t| matches!(t.code, 11 | 33) && t.body.starts_with(&id.to_le_bytes())).unwrap().body.clone();
        if before == after { same += 1 } else { changed += 1; if changed < 4 { println!("id {id} {:?}\n {:02x?}\n {:02x?}", lines, before, after) } }
    }
    println!("same {same} changed {changed} skipped {skipped}");
}
