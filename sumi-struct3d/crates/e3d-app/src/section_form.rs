//! The form of one section: pick a shape, type its dimensions and read the static parameters that follow from the
//! formulas (area, torsion constant, inertias, moduli), or type the parameters by hand for a section of any other shape.
//! No CAD program is needed. Opened from the Sections tab to add a section or to edit one.

use e3d_core::shapes::{self, Formulas, Props, SHAPES};
use e3d_core::Section;
use e3d_i18n::{t as tr, tf};
use eframe::egui::{self, Color32, RichText};

/// What the form was asked to do when it closes.
pub enum Done {
    /// A new section.
    Add(Section),
    /// The section at this index, replaced (its handle is kept by the caller).
    Replace(usize, Section),
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Builtin(usize),
    User(usize),
    Manual,
}

pub struct SectionForm {
    open: bool,
    editing: Option<usize>,
    name: String,
    pick: Pick,
    dims: [f64; 6],
    manual: Props,
    user: Vec<Formulas>,
    error: String,
}

impl Default for SectionForm {
    fn default() -> Self {
        SectionForm { open: false, editing: None, name: String::new(), pick: Pick::Builtin(0), dims: [0.0; 6], manual: Props::default(), user: Vec::new(), error: String::new() }
    }
}

/// estru3D's own library of shapes, when the user has one.
fn user_library() -> Vec<Formulas> {
    let Some(home) = std::env::var_os("HOME") else { return Vec::new() };
    let path = std::path::Path::new(&home).join(".estru3d").join("Librerias").join("formulas.estru3d-lib");
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    // the shapes the program already has are not offered twice
    shapes::parse_library(&text).into_iter().filter(|f| !SHAPES.iter().any(|s| s.name.eq_ignore_ascii_case(&f.name))).collect()
}

/// The variables a..f a text uses.
fn letters(f: &Formulas) -> usize {
    let all = [&f.area, &f.ip, &f.iy, &f.iz, &f.wp, &f.wy, &f.wz];
    (0..6).rev().find(|k| all.iter().any(|t| t.to_lowercase().chars().enumerate().any(|(i, c)| c == (b'a' + *k as u8) as char && !t.chars().nth(i.wrapping_sub(1)).is_some_and(|p| p.is_alphabetic()) && !t.chars().nth(i + 1).is_some_and(|n| n.is_alphabetic())))).map_or(1, |k| k + 1)
}

fn length_unit(u: &str) -> &'static str {
    match u.to_lowercase().as_str() {
        "cent" => "cm",
        "inch" => "in",
        "feet" => "ft",
        "mili" => "mm",
        _ => "m",
    }
}

impl SectionForm {
    /// A new section, rectangular to begin with.
    pub fn add(&mut self, taken: &[String]) {
        *self = SectionForm { open: true, user: user_library(), ..Default::default() };
        self.dims[0] = 0.3;
        self.dims[1] = 0.3;
        let mut n = 1;
        while taken.contains(&format!("S{n}")) {
            n += 1;
        }
        self.name = format!("S{n}");
    }

    /// An existing section: the shape it was made from, or the manual form when it was not made from one.
    pub fn edit(&mut self, index: usize, s: &Section) {
        *self = SectionForm { open: true, editing: Some(index), name: s.name.clone(), user: user_library(), ..Default::default() };
        match shapes::of_kind(&s.kind) {
            Some(sh) => {
                self.pick = Pick::Builtin(SHAPES.iter().position(|x| x.name == sh.name).unwrap_or(0));
                self.dims[..sh.params.len()].copy_from_slice(&shapes::dims_of(sh, s));
            }
            None => {
                let user = self.user.iter().position(|f| s.kind == format!("G-{}", f.name));
                match user {
                    Some(k) => {
                        self.pick = Pick::User(k);
                        self.dims = [s.a, s.b, s.c, s.d, s.e, s.f];
                    }
                    None => {
                        self.pick = Pick::Manual;
                        self.manual = Props { area: s.area, ip: s.ip, iy: s.iy, iz: s.iz, wp: s.wp, wy: s.wy, wz: s.wz };
                        self.dims = [s.a, s.b, s.c, s.d, s.e, s.f];
                    }
                }
            }
        }
    }

    /// The properties the form shows now, or why there are none.
    fn current(&self) -> Result<Props, String> {
        match self.pick {
            Pick::Builtin(k) => {
                let sh = &SHAPES[k];
                let v = &self.dims[..sh.params.len()];
                if let Some(why) = (sh.check)(v) {
                    return Err(tr(why).to_string());
                }
                Ok((sh.props)(v))
            }
            Pick::User(k) => self.user[k].props(&self.dims),
            Pick::Manual => Ok(self.manual),
        }
    }

