//! What `fScenes` shows in its two tables: the rows of "Models and lights" (`gvModels`: placements, lights, saved
//! views, billboards and sounds, in that order) and the "Properties" of the selected one (`gvProps`, `FillProps` and
//! `gvProps_Save`). The form's logic without the form, so it can be tested.

use crate::scene::{sound_kind, Light, LightKind, Orbit, Scene, SunStudy};

/// One row of the list: what kind and which one in the scene's own list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Placement(usize),
    Light(usize),
    Camera(usize),
    Billboard(usize),
    Sound(usize),
    /// A figure (a walking person) on its path.
    Figure(usize),
}

/// What a name needs from the design: the Models' names and the sounds' names, by id.
pub struct Names<'a> {
    pub models: &'a [(String, String)],
    pub sounds: &'a [(String, String)],
    /// The people of the library: file and name.
    pub people: &'a [(String, String)],
}

/// A line of the Properties table: `key` says what it is, `fixed` lines can't be typed over.
#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub key: &'static str,
    pub name: String,
    pub value: String,
    pub fixed: bool,
}

/// The rows, in the order `FillModels` adds them.
pub fn rows(sc: &Scene) -> Vec<Row> {
    let mut r = Vec::new();
    r.extend((0..sc.placements.len()).map(Row::Placement));
    r.extend((0..sc.lights.len()).map(Row::Light));
    r.extend((0..sc.cameras.len()).map(Row::Camera));
    r.extend((0..sc.billboards.len()).map(Row::Billboard));
    r.extend((0..sc.sounds.len()).map(Row::Sound));
    r.extend((0..sc.figures.len()).map(Row::Figure));
    r
}

/// `ItemName`
pub fn name(sc: &Scene, row: Row, n: &Names) -> String {
    match row {
        Row::Light(i) => sc.lights[i].name.clone(),
        Row::Camera(i) => sc.cameras[i].name.clone(),
        Row::Billboard(i) => sc.billboards[i].name.clone(),
        Row::Sound(i) => sc.sounds[i].name.clone(),
        Row::Figure(i) => sc.figures[i].name.clone(),
        Row::Placement(i) => match n.models.iter().find(|m| m.0 == sc.placements[i].model) {
            Some(m) => m.1.clone(),
            None => "<missing model>".into(),
        },
    }
}

/// The "Type" column.
pub fn kind_name(sc: &Scene, row: Row) -> &'static str {
    match row {
        Row::Light(i) => light_kind_name(sc.lights[i].kind),
        Row::Camera(_) => "Camera",
        Row::Billboard(_) => "Billboard",
        Row::Sound(_) => "Sound",
        Row::Figure(_) => "Figure",
        Row::Placement(_) => "Model",
    }
}

pub fn light_kind_name(k: LightKind) -> &'static str {
    if k == LightKind::Sun {
        "Sun"
    } else {
        "Point light"
    }
}

/// `ItemShown`: the check of the list.
pub fn shown(sc: &Scene, row: Row) -> bool {
    match row {
        Row::Camera(_) => true,
        Row::Light(i) => sc.lights[i].enabled,
        Row::Placement(i) => sc.placements[i].visible,
        Row::Billboard(i) => sc.billboards[i].visible,
        Row::Sound(i) => sc.sounds[i].visible,
        Row::Figure(i) => sc.figures[i].visible,
    }
}

/// The check of the list clicked: a Model or a picture shown / hidden, a light on / off.
pub fn toggle(sc: &mut Scene, row: Row) {
    match row {
        Row::Camera(_) => {}
        Row::Light(i) => sc.lights[i].enabled = !sc.lights[i].enabled,
        Row::Placement(i) => sc.placements[i].visible = !sc.placements[i].visible,
        Row::Billboard(i) => sc.billboards[i].visible = !sc.billboards[i].visible,
        Row::Sound(i) => sc.sounds[i].visible = !sc.sounds[i].visible,
        Row::Figure(i) => sc.figures[i].visible = !sc.figures[i].visible,
    }
}

