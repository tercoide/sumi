//! The Iron profiles tab (`fProfiles`, `SteelProfiles`): the steel catalog by family; a profile goes into the
//! design's sections with the metal material chosen (Cmd SECTION create). Nominal sizes in mm, without root radii
//! or flange slopes, as Gambas: area and inertias come out a little under the makers' tables.

use egui_extras::{Column, TableBuilder};
use sumi_file::model::Section;
use sumi_i18n::{t, tf};

use super::App;

pub const FAMILIES: [&str; 8] = ["IPE", "IPN", "HEA", "HEB", "UPN", "L", "RHS", "CHS"];

/// `SteelProfiles.ShapeOf`
fn shape_of(family: &str) -> &str {
    match family {
        "IPE" | "IPN" | "HEA" | "HEB" => "I",
        "UPN" => "C",
        f => f,
    }
}

/// `SteelProfiles.Rows`: name;H;B;Tw;Tf in mm
fn rows(family: &str) -> Vec<&'static str> {
    let s = match family {
        "IPE" => "80;80;46;3.8;5.2|100;100;55;4.1;5.7|120;120;64;4.4;6.3|140;140;73;4.7;6.9|160;160;82;5;7.4|180;180;91;5.3;8|200;200;100;5.6;8.5|220;220;110;5.9;9.2|240;240;120;6.2;9.8|270;270;135;6.6;10.2|300;300;150;7.1;10.7|330;330;160;7.5;11.5|360;360;170;8;12.7|400;400;180;8.6;13.5|450;450;190;9.4;14.6|500;500;200;10.2;16|550;550;210;11.1;17.2|600;600;220;12;19",
        "IPN" => "80;80;42;3.9;5.9|100;100;50;4.5;6.8|120;120;58;5.1;7.7|140;140;66;5.7;8.6|160;160;74;6.3;9.5|180;180;82;6.9;10.4|200;200;90;7.5;11.3|220;220;98;8.1;12.2|240;240;106;8.7;13.1|260;260;113;9.4;14.1|280;280;119;10.1;15.2|300;300;125;10.8;16.2",
        "HEA" => "100;96;100;5;8|120;114;120;5;8|140;133;140;5.5;8.5|160;152;160;6;9|180;171;180;6;9.5|200;190;200;6.5;10|220;210;220;7;11|240;230;240;7.5;12|260;250;260;7.5;12.5|280;270;280;8;13|300;290;300;8.5;14|320;310;300;9;15.5|340;330;300;9.5;16.5|360;350;300;10;17.5|400;390;300;11;19|450;440;300;11.5;21|500;490;300;12;23",
        "HEB" => "100;100;100;6;10|120;120;120;6.5;11|140;140;140;7;12|160;160;160;8;13|180;180;180;8.5;14|200;200;200;9;15|220;220;220;9.5;16|240;240;240;10;17|260;260;260;10;17.5|280;280;280;10.5;18|300;300;300;11;19|320;320;300;11.5;20.5|340;340;300;12;21.5|360;360;300;12.5;22.5|400;400;300;13.5;24|450;450;300;14;26|500;500;300;14.5;28",
        "UPN" => "80;80;45;6;8|100;100;50;6;8.5|120;120;55;7;9|140;140;60;7;10|160;160;65;7.5;10.5|180;180;70;8;11|200;200;75;8.5;11.5|220;220;80;9;12.5|240;240;85;9.5;13|260;260;90;10;14|280;280;95;10;15|300;300;100;10;16",
        "L" => "40x4;40;40;4;0|50x5;50;50;5;0|60x6;60;60;6;0|70x7;70;70;7;0|80x8;80;80;8;0|90x9;90;90;9;0|100x10;100;100;10;0|120x12;120;120;12;0|150x15;150;150;15;0",
        "RHS" => "40x40x3;40;40;3;0|50x50x3;50;50;3;0|60x60x4;60;60;4;0|80x80x4;80;80;4;0|100x100x5;100;100;5;0|120x120x6;120;120;6;0|150x150x8;150;150;8;0|200x200x10;200;200;10;0|100x50x4;100;50;4;0|120x60x4;120;60;4;0|150x100x5;150;100;5;0|200x100x6;200;100;6;0",
        "CHS" => "48.3x3.2;48.3;48.3;3.2;0|60.3x3.6;60.3;60.3;3.6;0|76.1x4;76.1;76.1;4;0|88.9x4;88.9;88.9;4;0|114.3x5;114.3;114.3;5;0|139.7x6;139.7;139.7;6;0|168.3x6.3;168.3;168.3;6.3;0|219.1x8;219.1;219.1;8;0",
        _ => "",
    };
    s.split('|').filter(|r| !r.is_empty()).collect()
}

