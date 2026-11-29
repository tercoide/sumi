//! The Terrain tab (`fTerrain`): the survey's numbers, the settings of the earthworks (auto platform, the platform,
//! the pits' margin, the site's margin, contours, swell), the earthworks, the pits and the points.

use egui_extras::{Column, TableBuilder};
use sumi_file::ElementData;
use sumi_i18n::{t, tf};

use super::App;

fn table(ui: &mut egui::Ui, id: &str, headers: &[&str], rows: &[Vec<String>], height: f32) {
    TableBuilder::new(ui)
        .id_salt(id)
        .max_scroll_height(height)
        .min_scrolled_height(height.min(22.0 * rows.len() as f32 + 4.0))
        .striped(true)
        .resizable(true)
        .auto_shrink([false, true])
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::initial(if headers.len() == 3 { 330.0 } else { 100.0 }))
        .columns(Column::initial(100.0), headers.len().saturating_sub(2))
        .column(Column::remainder())
        .header(22.0, |mut h| {
            for c in headers {
                h.col(|ui| {
                    ui.strong(t(c));
                });
            }
        })
        .body(|body| {
            body.rows(20.0, rows.len(), |mut row| {
                for c in &rows[row.index()] {
                    row.col(|ui| {
                        ui.label(c);
                    });
                }
            });
        });
}

impl App {
    pub(super) fn terrain_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.doc else { return };
        let Some(r) = d.earthworks() else {
            ui.label(t("No terrain yet: import a survey or a grid, add points or take contours from the model"));
            return;
        };
        let mut status = tf(
            "{0} points, {1} triangles, {2} m2; ground from {3} to {4} m",
            &[&r.points.to_string(), &r.triangles.to_string(), &format!("{:.1}", r.area), &format!("{:.2}", r.lowest), &format!("{:.2}", r.highest)],
        );
        if !r.plot.is_empty() && r.plot != "none" {
            status += &tf(", plot {0}", &[&r.plot]);
        }
        ui.label(status);
        // the settings (TERRAIN auto platform margin site_margin contour swell)
        let Some(k) = d.entities().iter().position(|e| e.id == r.terrain) else { return };
        let Some(ElementData::Terrain(mut td)) = d.entities()[k].element() else { return };
        let before = td.clone();
        ui.horizontal(|ui| {
            let mut auto = td.auto != 0;
            if ui.checkbox(&mut auto, t("Platform under the first level's slabs")).changed() {
                td.auto = auto as i64;
            }
            ui.label(t("Platform"));
            let mut p = r.platform.unwrap_or(td.platform);
            if ui.add_enabled(!auto, egui::DragValue::new(&mut p).speed(0.01).fixed_decimals(3).suffix(" m")).changed() {
                td.platform = p;
            }
            for (label, v, tip) in [
                ("Pit margin", &mut td.margin, "Room dug around each footing, m"),
                ("Site margin", &mut td.site_margin, "Around the building, without a plot, m"),
                ("Contours every", &mut td.contour, "m"),
                ("Swell", &mut td.swell, "Loose volume over the solid one, for the haulage"),
            ] {
                ui.label(t(label)).on_hover_text(t(tip));
                ui.add(egui::DragValue::new(v).speed(0.01).fixed_decimals(2).range(0.0..=100.0));
            }
        });
        let haul = tf("Loading and haulage (loose, swell {0})", &[&format!("{:.2}", r.swell)]);
        let mut rows: Vec<(String, f64, &str)> = vec![
            (t("Clearing of the site").into(), r.work_area, "m2"),
            (t("Levelling and setting out").into(), r.footprint, "m2"),
            (t("Cut to the platform").into(), r.cut, "m3"),
            (t("Fill to the platform").into(), r.fill, "m3"),
            (t("Basement excavation").into(), r.basement, "m3"),
            (t("Footing pits").into(), r.pits, "m3"),
            (t("Wall footing trenches").into(), r.trenches, "m3"),
            (t("Backfill around footings").into(), r.backfill, "m3"),
        ];
        if r.surplus >= 0.0 {
            rows.push((t("Surplus earth to carry away").into(), r.surplus, "m3"));
            rows.push((haul, r.haul, "m3"));
        } else {
            rows.push((t("Earth to bring in").into(), -r.surplus, "m3"));
        }
        let earth: Vec<Vec<String>> = rows.into_iter().map(|(a, v, u)| vec![a, format!("{v:.2}"), u.to_string()]).collect();
        let pits: Vec<Vec<String>> = r
            .pit_list
            .iter()
            .map(|p| {
                vec![
                    format!("{}{}", p.footing, if p.trench { format!(" ({})", t("trench")) } else { String::new() }),
                    format!("{:.3}", p.bottom),
                    format!("{:.3}", p.cap),
                    format!("{:.3}", p.volume),
                    format!("{:.3}", p.pad + p.column),
                    format!("{:.3}", p.backfill),
                ]
            })
            .collect();
        let points: Vec<Vec<String>> = r
            .point_list
            .iter()
            .enumerate()
            .map(|(i, p)| vec![i.to_string(), format!("{:.3}", p.x), format!("{:.3}", p.y), format!("{:.3}", p.z)])
            .collect();
        ui.separator();
        ui.strong(t("Earthworks"));
        table(ui, "earth", &["Item", "Quantity", "Unit"], &earth, 260.0);
        for w in &r.warnings {
            ui.colored_label(egui::Color32::from_rgb(230, 170, 60), t(w));
        }
        ui.columns(2, |cols| {
            cols[0].strong(t("Pits"));
            let h = (cols[0].available_height() - 30.0).max(80.0);
            table(&mut cols[0], "pits", &["Footing", "Bottom", "Dug from", "Volume m3", "Footing m3", "Backfill m3"], &pits, h);
            cols[1].strong(t("Survey points"));
            let h = (cols[1].available_height() - 30.0).max(80.0);
            table(&mut cols[1], "points", &["#", "x", "elevation", "z"], &points, h);
        });
        if td != before {
            let Some(d) = &mut self.doc else { return };
            d.entities_mut()[k].set_element(&ElementData::Terrain(td));
            d.dirty = true;
            d.rebuild_all();
            self.scene_dirty = true;
        }
    }
}
