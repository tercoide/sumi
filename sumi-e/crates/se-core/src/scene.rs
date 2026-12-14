//! What a scene is made of, as sumi-e saves it: `Scene.class` and the classes of `.src/Drawing/3D` it holds
//! (`ScenePlacement`, `SceneLight`, `SceneCamera` + `glCamera`, `SceneSprite`, `SceneSound`), the named
//! `Environment`s scenes share, and the design's sounds (`SoundClip`, `SoundMix`) and sprites (`Sprite`).
//! Each type has Gambas' defaults, `from_json` as its `ImportJson` and `to_json` as its `ExportJson`.

use serde_json::{json, Map, Value};

use crate::json::*;

/// `Environment.class`: what surrounds a scene (behind it, weather, ambient light, ground, grass, wind).
#[derive(Debug, Clone, PartialEq)]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub background: i64,
    pub ambient_color: i64,
    /// 0 to 1
    pub ambient: f64,
    /// A plane that takes shadows and reflections.
    pub ground: bool,
    pub ground_color: i64,
    /// A texture of the design by name; "" = `ground_color`.
    pub ground_texture: String,
    /// Over a photo: meters in which the ground fades past the grass; 0 = no.
    pub ground_fade: f64,
    /// What is behind: 0 the background colour, 1 a sky, 2 a 360 degree photo.
    pub kind: i64,
    /// The equirectangular photo's file.
    pub photo: String,
    /// Degrees the photo is turned.
    pub rotation: f64,
    /// Degrees the photo's width covers; under 360 it repeats mirrored.
    pub span: f64,
    /// The photo's height at the eyes, 0 = top.
    pub horizon: f64,
    /// How much the sky or photo lights, instead of the ambient light.
    pub light: f64,
    pub clouds: f64,
    pub rain: f64,
    pub snow: f64,
    /// 0 to 1: what is far fades into the sky.
    pub fog: f64,
    /// Steps: each doubles the light.
    pub exposure: f64,
    pub grass: bool,
    pub grass_color: i64,
    /// Blades per m², near the camera.
    pub grass_density: f64,
    /// Meters.
    pub grass_height: f64,
    /// km/h
    pub wind: f64,
    /// Degrees, where it blows: 0 = +X, 90 = +Z.
    pub wind_direction: f64,
    /// 0 to 1
    pub wind_gust: f64,
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            id: String::new(),
            name: String::new(),
            background: 0, // Color.Black
            ambient_color: 0xFF_FFFF,
            ambient: 0.3,
            ground: true,
            ground_color: 0x80_8078,
            ground_texture: String::new(),
            ground_fade: 10.0,
            kind: 0,
            photo: String::new(),
            rotation: 0.0,
            span: 360.0,
            horizon: 0.5,
            light: 1.0,
            clouds: 0.0,
            rain: 0.0,
            snow: 0.0,
            fog: 0.0,
            exposure: 0.0,
            grass: false,
            grass_color: 0x58_7D19,
            grass_density: 300.0,
            grass_height: 0.2,
            wind: 10.0,
            wind_direction: 0.0,
            wind_gust: 0.3,
        }
    }
}

