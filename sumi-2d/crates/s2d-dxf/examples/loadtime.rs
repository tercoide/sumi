//! Mide el tiempo de leer un dibujo y construir lo que dibuja su Modelo:
//!   cargo run --release -p s2d-dxf --example loadtime -- file.dxf
fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let t = std::time::Instant::now();
    let d = s2d_dxf::read_dxf(std::path::Path::new(&path)).expect("readable").drawing;
    let read = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let model = d.sheets.iter().find(|s| s.is_model).map_or("*Model_Space".to_string(), |s| s.block.clone());
    let shapes = s2d_core::geometry::shapes(&d, &model);
    let points: usize = shapes.strokes.iter().map(|s| s.points.len()).sum();
    let first = t.elapsed().as_secs_f64();
    // otra vez: las fuentes y letras ya están leídas
    let t = std::time::Instant::now();
    s2d_core::geometry::shapes(&d, &model);
    println!(
        "read {read:.2} s, shapes {first:.2} s (again {:.2} s): {} strokes ({points} points), {} fills",
        t.elapsed().as_secs_f64(),
        shapes.strokes.len(),
        shapes.fills.len()
    );
}
