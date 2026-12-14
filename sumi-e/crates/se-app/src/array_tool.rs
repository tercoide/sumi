//! The Array tool (`cadArray`): copies of the selection, rectangular (counts along X, Y, Z and a spacing typed or
//! given by two points) or polar (a centre, an axis, a number and an angle, the items turning or not). The array
//! along a path (a curve clicked, the number of items, the distance, whether they turn with it). The tool is a ladder of steps like Gambas' (`St...`).

use glam::DVec3;
use se_core::edit;
use se_core::Design;

use crate::edit::{Editor, Kind, PLANE_NORMAL};

pub const KIND: u8 = 1;
pub const COUNTS: u8 = 2;
pub const SPACING: u8 = 3;
pub const SPACING2: u8 = 4;
pub const CENTRE: u8 = 10;
pub const AXIS: u8 = 11;
pub const POLAR_N: u8 = 12;
pub const ANGLE: u8 = 13;
pub const ROTATE: u8 = 14;
pub const PATH: u8 = 20;
pub const PATH_N: u8 = 21;
pub const PATH_DIST: u8 = 22;
pub const PATH_ALIGN: u8 = 23;

#[derive(Debug, Clone)]
pub struct ArrayState {
    pub polar: bool,
    pub counts: [u32; 3],
    pub spacing: DVec3,
    first: Option<DVec3>,
    centre: DVec3,
    axis: DVec3,
    pub n: u32,
    pub angle: f64,
    pub rotate: bool,
    /// Along a path: its points, if it goes round, the number of items, the distance (0 spreads them) and whether
    /// they turn with it
    pub path: Vec<DVec3>,
    pub closed: bool,
    pub path_n: u32,
    pub distance: f64,
    pub align: bool,
    pub on_path: bool,
}

impl Default for ArrayState {
    fn default() -> Self {
        ArrayState { polar: false, counts: [2, 1, 1], spacing: DVec3::X, first: None, centre: DVec3::ZERO, axis: PLANE_NORMAL, n: 6, angle: 60.0, rotate: true, path: Vec::new(), closed: false, path_n: 5, distance: 0.0, align: true, on_path: false }
    }
}

/// The points of an entity that can carry an array: a curve, or a spline's sampled points.
fn path_of(e: &sumi_file::Entity) -> Option<(Vec<DVec3>, bool)> {
    if let Some(c) = sumi_geom::imprint::curve_points(e) {
        return Some(c);
    }
    (e.entity == "SPLINE").then(|| (e.points().map(DVec3::from).collect::<Vec<_>>(), false)).filter(|(p, _)| p.len() >= 2)
}

fn p3(p: DVec3) -> String {
    format!("{},{},{}", crate::edit::trim_num(p.x, 3), crate::edit::trim_num(p.y, 3), crate::edit::trim_num(p.z, 3))
}

impl ArrayState {
    pub fn prompt(&self, stage: u8) -> String {
        match stage {
            KIND => format!("Rectangular or Polar [{}]", if self.polar { "P" } else { "R" }),
            COUNTS => format!("Items along X,Y,Z [{},{},{}]", self.counts[0], self.counts[1], self.counts[2]),
            SPACING => format!("Spacing dx,dy,dz, or its first point [{}]", p3(self.spacing)),
            SPACING2 => "Second point of the spacing".into(),
            CENTRE => "Center point (on the axis)".into(),
            AXIS => "Second point of the axis [Enter: perpendicular to the drawing plane]".into(),
            POLAR_N => format!("Number of items [{}]", self.n),
            PATH => "Click the path: a line, polyline, circle, arc or spline (not in the selection)".into(),
            PATH_N => format!("Number of items on the path [{}]", self.path_n),
            PATH_DIST => "Distance between items [Enter: spread over the path]".into(),
            PATH_ALIGN => format!("Turn the items with the path? Yes/No [{}]", if self.align { "Yes" } else { "No" }),
            ANGLE => format!("Angle between items [{}]", crate::edit::trim_num(360.0 / self.n as f64, 2)),
            _ => format!("Rotate the items? Yes/No [{}]", if self.rotate { "Yes" } else { "No" }),
        }
    }
}