impl Environment {
    /// `ImportJson`: what isn't there keeps its default.
    pub fn from_json(c: &Obj) -> Self {
        let mut e = Environment::default();
        if truthy(c, "id") {
            e.id = string(c, "id");
        }
        if truthy(c, "Name") {
            e.name = string(c, "Name");
        }
        i64_if(c, "background", &mut e.background);
        i64_if(c, "ambient_color", &mut e.ambient_color);
        f64_if(c, "ambient", &mut e.ambient);
        bool_if(c, "ground", &mut e.ground);
        i64_if(c, "ground_color", &mut e.ground_color);
        if truthy(c, "ground_texture") {
            e.ground_texture = string(c, "ground_texture");
        }
        f64_if(c, "ground_fade", &mut e.ground_fade);
        i64_if(c, "kind", &mut e.kind);
        if truthy(c, "photo") {
            e.photo = string(c, "photo");
        }
        f64_if(c, "rotation", &mut e.rotation);
        f64_if(c, "span", &mut e.span);
        f64_if(c, "horizon", &mut e.horizon);
        f64_if(c, "light", &mut e.light);
        f64_if(c, "clouds", &mut e.clouds);
        f64_if(c, "rain", &mut e.rain);
        f64_if(c, "snow", &mut e.snow);
        f64_if(c, "fog", &mut e.fog);
        f64_if(c, "exposure", &mut e.exposure);
        bool_if(c, "grass", &mut e.grass);
        i64_if(c, "grass_color", &mut e.grass_color);
        f64_if(c, "grass_density", &mut e.grass_density);
        f64_if(c, "grass_height", &mut e.grass_height);
        f64_if(c, "wind", &mut e.wind);
        f64_if(c, "wind_direction", &mut e.wind_direction);
        f64_if(c, "wind_gust", &mut e.wind_gust);
        e
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": text(&self.id), "Name": text(&self.name), "background": self.background,
            "ambient_color": self.ambient_color, "ambient": num(self.ambient), "ground": self.ground,
            "ground_color": self.ground_color, "ground_texture": text(&self.ground_texture),
            "ground_fade": num(self.ground_fade), "kind": self.kind, "photo": text(&self.photo),
            "rotation": num(self.rotation), "span": num(self.span), "horizon": num(self.horizon),
            "light": num(self.light), "clouds": num(self.clouds), "rain": num(self.rain), "snow": num(self.snow),
            "fog": num(self.fog), "exposure": num(self.exposure), "grass": self.grass,
            "grass_color": self.grass_color, "grass_density": num(self.grass_density),
            "grass_height": num(self.grass_height), "wind": num(self.wind),
            "wind_direction": num(self.wind_direction), "wind_gust": num(self.wind_gust)
        })
        .as_object()
        .map(|o| {
            // a Collection doesn't keep a key set to an empty text (Null)
            let mut o = o.clone();
            o.retain(|_, v| !v.is_null());
            Value::Object(o)
        })
        .unwrap()
    }

    /// `Overcast`: how much the sky is covered; rain and snow cover it too and the sun loses strength.
    pub fn overcast(&self) -> f64 {
        self.clouds.max((self.rain * 0.9).max(self.snow * 0.8))
    }

    /// `GroundFadeNow`: only over a photo, which has its own ground.
    pub fn ground_fade_now(&self) -> f64 {
        if self.kind == 2 && !self.photo.is_empty() {
            self.ground_fade
        } else {
            0.0
        }
    }

    /// `EnvSpanTiled`: the degrees the photo really covers, a whole turn in an even number of copies so that
    /// mirrored they close.
    pub fn span_tiled(&self) -> f64 {
        let mut n = ((360.0 / self.span.max(1.0)).round() as i64).max(1);
        if n > 1 && n % 2 != 0 {
            n += 1;
        }
        360.0 / n as f64
    }

    /// `FogDensity`: light the air takes per meter (at distance d, e^(-density d) of the solid is seen).
    pub fn fog_density(&self) -> f64 {
        self.fog * self.fog * 0.05
    }
}

/// `ScenePlacement`: a Model of the design put in the scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// By id: survives a rename.
    pub model: String,
    /// Where the Model's origin goes.
    pub position: [f64; 3],
    /// Degrees around X, Y and Z, applied X first, then Y, then Z.
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    pub visible: bool,
}

impl Default for Placement {
    fn default() -> Self {
        Placement {
            model: String::new(),
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
            visible: true,
        }
    }
}

impl Placement {
    pub fn from_json(c: &Obj) -> Self {
        let d = Placement::default();
        let mut p = Placement {
            model: string(c, "model"),
            position: xyz(c.get("position"), d.position),
            rotation: xyz(c.get("rotation"), d.rotation),
            scale: xyz(c.get("scale"), d.scale),
            ..d
        };
        bool_if(c, "visible", &mut p.visible);
        p
    }

