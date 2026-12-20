//! Writes every script's decompiled source under FFDec's flattened file names, to diff against FFDec's export.
use gfx_studio::{decompile, info, Movie};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::create_dir_all(&a[2]).unwrap();
    let m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    let names = info::exports(&m.tags);
    let mut put = |key: String, body: &[u8]| {
        let pcode = a.get(3).is_some_and(|m| m == "pcode");
        let src = if pcode { gfx_studio::pcode::disassemble(body).unwrap_or_else(|e| e) } else { decompile::source(body).unwrap_or_else(|e| format!("decompile failed: {e}")) };
        let file = format!("{}/scripts/{}.{}", a[2], key, if pcode { "pcode" } else { "as" });
        std::fs::create_dir_all(std::path::Path::new(&file).parent().unwrap()).unwrap();
        std::fs::write(file, src).unwrap();
    };
    let mut frame = 1;
    for t in &m.tags {
        match t.code {
            1 => frame += 1,
            12 => put(format!("frame_{frame}/DoAction"), &t.body),
            59 => {
                let id = u16::from_le_bytes([t.body[0], t.body[1]]);
                let key = match names.get(&id) {
                    Some(e) => e.replace('.', "/"),
                    None => format!("DefineSprite_{id}/DoInitAction"),
                };
                put(key, &t.body[2..]);
            }
            39 => {
                let id = u16::from_le_bytes([t.body[0], t.body[1]]);
                let mut f = 1;
                let dir = match names.get(&id) { Some(e) => format!("DefineSprite_{id}_{e}"), None => format!("DefineSprite_{id}") };
                for c in &t.children {
                    match c.code {
                        1 => f += 1,
                        12 => put(format!("{dir}/frame_{f}/DoAction"), &c.body),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}