/// The Remove button.
pub fn remove(sc: &mut Scene, row: Row) {
    match row {
        Row::Light(i) => drop(sc.lights.remove(i)),
        Row::Camera(i) => drop(sc.cameras.remove(i)),
        Row::Billboard(i) => drop(sc.billboards.remove(i)),
        Row::Sound(i) => drop(sc.sounds.remove(i)),
        Row::Figure(i) => drop(sc.figures.remove(i)),
        Row::Placement(i) => drop(sc.placements.remove(i)),
    }
}

/// Where the camera of an orbit is.
pub fn eye(o: &Orbit) -> [f64; 3] {
    let (sy, cy) = o.yaw.to_radians().sin_cos();
    let (sp, cp) = o.pitch.to_radians().sin_cos();
    [o.target[0] + sy * cp * o.distance, o.target[1] + sp * o.distance, o.target[2] + cy * cp * o.distance]
}

/// `glCamera.Aim`: the orbit that looks from `eye` at `target`; unchanged if they are closer than the minimum.
pub fn aim(o: &mut Orbit, eye: [f64; 3], target: [f64; 3]) {
    let d = [eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len < crate::scene::MIN_DISTANCE {
        return;
    }
    o.target = target;
    o.distance = len;
    o.pitch = (d[1] / len).clamp(-1.0, 1.0).asin().to_degrees().clamp(-89.9, 89.9);
    if d[0].abs() + d[2].abs() > 1e-9 {
        o.yaw = d[0].atan2(d[2]).to_degrees();
    }
}

/// `glCamera.FovOf`
pub fn fov_of(lens: f64) -> f64 {
    (2.0 * (12.0 / lens.max(1.0)).atan()).to_degrees()
}

fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (x * k).round() / k
}

/// `SceneLight.TextOfDay`: "dd/mm" of a day of the year (a year of 365 days).
pub fn text_of_day(day: i64) -> String {
    const MONTHS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut left = day.clamp(1, 365);
    for (m, len) in MONTHS.iter().enumerate() {
        if left <= *len {
            return format!("{:02}/{:02}", left, m + 1);
        }
        left -= len;
    }
    "31/12".into()
}

/// `SceneLight.DayOfText`: the day of the year of "day/month" (`-` and `.` also separate); 0 if it isn't a date.
pub fn day_of_text(text: &str) -> i64 {
    const MONTHS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let t = text.replace(['-', '.'], "/");
    let parts: Vec<&str> = t.split('/').collect();
    if parts.len() < 2 {
        return 0;
    }
    let (Ok(d), Ok(m)) = (parts[0].trim().parse::<i64>(), parts[1].trim().parse::<i64>()) else { return 0 };
    if !(1..=12).contains(&m) || d < 1 || d > MONTHS[(m - 1) as usize] {
        return 0;
    }
    MONTHS[..(m - 1) as usize].iter().sum::<i64>() + d
}

/// The study a sun has typed values for: what Gambas keeps on the light even with the hour at -1.
fn study_or_default(l: &Light) -> SunStudy {
    l.study.unwrap_or(SunStudy { latitude: -34.6, day: 172, hour: 12.0, north: 0.0 })
}

/// `SunHourText`
pub fn sun_hour_text(l: &Light) -> String {
    match &l.study {
        Some(s) => num(s.hour),
        None => "-".into(),
    }
}