    pub fn to_json(&self) -> Value {
        json!({"model": text(&self.model), "position": point(self.position), "rotation": point(self.rotation),
               "scale": point(self.scale), "visible": self.visible})
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightKind {
    /// Directional: `position` is the direction it comes from.
    Sun,
    /// Placed at `position`.
    Omni,
}

/// A sun placed by a sun study (`SceneLight.SunLatitude`...).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunStudy {
    /// Degrees, south negative.
    pub latitude: f64,
    /// Day of the year, 1 to 365.
    pub day: i64,
    /// Solar time, hours (12 = noon).
    pub hour: f64,
    /// Where north is: degrees clockwise (seen from above) from -Z.
    pub north: f64,
}

impl SunStudy {
    /// `PlaceSun`: the sun's direction, declination by Cooper's formula, rounded to 1e-6 as Gambas does.
    pub fn direction(&self) -> [f64; 3] {
        let decl = 23.44f64.to_radians() * (360.0 / 365.0 * (284.0 + self.day as f64)).to_radians().sin();
        let lat = self.latitude.to_radians();
        let h = (15.0 * (self.hour - 12.0)).to_radians();
        let e = -decl.cos() * h.sin();
        let n = lat.cos() * decl.sin() - lat.sin() * decl.cos() * h.cos();
        let u = lat.sin() * decl.sin() + lat.cos() * decl.cos() * h.cos();
        let fnorth = self.north.to_radians();
        let r = |x: f64| (x * 1e6).round() / 1e6;
        [
            r(n * fnorth.sin() + e * fnorth.cos()),
            r(u),
            r(-n * fnorth.cos() + e * fnorth.sin()),
        ]
    }

    /// `SunsetHour`: the solar time of sunset; 24 if it doesn't set, 12 if it doesn't rise.
    pub fn sunset_hour(&self) -> f64 {
        let decl = 23.44f64.to_radians() * (360.0 / 365.0 * (284.0 + self.day as f64)).to_radians().sin();
        let c = -self.latitude.to_radians().tan() * decl.tan();
        if c <= -1.0 {
            24.0
        } else if c >= 1.0 {
            12.0
        } else {
            12.0 + c.acos().to_degrees() / 15.0
        }
    }
}

/// `SceneLight`
#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    pub name: String,
    pub kind: LightKind,
    pub position: [f64; 3],
    pub color: i64,
    /// 0 to 1
    pub intensity: f64,
    pub enabled: bool,
    /// Casts a shadow when the scene has `shadows`.
    pub shadow: bool,
    /// Only a sun; `None` = its direction is typed (`SunHour` -1).
    pub study: Option<SunStudy>,
}

impl Default for Light {
    fn default() -> Self {
        Light {
            name: String::new(),
            kind: LightKind::Omni,
            position: [0.0; 3],
            color: 0xFF_FFFF,
            intensity: 1.0,
            enabled: true,
            shadow: true,
            study: None,
        }
    }
}

impl Light {
    pub fn from_json(c: &Obj) -> Self {
        let d = Light::default();
        let mut l = Light {
            name: string(c, "name"),
            kind: if c.get("kind").and_then(Value::as_str) == Some("sun") {
                LightKind::Sun
            } else {
                LightKind::Omni
            },
            position: xyz(c.get("position"), d.position),
            ..d
        };
        i64_if(c, "color", &mut l.color);
        f64_if(c, "intensity", &mut l.intensity);
        bool_if(c, "enabled", &mut l.enabled);
        bool_if(c, "shadow", &mut l.shadow);
        if let Some(Value::Object(s)) = c.get("study") {
            let g = |k: &str| s.get(k).map(as_f64).unwrap_or(0.0);
            let study = SunStudy {
                latitude: g("latitude"),
                day: s.get("day").map(as_i64).unwrap_or(0),
                hour: g("hour"),
                north: g("north"),
            };
            // Gambas keeps the study's values on any light, and PlaceSun moves it when the hour is >= 0
            if study.hour >= 0.0 {
                l.position = study.direction();
                l.study = Some(study);
            }
        }
        l
    }

    pub fn to_json(&self) -> Value {
        let mut j = json!({
            "name": text(&self.name),
            "kind": if self.kind == LightKind::Sun { "sun" } else { "omni" },
            "position": point(self.position), "color": self.color, "intensity": num(self.intensity),
            "enabled": self.enabled, "shadow": self.shadow
        });
        if let (LightKind::Sun, Some(s)) = (self.kind, &self.study) {
            j["study"] = json!({"latitude": num(s.latitude), "day": s.day, "hour": num(s.hour), "north": num(s.north)});
        }
        j
    }

    /// `Shines`: on, with some intensity, and a studied sun above the horizon.
    pub fn shines(&self) -> bool {
        if !self.enabled || self.intensity <= 0.0 {
            return false;
        }
        !(self.kind == LightKind::Sun && self.study.is_some() && self.position[1] <= 0.0)
    }
}

/// What `glCamera.ExportJson` saves: an orbit around `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orbit {
    pub target: [f64; 3],
    pub distance: f64,
    /// Degrees around the world's Y.
    pub yaw: f64,
    /// Degrees of elevation.
    pub pitch: f64,
    /// Vertical field of view, degrees: the lens of a scene camera.
    pub fov: f64,
}

