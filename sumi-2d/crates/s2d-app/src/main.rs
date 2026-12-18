//! Aplicación de escritorio sumi-2d (el port de GambasCAD).
//!
//!   sumi-2d [dibujo.dxf | dibujo.gcd] [--window x0 y0 x1 y1] [--sheet nombre]
//!
//! `--window` abre el dibujo mostrando esa caja (unidades del dibujo) en lugar de todo; `--sheet` muestra primero esa
//! hoja (el nombre de un layout de papel).

// Una compilación release en Windows no abre una ventana de consola detrás del programa
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ai;
mod ai_tools;
mod app;
mod autosave;
mod blockui;
mod builders;
mod clipboard;
mod completion;
mod dialogs;
#[cfg(test)]
mod gpubench;
mod help;
mod i18n;
mod icons;
mod dimstyles;
mod dimtool;
mod doc;
#[cfg(test)]
mod flows;
mod errors;
mod infowin;
mod libui;
mod pens;
mod pick;
mod printing;
mod printstyles;
mod textedit;
mod theme;
mod settings;
mod shell;
mod sheetui;
mod tools;

fn main() -> eframe::Result {
    errors::start(settings::Config::load().log_name());
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let window = args.iter().position(|a| a == "--window").and_then(|i| {
        let v: Vec<f64> = args.drain(i..(i + 5).min(args.len())).skip(1).filter_map(|x| x.parse().ok()).collect();
        (v.len() == 4).then(|| (glam::DVec2::new(v[0], v[1]), glam::DVec2::new(v[2], v[3])))
    });
    let sheet = args.iter().position(|a| a == "--sheet").and_then(|i| {
        let v: Vec<String> = args.drain(i..(i + 2).min(args.len())).collect();
        v.get(1).cloned()
    });
    // el Nuevo de otra ventana
    let new = args.iter().position(|a| a == "--new").map(|i| args.remove(i)).is_some();
    let file = args.first().map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]).with_title(format!("sumi-2d {}", env!("SUMI_BUILD_VERSION"))),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "sumi-2d",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            let mut app = app::App::new();
            if let Some(f) = file {
                app.open(&f);
            } else if new {
                app.new_drawing();
            }
            if let Some((lo, hi)) = window {
                app.show_window(lo, hi);
            }
            if let Some(s) = sheet {
                app.show_sheet(&s);
            }
            Ok(Box::new(app))
        }),
    )
}
