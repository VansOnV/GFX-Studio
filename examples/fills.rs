use gfx_studio::{shape, Movie};
fn main() {
    let m = Movie::open(&std::fs::read(std::env::args().nth(1).unwrap()).unwrap()).unwrap();
    let mut ids = std::collections::BTreeMap::new();
    let chars: std::collections::BTreeMap<u16,u16> = m.tags.iter().filter(|t| gfx_studio::info::character_id(t).is_some() && t.code!=59).map(|t| (gfx_studio::info::character_id(t).unwrap(), t.code)).collect();
    for t in m.tags.iter().filter(|t| shape::SHAPE_CODES.contains(&t.code)) {
        let s = shape::parse(t.code, &t.body).unwrap();
        for l in &s.layers { for f in l.fills.iter().chain(l.lines.iter().map(|x| &x.fill)) {
            if let shape::Fill::Bitmap{id,..} = f { ids.entry(*id).or_insert_with(Vec::new).push(s.id); }
        }}
    }
    for (id, sh) in ids { println!("image {id} tag {:?} in shapes {:?}", chars.get(&id), &sh[..sh.len().min(6)]); }
}
