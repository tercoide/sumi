//! The parts panel (Gambas `fParts`, `designer.PartGroups`) as a tree: the storeys (and All storeys, and what is
//! on none), in each its disciplines (Structure, Walling, Electrical...), in each its parts (columns, beams;
//! conduits, outlets...); each with its checkbox and padlock.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

/// Where a part is: on a storey, or on none (the site, the drawn layers).
pub type Scope = Option<usize>;

#[derive(Default)]
pub struct Visibility {
    /// The parts off, per storey: a storey, then a discipline, then a part can be switched.
    pub off: HashMap<Scope, HashSet<String>>,
    /// Locked: drawn and snapped to, never selected (`Layer.Locked`, `PlanView.LockedLevels`)
    pub locked: HashMap<Scope, HashSet<String>>,
    pub filter: String,
    /// Nodes opened in the panel.
    pub open: HashSet<String>,
}

/// The parts in use on each storey (and on none), with the level below on the plans that have one.
pub fn present(d: &Doc) -> BTreeMap<Scope, BTreeSet<String>> {
    let mut out: BTreeMap<Scope, BTreeSet<String>> = BTreeMap::new();
    for i in &d.items {
        let s = i.level.filter(|&l| l < d.levels.len());
        if !out.get(&s).is_some_and(|set| set.contains(&i.layer)) {
            out.entry(s).or_default().insert(i.layer.clone());
        }
    }
    let used: HashSet<&String> = out.values().flatten().collect();
    let drawn: Vec<String> = d.project.layers.iter().map(|l| l.name.clone()).filter(|n| !used.contains(n)).collect();
    if !drawn.is_empty() {
        out.entry(None).or_default().extend(drawn);
    }
    for l in 1..d.levels.len() {
        out.entry(Some(l)).or_default().insert(BELOW.into());
    }
    out
}

const BELOW: &str = "Structure/Level below";

/// `"<storey>|<layer>"` in the file.
fn cell_key(d: &Doc, s: Scope, layer: &str) -> Option<String> {
    match s {
        Some(i) => d.levels.get(i).map(|l| format!("{}|{layer}", l.name)),
        None => Some(format!("|{layer}")),
    }
}

fn parse_cell(d: &Doc, key: &str) -> Option<(Scope, String)> {
    let (st, layer) = key.split_once('|')?;
    let s = if st.is_empty() { None } else { Some(d.levels.iter().position(|l| l.name == st)?) };
    Some((s, layer.to_string()))
}

/// The entities whose part is locked on their storey, as the project keeps it (`parts`, the layers' locks):
/// they are not moved or changed by anything the user does, nor dragged along by what is joined to them
pub fn locked_entities(d: &Doc) -> std::collections::HashSet<usize> {
    let vis = Visibility::from_doc(d);
    if vis.locked.values().all(|s| s.is_empty()) {
        return Default::default();
    }
    d.entities()
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            let level = d.by_entity.get(*i).copied().flatten().and_then(|k| d.items[k].level);
            vis.is_locked(level, &e.layer)
        })
        .map(|(i, _)| i)
        .collect()
}

impl Visibility {
    pub fn from_doc(d: &Doc) -> Visibility {
        let mut v = Visibility::default();
        let all = present(d);
        // a part off everywhere, a storey off whole, a part off on one storey
        let everywhere = |set: &mut HashMap<Scope, HashSet<String>>, layer: &str| {
            for s in all.keys().copied().chain((0..d.levels.len()).map(Some)) {
                set.entry(s).or_default().insert(layer.to_string());
            }
        };
        let (mut off, mut locked) = (HashMap::new(), HashMap::new());
        for l in &d.project.layers {
            if !l.visible || l.frozen {
                everywhere(&mut off, &l.name);
            }
            if l.locked {
                everywhere(&mut locked, &l.name);
            }
        }
        if let Some(p) = &d.project.parts {
            for l in &p.off {
                everywhere(&mut off, l);
            }
            for l in &p.locked {
                everywhere(&mut locked, l);
            }
            let whole = |set: &mut HashMap<Scope, HashSet<String>>, names: &[String]| {
                for name in names {
                    if let Some(i) = d.levels.iter().position(|l| &l.name == name) {
                        set.entry(Some(i)).or_default().extend(all.get(&Some(i)).into_iter().flatten().cloned());
                    }
                }
            };
            whole(&mut off, &p.storeys_off);
            whole(&mut locked, &p.storeys_locked);
            for (keys, set) in [(&p.cells_off, &mut off), (&p.cells_locked, &mut locked)] {
                for (s, layer) in keys.iter().filter_map(|k| parse_cell(d, k)) {
                    set.entry(s).or_default().insert(layer);
                }
            }
        }
        v.off = off;
        v.locked = locked;
        v.open.insert("#all".into());
        v
    }