impl Editor {
    fn array_state(&mut self) -> Option<&mut ArrayState> {
        self.tool.as_mut().filter(|t| t.kind == Kind::Array).map(|t| &mut t.arr)
    }

    fn array_stage(&mut self, stage: u8) {
        if let Some(t) = &mut self.tool {
            t.stage = stage;
        }
        self.show_prompt();
    }

    /// What the selection is round: the mean of the entities' own points (for items that go round without turning).
    fn selection_centre(&self, d: &Design) -> DVec3 {
        let pts: Vec<DVec3> = self.selection.iter().filter_map(|&i| d.entities().get(i)).filter(|e| e.pts.len() >= 3).map(|e| DVec3::new(e.pts[0], e.pts[1], e.pts[2])).collect();
        if pts.is_empty() {
            DVec3::ZERO
        } else {
            pts.iter().sum::<DVec3>() / pts.len() as f64
        }
    }

    fn array_run(&mut self, d: &mut Design) {
        let about = self.selection_centre(d);
        let Some(a) = self.array_state().map(|a| a.clone()) else { return };
        let ms = if a.on_path {
            match edit::along_path(&a.path, a.closed, a.path_n, a.distance, None, a.align) {
                Ok(m) => m,
                Err(e) => {
                    self.message = e;
                    return;
                }
            }
        } else if a.polar {
            edit::polar(a.centre, a.axis, a.n, a.angle, a.rotate, about)
        } else {
            edit::rectangular(a.counts, a.spacing)
        };
        if ms.is_empty() {
            self.message = "Nothing to copy: one item only".into();
            return;
        }
        let out = edit::array(d, &mut self.history, &self.selection, &ms);
        self.message = format!("{} copies made", out.created.len());
        if !out.skipped.is_empty() {
            self.message += &format!("; {} entities were not copied (inserts are 2D)", out.skipped.len());
        }
        self.tool = None;
        self.selection.clear();
        self.prompt.clear();
    }

