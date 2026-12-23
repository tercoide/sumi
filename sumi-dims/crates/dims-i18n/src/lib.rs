//! Translations. The code is written with English source strings; the programs show Spanish by default
//! (`SUMI_LANG=en` for English). As a library the language starts as English, so the tests of the other crates
//! read the source strings; the programs call [`init_from_env`].
//!
//! * `t("English text")` -> the text in the current language;
//! * `tr!("pitch {:.0}, edge {}", p, e)` -> the translated format string filled in with the arguments. Placeholders are
//!   `{}` / `{:.N}` in order, or `{0}` / `{1:.2}` by position (a translation may reorder them); `{:.N}` rounds numbers.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(1);

pub fn set(lang: Lang) {
    LANG.store(if lang == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn get() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Es }
}

/// Spanish unless the environment says `SUMI_LANG=en`.
pub fn init_from_env() {
    let en = std::env::var("SUMI_LANG").map(|v| v.to_lowercase().starts_with("en")).unwrap_or(false);
    set(if en { Lang::En } else { Lang::Es });
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| ES.iter().copied().collect())
}

/// Text in the current language (the English text if there is no translation).
pub fn t(s: &'static str) -> &'static str {
    match get() {
        Lang::En => s,
        Lang::Es => table().get(s).copied().unwrap_or(s),
    }
}

/// Fills the placeholders of `fmt` (already in the right language) with `args`.
pub fn fill(fmt: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(fmt.len() + 16);
    let mut next = 0usize;
    let mut chars = fmt.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch != '{' {
            out.push(ch);
            continue;
        }
        let Some(end) = fmt[i..].find('}') else {
            out.push(ch);
            continue;
        };
        let spec = &fmt[i + 1..i + end];
        let (idx, prec) = match spec.split_once(':') {
            Some((a, b)) => (a, b.strip_prefix('.').and_then(|p| p.parse::<usize>().ok())),
            None => (spec, None),
        };
        let n = match idx.parse::<usize>() {
            Ok(n) => n,
            Err(_) => {
                let n = next;
                next += 1;
                n
            }
        };
        match args.get(n) {
            Some(a) => {
                let s = a.to_string();
                match (prec, s.parse::<f64>()) {
                    (Some(p), Ok(v)) => out.push_str(&format!("{v:.p$}")),
                    _ => out.push_str(&s),
                }
            }
            None => out.push_str(&fmt[i..=i + end]),
        }
        while chars.peek().is_some_and(|(j, _)| *j <= i + end) {
            chars.next();
        }
    }
    out
}

/// The translated format string filled in with the arguments.
pub fn tf(fmt: &'static str, args: &[&dyn Display]) -> String {
    fill(t(fmt), args)
}