/// `CStr` of a number
pub fn num(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        let s = format!("{:.6}", x);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn yes(b: bool) -> String {
    if b { "Yes" } else { "No" }.into()
}

/// `ColorText`
pub fn colour_text(c: i64) -> String {
    format!("#{:06X}", c & 0xFF_FFFF)
}

fn p(key: &'static str, name: &str, value: impl Into<String>) -> Prop {
    Prop { key, name: name.into(), value: value.into(), fixed: key == "type" }
}

/// `FillProps`: the lines of the Properties table of one row.
pub fn props(sc: &Scene, row: Row, n: &Names) -> Vec<Prop> {
    let mut v = Vec::new();
    match row {
        Row::Light(i) => {
            let l = &sc.lights[i];
            let xyz = if l.kind == LightKind::Sun { "Direction" } else { "Position" };
            v.push(p("name", "Name", l.name.clone()));
            v.push(p("type", "Type", light_kind_name(l.kind)));
            v.push(p("on", "On", yes(l.enabled)));
            v.push(p("x", &format!("{xyz} X"), num(l.position[0])));
            v.push(p("y", &format!("{xyz} Y"), num(l.position[1])));
            v.push(p("z", &format!("{xyz} Z"), num(l.position[2])));
            v.push(p("color", "Color", colour_text(l.color)));
            v.push(p("intensity", "Intensity", num(l.intensity)));
            v.push(p("shadow", "Casts shadows", yes(l.shadow)));
            if l.kind == LightKind::Sun {
                let s = study_or_default(l);
                v.push(p("hour", "Solar time (h, - = typed direction)", sun_hour_text(l)));
                v.push(p("day", "Date (day/month)", text_of_day(s.day)));
                v.push(p("latitude", "Latitude (south -)", num(s.latitude)));
                v.push(p("north", "North (degrees clockwise from -Z)", num(s.north)));
            }
        }
        Row::Camera(i) => {
            let c = &sc.cameras[i];
            let e = eye(&c.view);
            v.push(p("name", "Name", c.name.clone()));
            for (k, name, x) in [("eyex", "Eye X", e[0]), ("eyey", "Eye Y", e[1]), ("eyez", "Eye Z", e[2])] {
                v.push(p(k, name, num(round(x, 3))));
            }
            for (k, name, x) in [("tox", "Target X", c.view.target[0]), ("toy", "Target Y", c.view.target[1]), ("toz", "Target Z", c.view.target[2])] {
                v.push(p(k, name, num(round(x, 3))));
            }
            v.push(p("lens", "Lens (mm, full frame)", num(round(c.view.lens_mm(), 1))));
        }
        Row::Billboard(i) => {
            let b = &sc.billboards[i];
            let file = b.image.rsplit(['/', '\\']).next().unwrap_or("").to_string();
            v.push(p("name", "Name", b.name.clone()));
            v.push(p("type", "Image", file));
            v.push(p("on", "Visible", yes(b.visible)));
            v.push(p("x", "Position X", num(b.position[0])));
            v.push(p("y", "Position Y", num(b.position[1])));
            v.push(p("z", "Position Z", num(b.position[2])));
            v.push(p("height", "Height", num(b.height)));
            v.push(p("shadow", "Casts shadows", yes(b.shadow)));
        }
        Row::Sound(i) => {
            let s = &sc.sounds[i];
            let clip = n.sounds.iter().find(|c| c.0 == s.sound).map(|c| c.1.clone()).unwrap_or_else(|| "<missing sound>".into());
            v.push(p("name", "Name", s.name.clone()));
            v.push(p("type", "Sound", clip));
            v.push(p("on", "On", yes(s.visible)));
            v.push(p("kind", "Heard (everywhere, point, zone)", sound_kind_name(s.kind)));
            if s.kind != sound_kind::EVERYWHERE {
                v.push(p("x", "Position X", num(s.position[0])));
                v.push(p("y", "Position Y", num(s.position[1])));
                v.push(p("z", "Position Z", num(s.position[2])));
                v.push(p("reach", "Reach (m)", num(s.reach)));
                v.push(p("cone", "Looking at it (degrees, 0 = off)", num(s.cone)));
                v.push(p("conegain", "Looking away (0 to 1)", num(s.cone_gain)));
            }
        }
        Row::Figure(i) => {
            let f = &sc.figures[i];
            let person = n.people.iter().find(|c| c.0 == f.person).map(|c| c.1.clone()).unwrap_or_else(|| "<missing person>".into());
            v.push(p("name", "Name", f.name.clone()));
            v.push(p("type", "Person", person));
            v.push(p("on", "Visible", yes(f.visible)));
            v.push(p("x", "Stands at X", num(f.position[0])));
            v.push(p("y", "Stands at Y", num(f.position[1])));
            v.push(p("z", "Stands at Z", num(f.position[2])));
            v.push(p("heading", "Faces (degrees from +Z)", num(f.heading)));
            v.push(p("speed", "Walks at (m/s)", num(f.speed)));
            v.push(p("loop", "Goes round again", yes(f.looping)));
            v.push(p("path", "Path (x z; x z; ... at its ground)", path_text(&f.path)));
        }
        Row::Placement(i) => {
            let pl = &sc.placements[i];
            v.push(p("type", "Model", name(sc, row, n)));
            v.push(p("on", "Visible", yes(pl.visible)));
            for (k, nm, x) in [("x", "Position X", pl.position[0]), ("y", "Position Y", pl.position[1]), ("z", "Position Z", pl.position[2])] {
                v.push(p(k, nm, num(x)));
            }
            for (k, nm, x) in [("rx", "Rotation X", pl.rotation[0]), ("ry", "Rotation Y", pl.rotation[1]), ("rz", "Rotation Z", pl.rotation[2])] {
                v.push(p(k, nm, num(x)));
            }
            for (k, nm, x) in [("sx", "Scale X", pl.scale[0]), ("sy", "Scale Y", pl.scale[1]), ("sz", "Scale Z", pl.scale[2])] {
                v.push(p(k, nm, num(x)));
            }
        }
    }
    v
}

/// A path as the Properties table shows it: `x z; x z` (the points are on the ground).
pub fn path_text(path: &[[f64; 3]]) -> String {
    path.iter().map(|p| format!("{} {}", num(round(p[0], 3)), num(round(p[2], 3)))).collect::<Vec<_>>().join("; ")
}

/// What was typed for a path: points of two numbers (x z) or three (x y z) separated by `;`; "" or "-" is none.
/// `None` when a point isn't numbers.
pub fn parse_path(text: &str, ground: f64) -> Option<Vec<[f64; 3]>> {
    let t = text.trim();
    if t.is_empty() || t == "-" {
        return Some(Vec::new());
    }
    t.split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let v: Option<Vec<f64>> = s.split([' ', ',']).filter(|w| !w.is_empty()).map(float).collect();
            match v?.as_slice() {
                [x, z] => Some([*x, ground, *z]),
                [x, y, z] => Some([*x, *y, *z]),
                _ => None,
            }
        })
        .collect()
}

