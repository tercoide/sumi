//! Issues (BCF): missing voids found by `sumi_geom::clash`, pinned where they are, kept in the design (the file's
//! `"issues"`) with their status and comments, exported as a BCF 2.1 `.bcfzip` that other BIM tools read.
//!
//! The user's idea (2026-11-28): every crossing of an installation through concrete needs a void. When the model has
//! none, either the hole exists in reality and the model lacks it (a survey), or it has to be designed and drawn on
//! the structural plans (a building modeled from plans): the same issue, pointing at what to fix.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::Path;

use egui::RichText;
use egui_extras::{Column, TableBuilder};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use sumi_geom::clash::Crossing;
use sumi_i18n::{t, tf};

use super::{App, Focus};

/// Crossings of one element closer than this are one void (a bundle of lines), m.
const BUNDLE: f64 = 0.3;
const AUTHOR: &str = "sumi-designer";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    pub date: String,
    pub author: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    pub guid: String,
    /// What it is about: the concrete element and the runs (stable while they stay)
    pub key: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// Open or Closed
    pub status: String,
    /// Closed by the check (its crossing is gone), not by someone: found again, it opens again
    #[serde(default)]
    pub auto: bool,
    pub priority: String,
    pub labels: Vec<String>,
    pub created: String,
    pub modified: String,
    pub description: String,
    /// Where it is pinned, and the eye looking at it (the model's coordinates: Y up)
    pub at: [f64; 3],
    pub eye: [f64; 3],
    /// The concrete element first, then the runs
    pub components: Vec<String>,
    /// The void it needs across the runs, m (clearance included)
    pub void: [f64; 2],
    pub level: String,
    #[serde(default)]
    pub comments: Vec<Comment>,
}

/// Now as ISO 8601 (UTC), without a date library.
fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // days to y-m-d (Howard Hinnant's civil_from_days)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// A GUID that is always the same for the same text (an issue found again keeps it).
fn guid(text: &str) -> String {
    let h = |salt: u64| {
        let mut s = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut s);
        text.hash(&mut s);
        s.finish()
    };
    let (a, b) = (h(0x5375_6d69), h(0x4243_4621));
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

fn discipline(kind: &str, system: &str) -> &'static str {
    match kind {
        "pipe" => "Plumbing",
        "line" | "air duct" => "HVAC",
        "conduit" => "Electrical",
        _ => match system {
            "cables" => "Electrical",
            "air" => "HVAC",
            _ => "Plumbing",
        },
    }
}

/// The issues the crossings make: one per void (crossings of one element within `BUNDLE` of each other).
pub fn from_crossings(cs: &[Crossing], level_of: &dyn Fn(f64) -> String, centre: DVec3) -> Vec<Issue> {
    let mut by: HashMap<&str, Vec<&Crossing>> = HashMap::new();
    for c in cs {
        by.entry(c.concrete_id.as_str()).or_default().push(c);
    }
    let mut out = Vec::new();
    let mut keys: Vec<&str> = by.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        let list = &by[k];
        // single linkage: a crossing joins the group of any within BUNDLE
        let mut group: Vec<usize> = (0..list.len()).collect();
        fn root(g: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while g[r] != r {
                r = g[r];
            }
            g[i] = r;
            r
        }
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                if list[i].at.distance(list[j].at) <= BUNDLE {
                    let (a, b) = (root(&mut group, i), root(&mut group, j));
                    group[a] = b;
                }
            }
        }
        let mut groups: HashMap<usize, Vec<&Crossing>> = HashMap::new();
        for i in 0..list.len() {
            let r = root(&mut group, i);
            groups.entry(r).or_default().push(list[i]);
        }
        let mut gs: Vec<Vec<&Crossing>> = groups.into_values().collect();
        gs.sort_by(|a, b| a[0].at.y.total_cmp(&b[0].at.y).then(a[0].at.x.total_cmp(&b[0].at.x)));
        for g in gs {
            out.push(issue_of(&g, level_of, centre));
        }
    }
    out
}