#[macro_export]
macro_rules! tr {
    ($s:expr $(, $a:expr)* $(,)?) => {
        $crate::tf($s, &[$(&$a as &dyn ::std::fmt::Display),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders() {
        assert_eq!(fill("pitch {:.0}, edge {}", &[&70.4, &"x"]), "pitch 70, edge x");
        assert_eq!(fill("{1:.1} / {0}", &[&"a", &2.345]), "2.3 / a");
        assert_eq!(fill("no args {}", &[]), "no args {}");
        assert_eq!(fill("ratio {:.2} %", &[&0.5f64]), "ratio 0.50 %");
        // integers keep their value under a precision they do not need
        assert_eq!(fill("{:.0} bars", &[&3u32]), "3 bars");
    }

    #[test]
    fn spanish_table_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for (k, _) in ES {
            assert!(seen.insert(*k), "duplicate: {k}");
        }
    }

    /// Every literal passed to `tl("...")` or `tr!("...")` in the workspace's dims crates has a Spanish text.
    #[test]
    fn every_string_in_the_sources_is_translated() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut missing = Vec::new();
        for krate in std::fs::read_dir(&root).unwrap().flatten() {
            if krate.file_name() == "dims-i18n" {
                continue;
            }
            let Ok(files) = std::fs::read_dir(krate.path().join("src")) else { continue };
            for f in files.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "rs")) {
                let src = std::fs::read_to_string(f.path()).unwrap();
                for pat in ["tl(\"", "tr!(\"", "tr!(\n"] {
                    let mut rest = src.as_str();
                    while let Some(i) = rest.find(pat) {
                        let after = &rest[i + pat.len()..];
                        let prev = rest[..i].chars().last();
                        rest = after;
                        // `include_str!(` and the like end in `tr!(`
                        if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        // `tr!(` followed by a newline: the literal starts at the next quote
                        let body = if pat.ends_with('\n') {
                            match after.trim_start().strip_prefix('"') {
                                Some(b) => b,
                                None => continue,
                            }
                        } else {
                            after
                        };
                        // up to the closing quote (skipping escaped ones)
                        let mut end = 0;
                        let bytes = body.as_bytes();
                        while end < bytes.len() && !(bytes[end] == b'"' && (end == 0 || bytes[end - 1] != b'\\')) {
                            end += 1;
                        }
                        let lit = body[..end].replace("\\'", "'").replace("\\\"", "\"");
                        if !ES.iter().any(|(k, _)| *k == lit) {
                            missing.push(format!("{}: {lit}", f.path().file_name().unwrap().to_string_lossy()));
                        }
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "not translated:\n{}", missing.join("\n"));
    }

    #[test]
    fn translations_keep_their_placeholders() {
        for (k, v) in ES {
            let count = |s: &str| s.matches('{').count();
            assert_eq!(count(k), count(v), "{k}");
        }
    }
}

/// English -> Spanish. Engineering terms as in CIRSOC.
static ES: &[(&str, &str)] = &[
    ("{}: {} marks", "{}: {} marcas"),
    ("bolts (shear, bearing)", "pernos (corte, aplastamiento)"),
    ("plate shear yielding", "fluencia por corte de la chapa"),
    ("plate shear rupture", "rotura por corte de la chapa"),
    ("plate flexure + shear", "flexión + corte de la chapa"),
    ("plate block shear", "bloque de corte de la chapa"),
    ("fillet welds", "soldaduras de filete"),
    ("the axial force is added to the bolt shear (conservative)", "la fuerza axial se suma al corte de los pernos (del lado seguro)"),
    ("no shear tab of up to 8 bolts M16..M24 holds this (best ratio {:.2}, {}): use a deeper beam, a double plate or an end plate", "ninguna chapa de corte de hasta 8 pernos M16..M24 lo resiste (mejor relación {:.2}, {}): usar una viga más alta, una chapa doble o una chapa de extremo"),
    ("no compression on the base: uplift or zero axial force, the anchors have to be designed", "no hay compresión en la base: levantamiento o axil nulo, hay que dimensionar los anclajes"),
    ("the plate would be thicker than 50 mm", "la chapa pasaría de 50 mm de espesor"),
    ("the shear exceeds the friction: anchor bolts in shear or a shear key are needed", "el corte supera el rozamiento: hacen falta pernos de anclaje a corte o un diente de corte"),
    ("anchor bolts: minimum two per side, sized for erection and any uplift or moment (not designed here)", "pernos de anclaje: mínimo dos por lado, para el montaje y cualquier levantamiento o momento (no se dimensionan aquí)"),
    ("the pedestal's bearing cannot take this load with a plate up to 2 m: raise f'c or enlarge the pedestal", "el aplastamiento del pedestal no resiste esta carga con una placa de hasta 2 m: aumentar f'c o agrandar el pedestal"),
    ("continuity plates {:.0} x {:.0} do not carry {:.0} kN: a heavier column is needed", "las placas de continuidad {:.0} x {:.0} no resisten {:.0} kN: hace falta una columna más pesada"),
    ("bolts in tension ({}, with prying)", "pernos a tracción ({}, con efecto palanca)"),
    ("end plate bending (T-stub)", "flexión de la chapa de extremo (T-stub)"),
    ("bolts in shear / bearing", "pernos a corte / aplastamiento"),
    ("the tension flange needs a full-penetration weld", "el ala traccionada necesita soldadura de penetración completa"),
    ("column flange local bending", "flexión local del ala de la columna"),
    ("column web local yielding", "fluencia local del alma de la columna"),
    ("column web crippling (compression flange)", "pandeo local del alma de la columna (ala comprimida)"),
    ("column panel zone shear", "corte de la zona del panel de la columna"),
    ("the support is not a rolled I profile: the column's flange and web were not checked", "el apoyo no es un perfil I laminado: no se verificaron el ala y el alma de la columna"),
    ("prying is a 20 % reduction of the bolts and the plate a T-stub (stiffened outer row twice as strong): check against the code's end-plate method", "el efecto palanca se toma como una reducción del 20 % de los pernos y la chapa como un T-stub (fila exterior rigidizada con el doble de resistencia): verificar con el método del reglamento para chapas de extremo"),
    ("no extended end plate up to 8 bolts holds this (best ratio {:.2}, {}): use a deeper beam or flange-plate connection", "ninguna chapa de extremo extendida de hasta 8 pernos lo resiste (mejor relación {:.2}, {}): usar una viga más alta o una unión con cubrejuntas de ala"),
    ("no bolt grade {}", "no existe la calidad de bulón {}"),
    ("{}: the section cannot take the moment, enlarge it", "{}: la sección no resiste el momento, agrandarla"),
    ("{}: {:.0} mm² do not fit in two layers", "{}: {:.0} mm² no entran en dos capas"),
    ("bottom steel: the section is not tension controlled (c/d > 0.375)", "armadura inferior: la sección no está controlada por tracción (c/d > 0,375)"),
    ("a slab direction cannot take the moment: thicken the slab", "una dirección de la losa no resiste el momento: aumentar el espesor"),
    ("the bars of the shorter span go in the lower layer; d is taken to the centroid of one layer", "las barras del tramo más corto van en la capa inferior; d se toma al baricentro de una capa"),
    ("bottom", "inferior"),
    ("top, start", "superior, inicio"),
    ("top, end", "superior, fin"),
    ("{} {} (node {}): continues in {}: no framed connection (splice, if the member is spliced there)", "{} {} (nudo {}): continúa en {}: no es una unión de nudo (empalme, si el elemento se empalma allí)"),
    ("the analysis has Mu = {:.1} kN·m at this end, {:.0} % of the beam's Mp: designed as a simple joint; release the end in the model if that is the intent", "el análisis da Mu = {:.1} kN·m en este extremo, {:.0} % del Mp de la viga: se diseñó como unión simple; liberar el extremo en el modelo si esa es la intención"),
    ("the support is fixed (Mu = {:.1} kN·m): the plate is sized for the axial load only; the moment needs a larger plate and anchors", "el apoyo es empotrado (Mu = {:.1} kN·m): la placa se dimensiona solo para el axil; el momento necesita una placa mayor y anclajes"),
    ("no steel profile bars found (sections of kind 'Perfil': pick them from the tables or import a STAAD TABLE)", "no hay barras de perfiles de acero (secciones de tipo 'Perfil': elegirlas de las tablas o importar una TABLE de STAAD)"),
    ("start", "inicio"),
    ("end", "fin"),
    ("k lu / r > 100: 10.11.5 asks for a second-order analysis; the amplified-moment method is not valid", "k lu / r > 100: el artículo 10.11.5 pide un análisis de segundo orden; el método de momentos amplificados no es válido"),
    ("Pu reaches 0,75 Pc: the column is unstable at that load, enlarge the section", "Pu alcanza 0,75 Pc: la columna es inestable con esa carga, agrandar la sección"),
    ("the section is too small for 1 % of steel in bars of 12 to 32 mm within the clear spacing", "la sección es muy chica para el 1 % de armadura con barras de 12 a 32 mm dentro de la separación libre"),
    ("no layout up to 8 % of steel carries the demand (best ratio {:.2}): enlarge the section", "ninguna disposición de hasta 8 % de armadura resiste la solicitación (mejor relación {:.2}): agrandar la sección"),
    ("shear exceeds Vs,max (11.5.7.9): enlarge the section", "el corte supera Vs,máx (11.5.7.9): agrandar la sección"),
    ("first-order analysis, braced frame (10.12, k = 1): in a frame that sways, add the second-order sway moments (10.13) to M2", "análisis de primer orden, pórtico indesplazable (10.12, k = 1): en un pórtico desplazable, sumar a M2 los momentos de segundo orden (10.13)"),
    ("{}: only rectangular concrete columns are designed (section {})", "{}: solo se dimensionan columnas de hormigón rectangulares (sección {})"),
    ("{}: {}", "{}: {}"),
    ("reinforced concrete design: {}", "diseño de hormigón armado: {}"),
    ("columns: {}", "columnas: {}"),
    ("joints: {}", "uniones: {}"),
    ("{} {} (node {}, {}) to {}: Vu {:.1} kN, Nu {:.1} kN [{}]", "{} {} (nudo {}, {}) a {}: Vu {:.1} kN, Nu {:.1} kN [{}]"),
    ("  shear tab: {} x M{} {}, pitch {:.0}, edge {:.0}; plate {:.0} x {:.0} x {:.0} mm; fillet {:.0} mm both sides; governs: {} {:.2}", "  chapa de corte: {} x M{} {}, paso {:.0}, borde {:.0}; chapa {:.0} x {:.0} x {:.0} mm; filete {:.0} mm de ambos lados; gobierna: {} {:.2}"),
    (", rows {:.0} apart", ", filas separadas {:.0}"),
    ("  moment end plate {}: {} x M{} {} ({} in tension, {} in shear); plate {:.0} x {:.0} x {:.0} mm, gauge {:.0}, bolt lines {:.0} mm from the flange{}; Ff {:.0} kN", "  chapa de extremo por momento {}: {} x M{} {} ({} a tracción, {} a corte); chapa {:.0} x {:.0} x {:.0} mm, gramil {:.0}, filas de pernos a {:.0} mm del ala{}; Ff {:.0} kN"),
    ("  stiffener: triangular {:.0} mm thick, {:.0} high x {:.0} long, on the tension flange", "  rigidizador: triangular de {:.0} mm de espesor, {:.0} de alto x {:.0} de largo, en el ala traccionada"),
    ("fillet {:.0} mm both faces", "filete de {:.0} mm en ambas caras"),
    ("full penetration", "penetración completa"),
    ("  welds: flange {}, web fillet {:.0} mm; governs: {} {:.2}", "  soldaduras: ala {}, filete en el alma {:.0} mm; gobierna: {} {:.2}"),
    ("  column: {} {:.2}", "  columna: {} {:.2}"),
    ("  column fix: continuity plates {:.0} mm x {:.0} mm wide, a pair at each beam flange", "  refuerzo de la columna: placas de continuidad de {:.0} mm x {:.0} mm de ancho, un par en cada ala de la viga"),
    ("  column fix: web doubler plate(s) {:.0} mm thick in total", "  refuerzo de la columna: chapa(s) de refuerzo del alma, {:.0} mm de espesor en total"),
    ("base of {} at node {} ({}): Pu {:.1} kN, min {:.1} kN, Vu {:.1} kN [{}]", "base de {} en el nudo {} ({}): Pu {:.1} kN, mín {:.1} kN, Vu {:.1} kN [{}]"),
    ("  plate {:.0} x {:.0} x {:.0} mm; φPp {:.0} kN; friction {:.1} kN", "  placa {:.0} x {:.0} x {:.0} mm; φPp {:.0} kN; rozamiento {:.1} kN"),
    (" (2 layers)", " (2 c.)"),
    ("straight", "recta"),
    ("L", "L"),
    ("closed", "cerrado"),
    ("cross-tie", "gancho suplementario"),
    ("mark,shape,diameter_mm,length_mm,quantity,total_length_m,weight_kg", "marca,forma,diametro_mm,largo_mm,cantidad,largo_total_m,peso_kg"),
    ("element,what,mark,quantity", "elemento,que,marca,cantidad"),
    ("bottom bars", "barras inferiores"),
    ("top bars, start", "barras superiores, inicio"),
    ("top bars, end", "barras superiores, fin"),
    ("stirrups, start zone", "estribos, zona de inicio"),
    ("stirrups, end zone", "estribos, zona de fin"),
    ("stirrups, middle", "estribos, zona central"),
    ("bottom bars along {}", "barras inferiores según {}"),
    ("top bars along {}, {}", "barras superiores según {}, {}"),
    ("longitudinal bars", "barras longitudinales"),
    ("ties", "estribos"),
    ("cross-ties (parallel to y)", "ganchos suplementarios (paralelos a y)"),
    ("cross-ties (parallel to z)", "ganchos suplementarios (paralelos a z)"),
    ("section at the start support", "sección en el apoyo inicial"),
    ("section at midspan", "sección en el centro del tramo"),
    ("section at the end support", "sección en el apoyo final"),
    ("{} span {}: {:.0} x {:.0}, L = {:.0} mm", "{} tramo {}: {:.0} x {:.0}, L = {:.0} mm"),
    ("bottom {}  (anchor {:.0})", "inferior {}  (anclaje {:.0})"),
    ("top {} for {:.0} mm", "superior {} en {:.0} mm"),
    ("{} for {:.0} mm", "{} en {:.0} mm"),
    ("middle {}", "centro {}"),
    ("{}: shear tab, {} x M{} {}", "{}: chapa de corte, {} x M{} {}"),
    ("plate {:.0} x {:.0} x {:.0}", "chapa {:.0} x {:.0} x {:.0}"),
    ("pitch {:.0}, edge {:.0}, eccentricity {:.0}", "paso {:.0}, borde {:.0}, excentricidad {:.0}"),
    ("fillet {:.0} mm both sides", "filete {:.0} mm de ambos lados"),
    ("{}: end plate {}, {} x M{} {}, plate {:.0} x {:.0} x {:.0}", "{}: chapa de extremo {}, {} x M{} {}, chapa {:.0} x {:.0} x {:.0}"),
    ("stiffener", "rigidizador"),
    ("Ff = {:.0} kN, bolt lines {:.0} mm from the flange, gauge {:.0}", "Ff = {:.0} kN, filas de pernos a {:.0} mm del ala, gramil {:.0}"),
    ("flange weld: fillet {:.0} mm both faces, web fillet {:.0} mm", "soldadura del ala: filete de {:.0} mm en ambas caras, filete del alma {:.0} mm"),
    ("flange weld: full penetration, web fillet {:.0} mm", "soldadura del ala: penetración completa, filete del alma {:.0} mm"),
    ("stiffener {:.0} mm thick, {:.0} high x {:.0} long", "rigidizador de {:.0} mm de espesor, {:.0} de alto x {:.0} de largo"),
    ("column: continuity plates {:.0} x {:.0}, a pair at each beam flange", "columna: placas de continuidad {:.0} x {:.0}, un par en cada ala de la viga"),
    ("column: web doubler {:.0} mm", "columna: refuerzo del alma {:.0} mm"),
    ("governs: {} {:.2}", "gobierna: {} {:.2}"),
    ("{}: base plate {:.0} x {:.0} x {:.0}", "{}: placa base {:.0} x {:.0} x {:.0}"),
    ("φPp = {:.0} kN for Pu = {:.0} kN", "φPp = {:.0} kN para Pu = {:.0} kN"),
    ("anchor bolts: not designed", "pernos de anclaje: no se dimensionan"),
    ("{}: slab {:.0} x {:.0} mm, h = {:.0} mm, f'c {:.0} MPa", "{}: losa {:.0} x {:.0} mm, h = {:.0} mm, f'c {:.0} MPa"),
    ("{}: bottom {}; top {} ({:.0} mm) / {} ({:.0} mm); Vu/phiVc {:.2}", "{}: inferior {}; superior {} ({:.0} mm) / {} ({:.0} mm); Vu/phiVc {:.2}"),
    ("top bars: ld = {:.0} mm, ldh = {:.0} mm", "barras superiores: ld = {:.0} mm, ldh = {:.0} mm"),
    ("{}: {:.0} x {:.0} mm, f'c {:.0} MPa", "{}: {:.0} x {:.0} mm, f'c {:.0} MPa"),
    ("{} %%c{:.0}  ({:.0} mm2, {:.2} %)", "{} %%c{:.0}  ({:.0} mm2, {:.2} %)"),
    ("ties %%c{:.0} c/{:.0}, {} + {} cross-tie(s)", "estribos %%c{:.0} c/{:.0}, {} + {} gancho(s) suplementario(s)"),
    ("Pu {:.0} kN, Mz {:.1} My {:.1} kN.m, ratio {:.2}", "Pu {:.0} kN, Mz {:.1} My {:.1} kN.m, relación {:.2}"),
    ("lap: compression {:.0} mm, tension {:.0} mm", "empalme: compresión {:.0} mm, tracción {:.0} mm"),
    ("{} {} (node {}, {})", "{} {} (nudo {}, {})"),
    ("{}: no connection found", "{}: no se encontró una unión"),
    ("{} base at node {} ({})", "base de {} en el nudo {} ({})"),
    ("{} span {}: {:.0} x {:.0} mm, L {:.0} mm", "{} tramo {}: {:.0} x {:.0} mm, L {:.0} mm"),
    ("  bottom {} (anchorage {:.0} mm into each support)", "  inferior {} (anclaje {:.0} mm en cada apoyo)"),
    ("  top at the start {} for {:.0} mm past the face; at the end {} for {:.0} mm", "  superior al inicio {} en {:.0} mm desde la cara; al final {} en {:.0} mm"),
    ("  stirrups {} for {:.0} mm at the start, {} in the middle, {} for {:.0} mm at the end", "  estribos {} en {:.0} mm al inicio, {} en el centro, {} en {:.0} mm al final"),
    ("{}: slab {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa", "{}: losa {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa"),
    ("  {}: bottom {}; top {} past the face {:.0} mm / {} {:.0} mm; Vu/φVc {:.2}", "  {}: inferior {}; superior {} a {:.0} mm de la cara / {} {:.0} mm; Vu/φVc {:.2}"),
    ("  top bars: ld {:.0} mm, with a hook {:.0} mm", "  barras superiores: ld {:.0} mm, con gancho {:.0} mm"),
    ("{} ({}-{}): {:.0} x {:.0} mm, f'c {:.0} MPa, lu {:.0} mm", "{} ({}-{}): {:.0} x {:.0} mm, f'c {:.0} MPa, lu {:.0} mm"),
    ("  {} Ø{:.0} ({:.0} mm², {:.2} %), ties Ø{:.0} c/{:.0} + {} cross-tie(s) in y, {} in z", "  {} Ø{:.0} ({:.0} mm², {:.2} %), estribos Ø{:.0} c/{:.0} + {} gancho(s) suplementario(s) en y, {} en z"),
    ("  Pu {:.0} kN, Mz {:.1} / My {:.1} kN·m magnified (δ {:.2} / {:.2}{}), demand/capacity {:.2} ({})", "  Pu {:.0} kN, Mz {:.1} / My {:.1} kN·m amplificados (δ {:.2} / {:.2}{}), solicitación/capacidad {:.2} ({})"),
    (", slender", ", esbelta"),
    ("  laps: compression {:.0} mm, tension (class B) {:.0} mm", "  empalmes: compresión {:.0} mm, tracción (clase B) {:.0} mm"),
    ("no rectangular beam spans in {}", "no hay tramos de vigas rectangulares en {}"),
    ("{}: {} marks, {} lines", "{}: {} marcas, {} líneas"),
    ("mark", "marca"),
    ("shape", "forma"),
    ("length", "largo"),
    ("n", "cant."),
    ("total m", "total m"),
    ("by diameter:", "por diámetro:"),
    ("total", "total"),
    ("no rectangular concrete columns", "no hay columnas de hormigón rectangulares"),
    ("{}: {} entities, {} beam spans, {} slabs, {} columns, {} joints, {} bases", "{}: {} entidades, {} tramos de viga, {} losas, {} columnas, {} uniones, {} bases"),
    ("Beams", "Vigas"),
    ("Slabs", "Losas"),
    ("Columns", "Columnas"),
    ("Joints", "Uniones"),
    ("Schedule", "Planilla"),
    ("Notes", "Notas"),
    ("no code set '{}'", "no existe el reglamento '{}'"),
    ("Open a sumi-struct3d model (.struc3d-proj, .std, .ce5)", "Abrir un modelo de sumi-struct3d (.struc3d-proj, .std, .ce5)"),
    ("calculating {} ...", "calculando {} ..."),
    ("the calculation stopped unexpectedly", "el cálculo se detuvo inesperadamente"),
    ("{}: {} beam spans, {} slabs, {} columns, {} joints, {:.0} kg of steel", "{}: {} tramos de viga, {} losas, {} columnas, {} uniones, {:.0} kg de acero"),
    ("{}: {} entities", "{}: {} entidades"),
    ("Open…", "Abrir…"),
    ("Recalculate", "Recalcular"),
    ("Code set:", "Reglamento:"),
    ("Load JSON…", "Cargar JSON…"),
    ("Export DXF…", "Exportar DXF…"),
    ("Export schedule (CSV)…", "Exportar planilla (CSV)…"),
    ("Options", "Opciones"),
    ("bolts", "bulones"),
    ("shear tab e (mm)", "e de la chapa de corte (mm)"),
    ("footing f'c (MPa)", "f'c de la fundación (MPa)"),
    ("moment end plates", "chapas de extremo por momento"),
    ("above Mu/Mp", "si Mu/Mp supera"),
    ("columns: f'c if not named (MPa)", "columnas: f'c si el material no lo dice (MPa)"),
    ("design columns", "dimensionar columnas"),
    ("design joints", "dimensionar uniones"),
    ("Press Recalculate after changing them.", "Recalcular después de cambiarlas."),
    ("moment", "momento"),
    ("shear", "corte"),
    ("{} {} ({})", "{} {} ({})"),
    ("base of {}", "base de {}"),
    ("No results yet.", "Todavía no hay resultados."),
    ("No concrete beams.", "No hay vigas de hormigón."),
    ("bottom x", "inferior x"),
    ("bottom z", "inferior z"),
    ("top", "superior"),
    ("No slabs.", "No hay losas."),
    ("No rectangular concrete columns.", "No hay columnas de hormigón rectangulares."),
    ("Joints were not designed.", "No se dimensionaron las uniones."),
    ("Nothing to report.", "Nada para informar."),
    ("length (mm)", "largo (mm)"),
    ("quantity", "cantidad"),
    ("total (m)", "total (m)"),
    ("weight (kg)", "peso (kg)"),
    ("By diameter", "Por diámetro"),
    ("Total: {:.1} kg", "Total: {:.1} kg"),
    ("Ø{}: {:.1} m, {:.1} kg", "Ø{}: {:.1} m, {:.1} kg"),
    ("bottom {}", "inferior {}"),
    ("not a sumi-dims project (format '{}')", "no es un proyecto de sumi-dims (formato '{}')"),
    ("the project is version {}, this program reads up to {}", "el proyecto es de la versión {}, este programa lee hasta la {}"),
    ("{}: model {}, code set {}", "{}: modelo {}, reglamento {}"),
    ("saved {}", "guardado {}"),
    ("sumi-dims project, model", "proyecto de sumi-dims, modelo"),
    ("Save project", "Guardar proyecto"),
    ("Save project as…", "Guardar proyecto como…"),
    ("Level {} (y = {:.2} m)", "Nivel {} (cota {:.2} m)"),
    ("Level {}", "Nivel {}"),
    ("Unassigned", "Sin asignar"),
    ("storey,element,what,mark,quantity", "nivel,elemento,que,marca,cantidad"),
    ("storey,mark,quantity,total_length_m,weight_kg", "nivel,marca,cantidad,largo_total_m,peso_kg"),
    ("Show:", "Mostrar:"),
    ("Whole project", "Todo el proyecto"),
    ("By storey", "Por nivel"),
    ("{}: {:.0} kg", "{}: {:.0} kg"),
    ("--floors: '{}' is not a number of metres", "--floors: '{}' no es un número de metros"),
    ("level", "nivel"),
    ("beams", "vigas"),
    ("slabs", "losas"),
    ("columns", "columnas"),
    ("storey", "piso"),
    ("Storeys:", "Pisos:"),
    ("every level", "todos los niveles"),
    ("levels with slabs or beams", "niveles con losas o vigas"),
    ("chosen", "elegidos"),
    ("y = {:.2} m: {} beams, {} slabs, {} columns", "cota {:.2} m: {} vigas, {} losas, {} columnas"),
    ("All", "Todos"),
    ("None", "Ninguno"),
    ("Load states", "Estados de carga"),
    ("Combinations", "Combinaciones"),
    ("envelope of the ultimate combinations", "envolvente de las combinaciones últimas"),
    ("minor axis too", "también eje menor"),
    ("state", "estado"),
    ("ultimate", "última"),
    ("service", "servicio"),
    ("{} ({})", "{} ({})"),
    ("No forces for this item.", "No hay esfuerzos para este elemento."),
    ("Bending moments are drawn on the tension side. Hover a plot for the value of each case. The grey band is the envelope the design uses.", "Los momentos se dibujan del lado traccionado. Pase el cursor sobre un gráfico para ver el valor de cada caso. La banda gris es la envolvente que usa el diseño."),
    ("This slab has no plates: its forces are those of the beams that carry it.", "Esta losa no tiene placas: sus esfuerzos son los de las vigas que la sostienen."),
    ("maximum |value| {:.2}; red positive (bottom in tension), blue negative; axes u and w are the slab's first and second edges", "valor máximo |v| {:.2}; rojo positivo (abajo traccionado), azul negativo; los ejes u y w son el primer y el segundo borde de la losa"),
    ("Forces for every load case", "Esfuerzos de cada caso de carga"),
    ("⏮ Lower storey", "⏮ Piso inferior"),
    ("◀ Prev", "◀ Anterior"),
    ("Next ▶", "Siguiente ▶"),
    ("Upper storey ⏭", "Piso superior ⏭"),
    ("{} / {}", "{} / {}"),
    ("Bending moment Mz", "Momento flector Mz"),
    ("Shear Qy", "Corte Qy"),
    ("Axial force N (tension +)", "Esfuerzo normal N (tracción +)"),
    ("Torsion T", "Torsión T"),
    ("Bending moment My", "Momento flector My"),
    ("Shear Qz", "Corte Qz"),
    ("muu (bending along u)", "muu (flexión según u)"),
    ("mww (bending along w)", "mww (flexión según w)"),
    ("muw (twisting)", "muw (torsión)"),
    ("qu (shear along u)", "qu (corte según u)"),
    ("qw (shear along w)", "qw (corte según w)"),
    ("Rule set: {} ({}), {}", "Reglamento: {} ({}), {}"),
    ("Normative: {}", "Normativa: {}"),
    ("Materials: reinforcement fy {:.0} MPa, stirrups fy {:.0} MPa", "Materiales: armadura fy {:.0} MPa, estribos fy {:.0} MPa"),
    ("0,01 Ag ≤ Ast ≤ 0,08 Ag", "0,01 Ag ≤ Ast ≤ 0,08 Ag"),
    ("{:.0} mm", "{:.0} mm"),
    ("{}: {:.0} x {:.0} mm, f'c {:.0} MPa, {} Ø{:.0}", "{}: {:.0} x {:.0} mm, f'c {:.0} MPa, {} Ø{:.0}"),
    ("{}: {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa", "{}: {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa"),
    ("a = As fy / (0,85 f'c b);  φMn = φ As fy (d − a/2);  φMn ≥ Mu", "a = As fy / (0,85 f'c b);  φMn = φ As fy (d − a/2);  φMn ≥ Mu"),
    ("Anchorage of the bottom bars", "Anclaje de las barras inferiores"),
    ("As = {:.0} mm², a = {:.1} mm, εt = {:.4}, φ = {:.2}; φMn = {:.1} kN·m, Mu = {:.1} kN·m, Mu/φMn = {:.2}", "As = {:.0} mm², a = {:.1} mm, εt = {:.4}, φ = {:.2}; φMn = {:.1} kN·m, Mu = {:.1} kN·m, Mu/φMn = {:.2}"),
    ("As,min = 0,0018 b h per metre (fy 420 MPa)", "As,min = 0,0018 b h por metro (fy 420 MPa)"),
    ("As,min = {:.0} mm², As = {:.0} mm²", "As,min = {:.0} mm², As = {:.0} mm²"),
    ("As,min = {:.0} mm²/m, As = {:.0} mm²/m", "As,min = {:.0} mm²/m, As = {:.0} mm²/m"),
    ("As,min = max(√f'c / (4 fy), 1,4 / fy) bw d", "As,min = max(√f'c / (4 fy), 1,4 / fy) bw d"),
    ("Ast = {:.0} mm² = {:.2} % of Ag {:.0} mm²", "Ast = {:.0} mm² = {:.2} % de Ag {:.0} mm²"),
    ("Av,min = {:.0} mm², Av = {:.0} mm²", "Av,min = {:.0} mm², Av = {:.0} mm²"),
    ("Av,min = max(√f'c / 16, 0,33) bw s / fyt", "Av,min = max(√f'c / 16, 0,33) bw s / fyt"),
    ("Axial load and biaxial moment", "Carga axial y momento biaxial"),
    ("{} bars Ø{:.0}: grid {} x {}; smallest clear distance {:.0} mm, needed {:.0} mm", "{} barras Ø{:.0}: grilla {} x {}; menor distancia libre {:.0} mm, necesaria {:.0} mm"),
    ("{} bars Ø{:.0} in {} layer(s): room for {} per layer in {:.0} mm", "{} barras Ø{:.0} en {} capa(s): caben {} por capa en {:.0} mm"),
    ("{} checks: {} pass, {} fail", "{} verificaciones: {} cumplen, {} no cumplen"),
    ("clear cover to the stirrups ≥ Tabla 7.7.1", "recubrimiento libre a los estribos ≥ Tabla 7.7.1"),
    ("clear distance ≥ max(1,5 db, 40 mm)", "distancia libre ≥ max(1,5 db, 40 mm)"),
    ("clear distance ≥ max(db, 25 mm)", "distancia libre ≥ max(db, 25 mm)"),
    ("Clear spacing of the bars", "Separación libre de las barras"),
    ("compression {:.0} mm, tension {:.0} mm", "compresión {:.0} mm, tracción {:.0} mm"),
    ("compression lap per 12.16.1; tension lap Class B (1,3 ld)", "empalme en compresión según 12.16.1; en tracción Clase B (1,3 ld)"),
    ("Cover", "Recubrimiento"),
    ("cross-ties: {} parallel to y, {} parallel to z", "ganchos suplementarios: {} paralelos a y, {} paralelos a z"),
    ("dbe ≥ Tabla 7.10.5.1; every corner and alternate bar supported", "dbe ≥ Tabla 7.10.5.1; cada esquina y barra alterna sostenida"),
    ("Demand: envelope of the ultimate combinations", "Solicitaciones: envolvente de las combinaciones últimas"),
    ("Development of the top bars", "Anclaje de las barras superiores"),
    ("Dimensioning rules", "Reglas de dimensionado"),
    ("eØ{:.0} c/{:.0} mm, limit {:.0} mm", "eØ{:.0} c/{:.0} mm, límite {:.0} mm"),
    ("extension ≥ max(0,3 of the longer span, d, 12 db)", "extensión ≥ max(0,3 de la luz mayor, d, 12 db)"),
    ("Flexure, {}", "Flexión, {}"),
    ("governing combination {}: Pu = {:.0} kN, Mz = {:.1} kN·m, My = {:.1} kN·m, demand/capacity = {:.2}", "combinación que rige {}: Pu = {:.0} kN, Mz = {:.1} kN·m, My = {:.1} kN·m, demanda/capacidad = {:.2}"),
    ("k lu / r ≤ 34 − 12 M1/M2 (≤ 40): short; else Mc = δns M2, δns = Cm / (1 − Pu / 0,75 Pc) ≥ 1, EI = 0,4 Ec Ig / (1 + βd)", "k lu / r ≤ 34 − 12 M1/M2 (≤ 40): corta; si no Mc = δns M2, δns = Cm / (1 − Pu / 0,75 Pc) ≥ 1, EI = 0,4 Ec Ig / (1 + βd)"),
    ("Laps of the bars", "Empalmes de las barras"),
    ("Largest axial load", "Carga axial máxima"),
    ("Largest shear steel", "Mayor armadura de corte"),
    ("ld = {:.0} mm; hook ldh = {:.0} mm", "ld = {:.0} mm; gancho ldh = {:.0} mm"),
    ("ld = development length of Tabla 12.2.2 (hook ldh if there is no room)", "ld = longitud de desarrollo de la Tabla 12.2.2 (gancho ldh si no hay lugar)"),
    ("ld ≥ {:.0} mm into the support", "ld ≥ {:.0} mm dentro del apoyo"),
    ("ld of Tabla 12.2.2, top-bar factor 1,3", "ld de la Tabla 12.2.2, factor de barra superior 1,3"),
    ("Longitudinal steel ratio", "Cuantía de armadura longitudinal"),
    ("lu = {:.0} mm, r = 0,3 h; {}; δns z = {:.2}, y = {:.2}", "lu = {:.0} mm, r = 0,3 h; {}; δns z = {:.2}, y = {:.2}"),
    ("middle", "centro"),
    ("Minimum steel, {}", "Armadura mínima, {}"),
    ("Minimum steel, {} bars {}", "Armadura mínima, barras {} {}"),
    ("Minimum stirrup area, {} zone", "Área mínima de estribos, zona {}"),
    ("Mu+ = {:.1} kN·m ({}); Mu− start = {:.1} kN·m ({}), end = {:.1} kN·m ({}); Vu start = {:.1} kN ({}), end = {:.1} kN ({})", "Mu+ = {:.1} kN·m ({}); Mu− inicio = {:.1} kN·m ({}), fin = {:.1} kN·m ({}); Vu inicio = {:.1} kN ({}), fin = {:.1} kN ({})"),
    ("Mu = largest moment of any combination; Vu = largest shear at the supports (in the diagrams below)", "Mu = mayor momento de cualquier combinación; Vu = mayor corte en los apoyos (en los diagramas de más abajo)"),
    ("no bars, Mu = {:.1} kN·m", "sin barras, Mu = {:.1} kN·m"),
    ("Ø{:.0} c/{:.0}: limit {:.0} mm (h = {:.0} mm)", "Ø{:.0} c/{:.0}: límite {:.0} mm (h = {:.0} mm)"),
    ("(Pu, Mu) inside the φ(Pn, Mn) surface by strain compatibility, along the ray of the moment", "(Pu, Mu) dentro de la superficie φ(Pn, Mn) por compatibilidad de deformaciones, según la dirección del momento"),
    ("s = {:.0} mm, limit {:.0} mm", "s = {:.0} mm, límite {:.0} mm"),
    ("s ≤ d/2 and 600 mm (d/4 and 300 mm when Vs > √f'c bw d / 3)", "s ≤ d/2 y 600 mm (d/4 y 300 mm si Vs > √f'c bw d / 3)"),
    ("s ≤ min(16 db, 48 dbe, least side)", "s ≤ min(16 db, 48 dbe, lado menor)"),
    ("s ≤ min(2 h, 25 db, 300 mm)", "s ≤ min(2 h, 25 db, 300 mm)"),
    ("Shear, direction {}", "Corte, dirección {}"),
    ("Shear, {} zone", "Corte, zona {}"),
    ("short: not magnified", "corta: sin amplificar"),
    ("slender: moments magnified", "esbelta: momentos amplificados"),
    ("Slenderness", "Esbeltez"),
    ("Spacing, {} bars {}", "Separación, barras {} {}"),
    ("{} span {}: {:.0} x {:.0} mm, f'c {:.0} MPa, fy {:.0} MPa, d {:.0} mm", "{} tramo {}: {:.0} x {:.0} mm, f'c {:.0} MPa, fy {:.0} MPa, d {:.0} mm"),
    ("start {:.0} mm, end {:.0} mm (span {:.0} mm)", "inicio {:.0} mm, fin {:.0} mm (luz {:.0} mm)"),
    ("Stirrup spacing, {} zone", "Separación de estribos, zona {}"),
    ("Tension control, {}", "Control por tracción, {}"),
    ("Ties and cross-ties", "Estribos y ganchos suplementarios"),
    ("Tie spacing", "Separación de estribos"),
    ("Top bars past the support, {}", "Barras superiores más allá del apoyo, {}"),
    ("Vc = √f'c bw d / 6;  Vs = Av fy d / s;  φ (Vc + Vs) ≥ Vu, φ = 0,75", "Vc = √f'c bw d / 6;  Vs = Av fy d / s;  φ (Vc + Vs) ≥ Vu, φ = 0,75"),
    ("{}: Vc = {:.1} kN, Vs = {:.1} kN, φVn = {:.1} kN, Vu = {:.1} kN, Vu/φVn = {:.2}", "{}: Vc = {:.1} kN, Vs = {:.1} kN, φVn = {:.1} kN, Vu = {:.1} kN, Vu/φVn = {:.2}"),
    ("Vs = {:.1} kN, limit {:.1} kN", "Vs = {:.1} kN, límite {:.1} kN"),
    ("Vs ≤ 2 √f'c bw d / 3", "Vs ≤ 2 √f'c bw d / 3"),
    ("Vu ≤ φ Vc = φ √f'c b d / 6 per metre (the slab has no stirrups)", "Vu ≤ φ Vc = φ √f'c b d / 6 por metro (la losa no lleva estribos)"),
    ("Vu/φVc = {:.2}", "Vu/φVc = {:.2}"),
    ("εt = {:.4}", "εt = {:.4}"),
    ("εt ≥ 0,004 (c/d ≤ 0,375) for a beam", "εt ≥ 0,004 (c/d ≤ 0,375) en una viga"),
    ("φMn ≥ Mu", "φMn ≥ Mu"),
    ("φPn,max = 0,80 φ [0,85 f'c (Ag − Ast) + fy Ast], φ = 0,65 (ties)", "φPn,max = 0,80 φ [0,85 f'c (Ag − Ast) + fy Ast], φ = 0,65 (estribos)"),
    ("φPn,max = {:.0} kN, Pu = {:.0} kN, Pu/φPn,max = {:.2}", "φPn,max = {:.0} kN, Pu = {:.0} kN, Pu/φPn,max = {:.2}"),
    ("Horizontal bars marked as columns in the file, treated as beams:", "Barras horizontales marcadas como columnas en el archivo, tratadas como vigas:"),
    ("Vertical bars marked as beams in the file, treated as columns:", "Barras verticales marcadas como vigas en el archivo, tratadas como columnas:"),
    ("Vertical bars of generic kind in the file, treated as columns:", "Barras verticales de tipo genérico en el archivo, tratadas como columnas:"),
    ("Horizontal bars of generic kind in the file, treated as beams:", "Barras horizontales de tipo genérico en el archivo, tratadas como vigas:"),
    ("Section marked as general but it is a rectangle, accepted as rectangular:", "Sección marcada como general pero es un rectángulo, aceptada como rectangular:"),
    ("Section is not rectangular, its members are not dimensioned:", "Sección no rectangular, sus elementos no se dimensionan:"),
    ("Material not recognised as concrete (forces only, no reinforcement):", "Material no reconocido como hormigón (solo esfuerzos, sin armadura):"),
    ("Model check:", "Revisión del modelo:"),
    ("Not dimensioned: beam", "No dimensionada: viga"),
    ("Not dimensioned: slab", "No dimensionada: losa"),
    ("span", "tramo"),
    ("no reason recorded by the design", "el cálculo no registró el motivo"),
    ("Not dimensioned:", "No dimensionado:"),
    ("{}: not dimensioned, material '{}' is not recognised as concrete", "{}: no dimensionada, el material '{}' no se reconoce como hormigón"),
    ("{}: not dimensioned, the bar has no section", "{}: no dimensionada, la barra no tiene sección"),
    ("{}: not dimensioned, an end node of the bar is missing", "{}: no dimensionada, falta un nodo extremo de la barra"),
    ("{}: not dimensioned, only rectangular concrete columns are designed (section {})", "{}: no dimensionada, solo se dimensionan columnas de hormigón rectangulares (sección {})"),
    ("History", "Historial"),
    ("the model file changed", "el archivo del modelo cambió"),
    ("the rule set changed ({} → {})", "el reglamento cambió ({} → {})"),
    ("the settings changed", "la configuración cambió"),
    ("no item changed", "ningún elemento cambió"),
    ("notes", "avisos"),
    ("Revision {} — {} — rule set {} — {} items, {:.1} kg of steel, {} not dimensioned{}", "Revisión {} — {} — reglamento {} — {} elementos, {:.1} kg de acero, {} sin dimensionar{}"),
    ("steel {} kg", "acero {} kg"),
    ("revisions are kept in a .dims-proj: make one with `dims project <model> -o file.dims-proj`", "las revisiones se guardan en un .dims-proj: cree uno con `dims project <modelo> -o archivo.dims-proj`"),
    ("revision {} recorded: {} items, {} kg of steel, {} not dimensioned", "revisión {} registrada: {} elementos, {} kg de acero, {} sin dimensionar"),
    ("nothing changed since the last revision: not recorded", "nada cambió desde la última revisión: no se registra"),
    ("no revisions yet: `dims revise <file.dims-proj> -m \"comment\"` records one", "aún no hay revisiones: `dims revise <archivo.dims-proj> -m \"comentario\"` registra una"),
    ("Nothing to record yet: calculate first.", "Aún no hay nada que registrar: calcule primero."),
    ("No revisions yet. A revision keeps what this dimensioning gave, to compare it with the next one.", "Aún no hay revisiones. Una revisión guarda lo que dio este dimensionamiento, para compararlo con el siguiente."),
    ("Nothing changed since the last revision.", "Nada cambió desde la última revisión."),
    ("Comment:", "Comentario:"),
    ("Record revision", "Registrar revisión"),
    ("The name of the section states a size that its data do not have:", "El nombre de la sección indica un tamaño que sus datos no tienen:"),
    ("Bars without a section, nothing is calculated:", "Barras sin sección, no se calcula nada:"),
    ("Materials that are not defined, nothing is calculated:", "Materiales no definidos, no se calcula nada:"),
    ("(a) Vu ≤ 2/3 φVn, or (c) φMn ≥ 2 Mu and Vu ≤ 3/4 φVn at the end of the bars (condition (b), extra stirrups, is not evaluated)", "(a) Vu ≤ 2/3 φVn, o (c) φMn ≥ 2 Mu y Vu ≤ 3/4 φVn en el extremo de las barras (la condición (b), estribos adicionales, no se evalúa)"),
    ("Bends of the bars Ø{:.0}", "Dobleces de las barras Ø{:.0}"),
    ("Bends of the stirrups Ø{:.0}", "Dobleces de los estribos Ø{:.0}"),
    ("Bottom bars: development at the support, {}", "Barras inferiores: anclaje en el apoyo, {}"),
    ("Bottom bars: development from the point of maximum moment", "Barras inferiores: desarrollo desde el punto de momento máximo"),
    ("Bottom bars: into the supports", "Barras inferiores: dentro de los apoyos"),
    ("Bottom bars: straight or hooked end", "Barras inferiores: extremo recto o con gancho"),
    ("Mn = {:.1} kN·m, Vu = {:.1} kN, la = {:.0} mm: limit {:.0} mm, ld = {:.0} mm", "Mn = {:.1} kN·m, Vu = {:.1} kN, la = {:.0} mm: límite {:.0} mm, ld = {:.0} mm"),
    ("Top bars {}: beyond the point of inflection", "Barras superiores {}: más allá del punto de inflexión"),
    ("Top bars {}: development from the point of maximum moment", "Barras superiores {}: desarrollo desde el punto de momento máximo"),
    ("Top bars {}: past the point they are no longer needed", "Barras superiores {}: más allá del punto donde dejan de ser necesarias"),
    ("Top bars {}: stopped in a tension zone", "Barras superiores {}: cortadas en una zona traccionada"),
    ("Top bars {}: stopped in the compression zone", "Barras superiores {}: cortadas en la zona comprimida"),
    ("a third of the negative moment steel runs past the point of inflection by at least max(d, 12 db, ln/16)", "un tercio del acero de momento negativo se prolonga más allá del punto de inflexión al menos max(d, 12 db, ln/16)"),
    ("all the top bars run {:.0} mm past it; needed {:.0} mm (ln = {:.0} mm)", "todas las barras superiores lo pasan en {:.0} mm; se necesitan {:.0} mm (ln = {:.0} mm)"),
    ("at least 1/3 of the positive steel (1/4 in a continuous beam) runs into the support, 150 mm at least", "al menos 1/3 del acero de momento positivo (1/4 en una viga continua) entra en el apoyo, 150 mm como mínimo"),
    ("at {:.0} mm: Vu = {:.1} kN, φVn = {:.1} kN, Mu = {:.1} kN·m, φMn = {:.1} kN·m; (a) {}, (c) {}", "en {:.0} mm: Vu = {:.1} kN, φVn = {:.1} kN, Mu = {:.1} kN·m, φMn = {:.1} kN·m; (a) {}, (c) {}"),
    ("eØ{:.0}: D = {:.0} mm, tail = {:.0} mm; the stirrup is {:.0} mm wide inside the cover", "eØ{:.0}: D = {:.0} mm, extensión = {:.0} mm; el estribo mide {:.0} mm de ancho dentro del recubrimiento"),
    ("greatest negative moment at {:.0} mm; the bar goes on {:.0} mm; ld = {:.0} mm", "mayor momento negativo en {:.0} mm; la barra sigue {:.0} mm; ld = {:.0} mm"),
    ("greatest positive moment at {:.0} mm; the bar goes on {:.0} mm to the nearer end; ld = {:.0} mm", "mayor momento positivo en {:.0} mm; la barra sigue {:.0} mm hasta el extremo más cercano; ld = {:.0} mm"),
    ("ld straight (Tabla 12.2.2); ldh = 0,24 ψe λ fy db / √f'c ≥ 8 db, 150 mm with a standard hook", "ld recta (Tabla 12.2.2); ldh = 0,24 ψe λ fy db / √f'c ≥ 8 db, 150 mm con gancho estándar"),
    ("ld ≤ Mn / Vu + la at a simple support (the 1,3 factor of a compressed reaction is not taken)", "ld ≤ Mn / Vu + la en un apoyo simple (no se toma el factor 1,3 de la reacción comprimida)"),
    ("mandrel D = 4 db (db ≤ 16) or as the main bars; 135° hook with a 6 db tail", "mandril D = 4 db (db ≤ 16) o como las barras principales; gancho a 135° con extensión de 6 db"),
    ("mandrel D = 6 db (db ≤ 25), 8 db (≤ 32), 10 db above; tail of the 90° hook 12 db; of the 180° hook 4 db, 60 mm at least", "mandril D = 6 db (db ≤ 25), 8 db (≤ 32), 10 db por encima; extensión del gancho a 90° 12 db; del gancho a 180° 4 db, 60 mm como mínimo"),
    ("met", "cumple"),
    ("no longer needed ({})", "deja de ser necesaria ({})"),
    ("not met", "no cumple"),
    ("steel is not stopped in a tension zone unless Vu ≤ 2/3 φVn there, or the steel in place is twice the required with Vu ≤ 3/4 φVn", "el acero no se corta en una zona traccionada salvo que Vu ≤ 2/3 φVn allí, o que el acero colocado sea el doble del necesario con Vu ≤ 3/4 φVn"),
    ("the bar runs from the section of greatest moment at least a development length ld (Tabla 12.2.2, top bar)", "la barra sigue desde la sección de mayor momento al menos una longitud de desarrollo ld (Tabla 12.2.2, barra superior)"),
    ("the bar runs from the section of greatest moment at least ld on each side", "la barra sigue desde la sección de mayor momento al menos ld de cada lado"),
    ("the bars end {:.0} mm past the point of inflection, where the top face is in compression: 12.10.5 does not apply", "las barras terminan {:.0} mm después del punto de inflexión, donde la cara superior está comprimida: no rige 12.10.5"),
    ("the bars run past the point where the moment no longer needs them by at least max(d, 12 db)", "las barras pasan el punto donde el momento ya no las necesita al menos max(d, 12 db)"),
    ("the moment of the envelope vanishes {:.0} mm from the start of the span; the bars end at {:.0} mm: {:.0} mm past it, needed {:.0} mm", "el momento de la envolvente se anula a {:.0} mm del inicio del tramo; las barras terminan a {:.0} mm: {:.0} mm más allá, se necesitan {:.0} mm"),
    ("top bars end ({})", "terminan las barras superiores ({})"),
    ("{} of {} bars run the whole span and {:.0} mm into each support", "{} de {} barras recorren todo el tramo y entran {:.0} mm en cada apoyo"),
    ("Ø{:.0}: D = {:.0} mm, tail 90° = {:.0} mm, tail 180° = {:.0} mm", "Ø{:.0}: D = {:.0} mm, extensión a 90° = {:.0} mm, a 180° = {:.0} mm"),
    ("Ø{:.0}: ld = {:.0} mm, ldh = {:.0} mm; anchorage in place {:.0} mm", "Ø{:.0}: ld = {:.0} mm, ldh = {:.0} mm; anclaje colocado {:.0} mm"),
    ("Bending moments are drawn on the tension side. Hover a plot for the value of each case. The grey band is the envelope the design uses. Dashed: the resisting moment of the bars and where they stop.", "Los momentos flectores se dibujan del lado traccionado. Pasá el mouse por un gráfico para ver el valor de cada caso. La banda gris es la envolvente que usa el dimensionado. En trazos: el momento resistente de las barras y donde terminan."),
    ("resisting moment of the bars", "momento resistente de las barras"),
    ("φMn bottom bars", "φMn barras inferiores"),
    ("φMn top bars", "φMn barras superiores"),
];
