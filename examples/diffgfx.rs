//! Compares two .gfx files (or .ytd files) and prints the report. With one file it makes a small mod first.
use gfx_studio::{diff, ytd::Ytd, Movie};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a[0].ends_with(".ytd") {
        let (x, y) = (Ytd::open(&std::fs::read(&a[0]).unwrap()).unwrap(), Ytd::open(&std::fs::read(&a[1]).unwrap()).unwrap());
        print!("{}", diff::compare_ytd(&x, &y).text(&a[0], &a[1]));
        return;
    }
    let first = Movie::open(&std::fs::read(&a[0]).unwrap()).unwrap();
    let second = if a.len() > 1 {
        Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap()
    } else {
        let mut m = first.clone();
        let paths = m.script_paths();
        println!("{} scripts", paths.len());
        let p = &paths[0];
        let src = m.script_source(p).map_err(|e| println!("decompile failed: {e}")).unwrap_or_default();
        m.set_script_source(p, &src.replace("= _loc3_;", "= \"MOD\";")).unwrap();
        if let Some(i) = m.tags.iter().position(|t| t.code == 37) {
            let t = gfx_studio::display::parse_text(&m.tags[i].body).unwrap();
            m.tags[i].body = gfx_studio::display::set_edit_text(&m.tags[i].body, &t.variable, "MODDED TEXT").unwrap();
        }
        if let Some(i) = m.tags.iter().position(|t| t.code == 1005) {
            let id = u16::from_le_bytes([m.tags[i].body[0], m.tags[i].body[1]]);
            m.rename_font(id, "Renamed Font").unwrap();
        }
        if let Some(i) = m.tags.iter().position(|t| t.code == 2) {
            m.tags.remove(i);
        }
        m
    };
    if a.len() == 1 {
        std::fs::write("/tmp/claude-0/demo/font_lib_efigs_MOD.gfx", second.save()).unwrap();
    }
    print!("{}", diff::compare(&first, &second).text(&a[0], a.get(1).map_or("(modded)", |s| s)));
}
