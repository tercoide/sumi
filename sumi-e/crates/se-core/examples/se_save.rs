//! Reads a sumi-e project as sumi-e does and saves it: `se_save in.sumi-proj out.sumi-proj` (what the Gambas
//! oracle's `--roundtrip` does). The materials library is sumi-e's (`~/.config/sumi-e/materials.json`) if there.
use std::path::{Path, PathBuf};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let lib_file = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/sumi-e/materials.json"));
    let lib = sumi_file::library::load(lib_file.as_deref());
    let d = se_core::Design::load(Path::new(&a[1]), &lib).unwrap();
    d.save(Path::new(&a[2])).unwrap();
    println!("version {} -> {}, dropped BIM {}", d.info.version, sumi_file::sumie::VERSION, d.info.dropped_bim);
}