fn issue_of(g: &[&Crossing], level_of: &dyn Fn(f64) -> String, centre: DVec3) -> Issue {
    let c0 = g[0];
    let at = g.iter().map(|c| c.at).sum::<DVec3>() / g.len() as f64;
    let mut runs: Vec<&str> = g.iter().map(|c| c.run_id.as_str()).collect();
    runs.sort_unstable();
    runs.dedup();
    // the void: the bundle's spread across plus the largest run's own
    let spread = g.iter().map(|c| c.at.distance(at)).fold(0.0, f64::max) * 2.0;
    let (w, h) = g.iter().fold((0.0f64, 0.0f64), |(w, h), c| (w.max(c.void.0), h.max(c.void.1)));
    let void = [w + spread, h + if g.len() > 1 { spread.min(h) } else { 0.0 }];
    let what = {
        let mut kinds: Vec<String> = g.iter().map(|c| format!("{} {}", c.run_kind, c.system)).collect();
        kinds.sort();
        kinds.dedup();
        kinds.join(", ")
    };
    let gender = c0.concrete_gender.to_lowercase();
    let title = if runs.len() == 1 {
        format!("Missing void: {what} {} through {gender} {}", runs[0], c0.concrete_id)
    } else {
        format!("Missing void: {} runs ({what}) through {gender} {}", runs.len(), c0.concrete_id)
    };
    let priority = match c0.concrete_gender.as_str() {
        "COLUMN" | "BEAM" | "SHEARWALL" => "Major",
        _ if g.iter().all(|c| c.run_kind == "conduit") => "Minor",
        _ => "Normal",
    };
    let mut labels: Vec<String> = g.iter().map(|c| discipline(c.run_kind, &c.system).to_string()).collect();
    labels.push("Structure".into());
    labels.sort();
    labels.dedup();
    let description = format!(
        "{} {} through {} {} with no void in the model. It needs a void of about {:.0} x {:.0} mm (clearance \
         included), {:.2} m long. If the building exists, the hole is there and the model lacks it; if it is \
         being designed, the void has to be drawn on the structural plans and checked.",
        what,
        runs.join(", "),
        gender,
        c0.concrete_id,
        void[0] * 1000.0,
        void[1] * 1000.0,
        g.iter().map(|c| c.length).fold(0.0, f64::max),
    );
    // the eye: across the run, on the building's inner side, a few meters away and above (under a slab, below it
    // looking up at it)
    let dir = c0.dir;
    let hz = DVec3::new(dir.x, 0.0, dir.z);
    let inward = DVec3::new(centre.x - at.x, 0.0, centre.z - at.z).normalize_or(DVec3::X);
    let side = if hz.length() < 0.3 { inward } else { hz.normalize().cross(DVec3::Y) };
    let side = if side.dot(inward) < 0.0 { -side } else { side };
    let along = if hz.length() < 0.3 { inward.cross(DVec3::Y) } else { hz.normalize() };
    let eye = if c0.concrete_gender == "SLAB" {
        at + side * 2.4 + along * 0.8 + DVec3::Y * -1.2
    } else {
        at + side * 2.8 + along * 1.0 + DVec3::Y * 0.9
    };
    let key = format!("{}|{}", c0.concrete_id, runs.join(","));
    let now = now();
    let mut components = vec![c0.concrete_id.clone()];
    components.extend(runs.iter().map(|s| s.to_string()));
    Issue {
        guid: guid(&key),
        key,
        title,
        kind: "Missing void".into(),
        status: "Open".into(),
        auto: false,
        priority: priority.into(),
        labels,
        created: now.clone(),
        modified: now,
        description,
        at: at.to_array(),
        eye: eye.to_array(),
        components,
        void,
        level: level_of(at.y),
        comments: vec![],
    }
}

