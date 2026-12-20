//! `gfx-check file...` checks that each file survives open and save.
//! `gfx-check --shapes file` checks every shape and writes SVGs to ./svg.
use gfx_studio::{shape, Movie};

fn round_trip(path: &str) -> Result<usize, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let movie = Movie::open(&data)?;
    let saved = movie.save();
    let same = if movie.compressed() { Movie::open(&saved)?.save() == saved } else { saved == data };
    if same { Ok(data.len()) } else { Err("saved file differs".into()) }
}

fn check_shapes(path: &str) -> Result<(), String> {
    let mut movie = Movie::open(&std::fs::read(path).map_err(|e| e.to_string())?)?;
    std::fs::create_dir_all("svg").map_err(|e| e.to_string())?;
    let ids: Vec<u16> = movie.tags.iter()
        .filter(|t| shape::SHAPE_CODES.contains(&t.code))
        .map(|t| u16::from_le_bytes([t.body[0], t.body[1]]))
        .collect();
    let (mut ok, mut failed) = (0, Vec::new());
    for id in &ids {
        let result = movie.shape_svg(*id).and_then(|svg| {
            std::fs::write(format!("svg/{id}.svg"), &svg).map_err(|e| e.to_string())?;
            movie.replace_shape(*id, &svg, false)?;
            std::fs::write(format!("svg/{id}.again.svg"), movie.shape_svg(*id)?).map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => ok += 1,
            Err(e) => failed.push(format!("{id}: {e}")),
        }
    }
    std::fs::write("svg/reimported.gfx", movie.save()).map_err(|e| e.to_string())?;
    println!("shapes: {ok} of {} exported and reimported", ids.len());
    for f in failed.iter().take(12) {
        println!("  {f}");
    }
    Ok(())
}

/// Writes frame 1 of every sprite to ./sprites.
fn check_sprites(path: &str) -> Result<(), String> {
    let movie = Movie::open(&std::fs::read(path).map_err(|e| e.to_string())?)?;
    std::fs::create_dir_all("sprites").map_err(|e| e.to_string())?;
    let (mut ok, mut failed) = (0, 0);
    for tag in movie.tags.iter().filter(|t| t.code == 39) {
        let id = u16::from_le_bytes([tag.body[0], tag.body[1]]);
        match movie.preview(Some(id), 0, None) {
            Ok(p) => { ok += 1; std::fs::write(format!("sprites/{id}.svg"), p.svg).map_err(|e| e.to_string())? }
            Err(_) => failed += 1,
        }
    }
    println!("sprites: {ok} rendered, {failed} failed");
    Ok(())
}

/// Disassembles and reassembles every script and compares the bytes.
fn check_scripts(path: &str) -> Result<(), String> {
    let movie = Movie::open(&std::fs::read(path).map_err(|e| e.to_string())?)?;
    std::fs::create_dir_all("scripts").map_err(|e| e.to_string())?;
    let mut list = Vec::new();
    fn walk<'a>(tags: &'a [gfx_studio::Tag], out: &mut Vec<&'a gfx_studio::Tag>) {
        for t in tags {
            if matches!(t.code, 12 | 59) { out.push(t); }
            walk(&t.children, out);
        }
    }
    walk(&movie.tags, &mut list);
    let (mut same, mut raws, mut gotos, mut unknown) = (0, 0, 0, 0);
    for (i, tag) in list.iter().enumerate() {
        let code = &tag.body[if tag.code == 59 { 2 } else { 0 }..];
        let text = gfx_studio::pcode::disassemble(code)?;
        raws += text.lines().filter(|l| l.trim_start().starts_with("raw ")).count();
        std::fs::write(format!("scripts/{i}.pcode"), &text).map_err(|e| e.to_string())?;
        let source = gfx_studio::decompile::source(code)?;
        gotos += source.matches("goto ").count();
        unknown += source.matches("// unknown").count() + source.matches("?;").count();
        std::fs::write(format!("scripts/{i}.as"), source).map_err(|e| e.to_string())?;
        match gfx_studio::pcode::assemble(&text) {
            Ok(again) if again == code => same += 1,
            Ok(again) => println!("  script {i}: differs ({} vs {} bytes)", again.len(), code.len()),
            Err(e) => println!("  script {i}: {e}"),
        }
    }
    println!("scripts: {same} of {} identical after reassembly, {raws} raw lines", list.len());
    println!("source view: {gotos} gotos, {unknown} unclear spots");
    Ok(())
}

/// Saves unchanged, exports every texture and imports it again.
fn check_ytd(path: &str) -> Result<(), String> {
    let file = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut ytd = gfx_studio::ytd::Ytd::open(&file)?;
    println!("unchanged save identical: {}", ytd.save() == file);
    std::fs::create_dir_all("textures").map_err(|e| e.to_string())?;
    for i in 0..ytd.textures.len() {
        let name = ytd.textures[i].name.clone();
        let (png, dds) = (ytd.png(i)?, ytd.dds(i)?);
        std::fs::write(format!("textures/{name}.png"), &png).map_err(|e| e.to_string())?;
        std::fs::write(format!("textures/{name}.dds"), &dds).map_err(|e| e.to_string())?;
        ytd.replace(i, &png)?;
        ytd.replace(i, &dds)?;
        println!("  {name}: {}x{} {}", ytd.textures[i].width, ytd.textures[i].height, ytd.textures[i].format.name());
    }
    println!("reimporting every texture changed something: {}", ytd.changed);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, path] = &args[..] {
        if ["--shapes", "--sprites", "--scripts", "--ytd"].contains(&flag.as_str()) {
            let check = match flag.as_str() {
                "--shapes" => check_shapes,
                "--sprites" => check_sprites,
                "--ytd" => check_ytd,
                _ => check_scripts,
            };
            if let Err(e) = check(path) {
                println!("FAIL {path}: {e}");
                std::process::exit(1);
            }
            return;
        }
    }
    let mut failed = false;
    for path in &args {
        match round_trip(path) {
            Ok(n) => println!("OK   {path} ({n} bytes)"),
            Err(e) => { failed = true; println!("FAIL {path}: {e}") }
        }
    }
    std::process::exit(i32::from(failed));
}
