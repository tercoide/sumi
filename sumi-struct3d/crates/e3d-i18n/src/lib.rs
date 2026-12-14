//! Translations. The program is written with English source strings; the
//! user interface and the reports are shown in Spanish by default.
//!
//! * `t("English text")` -> the text in the current language;
//! * `tf("Bar {0}: {1}", &[&h, &n])` -> same, with numbered placeholders
//!   (the translation may reorder them).
//!
//! Language: Spanish unless `ESTRU3D_LANG=en` (or changed with [`set`]).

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
    LANG.store(if lang == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn get() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Es }
}

/// Spanish unless the environment says `ESTRU3D_LANG=en`.
pub fn init_from_env() {
    let en = std::env::var("ESTRU3D_LANG").map(|v| v.to_lowercase().starts_with("en")).unwrap_or(false);
    set(if en { Lang::En } else { Lang::Es });
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| ES.iter().copied().collect())
}

/// Text in the current language (the English text if there is no
/// translation).
pub fn t(s: &'static str) -> &'static str {
    match get() {
        Lang::En => s,
        Lang::Es => table().get(s).copied().unwrap_or(s),
    }
}

/// Like [`t`] with numbered placeholders `{0}`, `{1}`...
pub fn tf(s: &'static str, args: &[&dyn Display]) -> String {
    let mut out = t(s).to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &a.to_string());
    }
    out
}