/// `glCamera.MinDistance`
pub const MIN_DISTANCE: f64 = 0.01;

impl Default for Orbit {
    fn default() -> Self {
        Orbit {
            target: [0.0; 3],
            distance: 100.0,
            // glCamera._new
            yaw: 45.0,
            pitch: 20.0,
            fov: 45.0,
        }
    }
}

impl Orbit {
    pub fn from_json(c: &Obj) -> Self {
        let mut o = Orbit {
            target: xyz(c.get("target"), [0.0; 3]),
            ..Orbit::default()
        };
        if let Some(v) = c.get("distance") {
            o.distance = as_f64(v).max(MIN_DISTANCE);
        }
        f64_if(c, "yaw", &mut o.yaw);
        f64_if(c, "pitch", &mut o.pitch);
        if let Some(v) = c.get("fov") {
            o.fov = as_f64(v).clamp(5.0, 120.0);
        }
        o
    }

    pub fn to_json(&self) -> Value {
        let mut j = json!({"target": point(self.target), "distance": num(self.distance), "yaw": num(self.yaw),
                           "pitch": num(self.pitch)});
        if self.fov != 45.0 {
            j["fov"] = num(self.fov);
        }
        j
    }

    /// `glCamera.LensOf`: the focal length in mm of a full frame camera (24 mm high) with this field of view.
    pub fn lens_mm(&self) -> f64 {
        12.0 / (self.fov.to_radians() / 2.0).tan()
    }
}

/// `SceneCamera`: a saved view.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SavedCamera {
    pub name: String,
    pub view: Orbit,
}

impl SavedCamera {
    pub fn from_json(c: &Obj) -> Self {
        SavedCamera {
            name: string(c, "name"),
            view: Orbit::from_json(c),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut j = self.view.to_json();
        j["name"] = text(&self.name);
        j
    }
}

/// `SceneSprite` (a billboard on screen): a picture standing at a point, facing the camera.
#[derive(Debug, Clone, PartialEq)]
pub struct Billboard {
    pub name: String,
    pub image: String,
    /// The middle of its bottom edge.
    pub position: [f64; 3],
    /// Meters.
    pub height: f64,
    pub visible: bool,
    pub shadow: bool,
}

impl Default for Billboard {
    fn default() -> Self {
        Billboard {
            name: String::new(),
            image: String::new(),
            position: [0.0; 3],
            height: 1.75,
            visible: true,
            shadow: true,
        }
    }
}

impl Billboard {
    pub fn from_json(c: &Obj) -> Self {
        let mut b = Billboard {
            name: string(c, "name"),
            image: string(c, "image"),
            ..Billboard::default()
        };
        if truthy(c, "position") {
            b.position = xyz(c.get("position"), b.position);
        }
        f64_if(c, "height", &mut b.height);
        bool_if(c, "visible", &mut b.visible);
        bool_if(c, "shadow", &mut b.shadow);
        b
    }

    pub fn to_json(&self) -> Value {
        json!({"name": text(&self.name), "image": text(&self.image), "position": point(self.position),
               "height": num(self.height), "visible": self.visible, "shadow": self.shadow})
    }
}

/// `SceneSound.Kind`
pub mod sound_kind {
    pub const EVERYWHERE: i64 = 0;
    /// From `position`, (1 - d / reach)².
    pub const POINT: i64 = 1;
    /// Starts within `reach`, fades out on leaving.
    pub const ZONE: i64 = 2;
}

/// `SceneSound`: a sound of the design put in the scene.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedSound {
    pub name: String,
    /// A [`SoundClip`] of the design, by id.
    pub sound: String,
    pub kind: i64,
    pub position: [f64; 3],
    /// Meters.
    pub reach: f64,
    /// Degrees; 0 = none.
    pub cone: f64,
    /// 0 to 1, looking away.
    pub cone_gain: f64,
    pub visible: bool,
}

impl Default for PlacedSound {
    fn default() -> Self {
        PlacedSound {
            name: String::new(),
            sound: String::new(),
            kind: sound_kind::POINT,
            position: [0.0; 3],
            reach: 15.0,
            cone: 0.0,
            cone_gain: 0.3,
            visible: true,
        }
    }
}

