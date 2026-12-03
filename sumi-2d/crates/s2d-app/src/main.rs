//! sumi-2d desktop application (GambasCAD's port).
//!
//!   sumi-2d [drawing.dxf | drawing.gcd] [--window x0 y0 x1 y1]
//!
//! `--window` opens the drawing showing that box (drawing units) instead of all of it.

// A release build on Windows opens no console window behind the program
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

fn main() -> eframe::Result {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let window = args.iter().position(|a| a == "--window").and_then(|i| {
        let v: Vec<f64> = args.drain(i..(i + 5).min(args.len())).skip(1).filter_map(|x| x.parse().ok()).collect();
        (v.len() == 4).then(|| (glam::DVec2::new(v[0], v[1]), glam::DVec2::new(v[2], v[3])))
    });
    let file = args.first().map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]).with_title("sumi-2d"),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "sumi-2d",
        options,
        Box::new(move |_cc| {
            let mut app = app::App::default();
            if let Some(f) = file {
                app.open(&f);
            }
            if let Some((lo, hi)) = window {
                app.show_window(lo, hi);
            }
            Ok(Box::new(app))
        }),
    )
}
