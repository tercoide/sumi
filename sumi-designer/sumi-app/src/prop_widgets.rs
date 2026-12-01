//! The Properties panel's editors for what isn't free text: a name from the project's tables (sections, materials,
//! floor types, destinations) chosen from a list, yes / no as a checkbox, and the quick form that adds a
//! rectangular concrete section for a beam or a column and gives it to it.

use sumi_i18n::t;

use crate::doc::Doc;

/// How a field is edited
pub enum Widget {
    Text,
    /// One of these names; `true`: sections, with "New section…" at the end
    Choice(Vec<String>, bool),
    Check,
}

fn names(list: &[serde_json::Value]) -> Vec<String> {
    list.iter().filter_map(|v| v["Name"].as_str().map(String::from)).collect()
}

/// The editor of a data field (`Section`, `Material`, `Hang`...) of a type
pub fn widget_for(d: &Doc, gender: &str, field: &str) -> Widget {
    let p = &d.project;
    match field {
        "Section" if matches!(gender, "BEAM" | "COLUMN") => Widget::Choice(p.sections.iter().map(|s| s.name.clone()).collect(), true),
        "Material" => Widget::Choice(p.materials.iter().map(|m| m.name.clone()).collect(), false),
        "FloorType" => Widget::Choice(names(&p.floor_types), false),
        "Destination" => Widget::Choice(names(&p.destinations), false),
        _ if crate::props::defs(gender).iter().any(|x| x.ty == "bool" && x.slot.strip_prefix("d.") == Some(field)) => Widget::Check,
        _ => Widget::Text,
    }
}

/// The editor of a named property (`section`, `hang`...): its data field's
pub fn widget_for_prop(d: &Doc, gender: &str, name: &str) -> Widget {
    match crate::props::find(gender, name).and_then(|x| x.slot.strip_prefix("d.").map(str::to_string)) {
        Some(field) => widget_for(d, gender, &field),
        None => Widget::Text,
    }
}

/// What the user did with a list or a checkbox
#[derive(Default)]
pub struct Picked {
    /// A value chosen (applied at once)
    pub changed: bool,
    /// "New section…" chosen
    pub new_section: bool,
}

/// A list or a checkbox over the text value `v`; None for a text field (the caller's box)
pub fn edit(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, w: &Widget, v: &mut String) -> Option<Picked> {
    let mut out = Picked::default();
    match w {
        Widget::Text => return None,
        Widget::Check => {
            let mut on = v.trim().parse::<f64>().is_ok_and(|f| f != 0.0);
            if ui.checkbox(&mut on, "").changed() {
                *v = if on { "1" } else { "0" }.to_string();
                out.changed = true;
            }
        }
        Widget::Choice(list, sections) => {
            let shown = if v.is_empty() { t("(none)").to_string() } else { v.clone() };
            egui::ComboBox::from_id_salt(id).selected_text(shown).width(150.0).height(400.0).show_ui(ui, |ui| {
                // what it has, even if the table doesn't (an old file, a name typed by a command)
                if !v.is_empty() && !list.contains(v) {
                    ui.label(egui::RichText::new(v.as_str()).weak());
                }
                for n in list {
                    if ui.selectable_label(n == v, n).clicked() && n != v {
                        *v = n.clone();
                        out.changed = true;
                    }
                }
                if *sections {
                    ui.separator();
                    if ui.selectable_label(false, t("New section…")).clicked() {
                        out.new_section = true;
                    }
                }
            });
        }
    }
    Some(out)
}

/// The quick form for a rectangular section: its width and height in cm (only geometry: the material is the
/// member's own, its `material` property)
pub struct QuickSection {
    pub b: f64,
    pub h: f64,
    /// For a beam (V...), else a column (C...)
    pub beam: bool,
    /// Scrolled into sight once, when it opens
    pub seen: bool,
}

impl QuickSection {
    /// For the selected member, from its section if it is rectangular
    pub fn for_member(d: &Doc, gender: &str, section: &str) -> QuickSection {
        let beam = gender == "BEAM";
        let cur = d.project.sections.iter().find(|s| s.name == section && s.shape == "rect");
        QuickSection {
            b: cur.map(|s| s.b * 100.0).unwrap_or(if beam { 20.0 } else { 30.0 }),
            h: cur.map(|s| s.h * 100.0).unwrap_or(if beam { 50.0 } else { 30.0 }),
            beam,
            seen: false,
        }
    }