/// `SteelProfiles.MakeSection`: a row as a Section, not added to the design.
pub fn make_section(family: &str, row: &str) -> Section {
    let a: Vec<&str> = row.split(';').collect();
    let f = |i: usize| a.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) / 1000.0;
    let mut s: Section = serde_json::from_value(serde_json::json!({"Shape": shape_of(family)})).unwrap();
    s.name = if matches!(family, "L" | "RHS" | "CHS") { format!("{family} {}", a[0]) } else { format!("{family}{}", a[0]) };
    s.shape = shape_of(family).to_string();
    (s.h, s.b, s.tw, s.tf) = (f(1), f(2), f(3), f(4));
    s
}

#[derive(Default)]
pub struct ProfilesUi {
    pub family: usize,
    pub material: String,
}

impl App {
    pub(super) fn profiles_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.doc else { return };
        let metals: Vec<String> = d.project.materials.iter().filter(|m| m.category == "metal").map(|m| m.name.clone()).collect();
        let pu = &mut self.profiles_ui;
        if !metals.contains(&pu.material) {
            pu.material = if metals.iter().any(|m| m == "F24") { "F24".into() } else { metals.first().cloned().unwrap_or_default() };
        }
        ui.horizontal(|ui| {
            ui.label(t("Family"));
            egui::ComboBox::from_id_salt("family").selected_text(FAMILIES[pu.family]).show_ui(ui, |ui| {
                for (k, f) in FAMILIES.iter().enumerate() {
                    ui.selectable_value(&mut pu.family, k, *f);
                }
            });
            ui.label(t("Material"));
            egui::ComboBox::from_id_salt("metal").selected_text(pu.material.clone()).show_ui(ui, |ui| {
                for m in &metals {
                    ui.selectable_value(&mut pu.material, m.clone(), m);
                }
            });
            ui.label(t("Double click a profile to add it to the design's sections."));
        });
        let family = FAMILIES[pu.family];
        let ctx = sumi_geom::Ctx::with_entities(&d.project, &[]);
        let list: Vec<(Section, &str)> = rows(family).into_iter().map(|r| (make_section(family, r), r)).collect();
        let props: Vec<(f64, f64, f64, f64)> = list.iter().map(|(s, _)| super::tabs::section_props(&ctx, s)).collect();
        drop(ctx);
        let have: Vec<bool> = list.iter().map(|(s, _)| d.project.sections.iter().any(|x| x.name == s.name)).collect();
        let headers = ["Profile", "H (mm)", "B (mm)", "Tw (mm)", "Tf (mm)", "Area (cm2)", "Ix (cm4)", "Iy (cm4)", "In design"];
        let mut add = None;
        let room = (ui.available_height() - 10.0).max(80.0);
        TableBuilder::new(ui)
            .id_salt("profiles")
            .max_scroll_height(room)
            .striped(true)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(130.0))
            .columns(Column::initial(85.0), headers.len() - 2)
            .column(Column::remainder())
            .header(22.0, |mut h| {
                for c in headers {
                    h.col(|ui| {
                        ui.strong(t(c));
                    });
                }
            })
            .body(|body| {
                body.rows(20.0, list.len(), |mut row| {
                    let k = row.index();
                    let (s, r) = &list[k];
                    let a: Vec<&str> = r.split(';').collect();
                    let (area, ix, iy, _) = props[k];
                    let cells = [
                        s.name.clone(),
                        a[1].to_string(),
                        a[2].to_string(),
                        a[3].to_string(),
                        if a[4] == "0" { String::new() } else { a[4].to_string() },
                        format!("{:.2}", area * 1e4),
                        format!("{:.1}", ix * 1e8),
                        format!("{:.1}", iy * 1e8),
                        if have[k] { t("Yes").to_string() } else { String::new() },
                    ];
                    for c in cells {
                        row.col(|ui| {
                            ui.add(egui::Label::new(c).selectable(false));
                        });
                    }
                    if row.response().double_clicked() {
                        add = Some(k);
                    }
                });
            });
        if let Some(k) = add {
            let mut s = list[k].0.clone();
            if have[k] {
                self.message = Some(tf("{0} is already in the design", &[&s.name]));
            } else if self.profiles_ui.material.is_empty() {
                self.message = Some(t("Add a metal material first").to_string());
            } else {
                s.material = self.profiles_ui.material.clone();
                self.status = tf("{0} added to the sections", &[&s.name]);
                d.project.sections.push(s);
                d.dirty = true;
            }
        }
    }
}
