//! Translations, as estru3D's `e3d-i18n`: the program is written with English texts and shown in Spanish by
//! default (Argentine usage, like the Gambas program's `.lang/es.po`).
//!
//! * `t("English text")` -> the text in the current language;
//! * `tf("Wall {0}", &[&id])` -> the same with numbered placeholders.
//!
//! Spanish unless `SUMI_LANG=en` (or [`set`]).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    LANG.store(u8::from(lang == Lang::En), Ordering::Relaxed);
}

pub fn get() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Es
    }
}

pub fn init_from_env() {
    let en = std::env::var("SUMI_LANG")
        .map(|v| v.to_lowercase().starts_with("en"))
        .unwrap_or(false);
    set(if en { Lang::En } else { Lang::Es });
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| ES.iter().copied().collect())
}

/// The text in the current language (the English one if there is no translation).
pub fn t(s: &str) -> &str {
    match get() {
        Lang::En => s,
        Lang::Es => table().get(s).copied().unwrap_or(s),
    }
}

/// Like [`t`], with `{0}`, `{1}`... replaced.
pub fn tf(s: &str, args: &[&dyn Display]) -> String {
    let mut out = t(s).to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &a.to_string());
    }
    out
}

/// Whether a text has a Spanish translation (for the tests).
pub fn has(s: &str) -> bool {
    table().contains_key(s)
}