/// The check run again over what the design has: new ones open, ones found again keep their status and comments
/// (one closed by the check opens again), ones no longer found are closed by the check. Returns (new, closed).
pub fn merge(old: &mut Vec<Issue>, found: Vec<Issue>) -> (usize, usize) {
    let mut by_key: HashMap<String, usize> = old.iter().enumerate().map(|(i, x)| (x.key.clone(), i)).collect();
    let mut seen = vec![false; old.len()];
    let mut new = 0;
    for f in found {
        match by_key.get(&f.key) {
            Some(&i) => {
                seen[i] = true;
                let o = &mut old[i];
                if o.status == "Closed" && o.auto {
                    o.status = "Open".into();
                    o.auto = false;
                    o.modified = now();
                    o.comments.push(Comment { date: now(), author: AUTHOR.into(), text: "Found again by the check.".into() });
                }
                // where and what may have moved a little
                o.at = f.at;
                o.eye = f.eye;
                o.void = f.void;
                o.title = f.title;
                o.description = f.description;
                o.level = f.level;
            }
            None => {
                by_key.insert(f.key.clone(), old.len());
                old.push(f);
                seen.push(true);
                new += 1;
            }
        }
    }
    let mut closed = 0;
    for (i, o) in old.iter_mut().enumerate() {
        if !seen[i] && o.status != "Closed" {
            o.status = "Closed".into();
            o.auto = true;
            o.modified = now();
            o.comments.push(Comment {
                date: now(),
                author: AUTHOR.into(),
                text: "Closed by the check: the crossing is no longer there (the void was added, or the run moved).".into(),
            });
            closed += 1;
        }
    }
    (new, closed)
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The model's coordinates (Y up, north -Z) as IFC's (Z up).
fn ifc(p: [f64; 3]) -> [f64; 3] {
    [p[0], -p[2], p[1]]
}

fn xyz(tag: &str, p: [f64; 3]) -> String {
    format!("<{tag}><X>{:.4}</X><Y>{:.4}</Y><Z>{:.4}</Z></{tag}>", p[0], p[1], p[2])
}

/// Writes the issues as a BCF 2.1 `.bcfzip`.
/// `shots`: each issue's snapshot (PNG) by its guid, written beside its viewpoint.
pub fn export_bcf(path: &Path, project: &str, issues: &[&Issue], shots: &HashMap<String, Vec<u8>>) -> std::io::Result<()> {
    let f = std::fs::File::create(path)?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let err = |e: zip::result::ZipError| std::io::Error::other(e.to_string());
    z.start_file("bcf.version", opt).map_err(err)?;
    z.write_all(
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Version VersionId=\"2.1\">\n  <DetailedVersion>2.1</DetailedVersion>\n</Version>\n",
    )?;
    z.start_file("project.bcfp", opt).map_err(err)?;
    z.write_all(
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ProjectExtension>\n  <Project ProjectId=\"{}\">\n    <Name>{}</Name>\n  </Project>\n  <ExtensionSchema></ExtensionSchema>\n</ProjectExtension>\n",
            guid(project),
            xml(project)
        )
        .as_bytes(),
    )?;
    for i in issues {
        let vp = guid(&format!("{}:viewpoint", i.guid));
        let mut m = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Markup>\n");
        m += &format!(
            "  <Topic Guid=\"{}\" TopicType=\"{}\" TopicStatus=\"{}\">\n    <Title>{}</Title>\n    <Priority>{}</Priority>\n",
            i.guid,
            xml(&i.kind),
            xml(&i.status),
            xml(&i.title),
            xml(&i.priority)
        );
        for l in &i.labels {
            m += &format!("    <Labels>{}</Labels>\n", xml(l));
        }
        m += &format!(
            "    <CreationDate>{}</CreationDate>\n    <CreationAuthor>{AUTHOR}</CreationAuthor>\n    <ModifiedDate>{}</ModifiedDate>\n    <ModifiedAuthor>{AUTHOR}</ModifiedAuthor>\n    <Description>{}</Description>\n",
            i.created,
            i.modified,
            xml(&i.description)
        );
        if !i.level.is_empty() {
            m += &format!("    <Stage>{}</Stage>\n", xml(&i.level));
        }
        m += "  </Topic>\n";
        for (k, c) in i.comments.iter().enumerate() {
            m += &format!(
                "  <Comment Guid=\"{}\">\n    <Date>{}</Date>\n    <Author>{}</Author>\n    <Comment>{}</Comment>\n    <Viewpoint Guid=\"{vp}\"/>\n  </Comment>\n",
                guid(&format!("{}:comment{k}", i.guid)),
                c.date,
                xml(&c.author),
                xml(&c.text)
            );
        }
        let shot = shots.get(&i.guid);
        m += &format!(
            "  <Viewpoints Guid=\"{vp}\">\n    <Viewpoint>viewpoint.bcfv</Viewpoint>\n{}  </Viewpoints>\n</Markup>\n",
            if shot.is_some() { "    <Snapshot>snapshot.png</Snapshot>\n" } else { "" }
        );
        if let Some(png) = shot {
            z.start_file(format!("{}/snapshot.png", i.guid), zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).map_err(err)?;
            z.write_all(png)?;
        }
        z.start_file(format!("{}/markup.bcf", i.guid), opt).map_err(err)?;
        z.write_all(m.as_bytes())?;
        // the viewpoint: the camera on it, its elements selected
        let (eye, at) = (DVec3::from(i.eye), DVec3::from(i.at));
        let dir = (at - eye).normalize_or(DVec3::NEG_Z);
        let up = dir.cross(DVec3::Y).cross(dir).normalize_or(DVec3::Y);
        let mut v = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<VisualizationInfo Guid=\"{vp}\">\n  <Components>\n    <Selection>\n");
        for c in &i.components {
            v += &format!(
                "      <Component>\n        <OriginatingSystem>{AUTHOR}</OriginatingSystem>\n        <AuthoringToolId>{}</AuthoringToolId>\n      </Component>\n",
                xml(c)
            );
        }
        v += "    </Selection>\n    <Visibility DefaultVisibility=\"true\"/>\n  </Components>\n";
        v += &format!(
            "  <PerspectiveCamera>\n    {}\n    {}\n    {}\n    <FieldOfView>60</FieldOfView>\n  </PerspectiveCamera>\n</VisualizationInfo>\n",
            xyz("CameraViewPoint", ifc(i.eye)),
            xyz("CameraDirection", ifc(dir.to_array())),
            xyz("CameraUpVector", ifc(up.to_array()))
        );
        z.start_file(format!("{}/viewpoint.bcfv", i.guid), opt).map_err(err)?;
        z.write_all(v.as_bytes())?;
    }
    z.finish().map_err(err)?;
    Ok(())
}

