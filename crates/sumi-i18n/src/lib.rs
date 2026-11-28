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
    // from sumi-designer's .lang/es.po (the window as Gambas lays it out)
    ("3D text", "Texto 3D"),
    ("Add floor", "Agregar piso"),
    ("Aligned dimension", "Cota alineada"),
    ("Alter properties", "Cambiar propiedades"),
    ("Angle dimension", "Cota de ángulo"),
    ("Angle measure", "Medir ángulos"),
    ("Arc", "Arco"),
    ("Arc 3 point", "Arco por 3 puntos"),
    ("Arc dimension", "Cota de arco"),
    ("Area measure", "Medir áreas"),
    ("Array", "Matriz"),
    ("Baseline dimension", "Cota desde línea base"),
    ("Beams: from node to node, or on the current level, one after another", "Vigas: de nudo a nudo, o en el nivel actual, una tras otra"),
    ("Building", "Edificio"),
    ("Circle", "Circulo"),
    ("Click a tool, or type its name and press Enter.", "Haga clic en una herramienta, o escriba su nombre y presione Enter."),
    ("Colours: solid faces in their colours, lit by the sun", "Colores: caras macizas con sus colores, iluminadas por el sol"),
    ("Column: on the current level, with the current section", "Columna: en el nivel actual, con la sección actual"),
    ("Continue dimension", "Cota continua"),
    ("Coords:", "Coords:"),
    ("Copy", "Copiar"),
    ("Diameter dimension", "Cota de diámetro"),
    ("Distance measure", "Medir distancias"),
    ("Ellipse", "Elipse"),
    ("Enter a filter", "Escriba un filtro"),
    ("Export to Estru3D", "Exportar a Estru3D"),
    ("Footing: under a node, usually a column's base", "Base: bajo un nudo, normalmente la base de una columna"),
    ("Horizontal dimension", "Cota horizontal"),
    ("Iron profiles", "Perfiles de hierro"),
    ("Isolate: edit the selection alone, in its own tab", "Aislar: editar lo elegido solo, en su propia pestaña"),
    ("Left click on an entity: select it. Ctrl adds, Shift removes.", "Clic izquierdo sobre una entidad: la elige. Ctrl agrega, Shift quita."),
    ("Line", "Línea"),
    ("Linear dimension", "Cota lineal"),
    ("Materials", "Materiales"),
    ("Mesh", "Malla"),
    ("Mirror", "Espejar"),
    ("Models", "Modelos"),
    ("NURBS from faces: pick faces of a mesh, then the density", "NURBS desde caras: elija caras de una malla, luego la densidad"),
    ("NURBS surface", "Superficie NURBS"),
    ("New Model", "Modelo nuevo"),
    ("New Selection", "Selección nueva"),
    ("Nothing selected.", "Nada elegido."),
    ("Ordinate dimension", "Cota de ordenada"),
    ("Paint: give faces a finish", "Pintar: dar una terminación a las caras"),
    ("Parallelelpiped", "Paralelepípedo"),
    ("Point", "Punto"),
    ("Polygon", "Polígono"),
    ("Polyline", "Polilínea"),
    ("Quantities", "Cómputos"),
    ("Radius dimension", "Cota de radio"),
    ("Ray", "Rayo"),
    ("Ready.", "Listo."),
    ("Rectangle", "Rectángulo"),
    ("Revolve: turn the selected profiles around an axis", "Revolución: girar los perfiles elegidos alrededor de un eje"),
    ("Rooms", "Locales"),
    ("Rotate", "Girar"),
    ("Scale", "Escala"),
    ("Sections", "Secciones"),
    ("Select with polyline", "Elegir con polilínea"),
    ("Show color", "Ver en color"),
    ("Show material", "Ver con material"),
    ("Show texture", "Ver con textura"),
    ("Show wireframe", "Ver en alambre"),
    ("Snap apparent center", "Enganche a centro aparente"),
    ("Snap apparent intersection", "Enganche a intersección aparente"),
    ("Snap center", "Enganche al centro"),
    ("Snap end point", "Enganche a extremo"),
    ("Snap insert point", "Enganche a punto de inserción"),
    ("Snap intersection", "Enganche a intersección"),
    ("Snap mid point", "Enganche a punto medio"),
    ("Snap nearest", "Enganche al más cercano"),
    ("Snap node", "Enganche a nudo"),
    ("Snap perpendicular", "Enganche perpendicular"),
    ("Snap quadrant", "Enganche a cuadrante"),
    ("Snap tangent", "Enganche tangente"),
    ("Sphere", "Esfera"),
    ("Spline", "Spline"),
    ("Stretch", "Estirar"),
    ("Strip footing: click a shear wall and it goes under its base", "Zapata corrida: haga clic en un tabique y va debajo de su base"),
    ("Structural node", "Nudo estructural"),
    ("Sweep: move the selected profiles along a path", "Barrido: mover los perfiles elegidos a lo largo de un camino"),
    ("Textures: the materials' textures", "Texturas: las texturas de los materiales"),
    ("Toggle Grid", "Alternar grilla"),
    ("Torus", "Toro"),
    ("Vertical dimension", "Cota vertical"),
    ("Visible", "Visible"),
    ("Walls", "Muros"),
    ("Wireframe: only the edges", "Alambre: solo las aristas"),
    ("Wiring", "Cableado"),
    ("X-ray: see-through faces, to see what is inside", "Rayos X: caras transparentes, para ver lo que hay adentro"),
    ("Air duct: the points of its axis in a plan, Enter to end. It hangs under the slab and cuts the walls and slabs it crosses; what it carries and its size are chosen in the HVAC tab", "Conducto de aire: los puntos de su eje en una planta, Enter para terminar. Cuelga bajo la losa y corta los muros y losas que atraviesa; lo que lleva y su tamaño se eligen en la pestaña Climatización"),
    ("Conduit: the box where it starts, then the box where it ends; points in between fix its path", "Caño: la caja donde empieza, luego la caja donde termina; los puntos intermedios fijan su recorrido"),
    ("Duct: the vertical shaft for the pipes of every storey; it cuts the slabs it crosses", "Pleno: el conducto vertical para las cañerías de todos los pisos; corta las losas que atraviesa"),
    ("Electrical box: click on a wall (a light outlet also under a slab). Its kind, apartment and height come from the Electrical tab", "Caja eléctrica: haga clic sobre un muro (una boca de luz también bajo una losa). Su tipo, departamento y altura vienen de la pestaña Electricidad"),
    ("Fixture: click by a wall and it goes against it (equipment also away from walls). Its kind, or a whole bathroom, is chosen in the Plumbing tab", "Artefacto: haga clic junto a un muro y va contra él (los equipos también lejos de los muros). Su tipo, o un baño entero, se elige en la pestaña Sanitaria"),
    ("Lift: the center of its shaft in the plan of its lowest stop, then where its door faces. It builds its concrete core up to the highest level", "Ascensor: el centro de su pasadizo en la planta de su parada más baja, luego hacia dónde mira su puerta. Arma su núcleo de hormigón hasta el nivel más alto"),
    ("Lock: it is seen and snapped to, but not selected, so tools work on the rest", "Bloquear: se ve y se puede enganchar, pero no se selecciona, así las herramientas trabajan sobre el resto"),
    ("Pipe: the fixture or duct where it starts, then where it ends. What it carries is chosen in the Plumbing tab", "Cañería: el artefacto o pleno donde empieza, luego donde termina. Lo que lleva se elige en la pestaña Sanitaria"),
    ("Push/pull: click a face of a mesh, then the distance", "Empujar/estirar: haga clic en una cara de una malla, luego la distancia"),
    ("Shear wall: a concrete wall of the structure, its start and end in a plan; it goes down to where its storey starts", "Tabique: un muro de hormigón de la estructura, su inicio y su final en una planta; baja hasta donde empieza su piso"),
    ("Slab: four corners, on nodes or on the current level (Enter after two: a rectangle)", "Losa: cuatro esquinas, sobre nudos o en el nivel actual (Enter después de dos: un rectángulo)"),
    ("Stair: the foot of its first riser in a plan, then where it climbs to. It goes up to the next level; shape and width from the Building tab", "Escalera: el pie de su primera contrahuella en una planta, luego hacia dónde sube. Sube hasta el nivel siguiente; forma y ancho en la pestaña Edificio"),
    ("The floors of the building, the highest first. Each one goes from its elevation to the top of its columns, which hold the beams and the slab above. Click a cell to change it.", "Los pisos del edificio, el más alto primero. Cada uno va de su elevación a la cabeza de sus columnas, que sostienen las vigas y la losa de arriba. Haga clic en una celda para cambiarla."),
    ("Wall: on beams or slabs. Thickness and layers come from the current type, in the Walls tab", "Muro: sobre vigas o losas. El espesor y las capas vienen del tipo actual, en la pestaña Muros"),
    ("Click on nothing, then click again: a window. To the right it takes what is inside, to the left also what it crosses.", "Clic sobre la nada, luego otro clic: una ventana. Hacia la derecha toma lo que está adentro, hacia la izquierda también lo que cruza."),
    ("3D view. {0} entities.", "Vista 3D. {0} entidades."),
    ("Plan {0}. {1} entities shown.", "Planta {0}. {1} entidades a la vista."),
    ("This tab is not in the Rust version yet: use the Gambas program for it.", "Esta pestaña todavía no está en la versión en Rust: usá el programa en Gambas."),
    ("not in this version yet", "todavía no está en esta versión"),
    ("Hidden", "Oculta"),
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