    fn build(&self, original: Option<&Section>) -> Result<Section, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(tr("The section needs a name").into());
        }
        let q = self.current()?;
        if !(q.area > 0.0 && q.iy > 0.0 && q.iz > 0.0 && q.ip > 0.0) {
            return Err(tr("Area, torsion constant and both inertias must be positive: the calculation needs them").into());
        }
        let kind = match self.pick {
            Pick::Builtin(k) => SHAPES[k].kind(),
            Pick::User(k) => format!("G-{}", self.user[k].name),
            Pick::Manual => original.map_or("General".into(), |o| if shapes::of_kind(&o.kind).is_some() { "General".into() } else { o.kind.clone() }),
        };
        Ok(Section { name: name.into(), kind, area: q.area, ip: q.ip, iy: q.iy, iz: q.iz, wp: q.wp, wy: q.wy, wz: q.wz, a: self.dims[0], b: self.dims[1], c: self.dims[2], d: self.dims[3], e: self.dims[4], f: self.dims[5], ..original.cloned().unwrap_or_default() })
    }

    /// Draws the form when it is open; returns what the user decided.
    pub fn show(&mut self, ctx: &egui::Context, sections: &[Section], length: &str) -> Option<Done> {
        if !self.open {
            return None;
        }
        let unit = length_unit(length);
        let mut done = None;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("section_form")).show(ctx, |ui| {
            ui.set_min_width(520.0);
            ui.heading(if self.editing.is_some() { tr("Edit section") } else { tr("New section") });
            ui.horizontal(|ui| {
                ui.label(tr("Name"));
                ui.text_edit_singleline(&mut self.name);
            });
            let label = |p: Pick, user: &[Formulas]| match p {
                Pick::Builtin(k) => tr(SHAPES[k].name).to_string(),
                Pick::User(k) => user[k].name.clone(),
                Pick::Manual => tr("Other shape: parameters typed by hand").to_string(),
            };
            ui.horizontal(|ui| {
                ui.label(tr("Shape"));
                egui::ComboBox::from_id_salt("section_shape").selected_text(label(self.pick, &self.user)).show_ui(ui, |ui| {
                    for k in 0..SHAPES.len() {
                        ui.selectable_value(&mut self.pick, Pick::Builtin(k), tr(SHAPES[k].name));
                    }
                    for k in 0..self.user.len() {
                        ui.selectable_value(&mut self.pick, Pick::User(k), self.user[k].name.clone());
                    }
                    ui.selectable_value(&mut self.pick, Pick::Manual, tr("Other shape: parameters typed by hand"));
                });
            });
            ui.separator();
            match self.pick {
                Pick::Builtin(k) => {
                    for (i, p) in SHAPES[k].params.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{} — {}", p.symbol, tr(p.label)));
                            ui.add(egui::DragValue::new(&mut self.dims[i]).speed(0.005).max_decimals(6));
                            ui.label(unit);
                        });
                    }
                }
                Pick::User(k) => {
                    for i in 0..letters(&self.user[k]) {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}", (b'a' + i as u8) as char));
                            ui.add(egui::DragValue::new(&mut self.dims[i]).speed(0.005).max_decimals(6));
                            ui.label(unit);
                        });
                    }
                }
                Pick::Manual => {
                    ui.label(RichText::new(tr("Each value in the units of the model: lengths in the length unit, areas in its square, inertias in its fourth power.")).weak().small());
                    for (name, v) in [("Area", &mut self.manual.area), ("Ip", &mut self.manual.ip), ("Iy", &mut self.manual.iy), ("Iz", &mut self.manual.iz), ("Wp", &mut self.manual.wp), ("Wy", &mut self.manual.wy), ("Wz", &mut self.manual.wz)] {
                        ui.horizontal(|ui| {
                            ui.label(name);
                            ui.add(egui::DragValue::new(v).speed(0.0001).max_decimals(10));
                        });
                    }
                }
            }
            if self.pick != Pick::Manual {
                ui.separator();
                match self.current() {
                    Ok(q) => {
                        egui::Grid::new("section_props").num_columns(4).show(ui, |ui| {
                            ui.label(format!("{} ({unit}²)", tr("Area")));
                            ui.monospace(format!("{:.6e}", q.area));
                            ui.label(format!("Ip ({unit}⁴)"));
                            ui.monospace(format!("{:.6e}", q.ip));
                            ui.end_row();
                            ui.label(format!("Iy ({unit}⁴)"));
                            ui.monospace(format!("{:.6e}", q.iy));
                            ui.label(format!("Iz ({unit}⁴)"));
                            ui.monospace(format!("{:.6e}", q.iz));
                            ui.end_row();
                            ui.label(format!("Wy ({unit}³)"));
                            ui.monospace(format!("{:.6e}", q.wy));
                            ui.label(format!("Wz ({unit}³)"));
                            ui.monospace(format!("{:.6e}", q.wz));
                            ui.end_row();
                        });
                        ui.label(RichText::new(tr("Bars along x: Iz is the inertia of bending in the vertical plane (strong for a beam taller than wide); Iy of bending in the horizontal one.")).weak().small());
                    }
                    Err(e) => {
                        ui.colored_label(Color32::LIGHT_RED, e);
                    }
                }
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &self.error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let other = |me: Option<usize>| sections.iter().enumerate().any(|(i, s)| Some(i) != me && s.name == self.name.trim());
                if ui.button(if self.editing.is_some() { tr("Save changes") } else { tr("Add section") }).clicked() {
                    if other(self.editing) {
                        self.error = tf("a section named {0} already exists", &[&self.name.trim()]);
                    } else {
                        match self.build(self.editing.and_then(|i| sections.get(i))) {
                            Ok(s) => {
                                done = Some(match self.editing {
                                    Some(i) => Done::Replace(i, s),
                                    None => Done::Add(s),
                                });
                                close = true;
                            }
                            Err(e) => self.error = e,
                        }
                    }
                }
                if ui.button(tr("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.open = false;
        }
        done
    }
}
