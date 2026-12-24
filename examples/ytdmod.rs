//! Makes a modded copy of a .ytd for testing Compare: swaps red and blue in the named texture.
use gfx_studio::{texture, ytd::Ytd};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut y = Ytd::open(&std::fs::read(&a[0]).unwrap()).unwrap();
    let i = y.textures.iter().position(|t| t.name == a[2]).expect("texture name");
    let mut img = texture::read_png(&y.png(i).unwrap()).unwrap();
    for p in img.pixels.iter_mut() {
        p.swap(0, 2);
    }
    y.replace(i, &texture::write_png(&img).unwrap()).unwrap();
    std::fs::write(&a[1], y.save()).unwrap();
}
