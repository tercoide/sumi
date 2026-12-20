//! Revision history of a project: the design → calculate → dimension → redesign loop leaves a record of each
//! dimensioning (which model file, which code set and settings, what came out), so two stages can be compared.
//! Only a summary of the results is kept, never the whole analysis: the results can be recomputed from the model.

use crate::analysis::Analysis;
use crate::code::CodeSet;
use dims_i18n::{t as tl, tr};
use serde::{Deserialize, Serialize};

/// What one item came out as: its section and its reinforcement, as the reports write them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// "beam V1 span 2", "slab L1", "column 3".
    pub key: String,
    pub section: String,
    pub steel: String,
    /// Notes and warnings of the item (undersized section, bars that do not fit…).
    pub notes: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub number: u32,
    /// Seconds since 1970-01-01 UTC.
    pub when: u64,
    pub comment: String,
    /// FNV-1a 64 of the bytes of the model file, and of the settings (JSON).
    pub model_hash: String,
    pub settings_hash: String,
    pub code: String,
    pub items: Vec<Item>,
    /// Total weight of the reinforcement (kg) and how many items were left without any.
    pub steel_kg: f64,
    pub not_dimensioned: usize,
}

pub fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

fn bars(b: &Option<crate::rebar::Bars>) -> String {
    b.as_ref().map_or("-".into(), |b| b.label())
}

fn slab_bars(b: &Option<crate::rebar::SlabBars>) -> String {
    b.as_ref().map_or("-".into(), |b| b.label())
}

/// The record of an analysis. `model_bytes` is the model file as read.
pub fn snapshot(number: u32, comment: &str, model_bytes: &[u8], c: &CodeSet, settings_json: &str, a: &Analysis) -> Revision {
    let mut items = Vec::new();
    for b in &a.beams {
        items.push(Item {
            key: format!("{} {} {} {}", "beam", b.beam, "span", b.span),
            section: format!("{:.0} x {:.0} mm", b.b, b.h),
            steel: format!(
                "{} / {} / {} / {} / {} / {}",
                bars(&b.bottom),
                bars(&b.top_i),
                bars(&b.top_f),
                b.stirrup_i.label(),
                b.stirrup_mid.label(),
                b.stirrup_f.label()
            ),
            notes: b.notes.len(),
        });
    }
    for s in &a.slabs {
        items.push(Item {
            key: format!("{} {}", "slab", s.name),
            section: format!("h {:.0} mm", s.h),
            steel: format!("x {} / {}   z {} / {}", slab_bars(&s.x.bottom), slab_bars(&s.x.top_i), slab_bars(&s.z.bottom), slab_bars(&s.z.top_i)),
            notes: s.notes.len(),
        });
    }
    for k in &a.columns {
        items.push(Item {
            key: format!("{} {}", "column", k.bar),
            section: format!("{:.0} x {:.0} mm", k.dy, k.dz),
            steel: format!("{} Ø{:.0}, {}", k.bars.len(), k.db, format!("eØ{:.0} c/{:.0}", k.ties.db, k.ties.s / 10.0)),
            notes: k.notes.len(),
        });
    }
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Revision {
        number,
        when,
        comment: comment.into(),
        model_hash: fnv(model_bytes),
        settings_hash: fnv(settings_json.as_bytes()),
        code: c.id.clone(),
        items,
        steel_kg: a.schedule.total_weight(),
        not_dimensioned: a.skipped.iter().filter(|l| l.trim_start().starts_with('!')).count(),
    }
}

/// Dimensions the project's model again and appends a revision. `Ok(None)` when nothing differs from the last
/// revision (same model file, rule set and settings): the result would be the same.
pub fn record(project: &mut crate::project::Project, path: &std::path::Path, comment: &str) -> Result<Option<Revision>, String> {
    let code = project.code()?;
    let model_path = project.model_path(path);
    let bytes = std::fs::read(&model_path).map_err(|e| format!("{}: {e}", model_path.display()))?;
    let settings_json = serde_json::to_string(&project.settings).unwrap_or_default();
    if let Some(last) = project.revisions.last() {
        if what_changed(last, &bytes, &code, &settings_json).is_empty() {
            return Ok(None);
        }
    }
    let (model, lib) = crate::analysis::load(&model_path)?;
    let a = crate::analysis::analyze(&model, &lib, &code, &project.settings);
    let number = project.revisions.last().map_or(1, |r| r.number + 1);
    let r = snapshot(number, comment, &bytes, &code, &settings_json, &a);
    project.revisions.push(r.clone());
    Ok(Some(r))
}

/// One difference between two revisions.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Added(Item),
    Removed(Item),
    Changed { key: String, from: Item, to: Item },
}

