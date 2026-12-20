use gfx_studio::ytd::Ytd;
fn main(){let a:Vec<String>=std::env::args().collect();let y=Ytd::open(&std::fs::read(&a[1]).unwrap()).unwrap();
std::fs::create_dir_all(&a[2]).unwrap();
for (i,t) in y.textures.iter().enumerate(){ if let Ok(p)=y.png(i){std::fs::write(format!("{}/{}.png",a[2],t.name),p).unwrap();} println!("{} {}x{}",t.name,t.width,t.height);} }