    fn dims(&self) -> String {
        let cm = |x: f64| format!("{}", (x * 10.0).round() / 10.0);
        format!("{}{}x{}", if self.beam { "V" } else { "C" }, cm(self.b), cm(self.h))
    }

    /// The section it is: one already in the table with these sizes, else the name a new one takes (`V20x50`, then
    /// `V20x50 (2)` if that name is another's)
    fn resolve(&self, d: &Doc) -> (String, bool) {
        let (b, h) = (self.b / 100.0, self.h / 100.0);
        let same = |s: &sumi_file::model::Section| s.shape == "rect" && (s.b - b).abs() < 1e-6 && (s.h - h).abs() < 1e-6;
        if let Some(s) = d.project.sections.iter().find(|s| same(s)) {
            return (s.name.clone(), false);
        }
        let taken = |n: &str| d.project.sections.iter().any(|s| s.name == n);
        let mut name = self.dims();
        let base = name.clone();
        let mut k = 2;
        while taken(&name) {
            name = format!("{base} ({k})");
            k += 1;
        }
        (name, true)
    }

    /// The form; Some(true) when it is to be used, Some(false) when cancelled
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Doc) -> Option<bool> {
        let mut out = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.strong(t(if self.beam { "New section for beams: rectangular" } else { "New section for columns: rectangular" }));
            egui::Grid::new("quick-section").num_columns(2).show(ui, |ui| {
                ui.label(t("Width (cm)"));
                ui.add(egui::DragValue::new(&mut self.b).speed(1.0).range(5.0..=300.0).max_decimals(1));
                ui.end_row();
                ui.label(t("Height (cm)"));
                ui.add(egui::DragValue::new(&mut self.h).speed(1.0).range(5.0..=300.0).max_decimals(1));
                ui.end_row();
            });
            let (name, new) = self.resolve(d);
            ui.label(egui::RichText::new(if new { sumi_i18n::tf("Adds {0} to the sections", &[&name]) } else { sumi_i18n::tf("{0} is already in the sections: it is used", &[&name]) }).weak());
            ui.horizontal(|ui| {
                if ui.button(t("Use it")).clicked() {
                    out = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    out = Some(false);
                }
            });
        });
        // it opens at the panel's foot: all of it in sight
        if !self.seen {
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            self.seen = true;
        }
        out
    }

    /// Its section, added to the project's table if it is new; its name
    pub fn add(&self, d: &mut Doc) -> String {
        let (name, new) = self.resolve(d);
        if new {
            let mut s: sumi_file::model::Section = serde_json::from_value(serde_json::json!({"Shape": "rect"})).unwrap_or_default();
            s.name = name.clone();
            s.b = self.b / 100.0;
            s.h = self.h / 100.0;
            d.project.sections.push(s);
            d.dirty = true;
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_section_is_reused_or_named_apart() {
        let f = crate::app::test_base_project();
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut d = Doc::from_project(p);
        let n = d.project.sections.len();
        let existing = d.project.sections.iter().find(|s| s.shape == "rect" && s.name.starts_with('V')).cloned().expect("a rect beam section");
        // the same sizes and material: that one, nothing added
        let q = QuickSection { b: existing.b * 100.0, h: existing.h * 100.0, beam: true, seen: false };
        assert_eq!(q.add(&mut d), existing.name);
        assert_eq!(d.project.sections.len(), n);
        // new sizes: V17x43, added once
        let q = QuickSection { b: 17.0, h: 43.0, beam: true, seen: false };
        assert_eq!(q.add(&mut d), "V17x43");
        assert_eq!(q.add(&mut d), "V17x43");
        assert_eq!(d.project.sections.len(), n + 1);
        let s = d.project.sections.last().unwrap();
        assert!((s.b - 0.17).abs() < 1e-9 && (s.h - 0.43).abs() < 1e-9 && s.shape == "rect");
        // the same name taken by other sizes: named apart
        let mut q = QuickSection { b: 17.0, h: 43.0, beam: true, seen: false };
        d.project.sections.last_mut().unwrap().h = 0.44;
        assert_eq!(q.add(&mut d), "V17x43 (2)");
        q.h = 44.0;
        assert_eq!(q.add(&mut d), "V17x43");
    }
}
