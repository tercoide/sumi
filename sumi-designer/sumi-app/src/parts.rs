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
    /// Locked: drawn and snapped to, never selected (`Layer.Locked`, `PlanView.LockedLevels`)
    pub locked_layers: HashSet<String>,
    pub locked_storeys: HashSet<usize>,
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
            v.locked_layers.extend(p.locked.iter().cloned());
            for name in &p.storeys_locked {
                if let Some(i) = d.levels.iter().position(|l| &l.name == name) {
                    v.locked_storeys.insert(i);
                }
            }
        }
        for l in &d.project.layers {
            if !l.visible || l.frozen {
                v.off_layers.insert(l.name.clone());
            }
            if l.locked {
                v.locked_layers.insert(l.name.clone());
            }
        }
        v.open.insert("Structure".into());
        v
    }

    pub fn layer_shown(&self, layer: &str) -> bool {
        !self.off_layers.contains(layer)
    }

    /// Whether an element on that layer and storey can be picked (`ScreenSelect.Locked`).
    pub fn pickable(&self, layer: &str, storey: Option<usize>) -> bool {
        !self.locked_layers.contains(layer) && !storey.is_some_and(|l| self.locked_storeys.contains(&l))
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
        let mut lk: Vec<String> = self.locked_layers.iter().filter(|l| l.contains('/')).cloned().collect();
        lk.sort();
        parts.locked = lk;
        let mut sl: Vec<String> = self.locked_storeys.iter().filter_map(|&i| d.levels.get(i).map(|l| l.name.clone())).collect();
        sl.sort();
        parts.storeys_locked = sl;
        // the ordinary layers keep theirs in the layer table
        for l in d.project.layers.iter_mut() {
            if !l.name.contains('/') {
                l.locked = self.locked_layers.contains(&l.name);
            }
        }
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
    // in Gambas' order (designer.PartGroups); the drawn layers by name
    for g in out.values_mut() {
        let order = PART_ORDER.iter().find(|p| p[0] == g.0).map(|p| &p[1..]).unwrap_or(&[]);
        g.1.sort_by_key(|(_, label)| (order.iter().position(|o| o == label).unwrap_or(usize::MAX), label.clone()));
    }
    out
}

/// `designer.PartGroups`: each discipline and its parts, in the panel's order.
const PART_ORDER: &[&[&str]] = &[
    &["Structure", "Columns", "Shear walls", "Beams", "Slabs", "Stairs", "Lifts", "Foundation", "Nodes", "Level below"],
    &["Calculation", "Bars and nodes"],
    &["Walling", "Floors", "Steel frame", "Bricks", "Panels", "Insulation", "Plaster", "Painting"],
    &["Plumbing", "Water", "Piping", "Fixtures", "Equipment", "Ducts", "Sewage"],
    &["Electrical", "Power", "Lighting", "Boxes", "Boards", "Conduits", "Shafts"],
    &["HVAC", "Outdoor units", "Indoor units", "Air", "Lines", "Ducts"],
    &["Low currents", "Alarm", "Fire", "CCTV", "Data", "Intercom", "TV", "Audio", "Access", "Automation", "Boxes", "Conduits"],
    &["Site", "Terrain", "Contours", "Cut and fill", "Pits"],
];