static ES: &[(&str, &str)] = &[
    // menus
    ("File", "Archivo"),
    ("New", "Nuevo"),
    ("Open…", "Abrir…"),
    ("Open example project", "Abrir el proyecto de ejemplo"),
    ("Save", "Guardar"),
    ("Save as…", "Guardar como…"),
    ("Quit", "Salir"),
    ("Edit", "Editar"),
    ("Undo", "Deshacer"),
    ("Redo", "Rehacer"),
    ("Delete", "Borrar"),
    ("Select all", "Seleccionar todo"),
    ("Clear selection", "Quitar la selección"),
    ("View", "Ver"),
    ("Fit to window", "Encuadrar"),
    ("Isometric", "Isométrica"),
    ("Top", "Superior"),
    ("Front", "Frontal"),
    ("Back", "Posterior"),
    ("Left", "Izquierda"),
    ("Right", "Derecha"),
    ("Show edges", "Mostrar aristas"),
    ("Hover inspector", "Inspector al pasar"),
    ("Shaded", "Sombreado"),
    ("Textures", "Texturas"),
    ("Colours", "Colores"),
    ("Wireframe", "Alambre"),
    ("X-ray", "Rayos X"),
    ("Recent", "Recientes"),
    ("Language", "Idioma"),
    // views
    ("3D", "3D"),
    // panels
    ("Parts", "Partes"),
    ("Storeys", "Pisos"),
    ("Drawn", "Dibujado"),
    ("Filter", "Filtrar"),
    ("Properties", "Propiedades"),
    ("Nothing selected", "Nada seleccionado"),
    ("{0} selected", "{0} seleccionados"),
    ("Type", "Tipo"),
    ("Id", "Id"),
    ("Layer", "Capa"),
    ("Storey", "Piso"),
    ("Points", "Puntos"),
    ("Show all", "Mostrar todo"),
    ("Hide all", "Ocultar todo"),
    // status and messages
    ("No project open", "No hay un proyecto abierto"),
    ("Open a project with File > Open, or the example project.", "Abrí un proyecto con Archivo > Abrir, o el proyecto de ejemplo."),
    ("{0} entities, {1} shown", "{0} entidades, {1} a la vista"),
    ("Opened {0} in {1} s", "Abierto {0} en {1} s"),
    ("Saved {0}", "Guardado {0}"),
    ("Could not open {0}: {1}", "No se pudo abrir {0}: {1}"),
    ("Could not save {0}: {1}", "No se pudo guardar {0}: {1}"),
    (
        "This file was saved by a newer version of sumi-designer (format {0}; this version reads up to {1}). Some data may not be shown, and will be lost if you save it.",
        "Este archivo lo guardó una versión más nueva de sumi-designer (formato {0}; esta versión lee hasta el {1}). Puede que algunos datos no se vean, y se perderán si lo guardás.",
    ),
    ("There are unsaved changes. Save them?", "Hay cambios sin guardar. ¿Guardarlos?"),
    ("Don't save", "No guardar"),
    ("Cancel", "Cancelar"),
    ("OK", "Aceptar"),
    ("Apply", "Aplicar"),
    ("Projects", "Proyectos"),
    ("All files", "Todos los archivos"),
    (
        "Left drag: orbit · right or middle drag: pan · wheel: zoom · click: select (Shift adds) · click on empty space: window",
        "Arrastrar con el izquierdo: girar · con el derecho o el del medio: desplazar · rueda: acercar · clic: seleccionar (Mayús agrega) · clic en el vacío: ventana",
    ),
    (
        "Drag: pan · wheel: zoom · click: select (Shift adds) · click on empty space: window",
        "Arrastrar: desplazar · rueda: acercar · clic: seleccionar (Mayús agrega) · clic en el vacío: ventana",
    ),
    // tools
    ("Tools", "Herramientas"),
    ("Select", "Seleccionar"),
    ("Wall", "Muro"),
    ("Column", "Columna"),
    ("Beam", "Viga"),
    ("Slab", "Losa"),
    ("Move", "Mover"),
    ("Wall type", "Tipo de muro"),
    ("Section", "Sección"),
    ("Beam section", "Sección de vigas"),
    ("Thickness", "Espesor"),
    ("Material", "Material"),
    ("Drawing tools work in the plans: choose a floor.", "Las herramientas de dibujo trabajan en las plantas: elegí un piso."),
    ("Click the start of the wall", "Clic en el comienzo del muro"),
    ("Click the end of the wall (Esc ends)", "Clic en el final del muro (Esc termina)"),
    ("Click where the column goes", "Clic donde va la columna"),
    ("Click the start of the beam", "Clic en el comienzo de la viga"),
    ("Click the end of the beam (Esc ends)", "Clic en el final de la viga (Esc termina)"),
    ("Click a corner of the slab", "Clic en una esquina de la losa"),
    ("Click the opposite corner", "Clic en la esquina opuesta"),
    ("Click the base point", "Clic en el punto base"),
    ("Click where it goes", "Clic en el punto de destino"),
    ("Grid snap", "Ajuste a la grilla"),
    ("Ortho", "Orto"),
    ("Added {0}", "Agregado {0}"),
    ("Deleted {0} entities", "Borradas {0} entidades"),
    ("Moved {0} entities", "Movidas {0} entidades"),
    ("Nothing to undo", "No hay nada para deshacer"),
    ("Nothing to redo", "No hay nada para rehacer"),
    ("Esc: back to Select", "Esc: volver a Seleccionar"),
    // entity types
    ("WALL", "Muro"),
    ("COLUMN", "Columna"),
    ("BEAM", "Viga"),
    ("SLAB", "Losa"),
    ("NODE", "Nudo"),
    ("FOOTING", "Base"),
    ("SHEARWALL", "Tabique de hormigón"),
    ("STRIPFOOTING", "Zapata corrida"),
    ("STAIR", "Escalera"),
    ("LIFT", "Ascensor"),
    ("TERRAIN", "Terreno"),
    ("PLUMBFIX", "Artefacto"),
    ("DUCT", "Pleno"),
    ("PIPE", "Caño"),
    ("CONDUIT", "Cañería"),
    ("ELECBOX", "Caja"),
    ("AIRDUCT", "Conducto de aire"),
    ("LINE", "Línea"),
    ("POLYLINE", "Polilínea"),
    ("CIRCLE", "Círculo"),
    ("MESH", "Malla"),
    ("3DFACE", "Cara 3D"),
    // parts (the Gambas parts panel)
    ("Structure", "Estructura"),
    ("Columns", "Columnas"),
    ("Beams", "Vigas"),
    ("Slabs", "Losas"),
    ("Nodes", "Nudos"),
    ("Foundation", "Fundación"),
    ("Shear walls", "Tabiques"),
    ("Stairs", "Escaleras"),
    ("Lifts", "Ascensores"),
    ("Level below", "Nivel de abajo"),
    ("Calculation", "Cálculo"),
    ("Bars and nodes", "Barras y nudos"),
    ("Walling", "Muros"),
    ("Bricks", "Ladrillos"),
    ("Blocks", "Bloques"),
    ("Frames", "Entramados"),
    ("Floors", "Pisos"),
    ("Plumbing", "Sanitaria"),
    ("Water", "Agua"),
    ("Piping", "Desagües"),
    ("Fixtures", "Artefactos"),
    ("Equipment", "Equipos"),
    ("Ducts", "Plenos"),
    ("Sewage", "Cloacas"),
    ("Electrical", "Electricidad"),
    ("Power", "Fuerza motriz"),
    ("Lighting", "Iluminación"),
    ("Boxes", "Cajas"),
    ("Boards", "Tableros"),
    ("Conduits", "Cañerías"),
    ("Shafts", "Montantes"),
    ("HVAC", "Climatización"),
    ("Outdoor units", "Unidades exteriores"),
    ("Indoor units", "Unidades interiores"),
    ("Air", "Aire"),
    ("Lines", "Líneas"),
    ("Low currents", "Corrientes débiles"),
    ("Alarm", "Alarma"),
    ("Fire", "Incendio"),
    ("CCTV", "CCTV"),
    ("Data", "Datos"),
    ("Intercom", "Portero"),
    ("TV", "TV"),
    ("Audio", "Audio"),
    ("Access", "Acceso"),
    ("Automation", "Domótica"),
    ("Site", "Terreno"),
    ("Terrain", "Terreno natural"),
];
