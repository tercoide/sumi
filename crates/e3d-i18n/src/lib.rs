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
    ("Combination n (state 10 + n) = Σ factor × load state. Rows: combinations; columns: load states.", "Combinación n (estado 10 + n) = Σ factor × estado de carga. Filas: combinaciones; columnas: estados de carga."),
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
    ("Choose a load state 1..10 (combinations are generated)", "Elija un estado de cargas 1..10 (las combinaciones se generan)"),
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