impl PlacedSound {
    pub fn from_json(c: &Obj) -> Self {
        let mut s = PlacedSound {
            name: string(c, "name"),
            sound: string(c, "sound"),
            ..PlacedSound::default()
        };
        i64_if(c, "kind", &mut s.kind);
        if truthy(c, "position") {
            s.position = xyz(c.get("position"), s.position);
        }
        f64_if(c, "reach", &mut s.reach);
        f64_if(c, "cone", &mut s.cone);
        f64_if(c, "cone_gain", &mut s.cone_gain);
        bool_if(c, "visible", &mut s.visible);
        s
    }

    pub fn to_json(&self) -> Value {
        json!({"name": text(&self.name), "sound": text(&self.sound), "kind": self.kind,
               "position": point(self.position), "reach": num(self.reach), "cone": num(self.cone),
               "cone_gain": num(self.cone_gain), "visible": self.visible})
    }
}

/// Keys of a scene that are typed here; the rest of its object (the old sheet's paper, pan and zoom, its print
/// style...) is kept as it came, in its place.
const SCENE_LISTS: [&str; 8] = [
    "placements",
    "lights",
    "environment",
    "grass_area",
    "camera",
    "cameras",
    "sprites",
    "sounds",
];

/// Keys of scenes before version 28 that `UpgradeEnvironments` copied into the scene's environment: Gambas
/// leaves them out on save (it writes only the scene's properties), and so does this.
const MOVED_TO_ENVIRONMENT: [&str; 5] = [
    "BackGroundColor",
    "ambient",
    "GroundEnabled",
    "GroundColor",
    "GroundTexture",
];

/// `Scene.class`
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub id: String,
    pub name: String,
    pub placements: Vec<Placement>,
    pub lights: Vec<Light>,
    /// One of the design's environments, by id; "" = a private one (a scene alone, not in a design).
    pub environment: String,
    /// Where the grass grows, [x0, z0, x1, z1] in scene coordinates; `None` = everywhere.
    pub grass_area: Option<Vec<f64>>,
    /// The orbit of the scene's own view.
    pub camera: Orbit,
    pub cameras: Vec<SavedCamera>,
    pub billboards: Vec<Billboard>,
    pub figures: Vec<PlacedFigure>,
    pub sounds: Vec<PlacedSound>,
    /// Y of the ground plane.
    pub ground_height: f64,
    pub shadows: bool,
    pub reflections: bool,
    pub emissive: bool,
    pub show_lines: bool,
    pub draw_grid: bool,
    pub section_on: bool,
    /// The cut is across 0 = X, 1 = Y (a plan cut), 2 = Z.
    pub section_axis: i64,
    /// Meters along that axis.
    pub section_at: f64,
    /// False: what is below / before it stays.
    pub section_flip: bool,
    /// The rest of the scene's object, as it came.
    pub rest: Obj,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            id: String::new(),
            name: String::new(),
            placements: Vec::new(),
            lights: Vec::new(),
            environment: String::new(),
            grass_area: None,
            camera: Orbit::default(),
            cameras: Vec::new(),
            billboards: Vec::new(),
            figures: Vec::new(),
            sounds: Vec::new(),
            ground_height: 0.0,
            shadows: true,
            reflections: true,
            emissive: true,
            show_lines: true,
            draw_grid: true,
            section_on: false,
            section_axis: 1,
            section_at: 1.2,
            section_flip: false,
            rest: Map::new(),
        }
    }
}

fn list<'a>(c: &'a Obj, k: &str) -> impl Iterator<Item = &'a Obj> {
    c.get(k)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