pub fn sound_kind_name(k: i64) -> &'static str {
    ["Everywhere", "Point", "Zone"].get(k as usize).copied().unwrap_or("Everywhere")
}

/// `SceneSound.KindOf`: by name or first letter.
pub fn sound_kind_of(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    ["everywhere", "point", "zone"].iter().position(|n| *n == t || n.starts_with(&t) && t.len() == 1).map(|i| i as i64)
}

/// `IsYes`
fn is_yes(s: &str) -> bool {
    ["yes", "y", "si", "s", "true", "1"].contains(&s.to_lowercase().as_str())
}

fn float(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite())
}

/// `ColorText` read back: "#RRGGBB" or "&HRRGGBB".
fn colour_of(s: &str) -> Option<i64> {
    let t = s.trim().trim_start_matches('#').trim_start_matches("&H").trim_start_matches("&h");
    i64::from_str_radix(t, 16).ok().map(|c| c & 0xFF_FFFF)
}

/// `SetSunValue`: a sun study value typed in the panel; false if it isn't valid.
fn set_sun_value(l: &mut Light, key: &str, value: &str) -> bool {
    if key == "hour" && (value.is_empty() || value == "-") {
        l.study = None;
        return true;
    }
    let mut s = study_or_default(l);
    let had_hour = l.study.is_some();
    match key {
        "day" => {
            let d = day_of_text(value);
            if d <= 0 {
                return false;
            }
            s.day = d;
        }
        _ => {
            let Some(f) = float(value) else { return false };
            match key {
                "hour" => {
                    if !(0.0..=24.0).contains(&f) {
                        return false;
                    }
                    s.hour = f;
                }
                "latitude" => {
                    if !(-90.0..=90.0).contains(&f) {
                        return false;
                    }
                    s.latitude = f;
                }
                _ => s.north = f,
            }
        }
    }
    if !had_hour && key != "hour" {
        s.hour = 12.0; // setting where or when starts the study
    }
    l.position = s.direction();
    l.study = Some(s);
    true
}