/// The design's issues (the file's `"issues"`).
pub fn of(p: &sumi_file::Project) -> Vec<Issue> {
    p.extra.get("issues").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

pub fn store(p: &mut sumi_file::Project, issues: &[Issue]) {
    if issues.is_empty() {
        p.extra.remove("issues");
    } else if let Ok(v) = serde_json::to_value(issues) {
        p.extra.insert("issues".into(), v);
    }
}

/// What the Issues tab keeps between frames.
#[derive(Default)]
pub struct IssuesUi {
    pub selected: Option<usize>,
    pub show_closed: bool,
    pub comment: String,
    pub last: String,
    /// An export taking each issue's snapshot, one issue every few frames
    pub job: Option<BcfJob>,
}

/// An export in course: the file, the issues (indices in the design's list) and the snapshots taken.
pub struct BcfJob {
    path: std::path::PathBuf,
    name: String,
    ks: Vec<usize>,
    next: usize,
    /// Frames left before the shown issue is read back (its meshes go up and are drawn first)
    wait: u8,
    shots: HashMap<String, Vec<u8>>,
}

/// The frames an issue's view gets before its image is taken
const SHOT_WAIT: u8 = 3;

fn png(w: u32, h: u32, px: Vec<u8>) -> Option<Vec<u8>> {
    let img = image::RgbaImage::from_raw(w, h, px)?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

impl App {
    /// Runs the check: the crossings with no void become issues, merged with the design's.
    pub fn check_issues(&mut self) -> String {
        let Some(d) = &self.doc else { return String::new() };
        let cs = d.crossings();
        // the storey it is on: the highest level at or below it
        let mut levels: Vec<(f64, String)> = d.levels.iter().map(|l| (l.elevation, l.name.clone())).collect();
        levels.sort_by(|a, b| a.0.total_cmp(&b.0));
        let level_of = |y: f64| {
            levels.iter().rev().find(|l| l.0 <= y + 0.05).or(levels.first()).map(|l| l.1.clone()).unwrap_or_default()
        };
        let centre = d.bounds(|i| !i.is_2d).map(|(lo, hi)| (lo + hi) / 2.0).unwrap_or_default();
        let found = from_crossings(&cs, &level_of, centre);
        let Some(d) = &mut self.doc else { return String::new() };
        let mut all = of(&d.project);
        let (new, closed) = merge(&mut all, found);
        let open = all.iter().filter(|i| i.status != "Closed").count();
        if new > 0 || closed > 0 {
            store(&mut d.project, &all);
            d.dirty = true;
        }
        tf(
            "{0} crossings of installations through concrete with no void: {1} open issues ({2} new, {3} closed now).",
            &[&cs.len().to_string(), &open.to_string(), &new.to_string(), &closed.to_string()],
        )
    }

    /// Shows an issue as it is pinned: its elements selected, the rest of its storeys see-through, the eye on it.
    pub fn open_issue(&mut self, k: usize) {
        let Some(d) = &self.doc else { return };
        let issues = of(&d.project);
        let Some(i) = issues.get(k) else { return };
        let index: HashMap<&str, usize> = d.entities().iter().enumerate().map(|(n, e)| (e.id.as_str(), n)).collect();
        let ids: std::collections::HashSet<usize> = i.components.iter().filter_map(|c| index.get(c.as_str()).copied()).collect();
        let sel: Vec<usize> = ids.iter().copied().collect();
        let f = Focus::new(d, ids, true, i.title.clone());
        let (eye, at) = (DVec3::from(i.eye), DVec3::from(i.at));
        self.open_focus(f);
        self.look_from(eye, at);
        self.issue_pin = Some((at, eye));
        self.selection = sel;
        self.selection_dirty = true;
        self.main_tab = 0;
        self.status = i.title.clone();
    }

    /// The Issues tab: check, the list, the chosen one (status, comments), export.
    pub(super) fn issues_tab(&mut self, ui: &mut egui::Ui) {
        if self.doc.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(t("Check for missing voids")).on_hover_text(t("Every pipe, HVAC line, air duct and shaft crossing concrete (slabs, beams, columns, shear walls, footings, stairs) where the model has no void; electrical conduits only against columns, since they are embedded elsewhere")).clicked() {
                self.issues_ui.last = self.check_issues();
            }
            ui.checkbox(&mut self.issues_ui.show_closed, t("Show closed"));
            if ui.button(t("Export BCF…")).on_hover_text(t("The open issues (and the closed ones if shown) as a BCF 2.1 file for other BIM tools")).clicked() {
                self.export_issues();
            }
        });
        if !self.issues_ui.last.is_empty() {
            ui.label(&self.issues_ui.last);
        }
        let Some(d) = &self.doc else { return };
        let issues = of(&d.project);
        let shown: Vec<usize> = (0..issues.len()).filter(|&k| self.issues_ui.show_closed || issues[k].status != "Closed").collect();
        ui.label(tf(
            "{0} issues, {1} open. Double click one to see it where it is.",
            &[&issues.len().to_string(), &issues.iter().filter(|i| i.status != "Closed").count().to_string()],
        ));
        let mut open = None;
        let detail_h = if self.issues_ui.selected.is_some() { 190.0 } else { 0.0 };
        let room = (ui.available_height() - detail_h - 10.0).max(80.0);
        let headers = ["Status", "Priority", "Title", "Storey", "Void (mm)", "Labels"];
        TableBuilder::new(ui)
            .id_salt("issues")
            .max_scroll_height(room)
            .min_scrolled_height(room)
            .striped(true)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(60.0))
            .column(Column::initial(60.0))
            .column(Column::initial(520.0).clip(true))
            .column(Column::initial(90.0).clip(true))
            .column(Column::initial(80.0))
            .column(Column::remainder().clip(true))
            .header(22.0, |mut h| {
                for c in headers {
                    h.col(|ui| {
                        ui.strong(t(c));
                    });
                }
            })
            .body(|body| {
                body.rows(20.0, shown.len(), |mut row| {
                    let k = shown[row.index()];
                    let i = &issues[k];
                    row.set_selected(self.issues_ui.selected == Some(k));
                    let cells: [String; 6] = [
                        t(&i.status).to_string(),
                        t(&i.priority).to_string(),
                        i.title.clone(),
                        i.level.clone(),
                        format!("{:.0} x {:.0}", i.void[0] * 1000.0, i.void[1] * 1000.0),
                        i.labels.join(", "),
                    ];
                    for c in cells {
                        row.col(|ui| {
                            ui.add(egui::Label::new(c).truncate().selectable(false));
                        });
                    }
                    let r = row.response();
                    if r.clicked() {
                        self.issues_ui.selected = Some(k);
                    }
                    if r.double_clicked() {
                        open = Some(k);
                    }
                });
            });
        if let Some(k) = open {
            self.open_issue(k);
            return;
        }
        let Some(k) = self.issues_ui.selected.filter(|&k| k < issues.len()) else { return };
        let i = issues[k].clone();
        ui.separator();
        ui.label(RichText::new(&i.title).strong());
        ui.label(&i.description);
        let mut status = None;
        ui.horizontal(|ui| {
            if ui.button(t("See it")).clicked() {
                self.open_issue(k);
            }
            if i.status == "Closed" {
                if ui.button(t("Open again")).clicked() {
                    status = Some("Open");
                }
            } else if ui.button(t("Close")).on_hover_text(t("Done, or accepted as it is: the check won't open it again")).clicked() {
                status = Some("Closed");
            }
            ui.label(tf("Created {0}, changed {1}", &[&i.created, &i.modified]));
        });
        egui::ScrollArea::vertical().max_height(60.0).id_salt("issue comments").show(ui, |ui| {
            for c in &i.comments {
                ui.label(format!("{}  {}: {}", c.date, c.author, c.text));
            }
        });
        let mut add = None;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.issues_ui.comment).hint_text(t("A comment")).desired_width(500.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button(t("Add")).clicked() || enter) && !self.issues_ui.comment.trim().is_empty() {
                add = Some(std::mem::take(&mut self.issues_ui.comment));
            }
        });
        if status.is_some() || add.is_some() {
            self.edit_issue(k, status, add.as_deref());
        }
    }

    /// Closes or opens again issue k, or adds a comment to it
    pub(super) fn edit_issue(&mut self, k: usize, status: Option<&str>, comment: Option<&str>) -> bool {
        let Some(d) = &mut self.doc else { return false };
        let mut all = of(&d.project);
        let Some(x) = all.get_mut(k) else { return false };
        if let Some(s) = status {
            x.status = s.into();
            x.auto = false;
        }
        if let Some(text) = comment {
            x.comments.push(Comment { date: now(), author: user_name(), text: text.trim().to_string() });
        }
        x.modified = now();
        store(&mut d.project, &all);
        d.dirty = true;
        true
    }

    fn export_issues(&mut self) {
        let Some(d) = &self.doc else { return };
        let name = d.title();
        let mut dlg = rfd::FileDialog::new().add_filter("BCF", &["bcfzip", "bcf"]).set_file_name(format!("{}.bcfzip", name.trim_end_matches(".designer-proj")));
        if let Some(dir) = d.path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        // SUMI_BCF_OUT: the file, without the dialog (testing under Xvfb)
        let path = match std::env::var_os("SUMI_BCF_OUT") {
            Some(p) => std::path::PathBuf::from(p),
            None => {
                let Some(p) = dlg.save_file() else { return };
                p
            }
        };
        self.export_issues_to(path, self.issues_ui.show_closed);
    }

    /// The issues (the closed ones too if asked) as BCF into `path`: each one is shown in turn for its picture, and
    /// the file is written after the last
    pub(super) fn export_issues_to(&mut self, path: std::path::PathBuf, closed: bool) {
        let Some(d) = &self.doc else { return };
        let issues = of(&d.project);
        let list: Vec<&Issue> = issues.iter().filter(|i| closed || i.status != "Closed").collect();
        let name = d.title();
        let ks: Vec<usize> = issues.iter().enumerate().filter(|(_, i)| closed || i.status != "Closed").map(|(k, _)| k).collect();
        if ks.is_empty() {
            self.issues_ui.last = match export_bcf(&path, &name, &list, &HashMap::new()) {
                Ok(()) => tf("{0} issues written to {1}", &[&0, &path.display().to_string()]),
                Err(e) => tf("Could not write {0}: {1}", &[&path.display().to_string(), &e.to_string()]),
            };
            return;
        }
        // each issue is shown in turn and its image taken (bcf_step, after the view is drawn)
        let first = ks[0];
        self.issues_ui.job = Some(BcfJob { path, name, ks, next: 0, wait: SHOT_WAIT, shots: HashMap::new() });
        self.open_issue(first);
    }

    /// One step of an export with snapshots, after the 3D view is drawn: when the shown issue has had its frames,
    /// its image is read back, and the next one is shown; after the last, the file is written.
    pub(crate) fn bcf_step(&mut self, rs: &egui_wgpu::RenderState, ctx: &egui::Context) {
        let Some(job) = &mut self.issues_ui.job else { return };
        ctx.request_repaint();
        self.hover = None;
        if job.wait > 0 {
            job.wait -= 1;
            return;
        }
        let Some(d) = &self.doc else {
            self.issues_ui.job = None;
            return;
        };
        let issues = of(&d.project);
        let k = job.ks[job.next];
        if let (Some(i), Some((w, h, px))) = (issues.get(k), self.renderer.as_ref().and_then(|r| r.read_image(rs))) {
            if let Some(p) = png(w, h, px) {
                job.shots.insert(i.guid.clone(), p);
            }
        }
        job.next += 1;
        self.status = tf("Taking the issues' snapshots: {0} of {1}", &[&job.next.to_string(), &job.ks.len().to_string()]);
        if job.next < job.ks.len() {
            job.wait = SHOT_WAIT;
            let k = job.ks[job.next];
            self.open_issue(k);
            return;
        }
        let job = self.issues_ui.job.take().unwrap();
        let list: Vec<&Issue> = job.ks.iter().filter_map(|&k| issues.get(k)).collect();
        self.issues_ui.last = match export_bcf(&job.path, &job.name, &list, &job.shots) {
            Ok(()) => tf("{0} issues written to {1}, with their snapshots", &[&list.len().to_string(), &job.path.display().to_string()]),
            Err(e) => tf("Could not write {0}: {1}", &[&job.path.display().to_string(), &e.to_string()]),
        };
        self.status = self.issues_ui.last.clone();
        self.main_tab = super::shell::MAIN_TABS.iter().position(|t| *t == "Issues").unwrap_or(0);
    }
}

