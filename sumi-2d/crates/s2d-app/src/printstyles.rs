//! Named print styles (Gambas' `PrintStyle` files, `LoadPrintStyles`, `SavePrintStyles`, and `fPrint`'s
//! `ShowStyle`, `SetStyle`, `btnCreateNewPrintStyle_Click`). Each is a JSON file named as the style in the
//! printstyles folder; the keys sumi-2d doesn't use are kept as they were.

use std::path::{Path, PathBuf};

use glam::DVec2;
use serde_json::{json, Map, Value};

use crate::printing::{AreaKind, PrintDialog, PAPERS};
use crate::i18n::tr;

/// A style: its name and its JSON object.
pub type Style = (String, Map<String, Value>);

/// GambasCAD's folder (`~/.config/gambascad/printstyles`) when it exists, so both programs share the styles;
/// else `printstyles` in sumi-2d's configuration folder.
pub fn default_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(g) = home.map(|h| h.join(".config/gambascad/printstyles")).filter(|p| p.is_dir()) {
        return g;
    }
    crate::settings::config_dir().unwrap_or_default().join("printstyles")
}

/// Every style in the folder, by name; files that aren't a style are passed over.
pub fn load_all(dir: &Path) -> Vec<Style> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) else { continue };
        let file_name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
        let name = map.get("Name").and_then(Value::as_str).filter(|n| !n.is_empty()).map_or(file_name, str::to_string);
        out.push((name, map));
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

fn num(m: &Map<String, Value>, key: &str, default: f64) -> f64 {
    m.get(key).and_then(Value::as_f64).unwrap_or(default)
}

/// Puts a style in the dialog (`ShowStyle`).
pub fn show_style(dlg: &mut PrintDialog, m: &Map<String, Value>) {
    dlg.color_style = num(m, "ColorStyle", 0.0) as i32;
    dlg.paper_units = num(m, "ScalePaper", 1.0);
    dlg.drawing_units = num(m, "ScaleDrawingUnit", 1.0);
    dlg.fit = num(m, "PrintScale", 1.0) == -1.0;
    // Gambas' Printer.Landscape is 1
    dlg.landscape = num(m, "PrintOrientation", 0.0) == 1.0;
    let size = DVec2::new(num(m, "PaperSizeW", 210.0), num(m, "PaperSizeH", 297.0));
    // the paper by its name ("A4 210mm X 297mm"), else a custom size
    let name = m.get("PaperName").and_then(Value::as_str).unwrap_or("");
    let first = name.split_whitespace().next().unwrap_or("");
    dlg.paper = PAPERS.iter().position(|p| p.0.eq_ignore_ascii_case(first));
    if dlg.paper.is_none() {
        dlg.size = size;
    }
    dlg.left = num(m, "PrintOffsetX", 0.0);
    dlg.top = num(m, "PrintOffsetY", 0.0);
    // CenteringStyle: 0 custom, 1 top left, 2 centred
    dlg.placing = match num(m, "CenteringStyle", 2.0) as i32 {
        0 => 2,
        1 => 1,
        _ => 0,
    };
    let corners = (DVec2::new(num(m, "PrintAreaX0", 0.0), num(m, "PrintAreaY0", 0.0)), DVec2::new(num(m, "PrintAreaX1", 0.0), num(m, "PrintAreaY1", 0.0)));
    dlg.area = match num(m, "PrintArea", 0.0) as i32 {
        1 => AreaKind::View,
        2 if corners.1 != corners.0 => {
            dlg.window = Some(corners);
            AreaKind::Window
        }
        _ => AreaKind::All,
    };
}

