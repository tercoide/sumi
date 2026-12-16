//! sumi-e, the Rust port: `sumi-e [project.sumi-proj] [--mode shaded|shadows|hidden|wireframe|xray]
//! [--shot out.png] [--select id,id] [--tab Textures]`. `--shot` saves the first frame of the view and quits (for checks);
//! `--select` selects those entities first, to see the highlight.

// A release build on Windows opens no console window behind the program
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod ai;
mod ai_design;
mod ai_tools;
mod array_tool;
mod audio;
mod assets_tab;
mod draw;
mod errors;
mod edit;
mod materials_tab;
mod nav;
mod commands;
mod polyhaven;
mod prefs;
mod snaps;
mod solid_tools;
mod path;
mod tracer;
mod vr;
mod textures;
mod textures_tab;

use std::path::PathBuf;

fn main() -> eframe::Result {
    // its own texts are English: the shared tabs too
    sumi_i18n::set(sumi_i18n::Lang::En);
    errors::start();
    app::make_starter_textures();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |flag: &str| -> Option<String> {
        let i = args.iter().position(|a| a == flag)?;
        let v = args.get(i + 1).cloned();
        args.drain(i..(i + 2).min(args.len()));
        v
    };
    let mode = take("--mode");
    let shot = take("--shot").map(PathBuf::from);
    let select = take("--select");
    let tab = take("--tab");
    let render = args.iter().position(|a| a == "--render").map(|i| args.remove(i)).is_some();
    let vr = args.iter().position(|a| a == "--vr").map(|i| args.remove(i)).is_some();
    let window = args.iter().position(|a| a == "--window").map(|i| args.remove(i)).is_some();
    let file = args.first().map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1400.0, 900.0]).with_title(format!("sumi-e {}", env!("SUMI_BUILD_VERSION"))),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "sumi-e",
        options,
        Box::new(move |cc| {
            let mut app = app::App::new(cc);
            if let Some(m) = mode.as_deref().and_then(app::mode_named) {
                app.mode = m;
            }
            app.shot = shot;
            app.auto_render = render;
            app.window_mode = window;
            app.set_vr(vr);
            if let Some(f) = file {
                app.open_remembered(&f);
            } else if let Some(b) = app::base_project() {
                app.open(&b);
                app.set_template();
            }
            if let Some(ids) = select {
                app.select_ids(&ids);
            }
            if let Some(t) = tab {
                app.tab_named(&t);
            }
            Ok(Box::new(app))
        }),
    )
}
