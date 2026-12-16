//! sumi-designer, the Rust port: `sumi-designer [project]`.
//! Options: `--plan <n>` opens in the n-th plan (bottom up, from 0), `--view top|front|back|left|right|iso`
//! sets the 3D view, `--mode shaded|wireframe|xray`, `--focus Electrical` (one installation solid, the rest see-through), `--eye x,y,z --at x,y,z` (a point of view), `--en` / `--es` the language (else `SUMI_LANG`, Spanish by default).

// A release build on Windows opens no console window behind the program
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
// the 3D view and its cameras: shared with sumi-e
use sumi_render::{camera, render};
mod doc;
mod parts;
mod structure;
mod structural;
mod floors;
mod copies;
mod route;
mod pipes;
mod installs;
mod elements_sync;
mod glb;
mod checks;
mod loads;
mod props;
mod prop_widgets;
mod props_table;
mod ai_tools;
mod tools;
mod snaps;

use std::path::PathBuf;

fn main() -> eframe::Result {
    sumi_i18n::init_from_env();
    app::errors::start();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |flag: &str| -> Option<String> {
        let i = args.iter().position(|a| a == flag)?;
        if i + 1 < args.len() && !args[i + 1].starts_with("--") {
            let v = args[i + 1].clone();
            args.drain(i..i + 2);
            Some(v)
        } else {
            args.remove(i);
            Some(String::new())
        }
    };
    let plan = take("--plan").and_then(|v| v.parse::<usize>().ok());
    let view = take("--view");
    let mode = take("--mode");
    let focus = take("--focus");
    let eye = take("--eye");
    let at = take("--at");
    let shot = take("--shot").filter(|s| !s.is_empty());
    if take("--en").is_some() {
        sumi_i18n::set(sumi_i18n::Lang::En);
    }
    if take("--es").is_some() {
        sumi_i18n::set(sumi_i18n::Lang::Es);
    }
    let file = args.first().map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1400.0, 900.0])
            .with_title(format!("sumi-designer {}", env!("SUMI_BUILD_VERSION"))),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "sumi-designer",
        options,
        Box::new(move |cc| {
            let mut app = app::App::new(cc);
            app.shot = shot.map(|s| (PathBuf::from(s), 0));
            if let Some(f) = file {
                app.open(&f);
            }
            if let Some(p) = plan {
                app.show_plan(p);
            }
            if let Some(v) = view {
                app.standard_view(&v);
            }
            if let Some(m) = mode {
                app.set_mode(&m);
            }
            if let Some(f) = focus {
                app.set_focus(&f);
            }
            // a point of view: --eye x,y,z [--at x,y,z]
            let v3 = |s: &str| -> Option<glam::DVec3> {
                let v: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                (v.len() == 3).then(|| glam::DVec3::new(v[0], v[1], v[2]))
            };
            if let Some(e) = eye.as_deref().and_then(v3) {
                app.look_from(e, at.as_deref().and_then(v3).unwrap_or(e + glam::DVec3::NEG_Z));
            }
            Ok(Box::new(app))
        }),
    )
}
