//! Reads each .gcd and prints its counts:  cargo run --release -p s2d-dxf --example gcdsmoke -- file.gcd ...
fn main() {
    for path in std::env::args().skip(1) {
        match s2d_dxf::read_gcd(std::path::Path::new(&path)) {
            Ok(l) => {
                let d = &l.drawing;
                let n: usize = d.blocks.values().map(|b| b.entities.len()).sum();
                println!("{path}\tlayers={} blocks={} sheets={} entities={} warnings={}", d.layers.len(), d.blocks.len(), d.sheets.len(), n, l.warnings.len());
            }
            Err(e) => println!("{path}\tERROR {e}"),
        }
    }
}
