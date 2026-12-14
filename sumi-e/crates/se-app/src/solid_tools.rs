//! Revolve, Sweep and Stretch (`cadRevolve`, `cadSweep`, `cadStretch`): tools on the selection that ask for an axis and
//! an angle, a path, or a cutting plane and how far. The work is `se_core`'s (`Design::revolve`, `sweep`, `stretch`).

use glam::DVec3;
use se_core::Design;

use crate::edit::{trim_num, Editor, Kind};

/// The area of the faces the Area tool has (m²).
pub fn area_total(t: &crate::edit::Tool) -> Option<f64> {
    (!t.faces.is_empty()).then(|| t.faces.iter().map(|f| f.2).sum())
}

pub fn is_solid_tool(k: Kind) -> bool {
    matches!(k, Kind::Revolve | Kind::Sweep | Kind::Stretch | Kind::Trim)
}

/// What the tool asks at its step (after "N elements ->").
pub fn prompt(kind: Kind, stage: u8, angle: f64) -> String {
    match (kind, stage) {
        (Kind::Revolve, 1) => "First point of the axis".into(),
        (Kind::Revolve, 2) => "Second point of the axis [Enter: vertical]".into(),
        (Kind::Revolve, _) => format!("Angle [{}]", trim_num(angle, 3)),
        (Kind::Trim, 1) => "First point of the cut plane".into(),
        (Kind::Trim, 2) => "Second point of the cut plane".into(),
        (Kind::Trim, 3) => "Third point of the plane [Enter: square to the drawing plane]".into(),
        (Kind::Trim, _) => "Click the side to keep [B or Enter: both sides]".into(),
        (Kind::Sweep, _) => "Point at the path: a line or polyline".into(),
        (Kind::Stretch, 1) => "Cut point (the plane is square to the stretch)".into(),
        _ => "Stretch to, or the distance along the way you point (negative shortens)".into(),
    }
}

impl Editor {
    fn solid_done(&mut self, r: Result<String, String>) {
        self.message = match r {
            Ok(m) => m,
            Err(e) => e,
        };
        self.tool = None;
        self.selection.clear();
        self.prompt.clear();
    }

    pub(crate) fn solid_point(&mut self, p: DVec3, definitive: bool, d: &mut Design) {
        let hover = self.hover;
        let sel = self.selection.clone();
        let Some(t) = &mut self.tool else { return };
        match (t.kind, t.stage) {
            (Kind::Trim, 1) if definitive => {
                t.base = Some(p);
                t.stage = 2;
            }
            (Kind::Trim, 2) => {
                let Some(b) = t.base else { return };
                if let Some(n) = (p - b).cross(crate::edit::PLANE_NORMAL).try_normalize() {
                    t.axis = n;
                    if definitive {
                        t.p2 = Some(p);
                        t.stage = 3;
                    }
                }
            }
            (Kind::Trim, 3) => {
                let (Some(b), Some(p2)) = (t.base, t.p2) else { return };
                let n = (p2 - b).cross(p - b).try_normalize().or_else(|| (p2 - b).cross(crate::edit::PLANE_NORMAL).try_normalize());
                if let Some(n) = n {
                    t.axis = n;
                    if definitive {
                        t.stage = 4;
                    }
                }
            }
            (Kind::Trim, 4) if definitive => {
                let (Some(b), n) = (t.base, t.axis) else { return };
                let s = (p - b).dot(n);
                if s.abs() < 1e-9 {
                    self.message = "That point is on the plane: click on one side".into();
                    return;
                }
                let r = d.trim(&mut self.history, &sel, b, n, Some(if s > 0.0 { 1 } else { -1 }));
                self.solid_done(r);
            }
            (Kind::Revolve | Kind::Stretch, 1) if definitive => {
                t.base = Some(p);
                t.stage = 2;
            }
            (Kind::Revolve, 2) => {
                let Some(b) = t.base else { return };
                if let Some(a) = (p - b).try_normalize() {
                    t.axis = a;
                    if definitive {
                        t.angle = 360.0;
                        t.stage = 3;
                    }
                }
            }
            (Kind::Stretch, 2) => {
                let Some(b) = t.base else { return };
                t.p2 = Some(p);
                if definitive {
                    match (p - b).try_normalize() {
                        Some(a) => {
                            let r = d.stretch(&mut self.history, &sel, b, a, b.distance(p)).map(|n| format!("{n} entities stretched"));
                            self.solid_done(r);
                        }
                        None => self.message = "Another point than the cut point".into(),
                    }
                }
            }
            (Kind::Sweep, 1) if definitive => match hover.filter(|i| !sel.contains(i)) {
                Some(path) => {
                    let r = d.sweep(&mut self.history, &sel, path).map(|m| format!("{} meshes made", m.len()));
                    self.solid_done(r);
                }
                None => self.message = "Put the mouse over the path (not one of the selected)".into(),
            },
            _ => {}
        }
    }

    pub(crate) fn solid_enter(&mut self, d: &mut Design) {
        let Some(t) = &mut self.tool else { return };
        match (t.kind, t.stage) {
            (Kind::Revolve, 2) => {
                t.axis = crate::edit::PLANE_NORMAL;
                t.angle = 360.0;
                t.stage = 3;
            }
            (Kind::Trim, 3) => {
                if let (Some(b), Some(p2)) = (t.base, t.p2) {
                    if let Some(n) = (p2 - b).cross(crate::edit::PLANE_NORMAL).try_normalize() {
                        t.axis = n;
                        t.stage = 4;
                    }
                }
            }
            (Kind::Trim, 4) => {
                if let Some(b) = t.base {
                    let (n, sel) = (t.axis, self.selection.clone());
                    let r = d.trim(&mut self.history, &sel, b, n, None);
                    self.solid_done(r);
                }
                return;
            }
            (Kind::Revolve, 3) => {
                let a = t.angle;
                self.solid_value(a, d);
                return;
            }
            _ => {}
        }
        self.show_prompt();
    }

    pub(crate) fn solid_value(&mut self, f: f64, d: &mut Design) {
        let sel = self.selection.clone();
        let Some(t) = &mut self.tool else { return };
        match (t.kind, t.stage, t.base) {
            (Kind::Revolve, 3, Some(b)) => {
                if f == 0.0 || f.abs() > 360.0 {
                    self.message = "The angle must be between -360 and 360, not 0".into();
                    return;
                }
                t.angle = f;
                let axis = t.axis;
                let r = d.revolve(&mut self.history, &sel, b, axis, f).map(|m| format!("{} meshes made", m.len()));
                self.solid_done(r);
            }
            (Kind::Stretch, 2, Some(b)) if f != 0.0 => {
                let a = t.p2.and_then(|q| (q - b).try_normalize()).unwrap_or(crate::edit::PLANE_NORMAL);
                let r = d.stretch(&mut self.history, &sel, b, a, f).map(|n| format!("{n} entities stretched"));
                self.solid_done(r);
            }
            _ => self.message = format!("Bad input: {f}"),
        }
    }
}