/// `gvProps_Save`: a typed value goes to the item. `Some(text)` is what the cell shows now; `None` means it was
/// refused and the cell keeps its old text.
pub fn set_prop(sc: &mut Scene, row: Row, key: &str, value: &str) -> Option<String> {
    let value = value.trim();
    let f = || float(value);
    match key {
        "name" => {
            if value.is_empty() {
                return None;
            }
            match row {
                Row::Light(i) => sc.lights[i].name = value.into(),
                Row::Camera(i) => sc.cameras[i].name = value.into(),
                Row::Billboard(i) => sc.billboards[i].name = value.into(),
                Row::Sound(i) => sc.sounds[i].name = value.into(),
                Row::Figure(i) => sc.figures[i].name = value.into(),
                Row::Placement(_) => return None,
            }
            return Some(value.into());
        }
        "on" => {
            let want = is_yes(value);
            match row {
                Row::Light(i) => sc.lights[i].enabled = want,
                Row::Placement(i) => sc.placements[i].visible = want,
                Row::Billboard(i) => sc.billboards[i].visible = want,
                Row::Sound(i) => sc.sounds[i].visible = want,
                Row::Figure(i) => sc.figures[i].visible = want,
                Row::Camera(_) => return None,
            }
            return Some(yes(want));
        }
        "shadow" => {
            let want = is_yes(value);
            match row {
                Row::Light(i) => sc.lights[i].shadow = want,
                Row::Billboard(i) => sc.billboards[i].shadow = want,
                _ => return None,
            }
            return Some(yes(want));
        }
        "loop" => {
            let Row::Figure(i) = row else { return None };
            let want = is_yes(value);
            sc.figures[i].looping = want;
            return Some(yes(want));
        }
        "path" => {
            let Row::Figure(i) = row else { return None };
            let pts = parse_path(value, sc.ground_height)?;
            sc.figures[i].path = pts;
            return Some(path_text(&sc.figures[i].path));
        }
        "kind" => {
            let Row::Sound(i) = row else { return None };
            let k = sound_kind_of(value)?;
            sc.sounds[i].kind = k;
            return Some(sound_kind_name(k).into());
        }
        "color" => {
            let Row::Light(i) = row else { return None };
            let c = colour_of(value)?;
            sc.lights[i].color = c;
            return Some(colour_text(c));
        }
        "eyex" | "eyey" | "eyez" | "tox" | "toy" | "toz" => {
            let Row::Camera(i) = row else { return None };
            let f = f()?;
            let o = &mut sc.cameras[i].view;
            let (mut e, mut t) = (eye(o), o.target);
            match key {
                "eyex" => e[0] = f,
                "eyey" => e[1] = f,
                "eyez" => e[2] = f,
                "tox" => t[0] = f,
                "toy" => t[1] = f,
                _ => t[2] = f,
            }
            aim(o, e, t);
            return Some(num(round(f, 3)));
        }
        "lens" => {
            let Row::Camera(i) = row else { return None };
            let f = f()?;
            if !(8.0..=300.0).contains(&f) {
                return None;
            }
            sc.cameras[i].view.fov = fov_of(f).clamp(5.0, 120.0);
            return Some(num(round(f, 1)));
        }
        "hour" | "day" | "latitude" | "north" => {
            let Row::Light(i) = row else { return None };
            let l = &mut sc.lights[i];
            if l.kind != LightKind::Sun || !set_sun_value(l, key, value) {
                return None;
            }
            return Some(match key {
                "hour" => sun_hour_text(l),
                "day" => text_of_day(study_or_default(l).day),
                "latitude" => num(study_or_default(l).latitude),
                _ => num(study_or_default(l).north),
            });
        }
        _ => {}
    }
    // the numbers
    let f = f()?;
    match (row, key) {
        (Row::Light(i), "x" | "y" | "z") => {
            let l = &mut sc.lights[i];
            l.study = None; // a typed direction
            l.position[match key { "x" => 0, "y" => 1, _ => 2 }] = f;
        }
        (Row::Light(i), "intensity") => {
            sc.lights[i].intensity = f.max(0.0);
            return Some(num(f.max(0.0)));
        }
        (Row::Billboard(i), "x" | "y" | "z") => sc.billboards[i].position[match key { "x" => 0, "y" => 1, _ => 2 }] = f,
        (Row::Billboard(i), "height") => {
            if f <= 0.0 {
                return None;
            }
            sc.billboards[i].height = f;
        }
        (Row::Figure(i), "x" | "y" | "z") => sc.figures[i].position[match key { "x" => 0, "y" => 1, _ => 2 }] = f,
        (Row::Figure(i), "heading") => sc.figures[i].heading = f,
        (Row::Figure(i), "speed") => {
            if f < 0.0 {
                return None;
            }
            sc.figures[i].speed = f;
        }
        (Row::Sound(i), "x" | "y" | "z") => sc.sounds[i].position[match key { "x" => 0, "y" => 1, _ => 2 }] = f,
        (Row::Sound(i), "reach") => {
            if f <= 0.0 {
                return None;
            }
            sc.sounds[i].reach = f;
        }
        (Row::Sound(i), "cone") => {
            if !(0.0..=360.0).contains(&f) {
                return None;
            }
            sc.sounds[i].cone = f;
        }
        (Row::Sound(i), "conegain") => {
            if !(0.0..=1.0).contains(&f) {
                return None;
            }
            sc.sounds[i].cone_gain = f;
        }
        (Row::Placement(i), "x" | "y" | "z") => sc.placements[i].position[match key { "x" => 0, "y" => 1, _ => 2 }] = f,
        (Row::Placement(i), "rx" | "ry" | "rz") => sc.placements[i].rotation[match key { "rx" => 0, "ry" => 1, _ => 2 }] = f,
        (Row::Placement(i), "sx" | "sy" | "sz") => sc.placements[i].scale[match key { "sx" => 0, "sy" => 1, _ => 2 }] = f,
        _ => return None,
    }
    Some(num(f))
}

