//! Logic of the sumi launcher: which programs there are (`apps.json`), which build of each is the latest
//! (`target/release/<bin>` or `target/debug/<bin>`, the newer by modification time) and whether it is
//! out of date with respect to its sources.
//!
//! A build is out of date when any source file cargo recorded for it (the `<bin>.d` dep-info file next to
//! the binary, which lists every file of every crate of the workspace the binary uses) is newer than the
//! binary. Without a dep-info file, the newest file of the program's folder (`dir`) is used instead.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// One program of the suite, as `apps.json` describes it.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct App {
    pub name: String,
    /// The cargo package (`cargo build --release -p <package>`).
    pub package: String,
    /// The binary's file name in `target/<profile>/`.
    pub bin: String,
    /// The program's folder, from the repository root (to look for newer sources).
    pub dir: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub description_en: String,
    /// False for command-line programs: they are built but not opened from the launcher.
    #[serde(default = "yes")]
    pub gui: bool,
}

fn yes() -> bool {
    true
}

/// Reads the program list. Errors say what is wrong with the file.
pub fn parse_apps(text: &str) -> Result<Vec<App>, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

/// A binary found in `target/`.
#[derive(Debug, Clone, PartialEq)]
pub struct Build {
    pub path: PathBuf,
    pub profile: String,
    pub modified: SystemTime,
}

/// The latest build of `bin`: the newer of `target/release/<bin>` and `target/debug/<bin>`.
pub fn latest_build(target: &Path, bin: &str) -> Option<Build> {
    let exe = if cfg!(windows) { format!("{bin}.exe") } else { bin.to_string() };
    ["release", "debug"]
        .iter()
        .filter_map(|profile| {
            let path = target.join(profile).join(&exe);
            let md = std::fs::metadata(&path).ok()?;
            let modified = md.modified().ok()?;
            md.is_file().then(|| Build { path, profile: profile.to_string(), modified })
        })
        // on a tie release wins: max_by_key keeps the last equal one, and release is first
        .reduce(|a, b| if b.modified > a.modified { b } else { a })
}

/// The files a Makefile-style dep-info (`target: dep dep ...`, spaces escaped as `\ `) lists.
pub fn parse_depinfo(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let joined = text.replace("\\\n", " ");
    for line in joined.lines() {
        // the target ends at the first ": " (a Windows drive's colon is not followed by a space)
        let Some(i) = line.find(": ") else { continue };
        let mut cur = String::new();
        let mut chars = line[i + 2..].chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' if chars.peek() == Some(&' ') => {
                    cur.push(' ');
                    chars.next();
                }
                ' ' => {
                    if !cur.is_empty() {
                        out.push(PathBuf::from(std::mem::take(&mut cur)));
                    }
                }
                _ => cur.push(c),
            }
        }
        if !cur.is_empty() {
            out.push(PathBuf::from(cur));
        }
    }
    out
}

/// The files with their modification time (those that don't exist are skipped).
fn with_times(files: impl IntoIterator<Item = PathBuf>) -> Vec<(PathBuf, SystemTime)> {
    files.into_iter().filter_map(|f| { let t = std::fs::metadata(&f).ok()?.modified().ok()?; Some((f, t)) }).collect()
}

/// Every file under `dir` but those in `target`, `.git` and `node_modules`, with its modification time.
pub fn files_in_dir(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !matches!(name.to_str(), Some("target" | ".git" | "node_modules")) {
                    stack.push(e.path());
                }
            } else if let Some(t) = e.metadata().ok().and_then(|m| m.modified().ok()) {
                out.push((e.path(), t));
            }
        }
    }
    out
}

/// The sources of a build with their times, from its dep-info file if there is one, else from the program's
/// folder.
pub fn sources(build: &Build, root: &Path, app: &App) -> Vec<(PathBuf, SystemTime)> {
    if let Ok(text) = std::fs::read_to_string(build.path.with_extension("d")) {
        let v = with_times(parse_depinfo(&text));
        if !v.is_empty() {
            return v;
        }
    }
    files_in_dir(&root.join(&app.dir))
}

/// The sources changed after the build was made (so, in the code but not in the program), the newest first.
pub fn pending(build: &Build, root: &Path, app: &App) -> Vec<(PathBuf, SystemTime)> {
    let mut v: Vec<_> = sources(build, root, app).into_iter().filter(|(_, t)| *t > build.modified).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// What the launcher knows of a program.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// No binary in `target/`.
    Missing,
    /// The latest build is newer than every source.
    UpToDate(Build),
    /// A source is newer than the latest build.
    Stale(Build),
}

impl Status {
    pub fn build(&self) -> Option<&Build> {
        match self {
            Status::Missing => None,
            Status::UpToDate(b) | Status::Stale(b) => Some(b),
        }
    }
}

pub fn status(root: &Path, app: &App) -> Status {
    let Some(build) = latest_build(&root.join("target"), &app.bin) else { return Status::Missing };
    if sources(&build, root, app).iter().any(|(_, t)| *t > build.modified) { Status::Stale(build) } else { Status::UpToDate(build) }
}

