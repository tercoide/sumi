//! The icons, Gambas' own (`.hidden/svg` and `.hidden/png`, the files `Utils.SetIcon`, `tbnCreator` and the parts
//! panel load), built into the program.

/// An icon by its path under `icons/` (as in Gambas: `"cad/bim-column.svg"`); a missing one shows nothing.
pub fn icon(path: &str) -> egui::ImageSource<'static> {
    if let Some(f) = system(path) {
        if crate::sys_icons::is_symbolic(&f) {
            let fg = if is_dark() { "#dedede" } else { "#2e3436" };
            return from_system(&f, Some(fg));
        }
        return from_system(&f, None);
    }
    let raw = bytes(path);
    if !is_dark() || !path.ends_with(".svg") {
        return egui::ImageSource::Bytes {
            uri: format!("bytes://{path}").into(),
            bytes: egui::load::Bytes::Static(raw),
        };
    }
    egui::ImageSource::Bytes {
        uri: format!("bytes://{path}#dark").into(),
        bytes: egui::load::Bytes::Shared(for_dark(&String::from_utf8_lossy(raw)).into_bytes().into()),
    }
}

static SYSTEM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether the common actions take the desktop's icons (Settings).
pub fn set_system(on: bool) {
    SYSTEM.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The desktop theme's icon for a built-in one, when it has a standard name and the theme has it.
fn system(path: &str) -> Option<crate::sys_icons::Found> {
    if !SYSTEM.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    crate::sys_icons::lookup(crate::sys_icons::standard_name(path)?, 48)
}

fn from_system(f: &crate::sys_icons::Found, colour: Option<&str>) -> egui::ImageSource<'static> {
    let file = f.file.to_string_lossy();
    match colour {
        None => egui::ImageSource::Bytes {
            uri: format!("bytes://sys{file}").into(),
            bytes: egui::load::Bytes::Shared(f.bytes.clone()),
        },
        Some(hex) => {
            let svg = crate::sys_icons::recolor(&String::from_utf8_lossy(&f.bytes), hex);
            egui::ImageSource::Bytes {
                uri: format!("bytes://sys{file}#{hex}").into(),
                bytes: egui::load::Bytes::Shared(svg.into_bytes().into()),
            }
        }
    }
}

static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether the icons are drawn for a dark theme (the app sets it with its visuals).
pub fn set_dark(dark: bool) {
    DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Gambas' icons are made for a light background: on a dark one their blue (#0066b3) is lightened, and the thin
/// default lines of the 48-unit icons (1 unit, a third of a pixel at toolbar size) are made thicker. A light theme
/// gets the files as they are.
pub fn for_dark(svg: &str) -> String {
    let mut s = svg.replace("#0066b3", "#5aaaf0").replace("#0066B3", "#5aaaf0");
    if s.contains("viewBox=\"0 0 48 48\"") {
        if let Some(i) = s.find("<svg ") {
            let head_end = s[i..].find('>').map(|j| i + j).unwrap_or(i);
            if !s[i..head_end].contains("stroke-width") {
                s.insert_str(i + 5, "stroke-width=\"2\" ");
            }
        }
    }
    s
}

/// An SVG icon drawn in `color`: every `currentColor` in it takes that colour, so one file serves the light and
/// the dark theme and any state (pass a colour from `ui.visuals()`). Each colour is its own image in egui's cache.
pub fn icon_colored(path: &str, color: egui::Color32) -> egui::ImageSource<'static> {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let hex = format!("#{r:02x}{g:02x}{b:02x}");
    if let Some(f) = system(path).filter(crate::sys_icons::is_symbolic) {
        let svg = crate::sys_icons::recolor(&String::from_utf8_lossy(&f.bytes), &hex)
            .replacen("<svg ", &format!("<svg opacity=\"{:.3}\" ", a as f32 / 255.0), 1);
        return egui::ImageSource::Bytes {
            uri: format!("bytes://sys{}#{hex}{a:02x}", f.file.to_string_lossy()).into(),
            bytes: egui::load::Bytes::Shared(svg.into_bytes().into()),
        };
    }
    let svg = String::from_utf8_lossy(bytes(path))
        .replace("currentColor", &hex)
        .replacen("<svg ", &format!("<svg opacity=\"{:.3}\" ", a as f32 / 255.0), 1);
    egui::ImageSource::Bytes {
        uri: format!("bytes://{path}#{hex}{a:02x}").into(),
        bytes: egui::load::Bytes::Shared(svg.into_bytes().into()),
    }
}