// ---- the Sun rows of the Environment frame -------------------------------------------------------------------------

/// `TheSun`: the sun those rows move: the first one that is on, else the first.
pub fn the_sun(sc: &Scene) -> Option<usize> {
    let suns = || sc.lights.iter().enumerate().filter(|(_, l)| l.kind == LightKind::Sun);
    suns().find(|(_, l)| l.enabled).or_else(|| suns().next()).map(|(i, _)| i)
}

/// `SunAltitude`: its height over the horizon, in degrees.
pub fn sun_altitude(l: &Light) -> f64 {
    let p = l.position;
    let d = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    if d < 1e-9 {
        90.0
    } else {
        (p[1] / d).asin().to_degrees()
    }
}

/// `SunText`: what the Sun rows say.
pub fn sun_text(sc: &Scene) -> String {
    let Some(i) = the_sun(sc) else { return "Sun: none in this scene".into() };
    let l = &sc.lights[i];
    if !l.enabled {
        return "Sun: switched off".into();
    }
    let alt = sun_altitude(l);
    if l.study.is_none() {
        return format!("Sun: typed direction, {}\u{b0} high", alt.round());
    }
    if alt <= 0.0 {
        return "Sun: below the horizon (night)".into();
    }
    format!("Sun: {}\u{b0} high", alt.round())
}

/// `SetSunTime`: places the scene's sun by time (and date, if given) and switches it on. False without a sun.
pub fn set_sun_time(sc: &mut Scene, hour: f64, day: Option<i64>) -> bool {
    let Some(i) = the_sun(sc) else { return false };
    if !(0.0..=24.0).contains(&hour) {
        return false;
    }
    let l = &mut sc.lights[i];
    let mut s = study_or_default(l);
    if let Some(d) = day.filter(|d| (1..=365).contains(d)) {
        s.day = d;
    }
    s.hour = hour;
    l.enabled = true;
    l.position = s.direction();
    l.study = Some(s);
    true
}

