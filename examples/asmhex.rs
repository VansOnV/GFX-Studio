fn main() {
    let t = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    match gfx_studio::pcode::assemble(&t) {
        Ok(b) => { for x in &b { print!("{x:02x}"); } println!(); }
        Err(e) => println!("ERROR {e}"),
    }
}
