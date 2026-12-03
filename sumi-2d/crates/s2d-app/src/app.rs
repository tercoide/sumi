//! The window: a drawing's Model in the view, the file's name and the cursor's position below.
//!
//! The wheel zooms at the cursor and the middle button pans, as in GambasCAD; a double click of the middle button
//! (or Extents) shows the whole drawing. Until there are tools, the left button pans too.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui;
use glam::DVec2;
use s2d_core::geometry::{self, Stroke};
use s2d_core::Drawing;
use s2d_render::{Renderer, View};

/// The Model's background (GambasCAD's default: black).
const BACKGROUND: [u8; 3] = [0, 0, 0];

#[derive(Default)]
pub struct App {
    doc: Option<Doc>,
    renderer: Option<Renderer>,
    /// The last error or warning, for the status bar
    message: String,
    /// Where the cursor is, in drawing units
    cursor: String,
}

struct Doc {
    path: PathBuf,
    drawing: Drawing,
    strokes: Vec<Stroke>,
    bounds: Option<(DVec2, DVec2)>,
    view: Option<View>,
    /// A box to show instead of the extents when the view first opens
    window: Option<(DVec2, DVec2)>,
    uploaded: bool,
    load_seconds: f64,
}

impl App {
    /// Reads a DXF or GambasCAD .gcd and shows its Model.
    pub fn open(&mut self, path: &Path) {
        let start = Instant::now();
        let gcd = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcd"));
        let loaded = if gcd { s2d_dxf::read_gcd(path) } else { s2d_dxf::read_dxf(path) };
        match loaded {
            Ok(l) => {
                let model = l.drawing.sheets.iter().find(|s| s.is_model).map_or("*Model_Space".to_string(), |s| s.block.clone());
                let strokes = geometry::strokes(&l.drawing, &model);
                let bounds = geometry::bounds(&strokes);
                self.message = l.warnings.first().cloned().unwrap_or_default();
                self.doc = Some(Doc {
                    path: path.to_path_buf(),
                    drawing: l.drawing,
                    strokes,
                    bounds,
                    view: None,
                    window: None,
                    uploaded: false,
                    load_seconds: start.elapsed().as_secs_f64(),
                });
            }
            Err(e) => self.message = format!("{}: {e}", path.display()),
        }
    }

    /// Shows the box `(lo, hi)` of the drawing, once the view knows its size.
    pub fn show_window(&mut self, lo: DVec2, hi: DVec2) {
        if let Some(doc) = self.doc.as_mut() {
            doc.window = Some((lo, hi));
        }
    }

    fn open_dialog(&mut self) {
        let file = rfd::FileDialog::new().add_filter("Drawings", &["dxf", "DXF", "gcd"]).pick_file();
        if let Some(f) = file {
            self.open(&f);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let mut zoom_extents = false;
        egui::Panel::top("tools").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open…").clicked() {
                    self.open_dialog();
                }
                zoom_extents = ui.button("Extents").clicked();
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(doc) = &self.doc {
                    let entities: usize = doc.drawing.blocks.values().map(|b| b.entities.len()).sum();
                    ui.label(doc.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()));
                    ui.separator();
                    ui.label(format!("{entities} entities, {} strokes, read in {:.2} s", doc.strokes.len(), doc.load_seconds));
                    ui.separator();
                }
                ui.label(&self.cursor);
                if !self.message.is_empty() {
                    ui.separator();
                    ui.label(&self.message);
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.view(ui, frame, zoom_extents));
    }
}

impl App {
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame, zoom_extents: bool) {
        let rect = ui.max_rect();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let size = DVec2::new(rect.width() as f64, rect.height() as f64);
        let Some(doc) = self.doc.as_mut() else {
            ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
            return;
        };
        if doc.view.is_none() || zoom_extents || response.double_clicked_by(egui::PointerButton::Middle) {
            let extents = doc.bounds.unwrap_or((DVec2::splat(-10.0), DVec2::splat(10.0)));
            let (lo, hi) = if zoom_extents { extents } else { doc.window.take().unwrap_or(extents) };
            doc.view = Some(View::fit(lo, hi, size));
        }
        let view = doc.view.as_mut().unwrap();
        // pan: the middle button (and the left one until there are tools)
        if response.dragged_by(egui::PointerButton::Middle) || response.dragged_by(egui::PointerButton::Primary) {
            let d = response.drag_delta();
            view.center -= DVec2::new(d.x as f64, -d.y as f64) / view.zoom;
        }
        if let Some(pos) = response.hover_pos() {
            let pixel = DVec2::new((pos.x - rect.min.x) as f64, (pos.y - rect.min.y) as f64);
            // the wheel zooms keeping the point under the cursor where it is
            let scroll = ui.input(|i| i.smooth_scroll_delta.y) as f64;
            if scroll != 0.0 {
                let before = view.to_world(pixel, size);
                view.zoom *= (scroll / 200.0).exp();
                let after = view.to_world(pixel, size);
                view.center += before - after;
            }
            let w = view.to_world(pixel, size);
            self.cursor = format!("{:.4}, {:.4}", w.x, w.y);
        }
        let Some(rs) = frame.wgpu_render_state() else { return };
        let renderer = self.renderer.get_or_insert_with(|| Renderer::new(rs));
        if !doc.uploaded {
            renderer.set_strokes(rs, &doc.strokes);
            doc.uploaded = true;
        }
        let px = ui.ctx().pixels_per_point();
        let size_px = [(rect.width() * px) as u32, (rect.height() * px) as u32];
        // the view in physical pixels
        let mut v = *view;
        v.zoom *= px as f64;
        if let Some(tex) = renderer.draw(rs, &v, size_px, BACKGROUND) {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(tex, rect, uv, egui::Color32::WHITE);
        }
    }
}