/// Who writes a comment: the user's login, as a name (never sent anywhere but the file).
fn user_name() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_are_stable_and_well_formed() {
        let a = guid("40B9|4122");
        assert_eq!(a, guid("40B9|4122"));
        assert_ne!(a, guid("40B9|4124"));
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
    }

    /// The base project's crossings as issues, exported: one topic folder per issue (markup and viewpoint).
    #[test]
    fn exports_the_base_project() {
        let f = crate::app::test_base_project();
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let d = crate::doc::Doc::from_project(p);
        let cs = d.crossings();
        let issues = from_crossings(&cs, &|_| "Level".into(), DVec3::new(4.0, 3.0, 2.5));
        assert!(!issues.is_empty());
        // every crossing is in one issue
        let n: usize = issues.iter().map(|i| i.components.len() - 1).sum();
        assert!(n <= cs.len());
        let out = std::env::var("SUMI_BCF_OUT").map(std::path::PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join(format!("sumi-test-{}.bcfzip", std::process::id())));
        export_bcf(&out, "base", &issues.iter().collect::<Vec<_>>(), &HashMap::new()).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!(z.len(), 2 + 2 * issues.len());
        let mut markup = String::new();
        std::io::Read::read_to_string(&mut z.by_name(&format!("{}/markup.bcf", issues[0].guid)).unwrap(), &mut markup).unwrap();
        assert!(markup.contains("<Title>Missing void"), "{markup}");
        // found again: nothing new, nothing closed
        let mut old = issues.clone();
        let again = from_crossings(&cs, &|_| "Level".into(), DVec3::new(4.0, 3.0, 2.5));
        assert_eq!(merge(&mut old, again), (0, 0));
        // nothing found: all closed by the check
        assert_eq!(merge(&mut old, vec![]), (0, issues.len()));
        assert!(old.iter().all(|i| i.status == "Closed" && i.auto));
        if std::env::var_os("SUMI_BCF_OUT").is_none() {
            let _ = std::fs::remove_file(&out);
        }
    }

    #[test]
    fn dates_are_iso() {
        let d = now();
        assert_eq!(d.len(), 20);
        assert!(d.starts_with("20") && d.ends_with('Z'), "{d}");
    }
}