impl Scene {
    /// `ImportJson`; `environments` are the design's ids (an unknown one leaves the scene its private one).
    pub fn from_json(c: &Obj, environments: &[Environment]) -> Self {
        let mut s = Scene {
            id: string(c, "id"),
            name: string(c, "Name"),
            ..Scene::default()
        };
        f64_if(c, "GroundHeight", &mut s.ground_height);
        bool_if(c, "Shadows", &mut s.shadows);
        bool_if(c, "Reflections", &mut s.reflections);
        bool_if(c, "Emissive", &mut s.emissive);
        bool_if(c, "ShowLines", &mut s.show_lines);
        bool_if(c, "DrawGrid", &mut s.draw_grid);
        bool_if(c, "SectionOn", &mut s.section_on);
        i64_if(c, "SectionAxis", &mut s.section_axis);
        f64_if(c, "SectionAt", &mut s.section_at);
        bool_if(c, "SectionFlip", &mut s.section_flip);
        s.placements = list(c, "placements").map(Placement::from_json).collect();
        s.lights = list(c, "lights").map(Light::from_json).collect();
        if let Some(id) = c.get("environment").and_then(Value::as_str) {
            if environments.iter().any(|e| e.id == id) {
                s.environment = id.into();
            }
        }
        if truthy(c, "grass_area") {
            s.grass_area = Some(floats(c.get("grass_area")));
        }
        if let Some(Value::Object(o)) = c.get("camera") {
            s.camera = Orbit::from_json(o);
        }
        s.cameras = list(c, "cameras").map(SavedCamera::from_json).collect();
        s.billboards = list(c, "sprites").map(Billboard::from_json).collect();
        s.sounds = list(c, "sounds").map(PlacedSound::from_json).collect();
        let mut rest = c.clone();
        for k in SCENE_LISTS.iter().chain(&MOVED_TO_ENVIRONMENT) {
            rest.shift_remove(*k);
        }
        s.rest = rest;
        s
    }

    pub fn to_json(&self) -> Value {
        let mut j = self.rest.clone();
        j.insert("id".into(), text(&self.id));
        j.insert("Name".into(), text(&self.name));
        j.insert("GroundHeight".into(), num(self.ground_height));
        j.insert("Shadows".into(), self.shadows.into());
        j.insert("Reflections".into(), self.reflections.into());
        j.insert("Emissive".into(), self.emissive.into());
        j.insert("ShowLines".into(), self.show_lines.into());
        j.insert("DrawGrid".into(), self.draw_grid.into());
        j.insert("SectionOn".into(), self.section_on.into());
        j.insert("SectionAxis".into(), self.section_axis.into());
        j.insert("SectionAt".into(), num(self.section_at));
        j.insert("SectionFlip".into(), self.section_flip.into());
        j.insert(
            "placements".into(),
            self.placements.iter().map(Placement::to_json).collect(),
        );
        j.insert("lights".into(), self.lights.iter().map(Light::to_json).collect());
        j.insert("environment".into(), text(&self.environment));
        // j["grass_area"] = Null doesn't make the key
        if let Some(a) = &self.grass_area {
            j.insert("grass_area".into(), a.iter().map(|x| num(*x)).collect());
        }
        j.insert("camera".into(), self.camera.to_json());
        if !self.cameras.is_empty() {
            j.insert(
                "cameras".into(),
                self.cameras.iter().map(SavedCamera::to_json).collect(),
            );
        }
        if !self.billboards.is_empty() {
            j.insert(
                "sprites".into(),
                self.billboards.iter().map(Billboard::to_json).collect(),
            );
        }
        if !self.sounds.is_empty() {
            j.insert("sounds".into(), self.sounds.iter().map(PlacedSound::to_json).collect());
        }
        Value::Object(j)
    }
}

/// `SoundClip`: a sound file of the design.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundClip {
    pub id: String,
    pub name: String,
    /// WAV, OGG, MP3 or FLAC.
    pub path: String,
    /// Its strip in the mix ([`SoundMix::GROUPS`]).
    pub group: i64,
    pub volume: f64,
    pub looped: bool,
    /// Seconds.
    pub fade_in: f64,
    pub fade_out: f64,
}

impl Default for SoundClip {
    fn default() -> Self {
        SoundClip {
            id: String::new(),
            name: String::new(),
            path: String::new(),
            group: 0,
            volume: 1.0,
            looped: true,
            fade_in: 0.5,
            fade_out: 1.0,
        }
    }
}

impl SoundClip {
    pub fn from_json(c: &Obj) -> Self {
        let mut s = SoundClip {
            id: string(c, "id"),
            name: string(c, "Name"),
            path: string(c, "path"),
            ..SoundClip::default()
        };
        i64_if(c, "group", &mut s.group);
        f64_if(c, "volume", &mut s.volume);
        bool_if(c, "loop", &mut s.looped);
        f64_if(c, "fade_in", &mut s.fade_in);
        f64_if(c, "fade_out", &mut s.fade_out);
        s
    }

    pub fn to_json(&self) -> Value {
        json!({"id": text(&self.id), "Name": text(&self.name), "path": text(&self.path), "group": self.group,
               "volume": num(self.volume), "loop": self.looped, "fade_in": num(self.fade_in),
               "fade_out": num(self.fade_out)})
    }
}