    pub fn is_off(&self, s: Scope, layer: &str) -> bool {
        self.off.get(&s).is_some_and(|set| set.contains(layer))
    }

    pub fn is_locked(&self, s: Scope, layer: &str) -> bool {
        self.locked.get(&s).is_some_and(|set| set.contains(layer))
    }

    /// Whether an element of that part on that storey is drawn.
    pub fn item_shown(&self, layer: &str, storey: Scope) -> bool {
        !self.is_off(storey, layer)
    }

    /// The level below drawn on that storey's plan.
    pub fn below_shown(&self, storey: usize) -> bool {
        !self.is_off(Some(storey), BELOW)
    }

    /// Whether an element on that layer and storey can be picked (`ScreenSelect.Locked`).
    pub fn pickable(&self, layer: &str, storey: Scope) -> bool {
        !self.is_locked(storey, layer)
    }

    /// Writes the state back into the project's `"parts"` (as `designer.PartsJson`): a part off on every storey
    /// in `off`, a storey with all its parts off in `storeys_off`, the rest one by one in `cells_off`.
    pub fn store(&self, d: &mut Doc) {
        let all = present(d);
        let mut parts = d.project.parts.clone().unwrap_or_default();
        let pack = |set: &HashMap<Scope, HashSet<String>>| -> (Vec<String>, Vec<String>, Vec<String>) {
            let has = |s: Scope, l: &str| set.get(&s).is_some_and(|x| x.contains(l));
            let layers: BTreeSet<&String> = all.values().flatten().collect();
            let global: BTreeSet<String> = layers
                .into_iter()
                .filter(|l| l.contains('/') && all.iter().filter(|(_, x)| x.contains(*l)).all(|(s, _)| has(*s, l)))
                .cloned()
                .collect();
            let storeys: BTreeSet<usize> = all
                .iter()
                .filter_map(|(s, x)| s.filter(|_| !x.is_empty() && x.iter().all(|l| has(*s, l))))
                .collect();
            let mut cells: Vec<String> = set
                .iter()
                .flat_map(|(s, x)| x.iter().map(move |l| (*s, l)))
                .filter(|(s, l)| !global.contains(*l) && !s.is_some_and(|i| storeys.contains(&i)))
                .filter(|(s, l)| all.get(s).is_some_and(|x| x.contains(*l)))
                .filter_map(|(s, l)| cell_key(d, s, l))
                .collect();
            cells.sort();
            let names = storeys.iter().filter_map(|&i| d.levels.get(i).map(|l| l.name.clone())).collect();
            (global.into_iter().collect(), names, cells)
        };
        (parts.off, parts.storeys_off, parts.cells_off) = pack(&self.off);
        (parts.locked, parts.storeys_locked, parts.cells_locked) = pack(&self.locked);
        // the ordinary layers keep their lock in the layer table: locked where they are
        for l in d.project.layers.iter_mut() {
            if !l.name.contains('/') {
                let mut at = all.iter().filter(|(_, x)| x.contains(&l.name)).peekable();
                l.locked = at.peek().is_some() && at.all(|(s, _)| self.is_locked(*s, &l.name));
            }
        }
        d.project.parts = Some(parts);
    }
}

