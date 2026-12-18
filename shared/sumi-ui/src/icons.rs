//! Los íconos, los propios de Gambas (`.hidden/svg` y `.hidden/png`, los archivos que cargan `Utils.SetIcon`,
//! `tbnCreator` y el panel de partes), incluidos en el programa.

/// Un ícono por su ruta bajo `icons/` (como en Gambas: `"cad/bim-column.svg"`); uno que falta no muestra nada.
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

/// Si las acciones comunes toman los íconos del escritorio (Configuración).
pub fn set_system(on: bool) {
    SYSTEM.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// El ícono del tema del escritorio para uno incluido, cuando tiene un nombre estándar y el tema lo tiene.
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

/// Si los íconos se dibujan para un tema oscuro (la aplicación lo fija con sus visuales).
pub fn set_dark(dark: bool) {
    DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Los íconos de Gambas están hechos para un fondo claro: en uno oscuro su azul (#0066b3) se aclara, y las líneas finas
/// por omisión de los íconos de 48 unidades (1 unidad, un tercio de píxel al tamaño de la barra) se engrosan. Un tema
/// claro recibe los archivos tal cual.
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

/// Un ícono SVG dibujado en `color`: todo `currentColor` en él toma ese color, así un archivo sirve a los temas claro y
/// oscuro y a cualquier estado (pasar un color de `ui.visuals()`). Cada color es su propia imagen en la caché de egui.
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

// Los bytes del ícono incluido en el programa (vacío si no existe).
fn bytes(path: &str) -> &'static [u8] {
    match path {
        "actions/bug-report.svg" => include_bytes!("../icons/actions/bug-report.svg"),
        "actions/camera-aim.svg" => include_bytes!("../icons/actions/camera-aim.svg"),
        "actions/camera-save.svg" => include_bytes!("../icons/actions/camera-save.svg"),
        "actions/insert-image.svg" => include_bytes!("../icons/actions/insert-image.svg"),
        "actions/configure.svg" => include_bytes!("../icons/actions/configure.svg"),
        "actions/debug-run.svg" => include_bytes!("../icons/actions/debug-run.svg"),
        "actions/document-delete.svg" => include_bytes!("../icons/actions/document-delete.svg"),
        "actions/document-export.svg" => include_bytes!("../icons/actions/document-export.svg"),
        "actions/document-import.svg" => include_bytes!("../icons/actions/document-import.svg"),
        "actions/document-new.svg" => include_bytes!("../icons/actions/document-new.svg"),
        "actions/document-open.svg" => include_bytes!("../icons/actions/document-open.svg"),
        "actions/document-save-as.svg" => include_bytes!("../icons/actions/document-save-as.svg"),
        "actions/document-save.svg" => include_bytes!("../icons/actions/document-save.svg"),
        "actions/edit-clear.svg" => include_bytes!("../icons/actions/edit-clear.svg"),
        "actions/edit-copy.svg" => include_bytes!("../icons/actions/edit-copy.svg"),
        "actions/edit-redo.svg" => include_bytes!("../icons/actions/edit-redo.svg"),
        "actions/edit-undo.svg" => include_bytes!("../icons/actions/edit-undo.svg"),
        "actions/help-about.svg" => include_bytes!("../icons/actions/help-about.svg"),
        "actions/light-bulb.svg" => include_bytes!("../icons/actions/light-bulb.svg"),
        "actions/list-add.svg" => include_bytes!("../icons/actions/list-add.svg"),
        "actions/list-remove.svg" => include_bytes!("../icons/actions/list-remove.svg"),
        "actions/locks-dxy.svg" => include_bytes!("../icons/actions/locks-dxy.svg"),
        "actions/locks-dyn.svg" => include_bytes!("../icons/actions/locks-dyn.svg"),
        "actions/mail-attachment.svg" => include_bytes!("../icons/actions/mail-attachment.svg"),
        "actions/media-playback-pause.svg" => include_bytes!("../icons/actions/media-playback-pause.svg"),
        "actions/media-playback-start.svg" => include_bytes!("../icons/actions/media-playback-start.svg"),
        "actions/media-playback-stop.svg" => include_bytes!("../icons/actions/media-playback-stop.svg"),
        "actions/multimedia-audio-player.svg" => include_bytes!("../icons/actions/multimedia-audio-player.svg"),
        "actions/multimedia-volume-control.svg" => include_bytes!("../icons/actions/multimedia-volume-control.svg"),
        "actions/navigate-back.svg" => include_bytes!("../icons/actions/navigate-back.svg"),
        "actions/navigate-next.svg" => include_bytes!("../icons/actions/navigate-next.svg"),
        "actions/shading-color.svg" => include_bytes!("../icons/actions/shading-color.svg"),
        "actions/shading-shaded.svg" => include_bytes!("../icons/actions/shading-shaded.svg"),
        "actions/shading-texture.svg" => include_bytes!("../icons/actions/shading-texture.svg"),
        "actions/sun.svg" => include_bytes!("../icons/actions/sun.svg"),
        "actions/tools.svg" => include_bytes!("../icons/actions/tools.svg"),
        "actions/view-refresh.svg" => include_bytes!("../icons/actions/view-refresh.svg"),
        "actions/window-close.svg" => include_bytes!("../icons/actions/window-close.svg"),
        "actions/zoom-fit-drawing.svg" => include_bytes!("../icons/actions/zoom-fit-drawing.svg"),
        "actions/zoom-fit-selection.svg" => include_bytes!("../icons/actions/zoom-fit-selection.svg"),
        "block.svg" => include_bytes!("../icons/block.svg"),
        "cad/alter-array.svg" => include_bytes!("../icons/cad/alter-array.svg"),
        "cad/alter-array_polar.svg" => include_bytes!("../icons/cad/alter-array_polar.svg"),
        "cad/alter-attdef.svg" => include_bytes!("../icons/cad/alter-attdef.svg"),
        "cad/alter-break.svg" => include_bytes!("../icons/cad/alter-break.svg"),
        "cad/alter-chamfer.svg" => include_bytes!("../icons/cad/alter-chamfer.svg"),
        "cad/alter-complex.svg" => include_bytes!("../icons/cad/alter-complex.svg"),
        "cad/alter-copy.svg" => include_bytes!("../icons/cad/alter-copy.svg"),
        "cad/alter-delete.svg" => include_bytes!("../icons/cad/alter-delete.svg"),
        "cad/alter-divide.svg" => include_bytes!("../icons/cad/alter-divide.svg"),
        "cad/alter-explode.svg" => include_bytes!("../icons/cad/alter-explode.svg"),
        "cad/alter-extend.svg" => include_bytes!("../icons/cad/alter-extend.svg"),
        "cad/alter-fillet.svg" => include_bytes!("../icons/cad/alter-fillet.svg"),
        "cad/alter-linestyle.svg" => include_bytes!("../icons/cad/alter-linestyle.svg"),
        "cad/alter-lineweight.svg" => include_bytes!("../icons/cad/alter-lineweight.svg"),
        "cad/alter-match.svg" => include_bytes!("../icons/cad/alter-match.svg"),
        "cad/alter-mirror.svg" => include_bytes!("../icons/cad/alter-mirror.svg"),
        "cad/alter-mirrorx.svg" => include_bytes!("../icons/cad/alter-mirrorx.svg"),
        "cad/alter-move.svg" => include_bytes!("../icons/cad/alter-move.svg"),
        "cad/alter-offset.svg" => include_bytes!("../icons/cad/alter-offset.svg"),
        "cad/alter-properties.svg" => include_bytes!("../icons/cad/alter-properties.svg"),
        "cad/alter-rotate.svg" => include_bytes!("../icons/cad/alter-rotate.svg"),
        "cad/alter-scale.svg" => include_bytes!("../icons/cad/alter-scale.svg"),
        "cad/alter-stretch.svg" => include_bytes!("../icons/cad/alter-stretch.svg"),
        "cad/alter-text.svg" => include_bytes!("../icons/cad/alter-text.svg"),
        "cad/alter-trim.svg" => include_bytes!("../icons/cad/alter-trim.svg"),
        "cad/bim-beam.svg" => include_bytes!("../icons/cad/bim-beam.svg"),
        "cad/bim-column.svg" => include_bytes!("../icons/cad/bim-column.svg"),
        "cad/bim-footing.svg" => include_bytes!("../icons/cad/bim-footing.svg"),
        "cad/bim-lift.svg" => include_bytes!("../icons/cad/bim-lift.svg"),
        "cad/bim-shearwall.svg" => include_bytes!("../icons/cad/bim-shearwall.svg"),
        "cad/bim-slab3p.svg" => include_bytes!("../icons/cad/bim-slab3p.svg"),
        "cad/bim-slab4p.svg" => include_bytes!("../icons/cad/bim-slab4p.svg"),
        "cad/bim-stair.svg" => include_bytes!("../icons/cad/bim-stair.svg"),
        "cad/bim-stripfooting.svg" => include_bytes!("../icons/cad/bim-stripfooting.svg"),
        "cad/bim-wallcolumn.svg" => include_bytes!("../icons/cad/bim-wallcolumn.svg"),
        "cad/cursor-0.svg" => include_bytes!("../icons/cad/cursor-0.svg"),
        "cad/cursor-1.svg" => include_bytes!("../icons/cad/cursor-1.svg"),
        "cad/cursor-2.svg" => include_bytes!("../icons/cad/cursor-2.svg"),
        "cad/cursor-pan.svg" => include_bytes!("../icons/cad/cursor-pan.svg"),
        "cad/dim-aligned.svg" => include_bytes!("../icons/cad/dim-aligned.svg"),
        "cad/dim-ang3pt.svg" => include_bytes!("../icons/cad/dim-ang3pt.svg"),
        "cad/dim-arc.svg" => include_bytes!("../icons/cad/dim-arc.svg"),
        "cad/dim-baseline.svg" => include_bytes!("../icons/cad/dim-baseline.svg"),
        "cad/dim-continue.svg" => include_bytes!("../icons/cad/dim-continue.svg"),
        "cad/dim-diameter.svg" => include_bytes!("../icons/cad/dim-diameter.svg"),
        "cad/dim-intersection.svg" => include_bytes!("../icons/cad/dim-intersection.svg"),
        "cad/dim-linear.svg" => include_bytes!("../icons/cad/dim-linear.svg"),
        "cad/dim-linear_h.svg" => include_bytes!("../icons/cad/dim-linear_h.svg"),
        "cad/dim-linear_v.svg" => include_bytes!("../icons/cad/dim-linear_v.svg"),
        "cad/dim-ordinate.svg" => include_bytes!("../icons/cad/dim-ordinate.svg"),
        "cad/dim-radial_large.svg" => include_bytes!("../icons/cad/dim-radial_large.svg"),
        "cad/dim-radius.svg" => include_bytes!("../icons/cad/dim-radius.svg"),
        "cad/draw-arc.svg" => include_bytes!("../icons/cad/draw-arc.svg"),
        "cad/draw-arc_elliptical.svg" => include_bytes!("../icons/cad/draw-arc_elliptical.svg"),
        "cad/draw-attrib.svg" => include_bytes!("../icons/cad/draw-attrib.svg"),
        "cad/draw-circle.svg" => include_bytes!("../icons/cad/draw-circle.svg"),
        "cad/draw-ellipse.svg" => include_bytes!("../icons/cad/draw-ellipse.svg"),
        "cad/draw-exagon.svg" => include_bytes!("../icons/cad/draw-exagon.svg"),
        "cad/draw-leader.svg" => include_bytes!("../icons/cad/draw-leader.svg"),
        "cad/draw-line.svg" => include_bytes!("../icons/cad/draw-line.svg"),
        "cad/draw-mtext.svg" => include_bytes!("../icons/cad/draw-mtext.svg"),
        "cad/draw-pattern.svg" => include_bytes!("../icons/cad/draw-pattern.svg"),
        "cad/draw-pentagon.svg" => include_bytes!("../icons/cad/draw-pentagon.svg"),
        "cad/draw-point.svg" => include_bytes!("../icons/cad/draw-point.svg"),
        "cad/draw-polygon.svg" => include_bytes!("../icons/cad/draw-polygon.svg"),
        "cad/draw-polyline.svg" => include_bytes!("../icons/cad/draw-polyline.svg"),
        "cad/draw-ray.svg" => include_bytes!("../icons/cad/draw-ray.svg"),
        "cad/draw-rectangle.svg" => include_bytes!("../icons/cad/draw-rectangle.svg"),
        "cad/draw-solid.svg" => include_bytes!("../icons/cad/draw-solid.svg"),
        "cad/draw-spline.svg" => include_bytes!("../icons/cad/draw-spline.svg"),
        "cad/draw-star.svg" => include_bytes!("../icons/cad/draw-star.svg"),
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
        "cad/locks-active-false.svg" => include_bytes!("../icons/cad/locks-active-false.svg"),
        "cad/locks-active-true.svg" => include_bytes!("../icons/cad/locks-active-true.svg"),
        "cad/locks-grid.svg" => include_bytes!("../icons/cad/locks-grid.svg"),
        "cad/locks-ortho.svg" => include_bytes!("../icons/cad/locks-ortho.svg"),
        "cad/locks-simbology.svg" => include_bytes!("../icons/cad/locks-simbology.svg"),
        "cad/locks-snap.svg" => include_bytes!("../icons/cad/locks-snap.svg"),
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
        "cad/mesh-loopcut.svg" => include_bytes!("../icons/cad/mesh-loopcut.svg"),
        "cad/mesh-subdivide.svg" => include_bytes!("../icons/cad/mesh-subdivide.svg"),
        "cad/mesh-weld.svg" => include_bytes!("../icons/cad/mesh-weld.svg"),
        "cad/plumb-duct.svg" => include_bytes!("../icons/cad/plumb-duct.svg"),
        "cad/plumb-fixture.svg" => include_bytes!("../icons/cad/plumb-fixture.svg"),
        "cad/plumb-pipe.svg" => include_bytes!("../icons/cad/plumb-pipe.svg"),
        "cad/plumb-sewage.svg" => include_bytes!("../icons/cad/plumb-sewage.svg"),
        "cad/plumb-tank.svg" => include_bytes!("../icons/cad/plumb-tank.svg"),
        "cad/select-add.svg" => include_bytes!("../icons/cad/select-add.svg"),
        "cad/select-box.svg" => include_bytes!("../icons/cad/select-box.svg"),
        "cad/select-cross.svg" => include_bytes!("../icons/cad/select-cross.svg"),
        "cad/select-fence.svg" => include_bytes!("../icons/cad/select-fence.svg"),
        "cad/select-polyline.svg" => include_bytes!("../icons/cad/select-polyline.svg"),
        "cad/select-remove.svg" => include_bytes!("../icons/cad/select-remove.svg"),
        "cad/select.svg" => include_bytes!("../icons/cad/select.svg"),
        "cad/set-colors-1dot.svg" => include_bytes!("../icons/cad/set-colors-1dot.svg"),
        "cad/set-colors.svg" => include_bytes!("../icons/cad/set-colors.svg"),
        "cad/set-dim.svg" => include_bytes!("../icons/cad/set-dim.svg"),
        "cad/set-layers.svg" => include_bytes!("../icons/cad/set-layers.svg"),
        "cad/set-level-active-1.svg" => include_bytes!("../icons/cad/set-level-active-1.svg"),
        "cad/set-level-active-used-1.svg" => include_bytes!("../icons/cad/set-level-active-used-1.svg"),
        "cad/set-level-active-used.svg" => include_bytes!("../icons/cad/set-level-active-used.svg"),
        "cad/set-level-active.svg" => include_bytes!("../icons/cad/set-level-active.svg"),
        "cad/set-level-current-used.svg" => include_bytes!("../icons/cad/set-level-current-used.svg"),
        "cad/set-level-current.svg" => include_bytes!("../icons/cad/set-level-current.svg"),
        "cad/set-level-idle.svg" => include_bytes!("../icons/cad/set-level-idle.svg"),
        "cad/set-levels.svg" => include_bytes!("../icons/cad/set-levels.svg"),
        "cad/set-sheet-add.svg" => include_bytes!("../icons/cad/set-sheet-add.svg"),
        "cad/set-styles-2.svg" => include_bytes!("../icons/cad/set-styles-2.svg"),
        "cad/set-styles-alt.svg" => include_bytes!("../icons/cad/set-styles-alt.svg"),
        "cad/set-styles.svg" => include_bytes!("../icons/cad/set-styles.svg"),
        "cad/set-ucs.svg" => include_bytes!("../icons/cad/set-ucs.svg"),
        "cad/set-view-full.svg" => include_bytes!("../icons/cad/set-view-full.svg"),
        "cad/set-view-orthographic.svg" => include_bytes!("../icons/cad/set-view-orthographic.svg"),
        "cad/set-viewport.svg" => include_bytes!("../icons/cad/set-viewport.svg"),
        "cad/set-weights-1.svg" => include_bytes!("../icons/cad/set-weights-1.svg"),
        "cad/set-weights.svg" => include_bytes!("../icons/cad/set-weights.svg"),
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
        "cad/snap-point.svg" => include_bytes!("../icons/cad/snap-point.svg"),
        "cad/snap-quadrant.svg" => include_bytes!("../icons/cad/snap-quadrant.svg"),
        "cad/snap-tangent.svg" => include_bytes!("../icons/cad/snap-tangent.svg"),
        "cad/solid-capsule.svg" => include_bytes!("../icons/cad/solid-capsule.svg"),
        "cad/solid-intersect.svg" => include_bytes!("../icons/cad/solid-intersect.svg"),
        "cad/solid-shell.svg" => include_bytes!("../icons/cad/solid-shell.svg"),
        "cad/solid-subtract.svg" => include_bytes!("../icons/cad/solid-subtract.svg"),
        "cad/solid-tube.svg" => include_bytes!("../icons/cad/solid-tube.svg"),
        "cad/solid-union.svg" => include_bytes!("../icons/cad/solid-union.svg"),
        "cad/view-back.svg" => include_bytes!("../icons/cad/view-back.svg"),
        "cad/view-bottom.svg" => include_bytes!("../icons/cad/view-bottom.svg"),
        "cad/view-colours.svg" => include_bytes!("../icons/cad/view-colours.svg"),
        "cad/view-front.svg" => include_bytes!("../icons/cad/view-front.svg"),
        "cad/view-hidden.svg" => include_bytes!("../icons/cad/view-hidden.svg"),
        "cad/view-left.svg" => include_bytes!("../icons/cad/view-left.svg"),
        "cad/view-rendered.svg" => include_bytes!("../icons/cad/view-rendered.svg"),
        "cad/view-right.svg" => include_bytes!("../icons/cad/view-right.svg"),
        "cad/view-shadows.svg" => include_bytes!("../icons/cad/view-shadows.svg"),
        "cad/view-textures.svg" => include_bytes!("../icons/cad/view-textures.svg"),
        "cad/view-top.svg" => include_bytes!("../icons/cad/view-top.svg"),
        "cad/view-wireframe.svg" => include_bytes!("../icons/cad/view-wireframe.svg"),
        "cad/view-xray.svg" => include_bytes!("../icons/cad/view-xray.svg"),
        "drawing.svg" => include_bytes!("../icons/drawing.svg"),
        "png/locked_off.png" => include_bytes!("../icons/png/locked_off.png"),
        "png/locked_on.png" => include_bytes!("../icons/png/locked_on.png"),
        "solid.svg" => include_bytes!("../icons/solid.svg"),
        "ui/model.svg" => include_bytes!("../icons/ui/model.svg"),
        "ui/navigate-next.svg" => include_bytes!("../icons/ui/navigate-next.svg"),
        "ui/padlock-closed.svg" => include_bytes!("../icons/ui/padlock-closed.svg"),
        "ui/padlock-open.svg" => include_bytes!("../icons/ui/padlock-open.svg"),
        _ => b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'/>",
    }
}
