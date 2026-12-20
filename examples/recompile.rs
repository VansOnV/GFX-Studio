//! Decompiles every script, compiles the source again, and checks that decompiling the result gives the same source.
use gfx_studio::{compile, decompile, pcode, Movie, Tag};

fn walk(tags: &mut [Tag], path: &str, stats: &mut (usize, usize, usize), dir: &str) {
    for (i, t) in tags.iter_mut().enumerate() {
        let p = if path.is_empty() { i.to_string() } else { format!("{path}.{i}") };
        walk(&mut t.children, &p, stats, dir);
        if t.code != 12 && t.code != 59 { continue; }
        let skip = if t.code == 59 { 2 } else { 0 };
        let src = match decompile::source(&t.body[skip..]) { Ok(s) => s, Err(e) => { println!("{p}: decompile failed {e}"); continue } };
        stats.0 += 1;
        let result = compile::compile(&src).and_then(|text| pcode::assemble(&text).map_err(|e| format!("assemble: {e}")).map(|c| (text, c)));
        match result {
            Err(e) => { stats.1 += 1; println!("{p}: {e}"); }
            Ok((text, code)) => {
                let mut body = t.body[..skip].to_vec();
                body.extend(&code);
                t.body = body;
                let again = decompile::source(&code).unwrap_or_else(|e| format!("decompile failed: {e}"));
                if again != src {
                    stats.2 += 1;
                    std::fs::write(format!("{dir}/{p}.a.as"), &src).unwrap();
                    std::fs::write(format!("{dir}/{p}.b.as"), &again).unwrap();
                    std::fs::write(format!("{dir}/{p}.p"), &text).unwrap();
                    println!("{p}: differs");
                }
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::create_dir_all(&a[2]).unwrap();
    let mut m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    let mut stats = (0, 0, 0);
    walk(&mut m.tags, "", &mut stats, &a[2]);
    m.tags.iter_mut().for_each(|_| ());
    std::fs::write(&a[3], m.save()).unwrap();
    println!("{} scripts, {} failed to compile, {} came back different", stats.0, stats.1, stats.2);
}