/// A part's icon (`fParts.IconOf`): its tool's, a wall's for the other walling parts, the layers' for the rest.
fn icon_of(key: &str) -> &'static str {
    match key {
        "Structure/Columns" => "cad/bim-column.svg",
        "Structure/Beams" => "cad/bim-beam.svg",
        "Structure/Slabs" | "Walling/Floors" => "cad/bim-slab4p.svg",
        "Structure/Foundation" => "cad/bim-footing.svg",
        "Structure/Stairs" => "cad/bim-stair.svg",
        "Structure/Shear walls" => "cad/bim-shearwall.svg",
        "Structure/Lifts" => "cad/bim-lift.svg",
        "Structure/Nodes" => "cad/draw-point.svg",
        "Structure/Level below" | "Calculation/Bars and nodes" => "cad/snap-node.svg",
        "Walling/Painting" => "cad/finish-paint.svg",
        "Plumbing/Fixtures" => "cad/plumb-fixture.svg",
        "Plumbing/Equipment" => "cad/plumb-tank.svg",
        "Plumbing/Ducts" => "cad/plumb-duct.svg",
        "Plumbing/Sewage" => "cad/plumb-sewage.svg",
        "Plumbing/Water" | "Plumbing/Piping" => "cad/plumb-pipe.svg",
        "Electrical/Power" => "cad/elec-outlet.svg",
        "Electrical/Lighting" => "cad/elec-light.svg",
        "Electrical/Boxes" => "cad/elec-box.svg",
        "Electrical/Boards" => "cad/elec-board.svg",
        "Electrical/Conduits" => "cad/elec-conduit.svg",
        "Electrical/Shafts" => "cad/elec-shaft.svg",
        "HVAC/Outdoor units" => "cad/hvac-outdoor.svg",
        "HVAC/Indoor units" => "cad/hvac-indoor.svg",
        "HVAC/Air" => "cad/hvac-air.svg",
        "HVAC/Lines" => "cad/hvac-line.svg",
        "HVAC/Ducts" => "cad/hvac-airduct.svg",
        "Low currents/Alarm" => "cad/low-alarm.svg",
        "Low currents/Fire" => "cad/low-fire.svg",
        "Low currents/CCTV" => "cad/low-cctv.svg",
        "Low currents/Data" => "cad/low-data.svg",
        "Low currents/Intercom" => "cad/low-intercom.svg",
        "Low currents/TV" => "cad/low-tv.svg",
        "Low currents/Audio" => "cad/low-audio.svg",
        "Low currents/Access" => "cad/low-access.svg",
        "Low currents/Automation" => "cad/low-automation.svg",
        "Low currents/Boxes" => "cad/low-box.svg",
        "Low currents/Conduits" => "cad/low-conduit.svg",
        "Site/Terrain" | "Site/Contours" | "Site/Cut and fill" => "cad/site-terrain.svg",
        "Site/Pits" => "cad/site-pit.svg",
        k if k.starts_with("Walling/") => "cad/bim-wallcolumn.svg",
        _ => "cad/set-layers.svg",
    }
}

/// What a row's checkbox is: on, off or some (a group with some of its parts on).
#[derive(Clone, Copy, PartialEq)]
enum Check {
    On,
    Off,
    Some,
}

/// What was done on a row.
#[derive(Default)]
struct RowDone {
    arrow: bool,
    check: bool,
    lock: bool,
}

