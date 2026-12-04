//! Reads a sumi-e project and writes it again with sumi-e's version line: `sumie_save in.sumi-proj out.sumi-proj`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (p, info) = sumi_file::sumie::load(std::path::Path::new(&a[1])).unwrap();
    sumi_file::sumie::save(std::path::Path::new(&a[2]), &p).unwrap();
    println!("version {} -> {}, dropped BIM {}", info.version, sumi_file::sumie::VERSION, info.dropped_bim);
}
