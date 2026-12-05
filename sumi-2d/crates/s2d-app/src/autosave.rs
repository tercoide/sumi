//! Copies of a drawing with unsaved changes, kept while sumi-2d runs, and offered at the next start if it
//! closed without removing them (Gambas' `AutoSave` and `ErrorReport.OfferRecovery`).
//!
//! The copies go in the `recovery` folder of sumi-2d's configuration folder, named
//! `autosave-<process id>-<name>.dxf`: the process id tells a copy of a sumi-2d still running from one left by
//! a sumi-2d that closed. They are DXF (Gambas writes .gcd; sumi-2d writes DXF only).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PREFIX: &str = "autosave-";

/// The recovery folder.
pub fn recovery_dir() -> PathBuf {
    crate::settings::config_dir().unwrap_or_default().join("recovery")
}

/// The copy's file for a drawing (`FileOf`): its name with only letters, digits, _ and . kept; "new" for a new one.
pub fn file_of(dir: &Path, pid: u32, drawing_path: Option<&Path>) -> PathBuf {
    let stem = drawing_path.and_then(|p| p.file_stem()).map_or(String::new(), |s| s.to_string_lossy().to_string());
    let mut name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '.' { c } else { '_' }).collect();
    if name.is_empty() {
        name = "new".into();
    }
    dir.join(format!("{PREFIX}{pid}-{name}.dxf"))
}

/// The process id in a copy's name, if it is one of ours.
fn pid_of(file: &Path) -> Option<u32> {
    let name = file.file_name()?.to_str()?;
    name.strip_prefix(PREFIX)?.split('-').next()?.parse().ok()
}

/// Whether a copy belongs to another sumi-2d still running (`BelongsToOther`); where that can't be known
/// (no /proc), no.
fn belongs_to_other(file: &Path, me: u32) -> bool {
    match pid_of(file) {
        Some(pid) if pid != me => Path::new("/proc").join(pid.to_string()).exists(),
        _ => false,
    }
}

/// Every copy in the folder.
fn copies(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| pid_of(p).is_some() && p.extension().is_some_and(|e| e == "dxf")).collect();
    out.sort();
    out
}

/// The copies left by a sumi-2d that closed, to offer at the start.
pub fn left_over(dir: &Path, me: u32) -> Vec<PathBuf> {
    copies(dir).into_iter().filter(|p| pid_of(p) != Some(me) && !belongs_to_other(p, me)).collect()
}

/// This sumi-2d's copies.
fn mine(dir: &Path, me: u32) -> Vec<PathBuf> {
    copies(dir).into_iter().filter(|p| pid_of(p) == Some(me)).collect()
}

/// Removes this sumi-2d's copies (`ForgetAll`: on a clean exit).
pub fn forget_all(dir: &Path, me: u32) {
    for f in mine(dir, me) {
        let _ = std::fs::remove_file(f);
    }
}

/// The timer: checked once a minute, as Gambas' does.
pub struct AutoSave {
    pub dir: PathBuf,
    pub pid: u32,
    last: Instant,
    last_check: Instant,
}

impl Default for AutoSave {
    fn default() -> Self {
        AutoSave { dir: recovery_dir(), pid: std::process::id(), last: Instant::now(), last_check: Instant::now() }
    }
}

impl AutoSave {
    /// Once a minute (`AutoSaveTimer_Timer`): removes copies no longer needed; with `minutes` > 0, every
    /// `minutes` writes a copy of the drawing when it has unsaved changes and no tool is half used (`idle`).
    /// Gives a message when a copy was written or failed.
    pub fn tick(&mut self, drawing: Option<(&s2d_core::Drawing, Option<&Path>, bool)>, minutes: i32, idle: bool) -> Option<String> {
        if self.last_check.elapsed() < Duration::from_secs(60) {
            return None;
        }
        self.last_check = Instant::now();
        self.cleanup(drawing.map(|d| (d.1, d.2)));
        if minutes <= 0 || self.last.elapsed() < Duration::from_secs(minutes as u64 * 60) || !idle {
            return None;
        }
        let (drw, path, saved) = drawing?;
        if saved {
            return None;
        }
        Some(self.save_now(drw, path))
    }

    /// Writes the copy (`SaveNow`): first to a .tmp, then in its place, so a half written copy is never offered.
    pub fn save_now(&mut self, drw: &s2d_core::Drawing, path: Option<&Path>) -> String {
        self.last = Instant::now();
        let _ = std::fs::create_dir_all(&self.dir);
        let file = file_of(&self.dir, self.pid, path);
        let temp = file.with_extension("dxf.tmp");
        if let Err(e) = s2d_dxf::write_dxf(&temp, drw) {
            let _ = std::fs::remove_file(&temp);
            return format!("Could not autosave: {e}");
        }
        // the drawing may have been saved as another name since the last copy
        for f in mine(&self.dir, self.pid).into_iter().filter(|f| *f != file) {
            let _ = std::fs::remove_file(f);
        }
        match std::fs::rename(&temp, &file) {
            Ok(()) => format!("Autosaved to {}", file.display()),
            Err(e) => format!("Could not autosave: {e}"),
        }
    }

    /// Removes this sumi-2d's copies when the drawing has no unsaved changes or was closed (`Cleanup`).
    fn cleanup(&self, drawing: Option<(Option<&Path>, bool)>) {
        let needed = drawing.filter(|d| !d.1).map(|d| file_of(&self.dir, self.pid, d.0));
        for f in mine(&self.dir, self.pid) {
            if Some(&f) != needed.as_ref() {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_named_kept_and_offered() {
        let dir = std::env::temp_dir().join(format!("s2d-autosave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(file_of(&dir, 7, Some(Path::new("/x/my plan (2).dxf"))), dir.join("autosave-7-my_plan__2_.dxf"));
        assert_eq!(file_of(&dir, 7, None), dir.join("autosave-7-new.dxf"));

        let mut a = AutoSave { dir: dir.clone(), pid: std::process::id(), ..Default::default() };
        let drw = s2d_core::Drawing::blank();
        assert!(a.save_now(&drw, None).starts_with("Autosaved"));
        assert_eq!(mine(&dir, a.pid).len(), 1);
        // mine aren't offered; one left by a process that ended is (pid 0 is never a running sumi-2d's)
        assert!(left_over(&dir, a.pid).is_empty());
        std::fs::write(dir.join("autosave-0-old.dxf"), "").unwrap();
        std::fs::write(dir.join("other.dxf"), "").unwrap();
        assert_eq!(left_over(&dir, a.pid), vec![dir.join("autosave-0-old.dxf")]);
        // saved: the copy isn't needed
        a.cleanup(Some((None, true)));
        assert!(mine(&dir, a.pid).is_empty());
        a.save_now(&drw, Some(Path::new("p.dxf")));
        forget_all(&dir, a.pid);
        assert!(mine(&dir, a.pid).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