/// The Dusk button: a little before that day's sunset.
pub fn dusk_hour(sc: &Scene) -> Option<f64> {
    let l = &sc.lights[the_sun(sc)?];
    let s = study_or_default(l);
    Some((s.sunset_hour().min(24.0) - 0.4).clamp(12.0, 24.0))
}

/// The two sliders' values: the time in quarter hours (`None` for a typed direction) and the day.
pub fn sun_sliders(sc: &Scene) -> Option<(Option<f64>, i64)> {
    let l = &sc.lights[the_sun(sc)?];
    let s = study_or_default(l);
    Some((l.study.map(|st| st.hour), s.day))
}

pub fn clock_text(hour: f64) -> String {
    let m = (hour * 60.0).round() as i64;
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Billboard, PlacedSound, Placement, SavedCamera};

    fn scene() -> Scene {
        let mut sc = Scene::default();
        sc.placements.push(Placement { model: "m1".into(), ..Placement::default() });
        sc.lights.push(Light { name: "Sun".into(), kind: LightKind::Sun, position: [0.4, 1.0, 0.7], ..Light::default() });
        sc.lights.push(Light { name: "Lamp".into(), kind: LightKind::Omni, ..Light::default() });
        sc.cameras.push(SavedCamera { name: "Front".into(), view: Orbit::default() });
        sc.billboards.push(Billboard { name: "Person".into(), image: "/a/b/person.png".into(), ..Billboard::default() });
        sc.sounds.push(PlacedSound { name: "Birds".into(), sound: "s1".into(), ..PlacedSound::default() });
        sc
    }

    fn names() -> (Vec<(String, String)>, Vec<(String, String)>) {
        (vec![("m1".into(), "House".into())], vec![("s1".into(), "birds.ogg".into())])
    }

    #[test]
    fn the_list_is_models_lights_views_billboards_sounds() {
        let sc = scene();
        let (m, s) = names();
        let n = Names { models: &m, sounds: &s, people: &[] };
        let list: Vec<(String, &str)> = rows(&sc).into_iter().map(|r| (name(&sc, r, &n), kind_name(&sc, r))).collect();
        let want = [("House", "Model"), ("Sun", "Sun"), ("Lamp", "Point light"), ("Front", "Camera"), ("Person", "Billboard"), ("Birds", "Sound")];
        assert_eq!(list.iter().map(|(a, b)| (a.as_str(), *b)).collect::<Vec<_>>(), want);
    }

    #[test]
    fn days_and_their_dates() {
        assert_eq!(text_of_day(172), "21/06");
        assert_eq!(day_of_text("21/06"), 172);
        assert_eq!(day_of_text("1-1"), 1);
        assert_eq!(day_of_text("31/12"), 365);
        assert_eq!(day_of_text("30/02"), 0);
        assert_eq!(day_of_text("junk"), 0);
    }

    #[test]
    fn a_sun_study_is_typed_in_the_table() {
        let mut sc = scene();
        assert_eq!(sun_hour_text(&sc.lights[0]), "-");
        assert_eq!(set_prop(&mut sc, Row::Light(0), "hour", "9").as_deref(), Some("9"));
        let s = sc.lights[0].study.unwrap();
        assert_eq!((s.hour, s.day, s.latitude), (9.0, 172, -34.6));
        assert_eq!(sc.lights[0].position, s.direction());
        assert_eq!(set_prop(&mut sc, Row::Light(0), "hour", "30"), None); // refused
        assert_eq!(set_prop(&mut sc, Row::Light(0), "day", "1/1").as_deref(), Some("01/01"));
        // typing a direction goes back to a typed one
        set_prop(&mut sc, Row::Light(0), "x", "0.5");
        assert!(sc.lights[0].study.is_none());
        assert_eq!(set_prop(&mut sc, Row::Light(0), "north", "90").as_deref(), Some("90")); // starts a study at noon
        assert_eq!(sc.lights[0].study.unwrap().hour, 12.0);
        // a lamp has no study
        assert_eq!(set_prop(&mut sc, Row::Light(1), "hour", "9"), None);
    }

    #[test]
    fn the_cells_refuse_what_is_not_valid() {
        let mut sc = scene();
        assert_eq!(set_prop(&mut sc, Row::Billboard(0), "height", "0"), None);
        assert_eq!(set_prop(&mut sc, Row::Billboard(0), "height", "2,5").as_deref(), Some("2.5"));
        assert_eq!(set_prop(&mut sc, Row::Sound(0), "conegain", "1.5"), None);
        assert_eq!(set_prop(&mut sc, Row::Sound(0), "kind", "z").as_deref(), Some("Zone"));
        assert_eq!(set_prop(&mut sc, Row::Light(0), "color", "#FF8000").as_deref(), Some("#FF8000"));
        assert_eq!(sc.lights[0].color, 0xFF8000);
        assert_eq!(set_prop(&mut sc, Row::Light(0), "name", ""), None);
        assert_eq!(set_prop(&mut sc, Row::Placement(0), "rz", "abc"), None);
        assert_eq!(set_prop(&mut sc, Row::Placement(0), "rz", "90").as_deref(), Some("90"));
        assert_eq!(sc.placements[0].rotation[2], 90.0);
        assert_eq!(set_prop(&mut sc, Row::Light(1), "intensity", "-3").as_deref(), Some("0"));
    }

    #[test]
    fn a_saved_view_is_edited_by_its_eye_and_target() {
        let mut sc = scene();
        sc.cameras[0].view = Orbit { target: [0.0, 1.0, 0.0], distance: 10.0, yaw: 0.0, pitch: 0.0, fov: 45.0 };
        let (m, s) = names();
        let n = Names { models: &m, sounds: &s, people: &[] };
        let eye_z = props(&sc, Row::Camera(0), &n).into_iter().find(|p| p.key == "eyez").unwrap().value;
        assert_eq!(eye_z, "10");
        set_prop(&mut sc, Row::Camera(0), "eyex", "10");
        let o = sc.cameras[0].view;
        assert!((o.yaw - 45.0).abs() < 1e-9 && (eye(&o)[0] - 10.0).abs() < 1e-9);
        assert_eq!(set_prop(&mut sc, Row::Camera(0), "lens", "5"), None);
        assert_eq!(set_prop(&mut sc, Row::Camera(0), "lens", "50").as_deref(), Some("50"));
        assert!((sc.cameras[0].view.lens_mm() - 50.0).abs() < 0.01);
    }

    #[test]
    fn the_sun_rows_move_the_scenes_sun() {
        let mut sc = scene();
        assert_eq!(the_sun(&sc), Some(0));
        assert!(sun_text(&sc).starts_with("Sun: typed direction"));
        assert!(set_sun_time(&mut sc, 12.0, Some(172)));
        assert!(sun_text(&sc).starts_with("Sun: ") && sun_text(&sc).ends_with("high"));
        assert!(set_sun_time(&mut sc, 0.0, None));
        assert_eq!(sun_text(&sc), "Sun: below the horizon (night)");
        sc.lights[0].enabled = false;
        assert_eq!(sun_text(&sc), "Sun: switched off");
        assert!(set_sun_time(&mut sc, 9.0, None) && sc.lights[0].enabled);
        let dusk = dusk_hour(&sc).unwrap();
        assert!(dusk > 12.0 && dusk < 24.0);
        sc.lights.remove(0);
        assert!(!set_sun_time(&mut sc, 9.0, None));
        assert_eq!(sun_text(&sc), "Sun: none in this scene");
        assert_eq!(clock_text(9.5), "09:30");
    }

    #[test]
    fn an_everywhere_sound_has_no_position() {
        let mut sc = scene();
        sc.sounds[0].kind = sound_kind::EVERYWHERE;
        let (m, s) = names();
        let n = Names { models: &m, sounds: &s, people: &[] };
        let keys: Vec<&str> = props(&sc, Row::Sound(0), &n).iter().map(|p| p.key).collect();
        assert_eq!(keys, ["name", "type", "on", "kind"]);
    }
}
