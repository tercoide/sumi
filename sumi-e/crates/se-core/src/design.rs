//! sumi-e's own parts of a design (`Design.Environments`, `Scenes`, `Sounds`, `SoundMix`, `Sprites`), read
//! from and written into the shared [`Project`] as `JsonFile.LoadFile` / `SaveFile` do. The tables, Assets and
//! Models stay in the `Project`.

use serde_json::Value;
use sumi_file::Project;

use crate::scene::{Environment, Scene, SoundClip, SoundMix, Sprite};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneData {
    pub environments: Vec<Environment>,
    pub sounds: Vec<SoundClip>,
    pub sound_mix: SoundMix,
    pub sprites: Vec<Sprite>,
    pub scenes: Vec<Scene>,
}

impl SceneData {
    /// `LoadEnvironments`, `LoadSounds` and `LoadScenes`, in that order (scenes look their environment up).
    /// Not yet: new ids for an environment or scene without one (`sumi.NewId`, the design's handle seed), the
    /// first scene made when there is none (`sumi.AddScene`) and an environment made for a scene when the
    /// design has none (`AddEnvironment`); a file sumi-e wrote always has them.
    pub fn from_project(p: &Project) -> Self {
        let mut d = SceneData::default();
        for c in objects(p.extra.get("Environments")) {
            let mut e = Environment::from_json(c);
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
            let mut sc = Scene::from_json(c, &d.environments);
            if sc.environment.is_empty() {
                // sumie.DefaultEnvironment: the design's first
                if let Some(e) = d.environments.first() {
                    sc.environment = e.id.clone();
                }
            }
            if sc.name.is_empty() {
                sc.name = unique_scene_name(&d.scenes);
            }
            d.scenes.push(sc);
        }
        d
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