/// One row as `fParts.AddRow` makes it: indent (parts) or arrow (groups), checkbox, icon (a folder for groups),
/// the name (groups bold) and the padlock on the right.
fn row(ui: &mut egui::Ui, open: Option<bool>, check: Check, icon: Option<&str>, text: &str, locked: Check) -> RowDone {
    let mut done = RowDone::default();
    let fg = ui.visuals().text_color();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (r, resp) = ui.allocate_exact_size(egui::vec2(14.0, 18.0), egui::Sense::click());
        match open {
            Some(o) => {
                // the arrow: down when open
                let c = r.center();
                let pts = if o {
                    vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)]
                } else {
                    vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(3.0, 0.0), c + egui::vec2(-2.0, 4.0)]
                };
                ui.painter().add(egui::Shape::convex_polygon(pts, fg, egui::Stroke::NONE));
                done.arrow |= resp.clicked();
            }
            None => {
                ui.add_space(8.0);
            }
        }
        // the checkbox: orange with a white tick (Gambas' theme)
        let (r, resp) = ui.allocate_exact_size(egui::vec2(16.0, 18.0), egui::Sense::click());
        let b = egui::Rect::from_center_size(r.center(), egui::vec2(14.0, 14.0));
        let p = ui.painter();
        if check == Check::Off {
            p.rect(b, 2.0, egui::Color32::from_gray(30), egui::Stroke::new(1.0, egui::Color32::from_gray(110)), egui::StrokeKind::Inside);
        } else {
            p.rect_filled(b, 2.0, crate::app::ORANGE);
            let w = egui::Stroke::new(1.8, egui::Color32::WHITE);
            if check == Check::On {
                p.line_segment([b.left_center() + egui::vec2(3.0, 0.0), b.center_bottom() + egui::vec2(-1.0, -3.5)], w);
                p.line_segment([b.center_bottom() + egui::vec2(-1.0, -3.5), b.right_top() + egui::vec2(-3.0, 3.5)], w);
            } else {
                p.line_segment([b.left_center() + egui::vec2(3.5, 0.0), b.right_center() + egui::vec2(-3.5, 0.0)], w);
            }
        }
        done.check |= resp.clicked();
        // the icon: the part's, or a folder
        match icon {
            Some(path) => {
                ui.add(egui::Image::new(crate::icons::icon(path)).fit_to_exact_size(egui::vec2(16.0, 16.0)));
            }
            None => {
                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 18.0), egui::Sense::hover());
                let c = r.center();
                let tab = egui::Rect::from_min_max(c + egui::vec2(-7.0, -6.0), c + egui::vec2(-1.0, -3.0));
                let body = egui::Rect::from_min_max(c + egui::vec2(-7.0, -4.0), c + egui::vec2(7.0, 6.0));
                ui.painter().rect_filled(tab, 1.0, crate::app::ORANGE);
                ui.painter().rect_filled(body, 1.5, crate::app::ORANGE);
            }
        }
        let label = if open.is_some() {
            egui::RichText::new(text).strong()
        } else {
            egui::RichText::new(text)
        };
        let l = ui.add(egui::Label::new(label).sense(egui::Sense::click()));
        done.arrow |= open.is_some() && l.double_clicked();
        done.check |= open.is_none() && l.clicked();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = padlock(ui, locked)
                .on_hover_text(t("Lock: it is seen and snapped to, but not selected, so tools work on the rest"));
            done.lock |= r.clicked();
        });
    });
    done
}

/// The padlock (an SVG coloured from the theme, so it shows on light and dark): closed and orange when locked,
/// closed and half orange when only some are, open in the text's colour when not; brighter under the mouse.
fn padlock(ui: &mut egui::Ui, locked: Check) -> egui::Response {
    let v = ui.visuals();
    let (path, col) = match locked {
        Check::On => ("ui/padlock-closed.svg", crate::app::ORANGE),
        Check::Some => ("ui/padlock-closed.svg", crate::app::ORANGE.lerp_to_gamma(v.text_color(), 0.5)),
        Check::Off => ("ui/padlock-open.svg", v.text_color()),
    };
    let r = ui.add(egui::Image::new(crate::icons::icon_colored(path, col)).fit_to_exact_size(egui::vec2(16.0, 16.0)).sense(egui::Sense::click()));
    if r.hovered() && locked == Check::Off {
        let strong = ui.visuals().strong_text_color();
        egui::Image::new(crate::icons::icon_colored(path, strong)).paint_at(ui, r.rect);
    }
    r
}

fn state(on: usize, of: usize) -> Check {
    if on == 0 {
        Check::Off
    } else if on == of {
        Check::On
    } else {
        Check::Some
    }
}