/// English -> Spanish. Engineering terms as in the Gambas estru3D.
static ES: &[(&str, &str)] = &[
    // menus
    ("File", "Archivo"),
    ("Edit", "Editar"),
    ("Calculate", "Calcular"),
    ("Language", "Idioma"),
    ("New", "Nuevo"),
    ("Open…", "Abrir…"),
    ("Import STAAD…", "Importar STAAD…"),
    ("Export for Gambas (.ce5)…", "Exportar para Gambas (.ce5)…"),
    ("Export for Gambas", "Exportar para Gambas"),
    ("Exported {0} for the Gambas program", "Exportado {0} para el programa Gambas"),
    ("A .ce5 cannot carry everything in this project. Exporting {0} loses:", "Un .ce5 no puede llevar todo este proyecto. Al exportar {0} se pierde:"),
    ("The project itself is not changed.", "El proyecto en sí no cambia."),
    ("Export anyway", "Exportar igual"),
    ("{0} plates: a .ce5 does not store plates", "{0} placas: un .ce5 no guarda placas"),
    ("Materials not in the library, read back as Unitario: {0}", "Materiales que no están en la biblioteca, se leerán como Unitario: {0}"),
    ("Sections with the same name (bars may read the wrong one): {0}", "Secciones con el mismo nombre (las barras pueden leer la equivocada): {0}"),
    ("Data of the project that this version does not use", "Datos del proyecto que esta versión no usa"),
    ("Materials", "Materiales"),
    ("Add plate", "Agregar placa"),
    ("Click 3 or 4 corners in order; for a triangle click the first corner again after the third", "Clic en 3 o 4 esquinas en orden; para un triángulo, clic otra vez en la primera después de la tercera"),
    ("Plate {0}: nodes {1}, thickness {2}", "Placa {0}: nodos {1}, espesor {2}"),
    ("New plate, nodes", "Nueva placa, nodos"),
    ("(empty: triangle)", "(vacío: triángulo)"),
    ("Plates need a space frame (type 4). The pressure is in global axes, force per area, for the current load state.", "Las placas necesitan pórtico espacial (tipo 4). La presión está en ejes globales, fuerza por área, del estado de carga actual."),
    ("From the library", "Desde la biblioteca"),
    ("Add", "Agregar"),
    ("New material", "Material nuevo"),
    ("These materials belong to the project and are saved in it (.struc3d-proj); a .ce5 keeps only their names.", "Estos materiales son del proyecto y se guardan en él (.struc3d-proj); un .ce5 guarda solo sus nombres."),
    ("Density", "Densidad"),
    ("Used by", "Usado por"),
    ("In use: change those elements first", "En uso: cambiá antes esos elementos"),
    ("Units of the file to import", "Unidades del archivo a importar"),
    ("The file declares: UNIT {0} {1}", "El archivo declara: UNIT {0} {1}"),
    ("The file does not declare its units. Choose the ones its numbers are in.", "El archivo no declara sus unidades. Elegí las que usan sus números."),
    ("Length in the file", "Longitud en el archivo"),
    ("Force in the file", "Fuerza en el archivo"),
    ("Working units of the structure (everything is converted to them)", "Unidades de trabajo de la estructura (todo se convierte a ellas)"),
    ("Force", "Fuerza"),
    ("1 {0} of the file = {1} {2} of the model", "1 {0} del archivo = {1} {2} del modelo"),
    ("Import", "Importar"),
    ("{0} (STAAD import) — {1} nodes, {2} bars, {3} warnings", "{0} (importado de STAAD) — {1} nudos, {2} barras, {3} avisos"),
    ("Save", "Guardar"),
    ("Save as…", "Guardar como…"),
    ("Quit", "Salir"),
    ("Undo", "Deshacer"),
    ("Redo", "Rehacer"),
    ("Delete selected", "Eliminar lo seleccionado"),
    ("Calculate now", "Calcular ahora"),
    ("After every edit (up to {0} equations)", "Después de cada cambio (hasta {0} ecuaciones)"),
    ("Gambas-compatible (bugs included)", "Compatible con Gambas (con sus errores)"),
    ("Report (opens in browser)", "Listado (se abre en el navegador)"),
    ("Export tables as CSV…", "Exportar tablas a CSV…"),
    ("Export 3D model (STL / OBJ / GLB)…", "Exportar modelo 3D (STL / OBJ / GLB)…"),
    // side panel
    ("Display", "Ver"),
    ("Nodes", "Nudos"),
    ("Numbers", "Números"),
    ("Supports", "Apoyos"),
    ("Loads", "Cargas"),
    ("Reactions", "Reacciones"),
    ("Values in the drawing", "Valores en el dibujo"),
    ("Deformed", "Deformada"),
    ("Diagram", "Diagrama"),
    ("diagram ×", "diagrama ×"),
    ("none", "ninguno"),
    ("Fit view", "Encuadrar"),
    ("Top", "Planta"),
    // load generation
    ("Loads", "Cargas"),
    ("Generate self-weight (state {0})…", "Generar peso propio (estado {0})…"),
    ("Generate slab loads g, p (states {0}, {1})…", "Generar sobrecargas de losas g, p (estados {0}, {1})…"),
    ("Generate self-weight", "Generar peso propio"),
    ("Generate slab loads", "Generar sobrecargas de losas"),
    ("Self-weight: section area × material density on every bar (× lightening on slab bars), as a global uniform load.", "Peso propio: área de la sección × densidad del material en cada barra (× alivianado en las barras de losa), como carga uniforme global."),
    ("Slab loads: dead load g and live load p of each slab onto its grid bars, by tributary area, so that each slab carries exactly g × area and p × area.", "Sobrecargas: carga permanente g y accidental p de cada losa sobre las barras de su cuadrícula, por área de influencia, de modo que cada losa reciba exactamente g × área y p × área."),
    ("Gambas-compatible: every slab bar gets 0.5 × its length as width (Gambas GenerarSobrecargas).", "Compatible con Gambas: cada barra de losa recibe 0,5 × su longitud como ancho (GenerarSobrecargas de Gambas)."),
    ("State {0} ({1}) has {2} loads: they will be deleted and replaced.", "El estado {0} ({1}) tiene {2} cargas: se borrarán y reemplazarán."),
    ("State {0} ({1}) is empty.", "El estado {0} ({1}) está vacío."),
    ("Generate", "Generar"),
    ("Close", "Cerrar"),
    ("fixed reader, Gambas solver", "lector corregido, resolución como Gambas"),
    // slab models compared (e3d-design::compare)
    ("Slab models compared: summary (service D + L)", "Modelos de losa comparados: resumen (servicio D + L)"),
    ("Quantity", "Magnitud"),
    ("Grillage (file)", "Emparrillado (archivo)"),
    ("Grillage (Hambly)", "Emparrillado (Hambly)"),
    ("FEM", "MEF"),
    ("file vs FEM", "archivo vs MEF"),
    ("Hambly vs FEM", "Hambly vs MEF"),
    ("Equations", "Ecuaciones"),
    ("Calculation time (s)", "Tiempo de cálculo (s)"),
    ("Total load D + L", "Carga total D + L"),
    ("Largest vertical displacement", "Mayor desplazamiento vertical"),
    ("Largest difference of a support reaction", "Mayor diferencia en una reacción de apoyo"),
    ("FEM: {0} shell elements ({1} of them triangles) on a rectangular mesh of each floor (slabs that are skewed, inclined or vertical: in their own plane, triangles only along a skewed side), sharing the grillage lines and those of beams and columns; the slab bars are removed, beams are split at the mesh nodes. Hambly: the same grillage with I = b t³/12 and J = b t³/6 per strip of width b and no hinges at the edges, like the plates. Differences: size of the grillage value relative to FEM (+: the grillage gives more, for negative moments too).", "MEF: {0} elementos de cáscara ({1} triángulos) en una malla rectangular de cada piso (losas con un lado oblicuo, inclinadas o verticales: en su propio plano, triángulos solo junto al lado oblicuo), que comparte las líneas del emparrillado y las de vigas y columnas; se quitan las barras de losa y las vigas se dividen en los nudos de la malla. Hambly: el mismo emparrillado con I = b t³/12 y J = b t³/6 por faja de ancho b y sin articulaciones en los bordes, como las placas. Diferencias: tamaño del valor del emparrillado respecto del MEF (+: el emparrillado da más, también en momentos negativos)."),
    ("Slabs: deflection and moments per unit width (service D + L)", "Losas: flecha y momentos por unidad de ancho (servicio D + L)"),
    ("δ: largest deflection relative to the slab's corners. M+: largest in the middle three fifths; M−: most negative in the first and last fifth. FEM moments at element centres, turned to the slab's directions.", "δ: mayor flecha respecto de las esquinas de la losa. M+: el mayor en los tres quintos centrales; M−: el más negativo en el primer y último quinto. Momentos MEF en el centro de cada elemento, girados a las direcciones de la losa."),
    ("Beams: moments and deflection (service D + L)", "Vigas: momentos y flecha (servicio D + L)"),
    ("Whole beam (all its spans); δ: largest displacement of its nodes relative to the line between its ends.", "Viga completa (todos sus tramos); δ: mayor desplazamiento de sus nudos respecto de la recta entre sus extremos."),
    ("Slab model", "Modelo de losas"),
    ("grillage (as in the file)", "emparrillado (como en el archivo)"),
    ("grillage (Hambly)", "emparrillado (Hambly)"),
    ("finite elements (plates)", "elementos finitos (placas)"),
    ("Compare slab models (report)…", "Comparar modelos de losa (informe)…"),
    ("Slab models compared", "Modelos de losa comparados"),
    ("Comparison written to {0}", "Comparación escrita en {0}"),
    ("Comparison not done: {0}", "No se pudo comparar: {0}"),
    ("Calculated in {0} s ({1}, slabs: {2})", "Calculado en {0} s ({1}, losas: {2})"),
    ("slabs", "losas"),
    ("Plates", "Placas"),
    ("per m", "por m"),
    ("Plates: forces per unit width at the element centre", "Placas: esfuerzos por unidad de ancho en el centro de cada elemento"),
    ("Plate", "Placa"),
    ("Local axes of each element: x along its side from its 1st to its 2nd node. Moments ({0}·{1}/{1}) positive with the bottom in tension.", "Ejes locales de cada elemento: x a lo largo de su lado del 1.er al 2.º nudo. Momentos ({0}·{1}/{1}) positivos con tracción abajo."),
    ("FEM mesh: shortest side / worst aspect ratio", "Malla MEF: lado más corto / peor relación de lados"),
    ("FEM mesh: nodes moved onto mesh lines (largest move)", "Malla MEF: nudos movidos a las líneas de la malla (mayor movimiento)"),
    ("Calculation model with plates: to edit, choose a grillage in Calculate > Slab model (the edit tables work in any case)", "Modelo de cálculo con placas: para editar elegí un emparrillado en Calcular > Modelo de losas (las tablas de edición funcionan igual)"),
    // design (e3d-design)
    ("Design (CIRSOC 201)", "Dimensionado (CIRSOC 201)"),
    ("Design not done: {0}", "No se pudo dimensionar: {0}"),
    ("Beam", "Viga"),
    ("Span", "Tramo"),
    ("Bottom", "Inferior"),
    ("Combination", "Combinación"),
    ("Use", "Uso"),
    ("Dir.", "Dir."),
    ("L short", "L menor"),
    ("Limit", "Límite"),
    ("Notes", "Observaciones"),
    ("Stirrups i", "Estribos i"),
    ("Stirrups f", "Estribos f"),
    ("Top i", "Superior i"),
    ("Top f", "Superior f"),
    ("Top 1", "Superior 1"),
    ("Top 2", "Superior 2"),
    ("strength", "resistencia"),
    ("deflection", "flecha"),
    ("dead load D", "carga permanente D"),
    ("live load L", "sobrecarga L"),
    ("wind W", "viento W"),
    ("earthquake E", "sismo E"),
    ("floor {0}", "piso {0}"),
    ("State {0} ({1}): {2}", "Estado {0} ({1}): {2}"),
    ("Design combinations (CIRSOC 201-2005, 9.2)", "Combinaciones de diseño (CIRSOC 201-2005, 9.2)"),
    ("Beams: design forces (envelope of the strength combinations)", "Vigas: esfuerzos de diseño (envolvente de las combinaciones de resistencia)"),
    ("Beams: reinforcement (CIRSOC 201)", "Vigas: armaduras (CIRSOC 201)"),
    ("Beams: deflection (service D + L)", "Vigas: flechas (servicio D + L)"),
    ("Slabs: moments and shear per unit width (envelope of the strength combinations)", "Losas: momentos y corte por unidad de ancho (envolvente de las combinaciones de resistencia)"),
    ("Slabs: reinforcement per metre (CIRSOC 201)", "Losas: armaduras por metro (CIRSOC 201)"),
    ("Slabs: deflection (service D + L)", "Losas: flechas (servicio D + L)"),
    ("Moments positive when the bottom is in tension. Supports are columns and supported nodes; a beam resting on another beam is one span.", "Momentos positivos con tracción abajo. Son apoyos las columnas y los nudos con apoyo; una viga que apoya sobre otra viga es un solo tramo."),
    ("Steel fy = {0} MPa; bars centroid {1} mm from the face; minimum steel included; stirrups of two legs.", "Acero fy = {0} MPa; baricentro de barras a {1} mm de la cara; incluye armadura mínima; estribos de dos ramas."),
    ("Immediate elastic deflection with gross sections, relative to the line between the span's supports; cracking and creep not included.", "Flecha elástica instantánea con sección bruta, respecto de la recta entre los apoyos del tramo; sin fisuración ni fluencia lenta."),
    ("Per unit width of slab. Grillage: bar force / strip width; supports 1 and 2: first and last fifth of the span. Plates: Wood–Armer design moments (twisting moment included); bottom over the whole slab, top over each half.", "Por unidad de ancho de losa. Emparrillado: esfuerzo de la barra / ancho de faja; apoyos 1 y 2: primer y último quinto de la luz. Placas: momentos de diseño de Wood–Armer (incluido el momento torsor); armadura inferior en toda la losa, superior en cada mitad."),
    ("Steel fy = {0} MPa; bars centroid {1} mm from the face; minimum 0.0018 b h; spacing at most 2.5 h and 25 cm.", "Acero fy = {0} MPa; baricentro de barras a {1} mm de la cara; mínima 0,0018 b h; separación máxima 2,5 h y 25 cm."),
    ("Grid nodes relative to the surface through the four corners; immediate elastic deflection, gross sections.", "Nudos de la cuadrícula respecto de la superficie por las cuatro esquinas; flecha elástica instantánea, sección bruta."),
    ("axial force above 0.1 f'c Ag: design as a column", "esfuerzo normal mayor que 0,1 f'c Ag: dimensionar como columna"),
    ("c/d > 0.375: not tension controlled, add compression steel or a larger section", "c/d > 0,375: no controlada por tracción, agregar armadura comprimida o agrandar la sección"),
    ("deflection above L/{0}", "flecha mayor que L/{0}"),
    ("hogging moment inside the span ({0}): top steel along it", "momento negativo dentro del tramo ({0}): armadura superior a lo largo"),
    ("material '{0}': f'c not in its name, {1} MPa assumed", "material '{0}': su nombre no dice f'c, se toma {1} MPa"),
    ("minimum (Vu ≤ φVc/2)", "mínimos (Vu ≤ φVc/2)"),
    ("section is not rectangular: forces only", "la sección no es rectangular: solo esfuerzos"),
    ("section too small for the moment", "sección insuficiente para el momento"),
    ("section too small for the shear (Vs > 2/3 √f'c b d)", "sección insuficiente para el corte (Vs > 2/3 √f'c b d)"),
    ("shear above φVc: the slab needs to be thicker", "corte mayor que φVc: la losa necesita más espesor"),
    ("slab too thin for the moment", "losa insuficiente para el momento"),
    ("slab without thickness: forces only", "losa sin espesor: solo esfuerzos"),
    ("torsion above the threshold of 11.6.1: torsion not designed (if it is compatibility torsion from the slabs, 11.6.2.2 allows redistributing it)", "torsión mayor que el umbral de 11.6.1: no se dimensiona a torsión (si es torsión de compatibilidad de las losas, 11.6.2.2 permite redistribuirla)"),
    ("material '{0}' is not concrete: forces only", "el material '{0}' no es hormigón: solo esfuerzos"),
    ("Solver", "Método de resolución"),
    ("band (Gambas)", "banda (Gambas)"),
    ("full Gauss (small models)", "Gauss completo (modelos chicos)"),
    ("sparse LDLᵀ (fast)", "dispersa LDLᵀ (rápida)"),
    ("conjugate gradients (iterative)", "gradientes conjugados (iterativo)"),
    ("Calculated in {0} s ({1})", "Calculado en {0} s ({1})"),
    ("Full Gauss needs {0} MB for {1} equations: choose another solver", "Gauss completo necesita {0} MB para {1} ecuaciones: elija otro método"),
    ("slab {0}: lightening {1} is not between 0 and 1, taken as solid (1)", "losa {0}: alivianado {1} no está entre 0 y 1, se toma maciza (1)"),
    ("Generated loads", "Cargas generadas"),
    ("self-weight", "peso propio"),
    ("slab dead load g", "permanente de losas g"),
    ("slab live load p", "accidental de losas p"),
    ("State {0}, {1}: {2} loads removed, {3} added, total {4} {5}", "Estado {0}, {1}: {2} cargas borradas, {3} agregadas, total {4} {5}"),
    ("g × area = {0} ({1}%)", "g × área = {0} ({1}%)"),
    ("Loads generated: undo with Ctrl+Z", "Cargas generadas: deshacer con Ctrl+Z"),
    ("{0} slab bars belong to no slab: their weight is not lightened", "{0} barras de losa no pertenecen a ninguna losa: su peso no se aliviana"),
    (" (Gambas stops here with a Null object error)", " (Gambas se detiene aquí con un error de objeto nulo)"),
    ("{0} bars have no section and got no self-weight", "{0} barras no tienen sección y quedaron sin peso propio"),
    ("slab {0} has no bars: its loads were not generated", "la losa {0} no tiene barras: no se generaron sus cargas"),
    ("slab {0}: {1} bars are not the side of any grid cell and got no load", "losa {0}: {1} barras no son lado de ninguna celda de la cuadrícula y quedaron sin carga"),
    ("slab {0}: the grid carries {1} of {2} area ({3}%): check how its bars connect", "losa {0}: la cuadrícula toma {1} de {2} de área ({3}%): revise cómo se conectan sus barras"),
    ("some slabs have missing corner nodes: their area is not in g x area", "algunas losas tienen nudos de esquina inexistentes: su área no está en g x área"),
    ("Front", "Frente"),
    ("Side", "Lateral"),
    ("Iso", "Iso"),
    ("Slabs as a colour map", "Losas como mapa de colores"),
    ("Filter", "Filtro"),
    ("Floor", "Piso"),
    ("all floors", "todos los pisos"),
    ("Columns", "Columnas"),
    ("Beams", "Vigas"),
    ("Slabs", "Losas"),
    ("Walls", "Tabiques"),
    ("Other", "Otras"),
    ("Load state", "Estado de cargas"),
    ("  (no loads)", "  (sin cargas)"),
    ("combination {0}", "combinación {0}"),
    ("Results are out of date.", "Los resultados no están actualizados."),
    ("Draw bars to calculate.", "Dibuje barras para poder calcular."),
    ("Click a node or a bar to select it.", "Haga clic en un nudo o una barra para seleccionarlo."),
    ("Reaction", "Reacción"),
    ("start", "inicio"),
    ("end", "fin"),
    ("No structure open.", "No hay ninguna estructura abierta."),
    ("Read warnings ({0})", "Advertencias de lectura ({0})"),
    ("Node {0}", "Nudo {0}"),
    ("Bar {0}  ({1} → {2})", "Barra {0}  ({1} → {2})"),
    // tabs and tables
    ("Project", "Proyecto"),
    ("Bars", "Barras"),
    ("Node loads", "Cargas en nudos"),
    ("Bar loads", "Cargas en barras"),
    ("Sections", "Secciones"),
    ("Combinations", "Combinaciones"),
    ("Node", "Nudo"),
    ("Bar", "Barra"),
    ("Start", "Inicio"),
    ("End", "Fin"),
    ("Material", "Material"),
    ("Section", "Sección"),
    ("Ends", "Extremos"),
    ("Length", "Longitud"),
    ("Type", "Tipo"),
    ("Name", "Nombre"),
    ("Area", "Área"),
    ("Delete", "Eliminar"),
    ("New node  x", "Nuevo nudo  x"),
    ("Add node", "Agregar nudo"),
    ("Remove loose nodes", "Eliminar nudos sueltos"),
    ("Nodes no bar uses (e3d.PurgarNudos)", "Nudos a los que no llega ninguna barra (e3d.PurgarNudos)"),
    ("{0} loose nodes removed", "{0} nudos sueltos eliminados"),
    ("node {0} is already at that position", "el nudo {0} ya está en esa posición"),
    ("removed with its bars: {0}", "eliminado junto con sus barras: {0}"),
    ("New bar  from node", "Nueva barra  desde el nudo"),
    ("to node", "hasta el nudo"),
    ("Add bar", "Agregar barra"),
    ("Add load", "Agregar carga"),
    ("State {0}: new load on node", "Estado {0}: nueva carga en el nudo"),
    ("State {0}: new load on bar", "Estado {0}: nueva carga en la barra"),
    ("node '{0}' does not exist", "el nudo '{0}' no existe"),
    ("bar '{0}' does not exist", "la barra '{0}' no existe"),
    ("Combinations are built from the load states: edit their factors in the Combinations tab.", "Las combinaciones se arman con los estados de carga: edite sus factores en la pestaña Combinaciones."),
    ("local axes unless the type says global · point: a = distance · partial: a = start, b = length · temperature: px top, py bottom, a height, b coefficient", "ejes locales salvo que el tipo diga global · puntual: a = distancia · parcial: a = inicio, b = longitud · temperatura: px arriba, py abajo, a altura, b coeficiente"),
    ("Add section", "Agregar sección"),
    ("The first section is the fallback for bars without one.", "La primera sección se usa para las barras que no tienen una."),
    ("Description", "Descripción"),
    ("Structure type", "Tipo de estructura"),
    ("Units", "Unidades"),
    ("Load states", "Estados de carga"),
    ("Combination n (state {0} + n) = Σ factor × load state. Rows: combinations; columns: load states.", "Combinación n (estado {0} + n) = Σ factor × estado de carga. Filas: combinaciones; columnas: estados de carga."),
    ("{0} (state {1})", "{0} (estado {1})"),
    ("plane truss", "reticulado plano"),
    ("space truss", "reticulado espacial"),
    ("plane frame", "pórtico plano"),
    ("space frame", "pórtico espacial"),
    // bar ends and load types
    ("rigid", "rígida"),
    ("hinge start", "rótula al inicio"),
    ("hinge end", "rótula al final"),
    ("both hinged", "rótulas en ambos extremos"),
    ("tensor", "tensor"),
    ("point", "puntual"),
    ("uniform", "repartida"),
    ("partial uniform", "repartida parcial"),
    ("temperature", "temperatura"),
    ("triangular", "triangular"),
    ("triangular (inv.)", "triangular (inv.)"),
    ("global", "global"),
    // modeler
    ("Modeler", "Modelador"),
    ("Select", "Seleccionar"),
    ("Slab", "Losa"),
    ("Support", "Apoyo"),
    ("Node load", "Carga en nudo"),
    ("Bar load", "Carga en barra"),
    ("Click a node or a bar; Del deletes it", "Haga clic en un nudo o una barra; Supr lo elimina"),
    ("Click on the work plane", "Haga clic en el plano de trabajo"),
    ("Click points one after another; right click or Esc ends the chain", "Haga clic punto tras punto; clic derecho o Esc termina la cadena"),
    ("Click the 4 corners in order around the slab", "Haga clic en las 4 esquinas en orden alrededor de la losa"),
    ("Click a node", "Haga clic en un nudo"),
    ("Click a node: adds the load to the current load state", "Haga clic en un nudo: agrega la carga al estado de cargas actual"),
    ("Click a bar: adds the load to the current load state", "Haga clic en una barra: agrega la carga al estado de cargas actual"),
    ("Plane", "Plano"),
    ("auto", "automático"),
    ("XZ (y =)  floors", "XZ (y =)  pisos"),
    ("at", "en"),
    ("Grid", "Grilla"),
    ("Section a × b", "Sección a × b"),
    ("Grid spacing", "Separación de la grilla"),
    ("Thickness", "Espesor"),
    ("g (state 2) / area", "g (estado 2) / área"),
    ("p (state 3) / area", "p (estado 3) / área"),
    ("fixed", "empotrado"),
    ("pinned", "articulado"),
    ("roller (y)", "móvil (y)"),
    ("free", "libre"),
    ("Empty structure: choose a tool (Node, Bar, Slab…) and click in the view", "Estructura vacía: elija una herramienta (Nudo, Barra, Losa…) y haga clic en el dibujo"),
    ("Node {0} at ({1}, {2}, {3})", "Nudo {0} en ({1}, {2}, {3})"),
    ("Bar {0}: {1} → {2}, L = {3}", "Barra {0}: {1} → {2}, L = {3}"),
    ("Slab {0}: {1} new nodes, {2} grid bars; g on state 2, p on state 3", "Losa {0}: {1} nudos nuevos, {2} barras de grilla; g en el estado 2, p en el estado 3"),
    (" — could not split bars {0} (triangular loads)", " — no se pudieron dividir las barras {0} (cargas triangulares)"),
    ("Node {0}: support {1}", "Nudo {0}: apoyo {1}"),
    ("Load added to node {0} (state {1})", "Carga agregada al nudo {0} (estado {1})"),
    ("Load added to bar {0} (state {1})", "Carga agregada a la barra {0} (estado {1})"),
    ("Choose a load case (combinations are generated)", "Elija un caso de carga (las combinaciones se generan)"),
    ("Load cases", "Casos de carga"),
    ("Profile table", "Tabla de perfiles"),
    ("Add profile", "Agregar perfil"),
    ("Adds the section of this profile (tables in cm, converted to the model's length unit)", "Agrega la sección de este perfil (tablas en cm, convertidas a la unidad de longitud del modelo)"),
    ("a section named {0} already exists", "ya existe una sección llamada {0}"),
    ("Replace by the nearest profile of the tables (area and depth)", "Reemplazar por el perfil más cercano de las tablas (área y altura)"),
    ("Number of load cases (at least 10; a .ce5 keeps only the first 10)", "Cantidad de casos de carga (mínimo 10; un .ce5 guarda solo los primeros 10)"),
    ("cases; the combinations follow them", "casos; las combinaciones van a continuación"),
    ("{0} load cases: a .ce5 keeps the first 10 (loads of the others and their combinations are lost)", "{0} casos de carga: un .ce5 guarda los primeros 10 (se pierden las cargas de los demás y sus combinaciones)"),
    // messages
    ("Open a .ce5 file or start a new one (File menu)", "Abra un archivo .ce5 o empiece uno nuevo (menú Archivo)"),
    ("New structure (plane frame)", "Estructura nueva (pórtico plano)"),
    ("{0} — {1} nodes, {2} bars, {3} read warnings", "{0} — {1} nudos, {2} barras, {3} advertencias de lectura"),
    ("Saved {0}", "Guardado {0}"),
    ("Could not save {0}: {1}", "No se pudo guardar {0}: {1}"),
    ("Could not write {0}: {1}", "No se pudo escribir {0}: {1}"),
    ("Report written to {0}", "Listado escrito en {0}"),
    ("{0} CSV tables written to {1}", "{0} tablas CSV escritas en {1}"),
    ("Exported {0} ({1} elements, {2} triangles)", "Exportado {0} ({1} elementos, {2} triángulos)"),
    ("Nothing to report: the structure could not be calculated.", "No hay nada para listar: la estructura no se pudo calcular."),
    ("Node {0} deleted", "Nudo {0} eliminado"),
    (" with bars {0}", " junto con las barras {0}"),
    ("Bar {0} deleted", "Barra {0} eliminada"),
    ("Unsaved changes", "Cambios sin guardar"),
    ("Save the changes to the current structure?", "¿Guardar los cambios de la estructura actual?"),
    ("Discard", "Descartar"),
    ("Cancel", "Cancelar"),
    // report
    ("estru3D — calculation report", "estru3D — listado de cálculo"),
    ("File", "Archivo"),
    ("(not saved)", "(sin guardar)"),
    ("Structure", "Estructura"),
    ("Nodes / bars", "Nudos / barras"),
    ("Calculation", "Cálculo"),
    ("length {0}, force {1} ({2})", "longitud {0}, fuerza {1} ({2})"),
    ("Model", "Modelo"),
    ("Restrained", "Restricciones"),
    ("Sections (used)", "Secciones (usadas)"),
    ("Section properties in {0} (area {0}², inertia {0}⁴).", "Propiedades de las secciones en {0} (área {0}², inercia {0}⁴)."),
    ("State", "Estado"),
    ("Point loads in {0}, distributed loads in {0}/{1}; a, b in {1}.", "Cargas puntuales en {0}, repartidas en {0}/{1}; a, b en {1}."),
    ("local", "local"),
    ("(ignored)", "(ignorada)"),
    ("Definition", "Definición"),
    ("Results — load state {0}", "Resultados — estado de cargas {0}"),
    ("Displacements", "Desplazamientos"),
    ("Equilibrium (forces)", "Equilibrio (fuerzas)"),
    ("Applied loads", "Cargas aplicadas"),
    ("Sum", "Suma"),
    ("Sum of the applied loads (node loads and the resultant of every bar load) plus the reactions; it should be 0. Temperature loads have no resultant.", "Suma de las cargas aplicadas (cargas en nudos y resultante de cada carga en barra) más las reacciones; debe dar 0. Las cargas de temperatura no tienen resultante."),
    ("Bar end forces (local axes)", "Esfuerzos en los extremos de las barras (ejes locales)"),
    ("Largest positive and negative section forces", "Esfuerzos máximos positivos y negativos"),
    ("x measured from the start node of the bar.", "x medida desde el nudo inicial de la barra."),
    ("at x [{0}]", "en x [{0}]"),
    ("None.", "Ninguna."),
    ("Generated by estru3D (Rust port). Bar end forces and section forces in the local axes of each bar.", "Generado por estru3D (versión Rust). Esfuerzos en los ejes locales de cada barra."),
    ("fixed (known Gambas bugs corrected)", "corregido (errores conocidos de Gambas corregidos)"),
    ("{0} combination {1} = {2}", "{0} combinación {1} = {2}"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanish_by_default_and_placeholders() {
        set(Lang::Es);
        assert_eq!(t("Nodes"), "Nudos");
        assert_eq!(tf("Bar {0}: {1} → {2}, L = {3}", &[&"7", &"1", &"2", &"3.000"]), "Barra 7: 1 → 2, L = 3.000");
        assert_eq!(t("not translated"), "not translated");
        set(Lang::En);
        assert_eq!(t("Nodes"), "Nodes");
        set(Lang::Es);
    }

    #[test]
    fn placeholders_match() {
        // every translation keeps the same placeholders
        for (en, es) in ES {
            for i in 0..6 {
                let p = format!("{{{i}}}");
                assert_eq!(en.contains(&p), es.contains(&p), "{en} / {es}");
            }
        }
    }
}