    pub(crate) fn array_point(&mut self, p: DVec3, definitive: bool, typed: bool, d: &mut Design) {
        let Some(stage) = self.tool.as_ref().map(|t| t.stage) else { return };
        match stage {
            PATH if definitive && !typed => {
                let hover = self.hover;
                let picked = hover.filter(|i| !self.selection.contains(i)).and_then(|i| d.entities().get(i)).and_then(path_of);
                match picked {
                    Some((pts, closed)) => {
                        if let Some(a) = self.array_state() {
                            a.path = pts;
                            a.closed = closed;
                        }
                        self.array_stage(PATH_N);
                    }
                    None => self.message = "Point at a line, polyline, circle, arc or spline that is not being copied".into(),
                }
            }
            COUNTS if typed => {
                let whole = |x: f64| x >= 0.0 && x == x.floor();
                if p.x < 1.0 || !whole(p.x) || !whole(p.y) || !whole(p.z) {
                    self.message = "Whole numbers of items".into();
                    return;
                }
                if let Some(a) = self.array_state() {
                    a.counts = [p.x as u32, (p.y as u32).max(1), (p.z as u32).max(1)];
                }
                self.array_stage(SPACING);
            }
            SPACING if typed => {
                if let Some(a) = self.array_state() {
                    a.spacing = p;
                }
                self.array_run(d);
            }
            SPACING if definitive => {
                if let Some(a) = self.array_state() {
                    a.first = Some(p);
                }
                self.array_stage(SPACING2);
            }
            SPACING2 => {
                if let Some(a) = self.array_state() {
                    a.spacing = p - a.first.unwrap_or(p);
                }
                if definitive {
                    self.array_run(d);
                }
            }
            CENTRE if definitive => {
                if let Some(a) = self.array_state() {
                    a.centre = p;
                }
                self.array_stage(AXIS);
            }
            AXIS if definitive => {
                let ok = self.array_state().is_some_and(|a| match (p - a.centre).try_normalize() {
                    Some(u) => {
                        a.axis = u;
                        true
                    }
                    None => false,
                });
                if ok {
                    self.array_stage(POLAR_N);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn array_enter(&mut self, d: &mut Design) {
        let Some(stage) = self.tool.as_ref().map(|t| t.stage) else { return };
        match stage {
            KIND => self.array_start_kind(),
            COUNTS => self.array_stage(SPACING),
            SPACING => self.array_run(d),
            AXIS => {
                if let Some(a) = self.array_state() {
                    a.axis = PLANE_NORMAL;
                }
                self.array_stage(POLAR_N);
            }
            POLAR_N | ANGLE => {
                if let Some(a) = self.array_state() {
                    a.angle = 360.0 / a.n as f64;
                }
                self.array_stage(if stage == POLAR_N { ANGLE } else { ROTATE });
            }
            ROTATE => self.array_run(d),
            PATH_N => self.array_stage(PATH_DIST),
            PATH_DIST => {
                if let Some(a) = self.array_state() {
                    a.distance = 0.0;
                }
                self.array_stage(PATH_ALIGN);
            }
            PATH_ALIGN => self.array_run(d),
            _ => {}
        }
    }

    pub(crate) fn array_value(&mut self, f: f64, d: &mut Design) {
        let Some(stage) = self.tool.as_ref().map(|t| t.stage) else { return };
        match stage {
            PATH_N => {
                if f < 2.0 || f != f.floor() {
                    self.message = "At least 2 items".into();
                    return;
                }
                if let Some(a) = self.array_state() {
                    a.path_n = f as u32;
                }
                self.array_stage(PATH_DIST);
            }
            PATH_DIST => {
                if f < 0.0 {
                    self.message = "A distance above 0, or Enter".into();
                    return;
                }
                if let Some(a) = self.array_state() {
                    a.distance = f;
                }
                self.array_stage(PATH_ALIGN);
            }
            COUNTS => self.array_point(DVec3::new(f, 1.0, 1.0), true, true, d),
            POLAR_N => {
                if f < 2.0 || f != f.floor() {
                    self.message = "At least 2 items".into();
                    return;
                }
                if let Some(a) = self.array_state() {
                    a.n = f as u32;
                    a.angle = 360.0 / f;
                }
                self.array_stage(ANGLE);
            }
            ANGLE => {
                if let Some(a) = self.array_state() {
                    a.angle = f;
                }
                self.array_stage(ROTATE);
            }
            _ => self.message = format!("Bad input: {f}"),
        }
    }

    pub(crate) fn array_word(&mut self, w: &str, d: &mut Design) {
        let Some(stage) = self.tool.as_ref().map(|t| t.stage) else { return };
        let u = w.to_uppercase();
        match stage {
            KIND => {
                if u == "R" || u.starts_with("RECT") {
                    if let Some(a) = self.array_state() {
                        a.polar = false;
                    }
                    self.array_start_kind();
                } else if u == "P" || u.starts_with("POL") {
                    if let Some(a) = self.array_state() {
                        a.polar = true;
                    }
                    self.array_start_kind();
                } else if u == "A" || u.starts_with("PAT") {
                    if let Some(a) = self.array_state() {
                        a.on_path = true;
                    }
                    self.array_stage(PATH);
                } else {
                    self.message = format!("Bad input: {w}");
                }
            }
            PATH_ALIGN => {
                let yes = matches!(u.as_str(), "Y" | "YES" | "S" | "SI");
                if yes || matches!(u.as_str(), "N" | "NO") {
                    if let Some(a) = self.array_state() {
                        a.align = yes;
                    }
                    self.array_run(d);
                } else {
                    self.message = format!("Bad input: {w}");
                }
            }
            ROTATE => {
                let yes = matches!(u.as_str(), "Y" | "YES" | "S" | "SI");
                if yes || matches!(u.as_str(), "N" | "NO") {
                    if let Some(a) = self.array_state() {
                        a.rotate = yes;
                    }
                    self.array_run(d);
                } else {
                    self.message = format!("Bad input: {w}");
                }
            }
            _ => self.message = format!("Bad input: {w}"),
        }
    }

    fn array_start_kind(&mut self) {
        if let Some(a) = self.array_state() {
            a.on_path = false;
        }
        let polar = self.array_state().is_some_and(|a| a.polar);
        self.array_stage(if polar { CENTRE } else { COUNTS });
    }
}