/// `SoundMix`: the master volume and four groups.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundMix {
    pub master: f64,
    pub volumes: [f64; 4],
    pub mutes: [bool; 4],
}

impl Default for SoundMix {
    fn default() -> Self {
        SoundMix {
            master: 1.0,
            volumes: [1.0; 4],
            mutes: [false; 4],
        }
    }
}

impl SoundMix {
    /// `GroupNames`, to be translated.
    pub const GROUPS: [&'static str; 4] = ["Ambience", "Music", "Effects", "Voices"];

    pub fn from_json(c: &Obj) -> Self {
        let mut m = SoundMix::default();
        f64_if(c, "master", &mut m.master);
        if truthy(c, "volumes") {
            for (i, v) in floats(c.get("volumes")).into_iter().take(4).enumerate() {
                m.volumes[i] = v;
            }
        }
        if let Some(Value::Array(a)) = c.get("mutes") {
            for (i, v) in a.iter().take(4).enumerate() {
                m.mutes[i] = as_bool(v);
            }
        }
        m
    }

    pub fn to_json(&self) -> Value {
        json!({"master": num(self.master), "volumes": self.volumes.iter().map(|x| num(*x)).collect::<Vec<_>>(),
               "mutes": self.mutes})
    }

    /// `Gain`: a group's volume through the master (an unknown group gets the master's).
    pub fn gain(&self, group: i64) -> f64 {
        match usize::try_from(group).ok().filter(|g| *g < 4) {
            None => self.master,
            Some(g) if self.mutes[g] => 0.0,
            Some(g) => self.master * self.volumes[g],
        }
    }
}

/// `Sprite`: something that moves, so far only a name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sprite {
    pub id: String,
    pub name: String,
}

impl Sprite {
    pub fn from_json(c: &Obj) -> Self {
        Sprite { id: string(c, "id"), name: string(c, "Name") }
    }

    pub fn to_json(&self) -> Value {
        json!({"id": text(&self.id), "Name": text(&self.name)})
    }
}

/// A person of the library put in a scene: it stands at `position`, or walks along `path` from the
/// first point at `speed` meters a second.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedFigure {
    pub name: String,
    /// Its `.person` file.
    pub person: String,
    /// Where it stands (the feet), when it has no path.
    pub position: [f64; 3],
    /// Degrees about the vertical, 0 facing +Z.
    pub heading: f64,
    pub path: Vec<[f64; 3]>,
    pub speed: f64,
    /// At the end of the path it goes back to the first point and on.
    pub looping: bool,
    pub visible: bool,
}

impl Default for PlacedFigure {
    fn default() -> Self {
        PlacedFigure { name: String::new(), person: String::new(), position: [0.0; 3], heading: 0.0, path: Vec::new(), speed: 1.3, looping: true, visible: true }
    }
}

impl PlacedFigure {
    pub fn from_json(c: &Obj) -> Self {
        let mut f = PlacedFigure { name: string(c, "name"), person: string(c, "person"), ..PlacedFigure::default() };
        if truthy(c, "position") {
            f.position = xyz(c.get("position"), f.position);
        }
        f64_if(c, "heading", &mut f.heading);
        f64_if(c, "speed", &mut f.speed);
        bool_if(c, "loop", &mut f.looping);
        bool_if(c, "visible", &mut f.visible);
        if let Some(Value::Array(a)) = c.get("path") {
            f.path = a.iter().map(|p| xyz(Some(p), [0.0; 3])).collect();
        }
        f
    }

    pub fn to_json(&self) -> Value {
        json!({"name": text(&self.name), "person": text(&self.person), "position": point(self.position),
               "heading": num(self.heading), "speed": num(self.speed), "loop": self.looping, "visible": self.visible,
               "path": self.path.iter().map(|p| point(*p)).collect::<Vec<_>>()})
    }

    /// Where it is and how it faces `t` seconds into the scene's time.
    pub fn stand(&self, t: f64) -> crate::figure::Stand {
        if self.path.len() < 2 {
            return crate::figure::Stand { at: if self.path.len() == 1 { self.path[0] } else { self.position }, heading: self.heading, walked: 0.0, walking: false };
        }
        crate::figure::along(&self.path, self.speed, self.looping, t, self.heading)
    }
}