/// The dialog as a style named `name` (`SetStyle`), over `base`'s keys when there is one.
pub fn make_style(dlg: &PrintDialog, name: &str, base: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut m = base.cloned().unwrap_or_default();
    let size = dlg.page_size();
    let paper_name = dlg.paper.map_or("Custom size in mm".to_string(), |i| format!("{} {}mm X {}mm", PAPERS[i].0, PAPERS[i].1, PAPERS[i].2));
    let (area, corners) = match dlg.area {
        AreaKind::All => (0, (DVec2::ZERO, DVec2::ZERO)),
        AreaKind::View => (1, dlg.view),
        AreaKind::Window => (2, dlg.window.unwrap_or_default()),
    };
    let centering = match dlg.placing {
        1 => 1,
        2 => 0,
        _ => 2,
    };
    let values = [
        ("Name", json!(name)),
        ("ColorStyle", json!(dlg.color_style)),
        ("ScalePaper", json!(dlg.paper_units)),
        ("ScaleDrawingUnit", json!(dlg.drawing_units)),
        ("PrintScale", json!(if dlg.fit { -1.0 } else { dlg.paper_units / dlg.drawing_units })),
        ("PaperSizeW", json!(size.x)),
        ("PaperSizeH", json!(size.y)),
        ("PaperName", json!(paper_name)),
        ("PrintOffsetX", json!(dlg.left)),
        ("PrintOffsetY", json!(dlg.top)),
        ("CenteringStyle", json!(centering)),
        ("PrintOrientation", json!(if dlg.landscape { 1 } else { 0 })),
        ("PrintArea", json!(area)),
        ("PrintAreaX0", json!(corners.0.x)),
        ("PrintAreaY0", json!(corners.0.y)),
        ("PrintAreaX1", json!(corners.1.x)),
        ("PrintAreaY1", json!(corners.1.y)),
    ];
    for (k, v) in values {
        m.insert(k.to_string(), v);
    }
    // what a new one has besides, as Gambas' PrintStyle starts
    for (k, v) in [("handle", json!("")), ("PrinterName", json!("")), ("ViewName", json!("")), ("PrintInvert", json!(false)), ("PlotFlags", json!(688)), ("PlotUnits", json!(1)), ("PlotRotation", json!(0)), ("StyleSheet", json!("")), ("StdScaleType", json!(16)), ("StdScale", json!(1))] {
        m.entry(k.to_string()).or_insert(v);
    }
    m
}

/// Why a name can't be a style's file, if it can't.
pub fn check_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr("No name"));
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err(tr("A style name can't have / or \\"));
    }
    Ok(())
}

/// Writes a style in the folder (`SavePrintStyles`, one file).
pub fn save(dir: &Path, name: &str, m: &Map<String, Value>) -> Result<(), String> {
    check_name(name)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    let text = serde_json::to_string_pretty(&Value::Object(m.clone())).map_err(|e| e.to_string())?;
    let path = dir.join(name.trim());
    std::fs::write(&path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_and_shown_again() {
        let dir = std::env::temp_dir().join(format!("s2d-printstyles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut dlg = PrintDialog::new(2, (DVec2::ZERO, DVec2::ONE), None);
        dlg.paper = Some(4);
        dlg.landscape = false;
        dlg.fit = false;
        dlg.drawing_units = 50.0;
        dlg.placing = 1;
        dlg.area = AreaKind::Window;
        dlg.window = Some((DVec2::new(1.0, 2.0), DVec2::new(30.0, 40.0)));
        let m = make_style(&dlg, "Plan 1:50", None);
        assert_eq!(m["PrintScale"], json!(0.02));
        assert_eq!((m["PaperSizeW"].as_f64(), m["CenteringStyle"].as_i64()), (Some(210.0), Some(1)));
        save(&dir, "Plan 1:50", &m).unwrap();
        assert!(save(&dir, "a/b", &m).is_err());

        // a Gambas file, its extra keys kept
        std::fs::write(dir.join("A3"), r#"{"Name":"A3","PaperName":"A3 297mm X 420mm","PaperSizeW":420,"PaperSizeH":297,"PrintScale":-1,"PrintOrientation":1,"CenteringStyle":2,"ColorStyle":0,"MarginTop":5}"#).unwrap();
        std::fs::write(dir.join("junk"), "not json").unwrap();
        let styles = load_all(&dir);
        assert_eq!(styles.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["A3", "Plan 1:50"]);

        let mut shown = PrintDialog::new(0, (DVec2::ZERO, DVec2::ONE), None);
        show_style(&mut shown, &styles[1].1);
        assert_eq!((shown.paper, shown.landscape, shown.fit, shown.drawing_units, shown.placing), (Some(4), false, false, 50.0, 1));
        assert_eq!((shown.area, shown.window, shown.color_style), (AreaKind::Window, dlg.window, 2));
        show_style(&mut shown, &styles[0].1);
        assert_eq!((shown.paper, shown.landscape, shown.fit, shown.placing, shown.area), (Some(3), true, true, 0, AreaKind::All));
        assert_eq!(make_style(&shown, "A3", Some(&styles[0].1))["MarginTop"], json!(5));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
