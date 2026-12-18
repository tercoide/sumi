//! Lee un DXF (o .gcd) y lo vuelve a escribir como DXF:
//!   cargo run --release -p s2d-dxf --example roundtrip -- in.dxf out.dxf
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, output) = (std::path::Path::new(&args[0]), std::path::Path::new(&args[1]));
    let loaded = if input.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcd")) {
        s2d_dxf::read_gcd(input)
    } else {
        s2d_dxf::read_dxf(input)
    }
    .expect("readable");
    s2d_dxf::write_dxf(output, &loaded.drawing).expect("writable");
}