pub fn diff(old: &Revision, new: &Revision) -> Vec<Change> {
    let mut out = Vec::new();
    for n in &new.items {
        match old.items.iter().find(|o| o.key == n.key) {
            None => out.push(Change::Added(n.clone())),
            Some(o) if o != n => out.push(Change::Changed { key: n.key.clone(), from: o.clone(), to: n.clone() }),
            _ => {}
        }
    }
    for o in &old.items {
        if !new.items.iter().any(|n| n.key == o.key) {
            out.push(Change::Removed(o.clone()));
        }
    }
    out
}

/// "2026-12-20 14:03" (UTC).
pub fn date(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // civil from days (H. Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

/// What differs between the state of the model now and the last revision: the reason a new one is due.
pub fn what_changed(last: &Revision, model_bytes: &[u8], c: &CodeSet, settings_json: &str) -> Vec<String> {
    let mut v = Vec::new();
    if last.model_hash != fnv(model_bytes) {
        v.push(tl("the model file changed").to_string());
    }
    if last.code != c.id {
        v.push(tr!("the rule set changed ({} → {})", last.code, c.id));
    }
    if last.settings_hash != fnv(settings_json.as_bytes()) {
        v.push(tl("the settings changed").to_string());
    }
    v
}

/// The history as report lines: each revision, and what changed from the one before.
pub fn lines(revs: &[Revision]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, r) in revs.iter().enumerate() {
        out.push(tr!(
            "Revision {} — {} — rule set {} — {} items, {:.1} kg of steel, {} not dimensioned{}",
            r.number,
            date(r.when),
            r.code,
            r.items.len(),
            r.steel_kg,
            r.not_dimensioned,
            if r.comment.is_empty() { String::new() } else { format!(" — {}", r.comment) }
        ));
        let Some(prev) = i.checked_sub(1).map(|p| &revs[p]) else { continue };
        if prev.model_hash != r.model_hash {
            out.push(format!("  {}", tl("the model file changed")));
        }
        if prev.code != r.code {
            out.push(format!("  {}", tr!("the rule set changed ({} → {})", prev.code, r.code)));
        }
        if prev.settings_hash != r.settings_hash {
            out.push(format!("  {}", tl("the settings changed")));
        }
        let ch = diff(prev, r);
        if ch.is_empty() {
            out.push(format!("  {}", tl("no item changed")));
        }
        for c in ch {
            out.push(match c {
                Change::Added(i) => format!("  + {}: {}, {}", i.key, i.section, i.steel),
                Change::Removed(i) => format!("  - {}", i.key),
                Change::Changed { key, from, to } => {
                    let mut s = format!("  ~ {key}:");
                    if from.section != to.section {
                        s += &format!(" {} → {};", from.section, to.section);
                    }
                    if from.steel != to.steel {
                        s += &format!(" {} → {}", from.steel, to.steel);
                    }
                    if from.notes != to.notes {
                        s += &format!(" ({} → {} {})", from.notes, to.notes, tl("notes"));
                    }
                    s
                }
            });
        }
        out.push(format!("  {}", tr!("steel {} kg", format!("{:+.1}", r.steel_kg - prev.steel_kg))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(k: &str, steel: &str) -> Item {
        Item { key: k.into(), section: "300 x 500 mm".into(), steel: steel.into(), notes: 0 }
    }
    fn rev(n: u32, items: Vec<Item>, hash: &str) -> Revision {
        Revision { number: n, when: 0, comment: String::new(), model_hash: hash.into(), settings_hash: "s".into(), code: "ar".into(), items, steel_kg: 10.0 * n as f64, not_dimensioned: 0 }
    }

    #[test]
    fn diff_finds_added_removed_changed() {
        let a = rev(1, vec![item("beam V1 span 1", "3Ø12"), item("beam V2 span 1", "3Ø16")], "a");
        let b = rev(2, vec![item("beam V1 span 1", "4Ø12"), item("beam V3 span 1", "2Ø12")], "b");
        let d = diff(&a, &b);
        assert_eq!(d.len(), 3);
        assert!(matches!(&d[0], Change::Changed { key, .. } if key == "beam V1 span 1"));
        assert!(matches!(&d[1], Change::Added(i) if i.key == "beam V3 span 1"));
        assert!(matches!(&d[2], Change::Removed(i) if i.key == "beam V2 span 1"));
        assert!(diff(&a, &a).is_empty());
    }

    #[test]
    fn dates_and_hashes() {
        assert_eq!(date(0), "1970-01-01 00:00");
        assert_eq!(date(1_766_000_000), "2025-12-17 19:33");
        assert_eq!(fnv(b""), "cbf29ce484222325");
        assert_ne!(fnv(b"a"), fnv(b"b"));
    }

    #[test]
    fn report_says_what_changed() {
        let a = rev(1, vec![item("beam V1 span 1", "3Ø12")], "a");
        let b = rev(2, vec![item("beam V1 span 1", "4Ø12")], "b");
        let l = lines(&[a, b]).join("\n");
        assert!(l.contains("model file changed") && l.contains("3Ø12 → 4Ø12") && l.contains("+10.0 kg"), "{l}");
    }
}
