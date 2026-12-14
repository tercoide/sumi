//! The sounds, through rodio (`SoundPlayer`): those of the scene while it is listened to, and one at a time from the
//! Sounds tab. The device opens the first time it is needed; with none, nothing sounds and nothing fails.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use glam::DVec3;
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};
use se_core::scene::{sound_kind, PlacedSound, SoundClip, SoundMix};
use se_core::sound::{Cue, Voice};

/// The volume of each ear, changed while a sound plays.
#[derive(Default)]
struct Ears([AtomicU32; 2]);

impl Ears {
    fn set(&self, left: f32, right: f32) {
        self.0[0].store(left.to_bits(), Ordering::Relaxed);
        self.0[1].store(right.to_bits(), Ordering::Relaxed);
    }

    fn get(&self, side: usize) -> f32 {
        f32::from_bits(self.0[side].load(Ordering::Relaxed))
    }
}

/// A sound mixed to one channel and sent to the two ears, each at its volume.
struct Stereo<S> {
    inner: S,
    ears: Arc<Ears>,
    /// The frame being sent: its value and the ear that is next.
    value: f32,
    side: usize,
}

impl<S: Source> Iterator for Stereo<S> {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<rodio::Sample> {
        if self.side == 0 {
            let n = self.inner.channels().get();
            let mut sum = self.inner.next()? as f32;
            for _ in 1..n {
                sum += self.inner.next().unwrap_or(0.0) as f32;
            }
            self.value = sum / f32::from(n);
        }
        let out = self.value * self.ears.get(self.side);
        self.side = 1 - self.side;
        Some(out as rodio::Sample)
    }
}

impl<S: Source> Source for Stereo<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap_or(ChannelCount::MIN)
    }
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        self.inner.total_duration()
    }
}

struct Live {
    voice: Voice,
    player: Option<Player>,
    ears: Arc<Ears>,
}

#[derive(Default)]
pub struct Audio {
    device: Option<MixerDeviceSink>,
    tried: bool,
    /// The scene's voices, by the placed sound's index.
    voices: HashMap<usize, Live>,
    clip: Option<(Player, Arc<Ears>)>,
}

/// A clip's file: as it is, or next to the project.
fn file_of(clip: &SoundClip, dir: Option<&Path>) -> PathBuf {
    let p = PathBuf::from(&clip.path);
    match dir {
        Some(d) if p.is_relative() => d.join(p),
        _ => p,
    }
}

/// How much of a sound at `at` each ear gets from a camera at `eye` looking along `dir` (both 1 straight ahead).
fn pan(eye: DVec3, dir: DVec3, at: DVec3) -> (f32, f32) {
    let right = dir.cross(DVec3::Y).normalize_or_zero();
    let p = (at - eye).normalize_or_zero().dot(right) as f32 * 0.8;
    ((1.0 - p).min(1.0), (1.0 + p).min(1.0))
}

impl Audio {
    fn open(&mut self) -> Result<(), String> {
        if !self.tried {
            self.tried = true;
            match DeviceSinkBuilder::open_default_sink() {
                Ok(mut d) => {
                    d.log_on_drop(false);
                    self.device = Some(d);
                }
                Err(e) => sumi_report::log::warning(&format!("No audio device: {e}"), "audio"),
            }
        }
        self.device.is_some().then_some(()).ok_or_else(|| "No audio device".into())
    }

    fn start(&mut self, path: &Path, looped: bool, ears: Arc<Ears>) -> Result<Player, String> {
        self.open()?;
        let file = std::fs::File::open(path).map_err(|e| format!("Can't read the sound {}: {e}", path.display()))?;
        let source = Decoder::try_from(file).map_err(|e| format!("Can't read the sound {}: {e}", path.display()))?;
        let Some(device) = &self.device else { return Err("No audio device".into()) };
        let player = Player::connect_new(device.mixer());
        if looped {
            player.append(Stereo { inner: source.repeat_infinite(), ears, value: 0.0, side: 0 });
        } else {
            player.append(Stereo { inner: source, ears, value: 0.0, side: 0 });
        }
        Ok(player)
    }