/// The panel (`fParts`): a filter, the storeys and each discipline's parts, the drawn layers last. True if
/// something was switched.
pub fn panel(ui: &mut egui::Ui, d: &Doc, v: &mut Visibility) -> bool {
    let mut changed = false;
    ui.add(egui::TextEdit::singleline(&mut v.filter).hint_text(t("Enter a filter")).desired_width(f32::INFINITY));
    let filter = v.filter.to_lowercase();
    let matches = |s: &str| filter.is_empty() || s.to_lowercase().contains(&filter);
    egui::ScrollArea::vertical()
        .id_salt("parts")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // the storeys, top down as in a building section
            let storeys: Vec<usize> = (0..d.levels.len()).rev().filter(|&i| matches(&d.levels[i].name)).collect();
            if !storeys.is_empty() {
                let open = v.open.contains("#storeys") || !filter.is_empty();
                let on = storeys.iter().filter(|i| !v.off_storeys.contains(i)).count();
                let lk = storeys.iter().filter(|i| v.locked_storeys.contains(i)).count();
                let r = row(ui, Some(open), state(on, storeys.len()), None, t("Storeys"), state(lk, storeys.len()));
                if r.arrow {
                    toggle(&mut v.open, "#storeys");
                }
                if r.lock {
                    let all = lk == storeys.len();
                    for &i in &storeys {
                        if all {
                            v.locked_storeys.remove(&i);
                        } else {
                            v.locked_storeys.insert(i);
                        }
                    }
                    changed = true;
                }
                if r.check {
                    let all_on = on == storeys.len();
                    for &i in &storeys {
                        if all_on {
                            v.off_storeys.insert(i);
                        } else {
                            v.off_storeys.remove(&i);
                        }
                    }
                    changed = true;
                }
                if open {
                    for &i in &storeys {
                        let on = !v.off_storeys.contains(&i);
                        let lk = if v.locked_storeys.contains(&i) { Check::On } else { Check::Off };
                        let r = row(ui, None, if on { Check::On } else { Check::Off }, Some("cad/bim-slab4p.svg"), &d.levels[i].name, lk);
                        if r.lock {
                            if lk == Check::On {
                                v.locked_storeys.remove(&i);
                            } else {
                                v.locked_storeys.insert(i);
                            }
                            changed = true;
                        }
                        if r.check {
                            if on {
                                v.off_storeys.insert(i);
                            } else {
                                v.off_storeys.remove(&i);
                            }
                            changed = true;
                        }
                    }
                }
            }
            for (_, (group, layers)) in groups(d) {
                let title = if group.is_empty() { t("Drawn").to_string() } else { t(&group).to_string() };
                let shown: Vec<&(String, String)> = layers
                    .iter()
                    .filter(|(l, label)| matches(t(label)) || matches(l) || matches(&title))
                    .collect();
                if shown.is_empty() {
                    continue;
                }
                let key = format!("g:{group}");
                let open = v.open.contains(&key) || !filter.is_empty();
                let on = shown.iter().filter(|(l, _)| v.layer_shown(l)).count();
                // the discipline's checkbox switches all its parts
                let lk = shown.iter().filter(|(l, _)| v.locked_layers.contains(l)).count();
                let r = row(ui, Some(open), state(on, shown.len()), None, &title, state(lk, shown.len()));
                if r.arrow {
                    toggle(&mut v.open, &key);
                }
                if r.lock {
                    let all = lk == shown.len();
                    for (l, _) in &shown {
                        if all {
                            v.locked_layers.remove(l);
                        } else {
                            v.locked_layers.insert(l.clone());
                        }
                    }
                    changed = true;
                }
                if r.check {
                    let all_on = on == shown.len();
                    for (l, _) in &shown {
                        if all_on {
                            v.off_layers.insert(l.clone());
                        } else {
                            v.off_layers.remove(l);
                        }
                    }
                    changed = true;
                }
                if open {
                    for (l, label) in shown {
                        let on = v.layer_shown(l);
                        let text = if group.is_empty() { label.clone() } else { t(label).to_string() };
                        let lk = if v.locked_layers.contains(l) { Check::On } else { Check::Off };
                        let r = row(ui, None, if on { Check::On } else { Check::Off }, Some(icon_of(l)), &text, lk);
                        if r.lock {
                            if lk == Check::On {
                                v.locked_layers.remove(l);
                            } else {
                                v.locked_layers.insert(l.clone());
                            }
                            changed = true;
                        }
                        if r.check {
                            if on {
                                v.off_layers.insert(l.clone());
                            } else {
                                v.off_layers.remove(l);
                            }
                            changed = true;
                        }
                    }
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
