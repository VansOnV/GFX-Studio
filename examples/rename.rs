use gfx_studio::Movie;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut m = Movie::open(&std::fs::read(&a[1]).unwrap()).unwrap();
    let preview = m.rename_in_scripts(&a[2], &a[3], false).unwrap();
    println!("found in {} scripts: {:?}", preview.len(), preview);
    m.rename_in_scripts(&a[2], &a[3], true).unwrap();
    let bytes = m.save();
    let mut m2 = Movie::open(&bytes).unwrap();
    println!("old left: {}", m2.rename_in_scripts(&a[2], &a[3], false).unwrap().len());
    println!("new now: {}", m2.rename_in_scripts(&a[3], "zzz_tmp", false).unwrap().len());
    let p = m2.script_paths()[0].clone();
    println!("first script decompiles: {}", m2.script_source(&p).is_ok());
}