/// A scope's parts by discipline: discipline -> [(layer, label)], in Gambas' order.
fn groups<'a>(layers: impl Iterator<Item = &'a String>) -> BTreeMap<usize, (String, Vec<(String, String)>)> {
    let mut out: BTreeMap<usize, (String, Vec<(String, String)>)> = BTreeMap::new();
    for l in layers {
        let (group, label) = match l.split_once('/') {
            Some((g, p)) => (g.to_string(), p.to_string()),
            None => (String::new(), l.to_string()),
        };
        let k = ORDER.iter().position(|o| *o == group).unwrap_or(ORDER.len() - 1);
        let e = out.entry(k).or_insert_with(|| (group.clone(), vec![]));
        if !e.1.iter().any(|x| &x.0 == l) {
            e.1.push((l.to_string(), label));
        }
    }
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
fn row(ui: &mut egui::Ui, depth: usize, open: Option<bool>, check: Check, icon: Option<&str>, text: &str, locked: Check) -> RowDone {
    let mut done = RowDone::default();
    let fg = ui.visuals().text_color();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.add_space(depth as f32 * 14.0);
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
                ui.add(egui::Image::new(sumi_ui::icons::icon(path)).fit_to_exact_size(egui::vec2(16.0, 16.0)));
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
    let r = ui.add(egui::Image::new(sumi_ui::icons::icon_colored(path, col)).fit_to_exact_size(egui::vec2(16.0, 16.0)).sense(egui::Sense::click()));
    if r.hovered() && locked == Check::Off {
        let strong = ui.visuals().strong_text_color();
        egui::Image::new(sumi_ui::icons::icon_colored(path, strong)).paint_at(ui, r.rect);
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

/// The cells a node stands for: (storey, part).
type Cells = Vec<(Scope, String)>;

/// Switches a node: all off when all are on, else all on.
fn switch(set: &mut HashMap<Scope, HashSet<String>>, cells: &Cells) {
    let all = cells.iter().all(|(s, l)| set.get(s).is_some_and(|x| x.contains(l)));
    for (s, l) in cells {
        let x = set.entry(*s).or_default();
        if all {
            x.remove(l);
        } else {
            x.insert(l.clone());
        }
    }
}

/// The panel (`fParts`): a filter and the tree, storey > discipline > part. "All storeys" switches a part on every
/// storey. True if something was switched.
pub fn panel(ui: &mut egui::Ui, d: &Doc, v: &mut Visibility) -> bool {
    let mut changed = false;
    ui.add(egui::TextEdit::singleline(&mut v.filter).hint_text(t("Enter a filter")).desired_width(f32::INFINITY));
    let filter = v.filter.to_lowercase();
    let matches = |s: &str| filter.is_empty() || s.to_lowercase().contains(&filter);
    let all = present(d);
    // the scopes, top down as in a building section: All storeys, each storey, then what is on none
    let mut scopes: Vec<(String, String, Vec<Scope>)> = vec![("#all".into(), t("All storeys").to_string(), all.keys().copied().collect())];
    for i in (0..d.levels.len()).rev() {
        scopes.push((format!("#s{i}"), d.levels[i].name.clone(), vec![Some(i)]));
    }
    if all.contains_key(&None) {
        scopes.push(("#none".into(), t("On no storey").to_string(), vec![None]));
    }
    egui::ScrollArea::vertical()
        .id_salt("parts")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (key, name, of) in &scopes {
                let layers: BTreeSet<&String> = of.iter().filter_map(|s| all.get(s)).flatten().collect();
                let cells_of = |l: &String| -> Cells {
                    of.iter().filter(|s| all.get(s).is_some_and(|x| x.contains(l))).map(|s| (*s, l.clone())).collect()
                };
                let tree: Vec<(String, String, Vec<(String, String, Cells)>)> = groups(layers.into_iter())
                    .into_values()
                    .map(|(group, parts)| {
                        let title = if group.is_empty() { t("Drawn").to_string() } else { t(&group).to_string() };
                        let parts = parts
                            .into_iter()
                            .map(|(l, label)| {
                                let text = if group.is_empty() { label } else { t(&label).to_string() };
                                let c = cells_of(&l);
                                (l, text, c)
                            })
                            .filter(|(l, text, _)| matches(name) || matches(&title) || matches(text) || matches(l))
                            .collect::<Vec<_>>();
                        (group, title, parts)
                    })
                    .filter(|g| !g.2.is_empty())
                    .collect();
                if tree.is_empty() {
                    continue;
                }
                let every: Cells = tree.iter().flat_map(|g| g.2.iter().flat_map(|p| p.2.iter().cloned())).collect();
                let open = v.open.contains(key) || !filter.is_empty();
                let icon = if key == "#all" { "cad/set-layers.svg" } else { "cad/bim-slab4p.svg" };
                changed |= node(ui, v, 0, Some(open), Some(icon), name, &every, key);
                if !open {
                    continue;
                }
                for (group, title, parts) in &tree {
                    let gkey = format!("{key}/{group}");
                    let gopen = v.open.contains(&gkey) || !filter.is_empty();
                    let cells: Cells = parts.iter().flat_map(|p| p.2.iter().cloned()).collect();
                    changed |= node(ui, v, 1, Some(gopen), None, title, &cells, &gkey);
                    if gopen {
                        for (l, text, cells) in parts {
                            changed |= node(ui, v, 2, None, Some(icon_of(l)), text, cells, "");
                        }
                    }
                }
            }
        });
    changed
}

/// One node of the tree and what clicking it does. True if a checkbox or padlock was switched.
fn node(ui: &mut egui::Ui, v: &mut Visibility, depth: usize, open: Option<bool>, icon: Option<&str>, text: &str, cells: &Cells, key: &str) -> bool {
    let on = cells.iter().filter(|(s, l)| !v.is_off(*s, l)).count();
    let lk = cells.iter().filter(|(s, l)| v.is_locked(*s, l)).count();
    let r = row(ui, depth, open, state(on, cells.len()), icon, text, state(lk, cells.len()));
    if r.arrow {
        toggle(&mut v.open, key);
    }
    if r.check {
        // the checkbox says "on": switch the "off" set the other way
        let all_on = on == cells.len();
        for (s, l) in cells {
            let x = v.off.entry(*s).or_default();
            if all_on {
                x.insert(l.clone());
            } else {
                x.remove(l);
            }
        }
    }
    if r.lock {
        switch(&mut v.locked, cells);
    }
    r.check || r.lock
}

fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part off on one storey, a whole storey off and a part off everywhere come back as they were from the file,
    /// each kept the shortest way (`cells_off`, `storeys_off`, `off`).
    #[test]
    fn storey_parts_are_kept_in_the_project() {
        let f = crate::app::test_base_project();
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut d = Doc::from_project(p);
        let all = present(&d);
        let storeys: Vec<usize> = all.keys().filter_map(|s| *s).filter(|s| all[&Some(*s)].len() > 1).collect();
        assert!(storeys.len() >= 2, "the base project has two storeys with parts");
        // a part also on a third storey (else, off where it is, it is off everywhere)
        let (a, b, part) = storeys
            .iter()
            .flat_map(|&a| storeys.iter().map(move |&b| (a, b)))
            .filter(|(a, b)| a != b)
            .find_map(|(a, b)| {
                let part = all[&Some(a)].iter().find(|l| {
                    l.contains('/') && l.as_str() != BELOW && all.iter().any(|(s, x)| *s != Some(a) && *s != Some(b) && x.contains(*l))
                })?;
                Some((a, b, part.clone()))
            })
            .expect("a part on three storeys");
        let mut v = Visibility::from_doc(&d);
        v.off.entry(Some(a)).or_default().insert(part.clone());
        v.off.entry(Some(b)).or_default().extend(all[&Some(b)].iter().cloned());
        v.store(&mut d);
        let parts = d.project.parts.clone().unwrap();
        assert_eq!(parts.storeys_off, vec![d.levels[b].name.clone()]);
        assert!(parts.cells_off.contains(&format!("{}|{part}", d.levels[a].name)));
        let w = Visibility::from_doc(&d);
        assert!(!w.item_shown(&part, Some(a)));
        assert!(all[&Some(b)].iter().all(|l| !w.item_shown(l, Some(b))));
        // on the other storeys it is still drawn
        assert!(all.iter().filter(|(s, x)| **s != Some(a) && **s != Some(b) && x.contains(&part)).all(|(s, _)| w.item_shown(&part, *s)));
    }
}
