//! sumi-e's own parts of a design (`Design.Environments`, `Scenes`, `Sounds`, `SoundMix`, `Sprites`), read
//! from and written into the shared [`Project`] as `JsonFile.LoadFile` / `SaveFile` do. The tables, Assets and
//! Models stay in the `Project`.

use serde_json::Value;
use sumi_file::Project;

use crate::scene::{Environment, Light, LightKind, Scene, SoundClip, SoundMix, Sprite};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneData {
    pub environments: Vec<Environment>,
    pub sounds: Vec<SoundClip>,
    pub sound_mix: SoundMix,
    pub sprites: Vec<Sprite>,
    pub scenes: Vec<Scene>,
}

impl SceneData {
    /// `LoadEnvironments`, `LoadSounds` and `LoadScenes` with handles from the project's seed (not stored: see
    /// [`crate::Design`], which keeps the seed).
    pub fn from_project(p: &Project) -> Self {
        let mut seed = p.drawing.get("HandSeed").and_then(Value::as_i64).unwrap_or(crate::project::FIRST_SEED);
        Self::load(p, &mut || {
            seed += 1;
            format!("{seed:X}")
        })
    }

    /// `LoadEnvironments`, `LoadSounds` and `LoadScenes`, in that order (scenes look their environment up);
    /// `new_id` is `sumi.NewId`. An environment without an id or with a repeated one gets a new one, and
    /// "Environment<n>" without a name; each scene spends a handle (`New Scene`), keeps the file's id unless it
    /// is empty or repeated, is "<new scene>" without a name (an empty name is never read) and takes the first
    /// environment when its own isn't there (one is made if the design has none); a design without scenes gets
    /// `sumi.AddScene`'s.
    pub fn load(p: &Project, new_id: &mut dyn FnMut() -> String) -> Self {
        let mut d = SceneData::default();
        for c in objects(p.extra.get("Environments")) {
            let mut e = Environment::from_json(c);
            if e.id.is_empty() || d.environments.iter().any(|x| x.id == e.id) {
                e.id = new_id();
            }
            if e.name.is_empty() {
                e.name = format!("Environment{}", d.environments.len() + 1);
            }
            d.environments.push(e);
        }
        d.sounds = objects(p.extra.get("Sounds")).map(SoundClip::from_json).collect();
        if let Some(Value::Object(m)) = p.extra.get("SoundMix") {
            d.sound_mix = SoundMix::from_json(m);
        }
        for c in objects(p.extra.get("Sprites")) {
            let s = Sprite::from_json(c);
            // a Collection keyed by id: the last with an id wins its place
            match d.sprites.iter_mut().find(|x| x.id == s.id) {
                Some(x) => *x = s,
                None => d.sprites.push(s),
            }
        }
        for c in p.scenes.iter().filter_map(Value::as_object) {
            let made = new_id(); // New Scene
            let mut sc = Scene::from_json(c, &d.environments);
            if sc.id.is_empty() {
                sc.id = made;
            }
            if sc.environment.is_empty() {
                sc.environment = d.default_environment(new_id);
            }
            if sc.name.is_empty() {
                sc.name = "<new scene>".into();
            }
            if d.scenes.iter().any(|x| x.id == sc.id) {
                sc.id = new_id();
            }
            d.scenes.push(sc);
        }
        if d.scenes.is_empty() {
            d.add_scene(new_id);
        }
        d
    }

    /// `sumie.DefaultEnvironment`: the design's first; made if it has none.
    pub fn default_environment(&mut self, new_id: &mut dyn FnMut() -> String) -> String {
        if let Some(e) = self.environments.first() {
            return e.id.clone();
        }
        self.add_environment("", new_id)
    }

    /// `sumie.AddEnvironment`: named "Environment<n>" (the first free) without a name; returns its id.
    pub fn add_environment(&mut self, name: &str, new_id: &mut dyn FnMut() -> String) -> String {
        let name = if name.is_empty() {
            (1..)
                .map(|i| format!("Environment{i}"))
                .find(|n| !self.environments.iter().any(|e| e.name.eq_ignore_ascii_case(n)))
                .unwrap()
        } else {
            name.to_string()
        };
        let e = Environment { id: new_id(), name, ..Environment::default() };
        let id = e.id.clone();
        self.environments.push(e);
        id
    }

    /// `sumi.AddScene` (no name: the first free "Scene<n>"): with the default environment (`Attached`) and a
    /// sun so that it is seen shaded. Returns its index.
    pub fn add_scene(&mut self, new_id: &mut dyn FnMut() -> String) -> usize {
        new_id(); // New Scene
        let mut sc = Scene { name: unique_scene_name(&self.scenes), id: new_id(), ..Scene::default() };
        sc.environment = self.default_environment(new_id);
        sc.lights.push(Light {
            name: "Sun 1".into(),
            kind: LightKind::Sun,
            position: [0.4, 1.0, 0.7],
            intensity: 0.75,
            ..Light::default()
        });
        self.scenes.push(sc);
        self.scenes.len() - 1
    }

    /// Writes them back where `SaveFile` puts them.
    pub fn write_into(&self, p: &mut Project) {
        let set = |p: &mut Project, k: &str, v: Value| {
            p.extra.insert(k.into(), v);
        };
        set(p, "Environments", self.environments.iter().map(Environment::to_json).collect());
        set(p, "Sounds", self.sounds.iter().map(SoundClip::to_json).collect());
        set(p, "SoundMix", self.sound_mix.to_json());
        set(p, "Sprites", self.sprites.iter().map(Sprite::to_json).collect());
        p.scenes = self.scenes.iter().map(Scene::to_json).collect();
    }

    pub fn environment(&self, id: &str) -> Option<&Environment> {
        self.environments.iter().find(|e| e.id == id)
    }

    /// `sumie.EnvironmentUsers`: how many scenes use it.
    pub fn environment_users(&self, id: &str) -> usize {
        self.scenes.iter().filter(|s| s.environment == id).count()
    }
}

fn objects(v: Option<&Value>) -> impl Iterator<Item = &serde_json::Map<String, Value>> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

/// `sumi.UniqueSceneName`: "Scene<n>", the first n no scene has (case ignored).
pub fn unique_scene_name(scenes: &[Scene]) -> String {
    (1..)
        .map(|i| format!("Scene{i}"))
        .find(|n| !scenes.iter().any(|s| s.name.eq_ignore_ascii_case(n)))
        .unwrap()
}
