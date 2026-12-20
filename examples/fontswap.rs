//! Rewrites every compacted font of a file from a TrueType font, for checking.
use gfx_studio::Movie;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let [_, input, ttf, output] = args.as_slice() else { return Err("usage: fontswap in.gfx font.ttf out.gfx".into()) };
    let mut movie = Movie::open(&std::fs::read(input).map_err(|e| e.to_string())?)?;
    let ttf = std::fs::read(ttf).map_err(|e| e.to_string())?;
    let ids: Vec<u16> = movie.tags.iter().filter(|t| t.code == 1005).map(|t| u16::from_le_bytes([t.body[0], t.body[1]])).collect();
    for id in ids {
        let change = movie.change_font(id, &ttf, id % 2 == 1, "ΩЖ")?;
        println!("font {id}: {} taken, {} missing", change.taken, change.missing.len());
    }
    std::fs::write(output, movie.save()).map_err(|e| e.to_string())
}
