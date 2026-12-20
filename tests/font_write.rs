use gfx_studio::{font, Movie};

const TTF: &str = "/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf";
const OTF: &str = "/usr/share/fonts/truetype/adf/GilliusADF-Regular.otf";

#[test]
fn fonts_of_the_sample_files_survive_rewriting() {
    let Ok(data) = std::fs::read(std::env::var("FONT_GFX").unwrap_or_default()) else { return };
    let movie = Movie::open(&data).unwrap();
    for tag in movie.tags.iter().filter(|t| t.code == 1005) {
        let id = u16::from_le_bytes([tag.body[0], tag.body[1]]);
        let mut a = font::parse(&tag.body).unwrap();
        let body = font::encode(id, &a);
        let mut b = font::parse(&body).unwrap();
        println!("{id} {}: {} -> {} bytes, {} glyphs", a.name, tag.body.len(), body.len(), a.glyphs.len());
        // The order of the file is kept by the writer, which sorts by code.
        a.order.sort();
        b.order.sort();
        assert_eq!(a, b);
    }
}

#[test]
fn replaces_and_extends_a_font() {
    let (Ok(data), Ok(ttf), Ok(otf)) = (std::fs::read(std::env::var("FONT_GFX").unwrap_or_default()), std::fs::read(TTF), std::fs::read(OTF)) else { return };
    let mut movie = Movie::open(&data).unwrap();
    let id = movie.tags.iter().find(|t| t.code == 1005).map(|t| u16::from_le_bytes([t.body[0], t.body[1]])).unwrap();
    let before = movie.font(id, None).unwrap();
    for file in [&ttf, &otf] {
        let change = movie.change_font(id, file, true, "Ω€").unwrap();
        assert!(change.taken > 0);
    }
    let after = movie.font(id, None).unwrap();
    assert_eq!(after.name, before.name);
    assert!(after.glyphs.len() > before.glyphs.len());
    let a = after.glyph('A').unwrap();
    // Above the baseline is negative, and about two thirds of an em tall.
    assert!(a.bounds[1] < -i32::from(after.nominal) / 2 && a.bounds[3].abs() < 8, "{:?}", a.bounds);
    assert!(Movie::open(&movie.save()).is_ok());
}
