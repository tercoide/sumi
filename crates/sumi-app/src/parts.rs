//! The parts panel (Gambas `fParts`, `designer.PartGroups`): the part layers grouped by discipline
//! (`Structure/Columns`...), the drawn layers, and the storeys; each with its checkbox.

use std::collections::{BTreeMap, HashSet};

use sumi_i18n::t;

use crate::doc::Doc;

/// The order of the disciplines, as in the Gambas panel.
const ORDER: [&str; 9] = [
    "Structure",
    "Calculation",
    "Walling",
    "Plumbing",
    "Electrical",
    "HVAC",
    "Low currents",
    "Site",
    "",
];

#[derive(Default)]
pub struct Visibility {
    pub off_layers: HashSet<String>,
    pub off_storeys: HashSet<usize>,
    pub filter: String,
    /// Groups opened in the panel.
    pub open: HashSet<String>,
}

impl Visibility {
    pub fn from_doc(d: &Doc) -> Visibility {
        let mut v = Visibility::default();
        if let Some(p) = &d.project.parts {
            v.off_layers.extend(p.off.iter().cloned());
            for name in &p.storeys_off {
                if let Some(i) = d.levels.iter().position(|l| &l.name == name) {
                    v.off_storeys.insert(i);
                }
            }
        }
        for l in &d.project.layers {
            if !l.visible || l.frozen {
                v.off_layers.insert(l.name.clone());
            }
        }
        v.open.insert("Structure".into());
        v
    }

    pub fn layer_shown(&self, layer: &str) -> bool {
        !self.off_layers.contains(layer)
    }

    /// Writes the state back into the project's `"parts"` (as `designer.PartsJson`).
    pub fn store(&self, d: &mut Doc) {
        let mut parts = d.project.parts.clone().unwrap_or_default();
        let mut off: Vec<String> = self
            .off_layers
            .iter()
            .filter(|l| l.contains('/'))
            .cloned()
            .collect();
        off.sort();
        parts.off = off;
        let mut so: Vec<String> = self
            .off_storeys
            .iter()
            .filter_map(|&i| d.levels.get(i).map(|l| l.name.clone()))
            .collect();
        so.sort();
        parts.storeys_off = so;
        d.project.parts = Some(parts);
    }
}

/// The layers in use, by discipline: discipline -> [(layer, label)].
fn groups(d: &Doc) -> BTreeMap<usize, (String, Vec<(String, String)>)> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: BTreeMap<usize, (String, Vec<(String, String)>)> = BTreeMap::new();
    let layers = d
        .items
        .iter()
        .map(|i| i.layer.as_str())
        .chain(d.project.layers.iter().map(|l| l.name.as_str()));
    for l in layers {
        if !seen.insert(l) {
            continue;
        }
        let (group, label) = match l.split_once('/') {
            Some((g, p)) => (g.to_string(), p.to_string()),
            None => (String::new(), l.to_string()),
        };
        let k = ORDER
            .iter()
            .position(|o| *o == group)
            .unwrap_or(ORDER.len() - 1);
        let e = out.entry(k).or_insert_with(|| (group.clone(), vec![]));
        if !e.1.iter().any(|x| x.0 == l) {
            e.1.push((l.to_string(), label));
        }
    }
    for g in out.values_mut() {
        g.1.sort_by(|a, b| a.1.cmp(&b.1));
    }
    out
}

/// The panel. True if something was switched.
pub fn panel(ui: &mut egui::Ui, d: &Doc, v: &mut Visibility) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(t("Filter"));
        ui.text_edit_singleline(&mut v.filter);
    });
    let filter = v.filter.to_lowercase();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // the storeys, top down as in a building section
            let open = v.open.contains("#storeys") || !filter.is_empty();
            let r = egui::CollapsingHeader::new(egui::RichText::new(t("Storeys")).strong())
                .open(Some(open))
                .show(ui, |ui| {
                    for (i, l) in d.levels.iter().enumerate().rev() {
                        if !filter.is_empty() && !l.name.to_lowercase().contains(&filter) {
                            continue;
                        }
                        let mut on = !v.off_storeys.contains(&i);
                        if ui
                            .checkbox(&mut on, format!("{}  ({:.2} m)", l.name, l.elevation))
                            .changed()
                        {
                            if on {
                                v.off_storeys.remove(&i);
                            } else {
                                v.off_storeys.insert(i);
                            }
                            changed = true;
                        }
                    }
                });
            if r.header_response.clicked() {
                toggle(&mut v.open, "#storeys");
            }
            for (_, (group, layers)) in groups(d) {
                let title = if group.is_empty() {
                    t("Drawn").to_string()
                } else {
                    t(&group).to_string()
                };
                let shown: Vec<&(String, String)> = layers
                    .iter()
                    .filter(|(l, label)| {
                        filter.is_empty()
                            || t(label).to_lowercase().contains(&filter)
                            || l.to_lowercase().contains(&filter)
                            || title.to_lowercase().contains(&filter)
                    })
                    .collect();
                if shown.is_empty() {
                    continue;
                }
                let on_count = shown.iter().filter(|(l, _)| v.layer_shown(l)).count();
                ui.horizontal(|ui| {
                    // the discipline's checkbox switches all its parts
                    let mut all = on_count == shown.len();
                    let cb = egui::Checkbox::new(&mut all, "")
                        .indeterminate(on_count > 0 && on_count < shown.len());
                    if ui.add(cb).changed() {
                        for (l, _) in &shown {
                            if all {
                                v.off_layers.remove(l);
                            } else {
                                v.off_layers.insert(l.clone());
                            }
                        }
                        changed = true;
                    }
                    let key = format!("g:{group}");
                    let open = v.open.contains(&key) || !filter.is_empty();
                    let arrow = if open { "−" } else { "+" };
                    if ui
                        .add(egui::Button::new(format!("{arrow} {title}")).frame(false))
                        .clicked()
                    {
                        toggle(&mut v.open, &key);
                    }
                });
                let key = format!("g:{group}");
                if v.open.contains(&key) || !filter.is_empty() {
                    ui.indent(&key, |ui| {
                        for (l, label) in shown {
                            let mut on = v.layer_shown(l);
                            let text = if group.is_empty() {
                                label.clone()
                            } else {
                                t(label).to_string()
                            };
                            if ui.checkbox(&mut on, text).changed() {
                                if on {
                                    v.off_layers.remove(l);
                                } else {
                                    v.off_layers.insert(l.clone());
                                }
                                changed = true;
                            }
                        }
                    });
                }
            }
        });
    changed
}

fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_string());
    }
}
