use gfx_studio::{texture, ytd::Ytd};
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let mut y = Ytd::open(&std::fs::read(&path).unwrap()).unwrap();
    let i = y.textures.iter().position(|t| t.name == "sonar_sweep").unwrap();
    let img = texture::Image { width: 100, height: 50, pixels: vec![[255, 0, 0, 255]; 5000] };
    let png = texture::write_png(&img).unwrap();
    let scaled = y.replace_fitted(i, &png).unwrap();
    let out = y.save();
    let back = Ytd::open(&out).unwrap();
    let p = texture::read_png(&back.png(i).unwrap()).unwrap();
    let c = p.pixels[p.width * 128 + 128];
    println!("scaled={scaled} size={}x{} centre={c:?} same_len={}", p.width, p.height, out.len() == std::fs::read(&path).unwrap().len());
}
