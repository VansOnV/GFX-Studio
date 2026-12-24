//! Exports every compacted font of a .gfx to a .ttf next to the given output prefix.
use gfx_studio::{font, info, Movie};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    for t in m.tags.iter().filter(|t| t.code == 1005) {
        let f = font::parse(&t.body).unwrap();
        let id = info::character_id(t).unwrap_or(0);
        let path = format!("{}_{id}.ttf", a[2]);
        let d = font::to_ttf(&f);
        std::fs::write(&path, &d).unwrap();
        std::fs::write(format!("{}_{id}.otf", a[2]), font::to_otf(&f)).unwrap();
        println!("{path}: {} glyphs, {} bytes, nominal {}", f.glyphs.len(), d.len(), f.nominal);
    }
}