    /// Listens to one sound from the Sounds tab, with the mix.
    pub fn play_clip(&mut self, clip: &SoundClip, mix: &SoundMix, dir: Option<&Path>) -> Result<(), String> {
        self.stop_clip();
        let ears = Arc::new(Ears::default());
        let g = (clip.volume * mix.gain(clip.group)).min(1.0) as f32;
        ears.set(g, g);
        let player = self.start(&file_of(clip, dir), clip.looped, ears.clone())?;
        self.clip = Some((player, ears));
        Ok(())
    }

    /// The volume or the mix changed while it is listened to.
    pub fn refresh_clip(&mut self, clip: &SoundClip, mix: &SoundMix) {
        if let Some((_, ears)) = &self.clip {
            let g = (clip.volume * mix.gain(clip.group)).min(1.0) as f32;
            ears.set(g, g);
        }
    }

    pub fn stop_clip(&mut self) {
        if let Some((p, _)) = self.clip.take() {
            p.stop();
        }
    }

    /// The camera moved, or `seconds` went by: the scene's sounds start, stop and change volume. Whether any is
    /// playing or fading (the view must go on asking), and the first error.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, sounds: &[PlacedSound], clips: &[SoundClip], mix: &SoundMix, dir_of: Option<&Path>, eye: DVec3, dir: DVec3, seconds: f64) -> (bool, Option<String>) {
        let mut error = None;
        self.voices.retain(|i, live| {
            let keep = *i < sounds.len();
            if !keep {
                if let Some(p) = live.player.take() {
                    p.stop();
                }
            }
            keep
        });
        let mut busy = false;
        for (i, placed) in sounds.iter().enumerate() {
            let Some(clip) = clips.iter().find(|c| c.id == placed.sound) else { continue };
            let live = self.voices.entry(i).or_insert_with(|| Live { voice: Voice::default(), player: None, ears: Arc::default() });
            let cue = live.voice.advance(placed, clip, mix, eye, dir, seconds);
            let (l, r) = if placed.kind == sound_kind::POINT { pan(eye, dir, DVec3::from(placed.position)) } else { (1.0, 1.0) };
            let gain = live.voice.gain as f32;
            live.ears.set(gain * l, gain * r);
            let ears = live.ears.clone();
            match cue {
                Some(Cue::Start) => match self.start(&file_of(clip, dir_of), clip.looped, ears) {
                    Ok(p) => {
                        if let Some(live) = self.voices.get_mut(&i) {
                            live.player = Some(p);
                        }
                    }
                    Err(e) => error = error.or(Some(e)),
                },
                Some(Cue::Stop) => {
                    if let Some(p) = live.player.take() {
                        p.stop();
                    }
                }
                None => {}
            }
            if let Some(live) = self.voices.get_mut(&i) {
                if !clip.looped && live.player.as_ref().is_some_and(Player::empty) {
                    live.player = None;
                    live.voice.ended();
                }
                busy |= live.voice.playing;
            }
        }
        (busy, error)
    }

    /// Ends the scene's sounds.
    pub fn stop_scene(&mut self) {
        for (_, mut live) in self.voices.drain() {
            if let Some(p) = live.player.take() {
                p.stop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_and_pan() {
        let ears = Arc::new(Ears::default());
        ears.set(1.0, 0.5);
        let two = rodio::buffer::SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(8000).unwrap(), vec![0.2, 0.6, 0.4, 0.4]);
        let out: Vec<f32> = Stereo { inner: two, ears, value: 0.0, side: 0 }.map(|s| s as f32).collect();
        assert!(out.iter().zip([0.4, 0.2, 0.4, 0.2]).all(|(a, b)| (a - b).abs() < 1e-6), "{out:?}");
        // looking north (-Z), a sound to the east is in the right ear
        let (l, r) = pan(DVec3::ZERO, DVec3::NEG_Z, DVec3::X);
        assert!(r == 1.0 && l < 0.3, "{l} {r}");
    }
}