/// The repository root: `SUMI_ROOT` if set, else the first folder, going up from the executable and then from
/// the current folder, that has `apps.json`'s sibling `Cargo.toml` with a `[workspace]` and a `target`.
pub fn find_root() -> Option<PathBuf> {
    if let Some(r) = std::env::var_os("SUMI_ROOT") {
        return Some(PathBuf::from(r));
    }
    let starts = [std::env::current_exe().ok(), std::env::current_dir().ok()];
    starts.into_iter().flatten().find_map(|s| {
        s.ancestors().find(|d| std::fs::read_to_string(d.join("Cargo.toml")).is_ok_and(|t| t.contains("[workspace]"))).map(Path::to_path_buf)
    })
}

/// Seconds since the Unix epoch to "YYYY-MM-DD HH:MM" in UTC-free local-agnostic form is not possible without a
/// time zone database, so the offset of the local zone is passed in (seconds east of UTC).
pub fn format_time(t: SystemTime, utc_offset_secs: i64) -> String {
    let secs = match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    } + utc_offset_secs;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // civil from days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File, FileTimes};
    use std::time::Duration;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sumi-launcher-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(path: &Path, age_secs: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = File::create(path).unwrap();
        f.set_times(FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(age_secs))).unwrap();
    }

    /// The file name `cargo` gives the program `x`.
    fn exe_x() -> &'static str {
        if cfg!(windows) { "x.exe" } else { "x" }
    }

    fn app() -> App {
        App { name: "x".into(), package: "x-app".into(), bin: "x".into(), dir: "x".into(), description: String::new(), description_en: String::new(), gui: true }
    }

    #[test]
    fn latest_is_the_newer_of_release_and_debug() {
        let root = tmp("latest");
        touch(&root.join(format!("target/release/{}", exe_x())), 100);
        touch(&root.join(format!("target/debug/{}", exe_x())), 10);
        let b = latest_build(&root.join("target"), "x").unwrap();
        assert_eq!(b.profile, "debug");
        touch(&root.join(format!("target/release/{}", exe_x())), 1);
        assert_eq!(latest_build(&root.join("target"), "x").unwrap().profile, "release");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_one_profile_and_none() {
        let root = tmp("one");
        assert!(latest_build(&root.join("target"), "x").is_none());
        touch(&root.join(format!("target/debug/{}", exe_x())), 5);
        assert_eq!(latest_build(&root.join("target"), "x").unwrap().profile, "debug");
        // a folder with the binary's name is not a build
        fs::create_dir_all(root.join(format!("target/release/{}", exe_x()))).unwrap();
        assert_eq!(latest_build(&root.join("target"), "x").unwrap().profile, "debug");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn depinfo_with_escaped_spaces_and_continuations() {
        let t = "/t/release/x: /a/one.rs /a/my\\ dir/two.rs \\\n /a/three.rs\n\n/a/one.rs:\n";
        assert_eq!(parse_depinfo(t), vec![PathBuf::from("/a/one.rs"), PathBuf::from("/a/my dir/two.rs"), PathBuf::from("/a/three.rs")]);
    }

    #[test]
    fn missing_up_to_date_and_stale_with_depinfo() {
        let root = tmp("status");
        let a = app();
        assert_eq!(status(&root, &a), Status::Missing);
        let src = root.join("x/src/main.rs");
        touch(&src, 50);
        touch(&root.join(format!("target/release/{}", exe_x())), 20);
        fs::write(root.join("target/release/x.d"), format!("t: {}\n", src.display())).unwrap();
        assert!(matches!(status(&root, &a), Status::UpToDate(_)));
        touch(&src, 1);
        assert!(matches!(status(&root, &a), Status::Stale(_)));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn without_depinfo_the_folder_is_scanned_and_target_ignored() {
        let root = tmp("scan");
        let a = app();
        touch(&root.join("x/src/lib.rs"), 50);
        touch(&root.join("x/target/junk"), 0); // ignored
        touch(&root.join(format!("target/release/{}", exe_x())), 20);
        assert!(matches!(status(&root, &a), Status::UpToDate(_)));
        touch(&root.join("x/Cargo.toml"), 2);
        assert!(matches!(status(&root, &a), Status::Stale(_)));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pending_lists_the_newer_sources_newest_first() {
        let root = tmp("pending");
        let a = app();
        touch(&root.join("x/src/old.rs"), 50);
        touch(&root.join("x/src/a.rs"), 5);
        touch(&root.join("x/src/b.rs"), 2);
        touch(&root.join(format!("target/release/{}", exe_x())), 20);
        let b = latest_build(&root.join("target"), "x").unwrap();
        let p = pending(&b, &root, &a);
        let names: Vec<_> = p.iter().map(|(f, _)| f.file_name().unwrap().to_str().unwrap().to_string()).collect();
        assert_eq!(names, ["b.rs", "a.rs"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apps_file() {
        let v = parse_apps(r#"[{"name":"a","package":"p","bin":"b","dir":"d"}]"#).unwrap();
        assert!(v[0].gui && v[0].description.is_empty());
        assert!(parse_apps("{").is_err());
        // the shipped list is valid
        assert!(parse_apps(include_str!("../apps.json")).unwrap().len() >= 5);
    }

    #[test]
    fn time_format() {
        assert_eq!(format_time(SystemTime::UNIX_EPOCH, 0), "1970-01-01 00:00");
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_249_000); // 2026-12-14 11:50 UTC
        assert_eq!(format_time(t, 0), "2026-12-14 11:50");
        assert_eq!(format_time(t, -3 * 3600), "2026-12-14 08:50");
    }
}