impl Placement {
    /// Where the Model's points go in the scene: scale, then turns about X, Y and Z (in that order), then the move.
    pub fn matrix(&self) -> glam::DMat4 {
        use glam::{DMat4, DVec3};
        let r = |a: f64| a.to_radians();
        DMat4::from_translation(DVec3::from_array(self.position))
            * DMat4::from_rotation_z(r(self.rotation[2]))
            * DMat4::from_rotation_y(r(self.rotation[1]))
            * DMat4::from_rotation_x(r(self.rotation[0]))
            * DMat4::from_scale(DVec3::from_array(self.scale))
    }
}

impl Scene {
    /// The direction of the sun the scene's view is lit by (towards it): the first sun that shines.
    pub fn sun_direction(&self) -> Option<[f64; 3]> {
        let l = self.lights.iter().find(|l| l.kind == LightKind::Sun && l.shines())?;
        let p = glam::DVec3::from_array(l.position);
        (p.length() > 1e-9).then(|| p.normalize().to_array())
    }
}

/// A Gambas colour (`&HRRGGBB`) as 0..1 floats.
pub fn rgb(c: i64) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

#[cfg(test)]
mod view_tests {
    use super::*;

    #[test]
    fn a_placement_scales_turns_and_moves() {
        let p = Placement { position: [10.0, 0.0, 0.0], rotation: [0.0, 90.0, 0.0], scale: [2.0, 1.0, 1.0], ..Placement::default() };
        let q = p.matrix().transform_point3(glam::DVec3::X);
        // x doubled to 2, turned 90 degrees about Y to -Z, then moved
        assert!((q - glam::DVec3::new(10.0, 0.0, -2.0)).length() < 1e-9, "{q:?}");
    }

    #[test]
    fn the_scene_is_lit_by_its_first_shining_sun() {
        let mut s = Scene::default();
        assert!(s.sun_direction().is_none());
        s.lights.push(Light { kind: LightKind::Sun, position: [0.0, 2.0, 0.0], enabled: false, ..Light::default() });
        s.lights.push(Light { kind: LightKind::Sun, position: [0.0, 3.0, 0.0], ..Light::default() });
        assert_eq!(s.sun_direction(), Some([0.0, 1.0, 0.0]));
        assert_eq!(rgb(0xFF8000), [1.0, 128.0 / 255.0, 0.0]);
    }
}

impl Environment {
    /// `Environment.Kind`: 0 a plain colour, 1 a procedural sky, 2 a 360 photo.
    pub const KIND_SKY: i64 = 1;

    /// What is behind the scene: the colour, or for a sky a blue that darkens towards night with the sun below the
    /// horizon and greys with the clouds, rain and snow (`overcast`); a photo isn't drawn yet (its colour stands).
    pub fn backdrop(&self, sun: Option<[f64; 3]>) -> [f32; 3] {
        if self.kind != Self::KIND_SKY {
            return rgb(self.background);
        }
        let height = sun.map_or(0.6, |s| s[1]).clamp(-0.3, 1.0);
        // from night (sun well below) to day (sun up), smoothly
        let day = ((height + 0.12) / 0.4).clamp(0.0, 1.0);
        let day = day * day * (3.0 - 2.0 * day);
        let clear = [0.42, 0.62, 0.88];
        let dusk = [0.05, 0.07, 0.16];
        let grey = [0.62, 0.64, 0.67];
        let cover = self.overcast().clamp(0.0, 1.0) as f32;
        let mut c = [0.0f32; 3];
        for i in 0..3 {
            let sky = clear[i] + (grey[i] - clear[i]) * cover;
            c[i] = (dusk[i] + (sky - dusk[i]) * day as f32) * (1.0 + (self.exposure as f32) * 0.1).clamp(0.2, 2.0);
        }
        c.map(|x| x.clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod sky_tests {
    use super::*;

    #[test]
    fn a_sky_goes_dark_at_night_and_grey_under_clouds() {
        let sky = Environment { kind: 1, ..Environment::default() };
        let day = sky.backdrop(Some([0.0, 1.0, 0.0]));
        let night = sky.backdrop(Some([0.0, -0.5, 0.0]));
        assert!(day[2] > 0.8 && night[2] < 0.2);
        let cloudy = Environment { clouds: 1.0, ..sky.clone() }.backdrop(Some([0.0, 1.0, 0.0]));
        assert!(cloudy[2] < day[2] && cloudy[0] > day[0]);
        // a plain colour is its colour
        let plain = Environment { background: 0xFF0000, ..Environment::default() };
        assert_eq!(plain.backdrop(None), [1.0, 0.0, 0.0]);
    }
}