fn bytes(path: &str) -> &'static [u8] {
    match path {
        "ui/padlock-closed.svg" => include_bytes!("../icons/ui/padlock-closed.svg"),
        "ui/padlock-open.svg" => include_bytes!("../icons/ui/padlock-open.svg"),
        "actions/bug-report.svg" => include_bytes!("../icons/actions/bug-report.svg"),
        "actions/configure.svg" => include_bytes!("../icons/actions/configure.svg"),
        "actions/document-export.svg" => include_bytes!("../icons/actions/document-export.svg"),
        "actions/document-new.svg" => include_bytes!("../icons/actions/document-new.svg"),
        "actions/document-open.svg" => include_bytes!("../icons/actions/document-open.svg"),
        "actions/document-save-as.svg" => include_bytes!("../icons/actions/document-save-as.svg"),
        "actions/document-save.svg" => include_bytes!("../icons/actions/document-save.svg"),
        "actions/edit-redo.svg" => include_bytes!("../icons/actions/edit-redo.svg"),
        "actions/edit-undo.svg" => include_bytes!("../icons/actions/edit-undo.svg"),
        "actions/help-about.svg" => include_bytes!("../icons/actions/help-about.svg"),
        "actions/list-add.svg" => include_bytes!("../icons/actions/list-add.svg"),
        "actions/mail-attachment.svg" => include_bytes!("../icons/actions/mail-attachment.svg"),
        "actions/locks-dxy.svg" => include_bytes!("../icons/actions/locks-dxy.svg"),
        "actions/locks-dyn.svg" => include_bytes!("../icons/actions/locks-dyn.svg"),
        "actions/zoom-fit-drawing.svg" => include_bytes!("../icons/actions/zoom-fit-drawing.svg"),
        "block.svg" => include_bytes!("../icons/block.svg"),
        "cad/alter-array.svg" => include_bytes!("../icons/cad/alter-array.svg"),
        "cad/alter-complex.svg" => include_bytes!("../icons/cad/alter-complex.svg"),
        "cad/alter-copy.svg" => include_bytes!("../icons/cad/alter-copy.svg"),
        "cad/alter-delete.svg" => include_bytes!("../icons/cad/alter-delete.svg"),
        "cad/alter-mirror.svg" => include_bytes!("../icons/cad/alter-mirror.svg"),
        "cad/alter-move.svg" => include_bytes!("../icons/cad/alter-move.svg"),
        "cad/alter-properties.svg" => include_bytes!("../icons/cad/alter-properties.svg"),
        "cad/alter-rotate.svg" => include_bytes!("../icons/cad/alter-rotate.svg"),
        "cad/alter-scale.svg" => include_bytes!("../icons/cad/alter-scale.svg"),
        "cad/alter-stretch.svg" => include_bytes!("../icons/cad/alter-stretch.svg"),
        "cad/bim-beam.svg" => include_bytes!("../icons/cad/bim-beam.svg"),
        "cad/bim-column.svg" => include_bytes!("../icons/cad/bim-column.svg"),
        "cad/bim-footing.svg" => include_bytes!("../icons/cad/bim-footing.svg"),
        "cad/bim-lift.svg" => include_bytes!("../icons/cad/bim-lift.svg"),
        "cad/bim-shearwall.svg" => include_bytes!("../icons/cad/bim-shearwall.svg"),
        "cad/bim-slab4p.svg" => include_bytes!("../icons/cad/bim-slab4p.svg"),
        "cad/bim-stair.svg" => include_bytes!("../icons/cad/bim-stair.svg"),
        "cad/bim-stripfooting.svg" => include_bytes!("../icons/cad/bim-stripfooting.svg"),
        "cad/bim-wallcolumn.svg" => include_bytes!("../icons/cad/bim-wallcolumn.svg"),
        "cad/dim-aligned.svg" => include_bytes!("../icons/cad/dim-aligned.svg"),
        "cad/dim-ang3pt.svg" => include_bytes!("../icons/cad/dim-ang3pt.svg"),
        "cad/dim-arc.svg" => include_bytes!("../icons/cad/dim-arc.svg"),
        "cad/dim-baseline.svg" => include_bytes!("../icons/cad/dim-baseline.svg"),
        "cad/dim-continue.svg" => include_bytes!("../icons/cad/dim-continue.svg"),
        "cad/dim-diameter.svg" => include_bytes!("../icons/cad/dim-diameter.svg"),
        "cad/dim-linear.svg" => include_bytes!("../icons/cad/dim-linear.svg"),
        "cad/dim-linear_h.svg" => include_bytes!("../icons/cad/dim-linear_h.svg"),
        "cad/dim-linear_v.svg" => include_bytes!("../icons/cad/dim-linear_v.svg"),
        "cad/dim-ordinate.svg" => include_bytes!("../icons/cad/dim-ordinate.svg"),
        "cad/dim-radius.svg" => include_bytes!("../icons/cad/dim-radius.svg"),
        "cad/draw-arc.svg" => include_bytes!("../icons/cad/draw-arc.svg"),
        "cad/draw-circle.svg" => include_bytes!("../icons/cad/draw-circle.svg"),
        "cad/draw-ellipse.svg" => include_bytes!("../icons/cad/draw-ellipse.svg"),
        "cad/draw-line.svg" => include_bytes!("../icons/cad/draw-line.svg"),
        "cad/draw-pattern.svg" => include_bytes!("../icons/cad/draw-pattern.svg"),
        "cad/draw-point.svg" => include_bytes!("../icons/cad/draw-point.svg"),
        "cad/draw-polygon.svg" => include_bytes!("../icons/cad/draw-polygon.svg"),
        "cad/draw-polyline.svg" => include_bytes!("../icons/cad/draw-polyline.svg"),
        "cad/draw-ray.svg" => include_bytes!("../icons/cad/draw-ray.svg"),
        "cad/draw-rectangle.svg" => include_bytes!("../icons/cad/draw-rectangle.svg"),
        "cad/draw-solid.svg" => include_bytes!("../icons/cad/draw-solid.svg"),
        "cad/draw-spline.svg" => include_bytes!("../icons/cad/draw-spline.svg"),
        "cad/draw-text.svg" => include_bytes!("../icons/cad/draw-text.svg"),
        "cad/elec-board.svg" => include_bytes!("../icons/cad/elec-board.svg"),
        "cad/elec-box.svg" => include_bytes!("../icons/cad/elec-box.svg"),
        "cad/elec-conduit.svg" => include_bytes!("../icons/cad/elec-conduit.svg"),
        "cad/elec-light.svg" => include_bytes!("../icons/cad/elec-light.svg"),
        "cad/elec-outlet.svg" => include_bytes!("../icons/cad/elec-outlet.svg"),
        "cad/elec-shaft.svg" => include_bytes!("../icons/cad/elec-shaft.svg"),
        "cad/finish-paint.svg" => include_bytes!("../icons/cad/finish-paint.svg"),
        "cad/hvac-air.svg" => include_bytes!("../icons/cad/hvac-air.svg"),
        "cad/hvac-airduct.svg" => include_bytes!("../icons/cad/hvac-airduct.svg"),
        "cad/hvac-indoor.svg" => include_bytes!("../icons/cad/hvac-indoor.svg"),
        "cad/hvac-line.svg" => include_bytes!("../icons/cad/hvac-line.svg"),
        "cad/hvac-outdoor.svg" => include_bytes!("../icons/cad/hvac-outdoor.svg"),
        "cad/inspector.svg" => include_bytes!("../icons/cad/inspector.svg"),
        "cad/isolate.svg" => include_bytes!("../icons/cad/isolate.svg"),
        "cad/locks-grid.svg" => include_bytes!("../icons/cad/locks-grid.svg"),
        "cad/locks-ortho.svg" => include_bytes!("../icons/cad/locks-ortho.svg"),
        "cad/low-access.svg" => include_bytes!("../icons/cad/low-access.svg"),
        "cad/low-alarm.svg" => include_bytes!("../icons/cad/low-alarm.svg"),
        "cad/low-audio.svg" => include_bytes!("../icons/cad/low-audio.svg"),
        "cad/low-automation.svg" => include_bytes!("../icons/cad/low-automation.svg"),
        "cad/low-box.svg" => include_bytes!("../icons/cad/low-box.svg"),
        "cad/low-cctv.svg" => include_bytes!("../icons/cad/low-cctv.svg"),
        "cad/low-conduit.svg" => include_bytes!("../icons/cad/low-conduit.svg"),
        "cad/low-data.svg" => include_bytes!("../icons/cad/low-data.svg"),
        "cad/low-fire.svg" => include_bytes!("../icons/cad/low-fire.svg"),
        "cad/low-intercom.svg" => include_bytes!("../icons/cad/low-intercom.svg"),
        "cad/low-tv.svg" => include_bytes!("../icons/cad/low-tv.svg"),
        "cad/measure-area.svg" => include_bytes!("../icons/cad/measure-area.svg"),
        "cad/measure-protractor.svg" => include_bytes!("../icons/cad/measure-protractor.svg"),
        "cad/measure-ruler.svg" => include_bytes!("../icons/cad/measure-ruler.svg"),
        "cad/plumb-duct.svg" => include_bytes!("../icons/cad/plumb-duct.svg"),
        "cad/plumb-fixture.svg" => include_bytes!("../icons/cad/plumb-fixture.svg"),
        "cad/plumb-pipe.svg" => include_bytes!("../icons/cad/plumb-pipe.svg"),
        "cad/plumb-sewage.svg" => include_bytes!("../icons/cad/plumb-sewage.svg"),
        "cad/plumb-tank.svg" => include_bytes!("../icons/cad/plumb-tank.svg"),
        "cad/select-polyline.svg" => include_bytes!("../icons/cad/select-polyline.svg"),
        "cad/select.svg" => include_bytes!("../icons/cad/select.svg"),
        "cad/set-colors.svg" => include_bytes!("../icons/cad/set-colors.svg"),
        "cad/set-dim.svg" => include_bytes!("../icons/cad/set-dim.svg"),
        "cad/set-layers.svg" => include_bytes!("../icons/cad/set-layers.svg"),
        "cad/set-levels.svg" => include_bytes!("../icons/cad/set-levels.svg"),
        "cad/set-sheet-add.svg" => include_bytes!("../icons/cad/set-sheet-add.svg"),
        "cad/set-styles.svg" => include_bytes!("../icons/cad/set-styles.svg"),
        "cad/set-view-orthographic.svg" => include_bytes!("../icons/cad/set-view-orthographic.svg"),
        "cad/site-pit.svg" => include_bytes!("../icons/cad/site-pit.svg"),
        "cad/site-terrain.svg" => include_bytes!("../icons/cad/site-terrain.svg"),
        "cad/snap-apparent_intersection.svg" => include_bytes!("../icons/cad/snap-apparent_intersection.svg"),
        "cad/snap-center_point.svg" => include_bytes!("../icons/cad/snap-center_point.svg"),
        "cad/snap-end_point.svg" => include_bytes!("../icons/cad/snap-end_point.svg"),
        "cad/snap-geometric_center.svg" => include_bytes!("../icons/cad/snap-geometric_center.svg"),
        "cad/snap-insert.svg" => include_bytes!("../icons/cad/snap-insert.svg"),
        "cad/snap-intersection.svg" => include_bytes!("../icons/cad/snap-intersection.svg"),
        "cad/snap-mid_point.svg" => include_bytes!("../icons/cad/snap-mid_point.svg"),
        "cad/snap-nearest.svg" => include_bytes!("../icons/cad/snap-nearest.svg"),
        "cad/snap-node.svg" => include_bytes!("../icons/cad/snap-node.svg"),
        "cad/snap-perpendicular.svg" => include_bytes!("../icons/cad/snap-perpendicular.svg"),
        "cad/snap-quadrant.svg" => include_bytes!("../icons/cad/snap-quadrant.svg"),
        "cad/snap-tangent.svg" => include_bytes!("../icons/cad/snap-tangent.svg"),
        "cad/view-back.svg" => include_bytes!("../icons/cad/view-back.svg"),
        "cad/view-bottom.svg" => include_bytes!("../icons/cad/view-bottom.svg"),
        "cad/view-colours.svg" => include_bytes!("../icons/cad/view-colours.svg"),
        "cad/view-front.svg" => include_bytes!("../icons/cad/view-front.svg"),
        "cad/view-hidden.svg" => include_bytes!("../icons/cad/view-hidden.svg"),
        "cad/view-left.svg" => include_bytes!("../icons/cad/view-left.svg"),
        "cad/view-right.svg" => include_bytes!("../icons/cad/view-right.svg"),
        "cad/view-shadows.svg" => include_bytes!("../icons/cad/view-shadows.svg"),
        "cad/view-textures.svg" => include_bytes!("../icons/cad/view-textures.svg"),
        "cad/view-rendered.svg" => include_bytes!("../icons/cad/view-rendered.svg"),
        "cad/view-top.svg" => include_bytes!("../icons/cad/view-top.svg"),
        "cad/view-wireframe.svg" => include_bytes!("../icons/cad/view-wireframe.svg"),
        "cad/view-xray.svg" => include_bytes!("../icons/cad/view-xray.svg"),
        "drawing.svg" => include_bytes!("../icons/drawing.svg"),
        "solid.svg" => include_bytes!("../icons/solid.svg"),
        "png/locked_on.png" => include_bytes!("../icons/png/locked_on.png"),
        "png/locked_off.png" => include_bytes!("../icons/png/locked_off.png"),
        _ => b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'/>",
    }
}
