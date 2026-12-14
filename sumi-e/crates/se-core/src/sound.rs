//! How a placed sound is heard from a camera (`SceneSound`) and when it starts, stops and how loud it is while it
//! plays (`SoundVoice`). No audio here: the window plays what a `Voice` says.

use glam::DVec3;

use crate::scene::{sound_kind, PlacedSound, SoundClip, SoundMix};

/// Degrees past the cone in which it goes down to `cone_gain`.
const CONE_EDGE: f64 = 30.0;

impl PlacedSound {
    /// Whether a camera at `eye` hears it at all: what starts it and, when it stops being so, fades it out.
    pub fn reaches(&self, eye: DVec3) -> bool {
        self.kind == sound_kind::EVERYWHERE || DVec3::from(self.position).distance(eye) < self.reach
    }

    /// 0 to 1: distance and view direction, for a camera at `eye` looking along `dir`. A zone isn't cut at its reach
    /// here: its fade does it.
    pub fn heard(&self, eye: DVec3, dir: DVec3) -> f64 {
        if self.kind == sound_kind::EVERYWHERE {
            return 1.0;
        }
        let to = DVec3::from(self.position) - eye;
        let d = to.length();
        let mut g = 1.0;
        if self.kind == sound_kind::POINT {
            if d >= self.reach {
                return 0.0;
            }
            g = (1.0 - d / self.reach).powi(2);
        }
        if self.cone <= 0.0 || d < 0.001 {
            return g;
        }
        let angle = (to.dot(dir.normalize_or_zero()) / d).clamp(-1.0, 1.0).acos().to_degrees();
        if angle <= self.cone / 2.0 {
            return g;
        }
        let t = ((angle - self.cone / 2.0) / CONE_EDGE).min(1.0);
        g * (1.0 + (self.cone_gain - 1.0) * t)
    }
}

/// One sound while the scene is listened to.
#[derive(Debug, Clone, Default)]
pub struct Voice {
    pub playing: bool,
    inside: bool,
    /// 0 to 1.
    fade: f64,
    /// What goes to the speakers, 0 to 1.
    pub gain: f64,
}

/// What the player has to do after `Voice::advance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Start,
    Stop,
}

impl Voice {
    /// The camera moved, or `seconds` went by.
    #[allow(clippy::too_many_arguments)]
    pub fn advance(&mut self, placed: &PlacedSound, clip: &SoundClip, mix: &SoundMix, eye: DVec3, dir: DVec3, seconds: f64) -> Option<Cue> {
        let inside = placed.visible && placed.reaches(eye);
        let mut cue = None;
        if inside && !self.inside && !self.playing {
            self.playing = true;
            self.fade = 0.0;
            cue = Some(Cue::Start);
        }
        self.inside = inside;
        let step = |fade: f64| if fade > 0.0 { seconds / fade } else { 1.0 };
        if inside {
            self.fade = (self.fade + step(clip.fade_in)).min(1.0);
        } else {
            self.fade = (self.fade - step(clip.fade_out)).max(0.0);
            if self.fade == 0.0 && self.playing {
                self.playing = false;
                cue = Some(Cue::Stop);
            }
        }
        self.gain = (self.fade * clip.volume * mix.gain(clip.group) * placed.heard(eye, dir)).min(1.0);
        cue
    }

    /// A sound that doesn't loop reached its end: it doesn't start again until the camera leaves and comes back.
    pub fn ended(&mut self) {
        self.playing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_cone_and_fades() {
        let mut s = PlacedSound { reach: 10.0, ..PlacedSound::default() };
        let (eye, at_it) = (DVec3::new(0.0, 0.0, 5.0), DVec3::NEG_Z);
        assert!((s.heard(eye, at_it) - 0.25).abs() < 1e-9);
        assert_eq!(s.heard(DVec3::new(0.0, 0.0, 11.0), at_it), 0.0);
        s.cone = 60.0;
        assert!((s.heard(eye, DVec3::Z) - 0.25 * 0.3).abs() < 1e-9, "looking away");
        s.cone = 0.0;
        let clip = SoundClip { fade_in: 1.0, fade_out: 1.0, looped: true, ..SoundClip::default() };
        let (mix, mut v) = (SoundMix::default(), Voice::default());
        assert_eq!(v.advance(&s, &clip, &mix, eye, at_it, 0.5), Some(Cue::Start));
        assert!((v.gain - 0.125).abs() < 1e-9);
        let far = DVec3::new(0.0, 0.0, 30.0);
        assert_eq!(v.advance(&s, &clip, &mix, far, at_it, 0.25), None, "fading out");
        assert_eq!(v.advance(&s, &clip, &mix, far, at_it, 1.0), Some(Cue::Stop));
        // ended, it waits until the camera leaves and comes back
        v.advance(&s, &clip, &mix, eye, at_it, 0.1);
        v.ended();
        assert_eq!(v.advance(&s, &clip, &mix, eye, at_it, 0.1), None);
    }
}
