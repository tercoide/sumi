//! Exportación IFC: un proyecto de sumi-designer como un archivo IFC4 (ADD2 TC1), para Revit, ArchiCAD, Allplan y visores BIM.
//!
//! Cada elemento sale como su clase IFC con lo que sumi sabe de él, y con la forma que sumi dibuja:
//! * pisos como `IfcBuildingStorey` (en un `IfcBuilding` sobre un `IfcSite`);
//! * muros colocados a lo largo de su línea (x a lo largo, el medio del núcleo sobre ella), con su eje, su cuerpo como lo
//!   construye sumi (uniones, cortes bajo vigas y losas, la cabeza de un hastial) y las capas de su tipo como un
//!   `IfcMaterialLayerSetUsage`; sus aberturas como `IfcOpeningElement`, cada puerta o ventana llenando la suya
//!   (`IfcDoor` / `IfcWindow`, su marco y vidrio como los dibuja sumi);
//! * losas como una extrusión de su contorno menos sus huecos, de su material; los acabados de sus pisos, arriba y
//!   abajo, como `IfcCovering` (FLOORING, CEILING);
//! * columnas y vigas como una extrusión del perfil de su sección (rectángulo, círculo, I), si no su malla;
//! * locales como `IfcSpace` (la caja de sus muros), sus muros como sus límites de espacio;
//! * cualquier otra cosa como triángulos (`IfcTriangulatedFaceSet`) en sus colores: una malla importada como su propia clase IFC.
//!
//! Las coordenadas de sumi (metros, Y arriba, norte -Z) salen como las de IFC (Z arriba): (x, -z, y). GlobalIds: el propio
//! de un elemento importado, si no uno hecho del id del proyecto y del elemento, así el mismo proyecto exporta con los mismos.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use glam::{DVec2, DVec3};
use serde_json::Value;
use sumi_file::data::{ElementData, MemberData, SlabData, WallData};
use sumi_file::{Entity, Project};
use sumi_geom::{Ctx, Item};

/// Lo que salió.
#[derive(Debug, Default, Clone)]
pub struct Exported {
    pub storeys: usize,
    pub walls: usize,
    pub openings: usize,
    pub slabs: usize,
    pub members: usize,
    pub spaces: usize,
    pub others: usize,
}

/// Qué IFC: IFC4 (ADD2 TC1), lo que leen la mayoría de los programas, o IFC4.3 (ADD2, ISO 16739-1:2024).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Schema {
    #[default]
    Ifc4,
    Ifc4x3,
}

impl Schema {
    fn name(self) -> &'static str {
        match self {
            Schema::Ifc4 => "IFC4",
            Schema::Ifc4x3 => "IFC4X3_ADD2",
        }
    }
    fn view(self) -> &'static str {
        match self {
            Schema::Ifc4 => "ReferenceView_V1.2",
            Schema::Ifc4x3 => "ReferenceView",
        }
    }
}

/// El proyecto como el texto de un archivo IFC. `name` va en su encabezado (el nombre del archivo).
pub fn export(p: &Project, name: &str, schema: Schema) -> (String, Exported) {
    let mut x = Exporter::new(p, schema);
    x.run();
    (x.w.finish(name, &p.headers, schema), x.out)
}

// ------------------------------------------------------------------ el escritor

struct Writer {
    lines: Vec<String>,
    next: u32,
}

impl Writer {
    fn add(&mut self, s: impl AsRef<str>) -> u32 {
        self.next += 1;
        self.lines.push(format!("#{}={};", self.next, s.as_ref()));
        self.next
    }

    fn finish(self, name: &str, headers: &serde_json::Map<String, Value>, schema: Schema) -> String {
        let author = headers.get("Author").and_then(Value::as_str).unwrap_or("");
        let mut s = String::new();
        s.push_str("ISO-10303-21;\nHEADER;\n");
        let _ = writeln!(s, "FILE_DESCRIPTION(('ViewDefinition [{}]'),'2;1');", schema.view());
        let _ = writeln!(
            s,
            "FILE_NAME({},{},({}),(''),'sumi-designer {}','sumi-designer','');",
            text(name),
            text(&now()),
            text(author),
            env!("CARGO_PKG_VERSION"),
        );
        let _ = writeln!(s, "FILE_SCHEMA(('{}'));\nENDSEC;\nDATA;", schema.name());
        for l in self.lines {
            s.push_str(&l);
            s.push('\n');
        }
        s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        s
    }
}

/// Un texto como lo escribe STEP: comillas duplicadas, una barra invertida como dos, lo que no es ASCII como \X2\...\X0\.
fn text(s: &str) -> String {
    let mut o = String::from("'");
    let mut wide: Vec<u16> = Vec::new();
    let flush = |o: &mut String, wide: &mut Vec<u16>| {
        if !wide.is_empty() {
            o.push_str("\\X2\\");
            for u in wide.iter() {
                let _ = write!(o, "{u:04X}");
            }
            o.push_str("\\X0\\");
            wide.clear();
        }
    };
    for c in s.chars() {
        if c.is_ascii() && !c.is_ascii_control() {
            flush(&mut o, &mut wide);
            match c {
                '\'' => o.push_str("''"),
                '\\' => o.push_str("\\\\"),
                _ => o.push(c),
            }
        } else if !c.is_ascii_control() {
            let mut b = [0u16; 2];
            wide.extend_from_slice(c.encode_utf16(&mut b));
        }
    }
    flush(&mut o, &mut wide);
    o.push('\'');
    o
}

/// Un real como lo escribe STEP: siempre con su punto.
fn real(f: f64) -> String {
    let f = if f.abs() < 1e-12 { 0.0 } else { f };
    let r = (f * 1e6).round() / 1e6;
    let s = format!("{r}");
    if s.contains('.') || s.contains('e') || s.contains('E') { s } else { format!("{s}.") }
}

fn label(s: &str) -> String {
    format!("IFCLABEL({})", text(s))
}

fn boolean(b: bool) -> String {
    format!("IFCBOOLEAN(.{}.)", if b { "T" } else { "F" })
}

/// Un real hasta su último dígito (los datos propios de sumi vuelven como salieron), como lo escribe STEP: `1.5`, `3.`, `1.E-07`.
fn exact(f: f64) -> String {
    let s = format!("{f:?}");
    match s.split_once('e') {
        Some((m, e)) => format!("{}E{e}", if m.contains('.') { m.to_string() } else { format!("{m}.") }),
        None if s.contains('.') => s.trim_end_matches('0').to_string(),
        None => format!("{s}."),
    }
}

fn pt3(p: DVec3) -> String {
    format!("({},{},{})", real(p.x), real(p.y), real(p.z))
}

fn refs(ids: &[u32]) -> String {
    let v: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", v.join(","))
}

fn now() -> String {
    // segundos desde 1970 como fecha, UTC (sin crate de reloj)
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rest) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // civil desde días (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

/// El punto de sumi (Y arriba) como el de IFC (Z arriba).
fn ifc(p: DVec3) -> DVec3 {
    DVec3::new(p.x, -p.z, p.y)
}

// ------------------------------------------------------------------ GlobalIds

const B64: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

/// 128 bits como los 22 caracteres de IFC.
fn compress(n: u128) -> String {
    let mut s = String::with_capacity(22);
    s.push(B64[(n >> 126) as usize] as char);
    for i in (0..21).rev() {
        s.push(B64[((n >> (i * 6)) & 63) as usize] as char);
    }
    s
}

fn fnv(seed: u64, s: &str) -> u64 {
    let mut h = seed;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn guid_of(key: &str) -> String {
    let hi = fnv(0xcbf2_9ce4_8422_2325, key);
    let lo = fnv(0x6c62_272e_07bb_0142, key);
    compress((u128::from(hi) << 64) | u128::from(lo))
}

// ------------------------------------------------------------------ el exportador

struct Exporter<'a> {
    p: &'a Project,
    project: u32,
    schema: Schema,
    w: Writer,
    out: Exported,
    used: HashSet<String>,
    /// la clave propia del proyecto para los GlobalIds
    seed: String,
    body_ctx: u32,
    axis_ctx: u32,
    origin: u32,
    up: u32,
    xdir: u32,
    materials: HashMap<String, u32>,
    styles: HashMap<[u8; 4], u32>,
    /// id de sumi -> elemento IFC (muros, para los espacios)
    by_id: HashMap<String, u32>,
    /// índice de piso (por cota) -> su id IFC y su ubicación
    storeys: Vec<(u32, u32)>,
    building: u32,
    building_place: u32,
    contained: BTreeMap<usize, Vec<u32>>,
    loose: Vec<u32>,
}

impl<'a> Exporter<'a> {
    fn new(p: &'a Project, schema: Schema) -> Self {
        let seed = p
            .headers
            .get("ProjectId")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| p.models.first().map(|m| format!("{}{}", m.id, m.name)))
            .unwrap_or_default();
        Exporter {
            p,
            project: 0,
            schema,
            w: Writer { lines: Vec::new(), next: 0 },
            out: Exported::default(),
            used: HashSet::new(),
            seed,
            body_ctx: 0,
            axis_ctx: 0,
            origin: 0,
            up: 0,
            xdir: 0,
            materials: HashMap::new(),
            styles: HashMap::new(),
            by_id: HashMap::new(),
            storeys: Vec::new(),
            building: 0,
            building_place: 0,
            contained: BTreeMap::new(),
            loose: Vec::new(),
        }
    }

    /// Un GlobalId: el importado cuando lo hay, si no uno desde esta clave; nunca dos veces.
    fn guid(&mut self, e: Option<&Entity>, key: &str) -> String {
        let own = e
            .and_then(|e| e.extra.get("ifc"))
            .and_then(|i| i.get("guid"))
            .and_then(Value::as_str)
            .filter(|g| g.len() == 22 && g.bytes().all(|b| B64.contains(&b)))
            .map(String::from);
        let mut g = own.unwrap_or_else(|| guid_of(&format!("{}|{key}", self.seed)));
        let mut k = 0;
        while !self.used.insert(g.clone()) {
            k += 1;
            g = guid_of(&format!("{}|{key}|{k}", self.seed));
        }
        text(&g)
    }

    fn point(&mut self, p: DVec3) -> u32 {
        self.w.add(format!("IFCCARTESIANPOINT({})", pt3(p)))
    }

    fn dir(&mut self, d: DVec3) -> u32 {
        self.w.add(format!("IFCDIRECTION({})", pt3(d)))
    }

    /// Una ubicación: en o, z hacia el eje dado, x a lo largo del dado.
    fn axis2(&mut self, o: DVec3, z: DVec3, x: DVec3) -> u32 {
        let o = self.point(o);
        let (z, x) = (self.dir(z), self.dir(x));
        self.w.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{z},#{x})"))
    }

    fn local(&mut self, rel: Option<u32>, axis: u32) -> u32 {
        let r = rel.map(|r| format!("#{r}")).unwrap_or_else(|| "$".into());
        self.w.add(format!("IFCLOCALPLACEMENT({r},#{axis})"))
    }

    fn rel(&mut self, kind: &str, key: &str, a: String, b: String) -> u32 {
        let g = self.guid(None, key);
        self.w.add(format!("{kind}({g},$,$,$,{a},{b})"))
    }

    fn material(&mut self, name: &str) -> u32 {
        if let Some(&m) = self.materials.get(name) {
            return m;
        }
        let cat = self
            .p
            .materials
            .iter()
            .find(|m| m.name == name)
            .map(|m| m.category.clone())
            .filter(|c| !c.is_empty() && c != "other")
            .map(|c| text(&c))
            .unwrap_or_else(|| "$".into());
        let m = self.w.add(format!("IFCMATERIAL({},$,{cat})", text(name)));
        // su color, para los que lo leen del material
        if let Some(c) = self.p.materials.iter().find(|x| x.name == name).map(|x| sumi_geom::builder::rgb(x.colour)) {
            let st = self.style(c);
            let item = self.w.add(format!("IFCSTYLEDITEM($,(#{st}),$)"));
            let rep = self.w.add(format!("IFCSTYLEDREPRESENTATION(#{},$,$,(#{item}))", self.body_ctx));
            self.w.add(format!("IFCMATERIALDEFINITIONREPRESENTATION($,$,(#{rep}),#{m})"));
        }
        self.materials.insert(name.to_string(), m);
        m
    }

    /// Un estilo de superficie de este color.
    fn style(&mut self, c: [f32; 4]) -> u32 {
        let key = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
        if let Some(&s) = self.styles.get(&key) {
            return s;
        }
        let col = self.w.add(format!(
            "IFCCOLOURRGB($,{},{},{})",
            real(f64::from(key[0]) / 255.0),
            real(f64::from(key[1]) / 255.0),
            real(f64::from(key[2]) / 255.0)
        ));
        let t = 1.0 - f64::from(key[3]) / 255.0;
        let sh = self.w.add(format!("IFCSURFACESTYLESHADING(#{col},{})", real(t)));
        let s = self.w.add(format!("IFCSURFACESTYLE($,.BOTH.,(#{sh}))"));
        self.styles.insert(key, s);
        s
    }

    // ------------------------------------------------------------------ el marco

    fn run(&mut self) {
        let p = self.p;
        // unidades, contextos
        let len = self.w.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
        let area = self.w.add("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)");
        let vol = self.w.add("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)");
        let ang = self.w.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)");
        let units = self.w.add(format!("IFCUNITASSIGNMENT({})", refs(&[len, area, vol, ang])));
        self.origin = self.point(DVec3::ZERO);
        self.up = self.dir(DVec3::Z);
        self.xdir = self.dir(DVec3::X);
        let wcs = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},#{},#{})", self.origin, self.up, self.xdir));
        let north = self.w.add("IFCDIRECTION((0.,1.))");
        let model = self.w.add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{wcs},#{north})"));
        self.body_ctx = self.w.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{model},$,.MODEL_VIEW.,$)"));
        self.axis_ctx = self.w.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Axis','Model',*,*,*,*,#{model},$,.GRAPH_VIEW.,$)"));
        let title = p
            .headers
            .get("Title")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("sumi-designer project")
            .to_string();
        let g = self.guid(None, "project");
        let project = self.w.add(format!("IFCPROJECT({g},$,{},$,$,$,$,(#{model}),#{units})", text(&title)));
        self.project = project;
        // sitio, edificio
        let site_axis = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
        let site_place = self.local(None, site_axis);
        let g = self.guid(None, "site");
        let site = self.w.add(format!("IFCSITE({g},$,'Site',$,$,#{site_place},$,$,.ELEMENT.,$,$,$,$,$)"));
        let b_axis = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
        self.building_place = self.local(Some(site_place), b_axis);
        let g = self.guid(None, "building");
        self.building = self.w.add(format!("IFCBUILDING({g},$,{},$,$,#{},$,$,.ELEMENT.,$,$,$)", text(&title), self.building_place));
        self.rel("IFCRELAGGREGATES", "project-site", format!("#{project}"), refs(&[site]));
        self.rel("IFCRELAGGREGATES", "site-building", format!("#{site}"), refs(&[self.building]));
        // la geometría que dibuja sumi
        let Some(model_i) = p.models.iter().position(|m| !m.is_auxiliar) else { return };
        let ents = &p.models[model_i].entities;
        let ctx = Ctx::with_entities(p, ents);
        // pisos, por cota (como ctx.levels)
        let levels: Vec<(String, f64)> = ctx.levels.iter().map(|l| (l.name.clone(), l.elevation)).collect();
        let mut st_ids = Vec::new();
        for (i, (name, z)) in levels.iter().enumerate() {
            let o = self.point(DVec3::new(0.0, 0.0, *z));
            let ax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{o},$,$)"));
            let pl = self.local(Some(self.building_place), ax);
            let g = self.guid(None, &format!("storey|{name}|{i}"));
            let st = self.w.add(format!("IFCBUILDINGSTOREY({g},$,{},$,$,#{pl},$,$,.ELEMENT.,{})", text(name), real(*z)));
            self.storeys.push((st, pl));
            st_ids.push(st);
        }
        self.out.storeys = st_ids.len();
        if !st_ids.is_empty() {
            self.rel("IFCRELAGGREGATES", "building-storeys", format!("#{}", self.building), refs(&st_ids));
        }
        let items: Vec<Item> = ents.iter().enumerate().filter_map(|(i, e)| sumi_geom::build_entity(&ctx, i, e)).collect();
        for it in &items {
            let e = &ents[it.entity];
            if it.is_2d || e.entity == "NODE" || it.geo.tris.is_empty() {
                continue;
            }
            let made = match e.element() {
                Some(ElementData::Wall(d)) => self.wall(&ctx, e, it, &d),
                Some(ElementData::Slab(d)) => self.slab(&ctx, e, it, &d),
                Some(ElementData::Member(d)) => self.member(&ctx, e, it, &d),
                _ => None,
            };
            let made = made.or_else(|| self.mesh(e, it));
            if let Some(id) = made {
                self.by_id.insert(e.id.clone(), id);
                self.sumi_pset(e, id);
                match it.level {
                    Some(l) => self.contained.entry(l).or_default().push(id),
                    None => self.loose.push(id),
                }
            }
        }
        self.spaces(&items, ents);
        self.sumi_tables(model_i);
        // lo que contiene cada piso
        for (l, ids) in std::mem::take(&mut self.contained) {
            let st = self.storeys.get(l).map(|s| s.0).unwrap_or(self.building);
            self.rel("IFCRELCONTAINEDINSPATIALSTRUCTURE", &format!("contains|{l}"), refs(&ids), format!("#{st}"));
        }
        let loose = std::mem::take(&mut self.loose);
        if !loose.is_empty() {
            let b = self.building;
            self.rel("IFCRELCONTAINEDINSPATIALSTRUCTURE", "contains|building", refs(&loose), format!("#{b}"));
        }
    }

    // ------------------------------------------------------------------ mallas

    /// Triángulos (en el marco de la ubicación, ejes IFC) como conjuntos de caras, uno por color, cada uno con estilo.
    fn face_sets(&mut self, tris: &[sumi_geom::Vertex], to_local: &dyn Fn(DVec3) -> DVec3) -> Vec<u32> {
        let mut by_colour: BTreeMap<[u8; 4], Vec<DVec3>> = BTreeMap::new();
        for t in tris.as_chunks::<3>().0 {
            let key = t[0].color.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
            let list = by_colour.entry(key).or_default();
            for v in t {
                list.push(to_local(ifc(sumi_geom::builder::to_d(v.pos))));
            }
        }
        let mut out = Vec::new();
        for (key, pts) in by_colour {
            let mut index: HashMap<(i64, i64, i64), usize> = HashMap::new();
            let mut coords: Vec<DVec3> = Vec::new();
            let mut faces: Vec<[usize; 3]> = Vec::new();
            for t in pts.as_chunks::<3>().0 {
                let ix = t.map(|p| {
                    let k = ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
                    *index.entry(k).or_insert_with(|| {
                        coords.push(p);
                        coords.len() - 1
                    })
                });
                if ix[0] != ix[1] && ix[1] != ix[2] && ix[0] != ix[2] {
                    faces.push(ix);
                }
            }
            if faces.is_empty() {
                continue;
            }
            let cl: Vec<String> = coords.iter().map(|p| pt3(*p)).collect();
            // IFC4.3 le dio a la lista su TagList
            let tags = if self.schema == Schema::Ifc4x3 { ",$" } else { "" };
            let list = self.w.add(format!("IFCCARTESIANPOINTLIST3D(({}){tags})", cl.join(",")));
            let fl: Vec<String> = faces.iter().map(|f| format!("({},{},{})", f[0] + 1, f[1] + 1, f[2] + 1)).collect();
            let fs = self.w.add(format!("IFCTRIANGULATEDFACESET(#{list},$,$,({}),$)", fl.join(",")));
            let c = key.map(|x| f32::from(x) / 255.0);
            let st = self.style(c);
            self.w.add(format!("IFCSTYLEDITEM(#{fs},(#{st}),$)"));
            out.push(fs);
        }
        out
    }

    // ------------------------------------------------------------------ propiedades

    /// Un conjunto de propiedades (`Pset_...` o el propio del programa) sobre estos objetos; valores ya tipados (`IFCLABEL('x')`).
    fn pset(&mut self, name: &str, key: &str, objects: &[u32], props: &[(String, String)]) {
        if props.is_empty() || objects.is_empty() {
            return;
        }
        let ids: Vec<u32> = props
            .iter()
            .map(|(n, v)| self.w.add(format!("IFCPROPERTYSINGLEVALUE({},$,{v},$)", text(n))))
            .collect();
        let g = self.guid(None, &format!("pset|{name}|{key}"));
        let set = self.w.add(format!("IFCPROPERTYSET({g},$,{},$,{})", text(name), refs(&ids)));
        self.rel("IFCRELDEFINESBYPROPERTIES", &format!("defpset|{name}|{key}"), refs(objects), format!("#{set}"));
    }

    /// Cantidades base (`Qto_...`): (nombre, clase L/A/V, valor).
    fn qto(&mut self, name: &str, key: &str, object: u32, qs: &[(&str, char, f64)]) {
        let ids: Vec<u32> = qs
            .iter()
            .filter(|q| q.2.is_finite() && q.2 > 0.0)
            .map(|(n, k, v)| {
                let class = match k {
                    'A' => "IFCQUANTITYAREA",
                    'V' => "IFCQUANTITYVOLUME",
                    _ => "IFCQUANTITYLENGTH",
                };
                self.w.add(format!("{class}({},$,$,{},$)", text(n), real(*v)))
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let g = self.guid(None, &format!("qto|{name}|{key}"));
        let q = self.w.add(format!("IFCELEMENTQUANTITY({g},$,{},$,$,{})", text(name), refs(&ids)));
        self.rel("IFCRELDEFINESBYPROPERTIES", &format!("defqto|{name}|{key}"), refs(&[object]), format!("#{q}"));
    }

    /// Lo que sumi sabe de un elemento y nada más guarda: su tipo, id, parte y datos propios, como el conjunto
    /// `sumi-designer`.
    fn sumi_pset(&mut self, e: &Entity, id: u32) {
        let mut props = vec![
            ("Entity".to_string(), label(&e.entity)),
            ("Id".to_string(), format!("IFCIDENTIFIER({})", text(&e.id))),
        ];
        if !e.layer.is_empty() {
            props.push(("Part".to_string(), label(&e.layer)));
        }
        // dónde está y qué más tiene: para reconstruirse como era cuando sumi lea el archivo de vuelta
        if e.entity != "MESH" {
            props.push(("Points".to_string(), format!("IFCTEXT({})", text(&Value::from(e.pts.clone()).to_string()))));
            let extra: serde_json::Map<String, Value> =
                e.extra.iter().filter(|(k, _)| k.as_str() != "ifc" && k.as_str() != "faces").map(|(k, v)| (k.clone(), v.clone())).collect();
            if !extra.is_empty() {
                props.push(("Extra".to_string(), format!("IFCTEXT({})", text(&Value::Object(extra).to_string()))));
            }
            if let Some(pr) = e.props.as_ref().filter(|m| !m.is_empty()) {
                props.push(("Props".to_string(), format!("IFCTEXT({})", text(&Value::Object(pr.clone()).to_string()))));
            }
        }
        if let Some(d) = e.element() {
            for (k, v) in d.to_json() {
                match v {
                    Value::String(s) if !s.is_empty() => props.push((k, label(&s))),
                    Value::Number(n) => props.push((k, format!("IFCREAL({})", exact(n.as_f64().unwrap_or(0.0))))),
                    _ => {}
                }
            }
        }
        self.pset("sumi-designer", &e.id, &[id], &props);
    }

    /// Las tablas del proyecto y las entidades que salieron sin elemento IFC (nodos, referencias dibujadas, lo que no tiene
    /// forma), como JSON en el conjunto del proyecto `sumi-designer`: sumi las lee de vuelta para reconstruir el proyecto como era.
    fn sumi_tables(&mut self, model: usize) {
        let mut tables = self.p.clone();
        let mut rest: Vec<Value> = Vec::new();
        for (i, m) in tables.models.iter_mut().enumerate() {
            if i == model {
                for e in std::mem::take(&mut m.entities) {
                    if !self.by_id.contains_key(&e.id) || e.id.is_empty() {
                        rest.push(serde_json::to_value(&e).unwrap_or(Value::Null));
                    }
                }
            }
        }
        // lo que se calcula de nuevo al cargar
        tables.quantities = None;
        let t = serde_json::to_string(&tables).unwrap_or_default();
        let r = Value::Array(rest).to_string();
        let project = self.project;
        self.pset(
            "sumi-designer",
            "project",
            &[project],
            &[
                ("Format".to_string(), label(&format!("{} {}", sumi_file::FILE_FORMAT, sumi_file::FILE_VERSION))),
                ("Tables".to_string(), format!("IFCTEXT({})", text(&t))),
                ("Entities".to_string(), format!("IFCTEXT({})", text(&r))),
            ],
        );
    }

    fn shape(&mut self, reps: &[u32]) -> u32 {
        self.w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,{})", refs(reps)))
    }

    fn body(&mut self, kind: &str, items: &[u32]) -> u32 {
        self.w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{},{})", self.body_ctx, text(kind), refs(items)))
    }

    /// Cualquier elemento como sus triángulos, colocado donde está (marco del piso, sin giro).
    fn mesh(&mut self, e: &Entity, it: &Item) -> Option<u32> {
        let class = class_of(e);
        let tris = it.geo.own();
        let tris = if tris.is_empty() { &it.geo.tris[..] } else { tris };
        let (rel, z) = self.storey_frame(it.level);
        let sets = self.face_sets(tris, &|p| p - DVec3::Z * z);
        if sets.is_empty() {
            return None;
        }
        let ax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
        let pl = self.local(Some(rel), ax);
        let rep = self.body("Tessellation", &sets);
        let sh = self.shape(&[rep]);
        let g = self.guid(Some(e), &format!("e|{}", e.id));
        let id = self.w.add(format!(
            "{}({g},$,{},$,{},#{pl},#{sh},{},{})",
            class.0,
            text(&element_name(e)),
            object_type(e),
            text(&e.id),
            class.1
        ));
        self.out.others += 1;
        // un muro de corte es un muro que soporta carga
        if let Some(ElementData::ShearWall(d)) = e.element() {
            self.out.walls += 1;
            self.out.others -= 1;
            self.pset("Pset_WallCommon", &e.id, &[id], &[("LoadBearing".to_string(), boolean(true)), ("IsExternal".to_string(), boolean(false))]);
            self.qto(
                "Qto_WallBaseQuantities",
                &e.id,
                id,
                &[
                    ("Length", 'L', d.length),
                    ("Width", 'L', d.thickness),
                    ("Height", 'L', d.height),
                    ("GrossSideArea", 'A', d.length * d.height),
                    ("GrossVolume", 'V', d.length * d.height * d.thickness),
                ],
            );
        }
        Some(id)
    }

    /// La ubicación y cota de un piso (la del edificio en 0 cuando no tiene).
    fn storey_frame(&self, level: Option<usize>) -> (u32, f64) {
        match level.and_then(|l| self.storeys.get(l).map(|s| (s.1, l))) {
            Some((pl, l)) => (pl, self.p_level_z(l)),
            None => (self.building_place, 0.0),
        }
    }

    fn p_level_z(&self, l: usize) -> f64 {
        let mut v: Vec<f64> = self.p.levels.iter().map(|x| x.elevation).collect();
        v.sort_by(f64::total_cmp);
        v.get(l).copied().unwrap_or(0.0)
    }

    // ------------------------------------------------------------------ muros

    fn wall(&mut self, ctx: &Ctx, e: &Entity, it: &Item, d: &WallData) -> Option<u32> {
        let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
        if pts.len() < 2 {
            return None;
        }
        let (a, b) = (ifc(pts[0]), ifc(pts[1]));
        let flat = DVec3::new(b.x - a.x, b.y - a.y, 0.0);
        let len = flat.length();
        if len < 1e-6 {
            return None;
        }
        let u = flat / len;
        // su marco: en su inicio, x a lo largo, z arriba (y a su izquierda: el lado B de sumi)
        let (rel, z0) = self.storey_frame(it.level);
        let origin = DVec3::new(a.x, a.y, a.z - z0);
        let ax = self.axis2(origin, DVec3::Z, u);
        let pl = self.local(Some(rel), ax);
        let v = DVec3::Z.cross(u);
        let to_local = move |p: DVec3| {
            let q = p - DVec3::new(0.0, 0.0, z0) - origin;
            DVec3::new(q.dot(u), q.dot(v), q.z)
        };
        // su cuerpo como lo dibuja sumi, su eje
        let sets = self.face_sets(it.geo.own(), &to_local);
        if sets.is_empty() {
            return None;
        }
        let p0 = self.w.add("IFCCARTESIANPOINT((0.,0.))");
        let p1 = self.w.add(format!("IFCCARTESIANPOINT(({},0.))", real(len)));
        let line = self.w.add(format!("IFCPOLYLINE((#{p0},#{p1}))"));
        let axis = self.w.add(format!("IFCSHAPEREPRESENTATION(#{},'Axis','Curve2D',(#{line}))", self.axis_ctx));
        let body = self.body("Tessellation", &sets);
        let sh = self.shape(&[axis, body]);
        let shear = e.entity == "SHEARWALL";
        let g = self.guid(Some(e), &format!("e|{}", e.id));
        let wall = self.w.add(format!(
            "IFCWALL({g},$,{},$,{},#{pl},#{sh},{},.{}.)",
            text(&element_name(e)),
            if d.type_name.is_empty() { "$".into() } else { text(&d.type_name) },
            text(&e.id),
            if shear { "SHEAR" } else { "STANDARD" }
        ));
        self.out.walls += 1;
        // sus propiedades y cantidades
        let external = d.exterior == "A" || d.exterior == "B";
        let height = it.hi.y - it.lo.y;
        let thick_all = sumi_geom::walls::type_thickness(ctx, &d.type_name).map(|(c, a, b)| c + a + b).unwrap_or(0.0);
        let mut props = vec![
            ("IsExternal".to_string(), boolean(external)),
            ("LoadBearing".to_string(), boolean(shear)),
        ];
        if !d.type_name.is_empty() {
            props.insert(0, ("Reference".to_string(), format!("IFCIDENTIFIER({})", text(&d.type_name))));
        }
        self.pset("Pset_WallCommon", &e.id, &[wall], &props);
        let holes: f64 = d
            .openings
            .split('|')
            .filter_map(|o| ctx.openings.get(o.split(';').next()?).map(|x| x.0 * x.1))
            .sum();
        self.qto(
            "Qto_WallBaseQuantities",
            &e.id,
            wall,
            &[
                ("Length", 'L', len),
                ("Width", 'L', thick_all),
                ("Height", 'L', height),
                ("GrossSideArea", 'A', len * height),
                ("NetSideArea", 'A', len * height - holes),
                ("GrossVolume", 'V', len * height * thick_all),
            ],
        );
        // su tipo y capas: desde la cara del lado A (-y local) hasta la del B
        if let Some(t) = ctx.wall_types.iter().find(|t| t.name == d.type_name) {
            let coats = |finish: &str| -> Vec<(String, f64)> {
                ctx.finishes
                    .get(finish)
                    .map(|f| {
                        f.layers
                            .iter()
                            .filter_map(|c| {
                                let th = ctx.coats.get(c)?.0;
                                (th > 0.0).then(|| (coat_material(self.p, c), th))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let (fa, fb) = (coats(&t.finish_a), coats(&t.finish_b));
            let core = t.thickness.max(0.01);
            let mut layers: Vec<(String, f64)> = fa.iter().rev().cloned().collect();
            layers.push((if t.material.is_empty() { t.name.clone() } else { t.material.clone() }, core));
            layers.extend(fb.iter().cloned());
            let start = -(fa.iter().map(|x| x.1).sum::<f64>() + core / 2.0);
            let set = self.layer_set(&layers, &t.name);
            let wt = self.wall_type(&t.name, set);
            self.rel("IFCRELDEFINESBYTYPE", &format!("type|{}", e.id), refs(&[wall]), format!("#{wt}"));
            let usage = self.w.add(format!("IFCMATERIALLAYERSETUSAGE(#{set},.AXIS2.,.POSITIVE.,{},$)", real(start)));
            self.rel("IFCRELASSOCIATESMATERIAL", &format!("mat|{}", e.id), refs(&[wall]), format!("#{usage}"));
        }
        // sus aberturas, con sus puertas y ventanas
        let thick = sumi_geom::walls::type_thickness(ctx, &d.type_name).map(|(c, a, b)| c + a + b).unwrap_or(0.15);
        let frames = &it.geo.tris[it.geo.own_tris.unwrap_or(it.geo.tris.len()).min(it.geo.tris.len())..];
        for (k, o) in d.openings.split('|').filter(|s| !s.is_empty() && *s != "none").enumerate() {
            let f: Vec<&str> = o.split(';').collect();
            let Some(&(w, h, sill0)) = f.first().and_then(|t| ctx.openings.get(*t)) else { continue };
            let Some(from) = f.get(1).and_then(|x| x.trim().parse::<f64>().ok()) else { continue };
            let sill = f.get(2).and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(sill0);
            let kind = ctx.opening_looks.get(f[0]).map(|l| l.0.clone()).unwrap_or_else(|| "window".into());
            // el hueco: una caja que atraviesa el muro
            let prof_c = self.w.add(format!("IFCCARTESIANPOINT(({},{}))", real(from + w / 2.0), real(0.0)));
            let prof_p = self.w.add(format!("IFCAXIS2PLACEMENT2D(#{prof_c},$)"));
            let prof = self.w.add(format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,#{prof_p},{},{})", real(w), real(thick + 0.04)));
            let sol_ax = self.axis2(DVec3::new(0.0, 0.0, sill), DVec3::Z, DVec3::X);
            let solid = self.w.add(format!("IFCEXTRUDEDAREASOLID(#{prof},#{sol_ax},#{},{})", self.up, real(h)));
            let rep = self.body("SweptSolid", &[solid]);
            let sh = self.shape(&[rep]);
            let oax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
            let opl = self.local(Some(pl), oax);
            let g = self.guid(None, &format!("opening|{}|{k}", e.id));
            let open = self.w.add(format!("IFCOPENINGELEMENT({g},$,'Opening',$,$,#{opl},#{sh},$,.OPENING.)"));
            self.rel("IFCRELVOIDSELEMENT", &format!("void|{}|{k}", e.id), format!("#{wall}"), format!("#{open}"));
            self.out.openings += 1;
            if kind == "hole" {
                continue;
            }
            // lo que lo llena: los marcos y vidrios que dibuja sumi en esa caja
            let to_l = &to_local;
            let mine: Vec<sumi_geom::Vertex> = frames
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|t| {
                    let c = t.iter().map(|v| to_l(ifc(sumi_geom::builder::to_d(v.pos)))).fold(DVec3::ZERO, |s, p| s + p) / 3.0;
                    c.x > from - 0.01 && c.x < from + w + 0.01 && c.z > sill - 0.01 && c.z < sill + h + 0.01
                })
                .flatten()
                .copied()
                .collect();
            let sets = self.face_sets(&mine, &to_local);
            let fax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
            let fpl = self.local(Some(pl), fax);
            let sh = if sets.is_empty() {
                "$".to_string()
            } else {
                let rep = self.body("Tessellation", &sets);
                format!("#{}", self.shape(&[rep]))
            };
            let g = self.guid(None, &format!("fill|{}|{k}", e.id));
            let fill = if kind == "door" {
                self.w.add(format!(
                    "IFCDOOR({g},$,{},$,{},#{fpl},{sh},$,{},{},.DOOR.,.NOTDEFINED.,$)",
                    text(f[0]),
                    text(f[0]),
                    real(h),
                    real(w)
                ))
            } else {
                self.w.add(format!(
                    "IFCWINDOW({g},$,{},$,{},#{fpl},{sh},$,{},{},.WINDOW.,.NOTDEFINED.,$)",
                    text(f[0]),
                    text(f[0]),
                    real(h),
                    real(w)
                ))
            };
            self.rel("IFCRELFILLSELEMENT", &format!("fills|{}|{k}", e.id), format!("#{open}"), format!("#{fill}"));
            // sus propiedades: su tipo, su valor U, exterior o interior
            let mut props = vec![
                ("Reference".to_string(), format!("IFCIDENTIFIER({})", text(f[0]))),
                ("IsExternal".to_string(), boolean(external)),
            ];
            if let Some(u) = self
                .p
                .opening_types
                .iter()
                .find(|t| t.get("Name").and_then(Value::as_str) == Some(f[0]))
                .and_then(|t| t.get("UValue").and_then(Value::as_f64))
                .filter(|u| *u > 0.0)
            {
                props.push(("ThermalTransmittance".to_string(), format!("IFCTHERMALTRANSMITTANCEMEASURE({})", real(u))));
            }
            let set = if kind == "door" { "Pset_DoorCommon" } else { "Pset_WindowCommon" };
            self.pset(set, &format!("{}|{k}", e.id), &[fill], &props);
            let qname = if kind == "door" { "Qto_DoorBaseQuantities" } else { "Qto_WindowBaseQuantities" };
            self.qto(qname, &format!("{}|{k}", e.id), fill, &[("Width", 'L', w), ("Height", 'L', h), ("Area", 'A', w * h)]);
            match it.level {
                Some(l) => self.contained.entry(l).or_default().push(fill),
                None => self.loose.push(fill),
            }
        }
        Some(wall)
    }

    fn layer_set(&mut self, layers: &[(String, f64)], name: &str) -> u32 {
        let mut ids = Vec::new();
        for (m, t) in layers {
            let mm = self.material(m);
            ids.push(self.w.add(format!("IFCMATERIALLAYER(#{mm},{},$,$,$,$,$)", real(*t))));
        }
        self.w.add(format!("IFCMATERIALLAYERSET({},{},$)", refs(&ids), text(name)))
    }

    fn wall_type(&mut self, name: &str, set: u32) -> u32 {
        let g = self.guid(None, &format!("walltype|{name}"));
        let t = self.w.add(format!("IFCWALLTYPE({g},$,{},$,$,$,$,$,$,.STANDARD.)", text(name)));
        self.rel("IFCRELASSOCIATESMATERIAL", &format!("walltypemat|{name}"), refs(&[t]), format!("#{set}"));
        t
    }

    // ------------------------------------------------------------------ losas

    fn slab(&mut self, ctx: &Ctx, e: &Entity, it: &Item, d: &SlabData) -> Option<u32> {
        let q: Vec<DVec3> = e.points().map(DVec3::from).take(4).collect();
        if q.len() < 4 {
            return None;
        }
        // su plano: el de los nodos (sumi: arriba por la normal; el tope en los nodos cuando cuelga, si no su medio)
        let mut n = (q[2] - q[0]).cross(q[3] - q[1]).normalize_or_zero();
        if n == DVec3::ZERO {
            return None;
        }
        if n.y < 0.0 {
            n = -n;
        }
        let t = if d.thickness > 0.0 { d.thickness } else { 0.001 };
        let top_off = if d.hang != 0 { 0.0 } else { t / 2.0 };
        let holes = if n.y > 0.9999 { ctx.holes.of_slab(&q) } else { vec![] };
        let (rel, z0) = self.storey_frame(it.level);
        let ni = ifc(n);
        let x = ifc(q[1] - q[0]).normalize_or_zero();
        let x = (x - ni * x.dot(ni)).normalize_or_zero();
        let o = ifc(q[0]) + ni * top_off - DVec3::Z * z0;
        let ax = self.axis2(o, ni, x);
        let pl = self.local(Some(rel), ax);
        let y = ni.cross(x);
        let in_plane = |p: DVec3| {
            let r = ifc(p) - DVec3::Z * z0 - o;
            DVec2::new(r.dot(x), r.dot(y))
        };
        let poly = |w: &mut Writer, pts: &[DVec2]| -> u32 {
            let mut ids: Vec<u32> = pts.iter().map(|p| w.add(format!("IFCCARTESIANPOINT(({},{}))", real(p.x), real(p.y)))).collect();
            ids.push(ids[0]);
            w.add(format!("IFCPOLYLINE({})", refs(&ids)))
        };
        let outer: Vec<DVec2> = q.iter().map(|p| in_plane(*p)).collect();
        let outer_id = poly(&mut self.w, &outer);
        let inner: Vec<u32> = holes
            .iter()
            .filter(|h| h.len() >= 3)
            .map(|h| {
                let pts: Vec<DVec2> = h.iter().map(|p| in_plane(DVec3::new(p.x, q[0].y, p.y))).collect();
                poly(&mut self.w, &pts)
            })
            .collect();
        let prof = if inner.is_empty() {
            self.w.add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{outer_id})"))
        } else {
            self.w.add(format!("IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{outer_id},{})", refs(&inner)))
        };
        let down = self.dir(DVec3::NEG_Z);
        let sol_ax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
        let solid = self.w.add(format!("IFCEXTRUDEDAREASOLID(#{prof},#{sol_ax},#{down},{})", real(t)));
        let c = match e.extra.get("rgb").and_then(Value::as_i64) {
            Some(c) => sumi_geom::builder::rgb(c),
            None => ctx.material_colour(&d.material),
        };
        let st = self.style(c);
        self.w.add(format!("IFCSTYLEDITEM(#{solid},(#{st}),$)"));
        let rep = self.body("SweptSolid", &[solid]);
        let sh = self.shape(&[rep]);
        let roof = n.y < 0.9999;
        let g = self.guid(Some(e), &format!("e|{}", e.id));
        let slab = self.w.add(format!(
            "IFCSLAB({g},$,{},$,{},#{pl},#{sh},{},.{}.)",
            text(&element_name(e)),
            if d.floor_type.is_empty() { "$".into() } else { text(&d.floor_type) },
            text(&e.id),
            if roof { "ROOF" } else { "FLOOR" }
        ));
        self.out.slabs += 1;
        let mut props = vec![("IsExternal".to_string(), boolean(roof)), ("LoadBearing".to_string(), boolean(true))];
        if !d.floor_type.is_empty() {
            props.insert(0, ("Reference".to_string(), format!("IFCIDENTIFIER({})", text(&d.floor_type))));
        }
        if roof {
            let pitch = n.y.clamp(-1.0, 1.0).acos();
            props.push(("PitchAngle".to_string(), format!("IFCPLANEANGLEMEASURE({})", real(pitch))));
        }
        self.pset("Pset_SlabCommon", &e.id, &[slab], &props);
        let area = 0.5 * (q[2] - q[0]).cross(q[3] - q[1]).length();
        let holes_area: f64 = holes
            .iter()
            .map(|h| (0..h.len()).map(|i| h[i].perp_dot(h[(i + 1) % h.len()])).sum::<f64>().abs() / 2.0)
            .sum();
        let perimeter: f64 = (0..4).map(|i| q[i].distance(q[(i + 1) % 4])).sum();
        self.qto(
            "Qto_SlabBaseQuantities",
            &e.id,
            slab,
            &[
                ("Width", 'L', t),
                ("Perimeter", 'L', perimeter),
                ("GrossArea", 'A', area),
                ("NetArea", 'A', area - holes_area),
                ("GrossVolume", 'V', area * t),
                ("NetVolume", 'V', (area - holes_area) * t),
            ],
        );
        if !d.material.is_empty() {
            let m = self.material(&d.material);
            self.rel("IFCRELASSOCIATESMATERIAL", &format!("mat|{}", e.id), refs(&[slab]), format!("#{m}"));
        }
        // los acabados de su piso: los triángulos sobre su tope y bajo su fondo
        let top = q[0] + n * top_off;
        let (mut over, mut under) = (Vec::new(), Vec::new());
        for tri in it.geo.own().as_chunks::<3>().0 {
            let c = tri.iter().map(|v| sumi_geom::builder::to_d(v.pos)).fold(DVec3::ZERO, |s, p| s + p) / 3.0;
            let s = (c - top).dot(n);
            if s > 0.0005 {
                over.extend_from_slice(tri);
            } else if s < -t - 0.0005 {
                under.extend_from_slice(tri);
            }
        }
        for (tris, kind, key) in [(over, "FLOORING", "floor"), (under, "CEILING", "ceiling")] {
            if tris.is_empty() {
                continue;
            }
            let sets = self.face_sets(&tris, &|p| p - DVec3::Z * z0);
            if sets.is_empty() {
                continue;
            }
            let ax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
            let cpl = self.local(Some(rel), ax);
            let rep = self.body("Tessellation", &sets);
            let sh = self.shape(&[rep]);
            let g = self.guid(None, &format!("{key}|{}", e.id));
            let cov = self.w.add(format!(
                "IFCCOVERING({g},$,{},$,$,#{cpl},#{sh},$,.{kind}.)",
                text(&format!("{} {}", if d.floor_type.is_empty() { "Floor" } else { &d.floor_type }, key))
            ));
            match it.level {
                Some(l) => self.contained.entry(l).or_default().push(cov),
                None => self.loose.push(cov),
            }
            // sumi lo dibuja de nuevo desde el tipo de piso de la losa
            self.pset("sumi-designer", &format!("{key}|{}", e.id), &[cov], &[("Entity".to_string(), label("FLOORFINISH"))]);
        }
        Some(slab)
    }

    // ------------------------------------------------------------------ columnas y vigas

    fn member(&mut self, ctx: &Ctx, e: &Entity, it: &Item, d: &MemberData) -> Option<u32> {
        let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
        if pts.len() < 2 {
            return None;
        }
        let s = ctx.sections.get(d.section.as_str())?;
        let (a, b) = (pts[0], pts[1]);
        let [xs, ys, zs] = sumi_geom::elements::member_axes(a, b, d.rotation)?;
        let column = e.entity == "COLUMN";
        let hang = !column && d.hang != 0;
        // el perfil en un marco: x a lo largo de la x de la sección (z de sumi), z a lo largo del miembro; su y es la -y de sumi
        let shift = if hang { -s.h / 2.0 } else { 0.0 };
        let (rel, z0) = self.storey_frame(it.level);
        let ax = self.axis2(ifc(a) - DVec3::Z * z0, ifc(xs), ifc(zs));
        let pl = self.local(Some(rel), ax);
        let _ = ys;
        let pc = self.w.add(format!("IFCCARTESIANPOINT((0.,{}))", real(-shift)));
        let pp = self.w.add(format!("IFCAXIS2PLACEMENT2D(#{pc},$)"));
        let name = text(&s.name);
        let prof = match s.shape.as_str() {
            "rect" => self.w.add(format!("IFCRECTANGLEPROFILEDEF(.AREA.,{name},#{pp},{},{})", real(s.b), real(s.h))),
            "circle" => {
                self.w.add(format!("IFCCIRCLEPROFILEDEF(.AREA.,{name},#{pp},{})", real(s.b / 2.0)))
            }
            "I" if s.tw > 0.0 && s.tf > 0.0 => self.w.add(format!(
                "IFCISHAPEPROFILEDEF(.AREA.,{name},#{pp},{},{},{},{},$,$,$)",
                real(s.b),
                real(s.h),
                real(s.tw),
                real(s.tf)
            )),
            _ => return None,
        };
        let sol_ax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
        let solid = self.w.add(format!("IFCEXTRUDEDAREASOLID(#{prof},#{sol_ax},#{},{})", self.up, real(a.distance(b))));
        let c = match e.extra.get("rgb").and_then(Value::as_i64) {
            Some(c) => sumi_geom::builder::rgb(c),
            None => ctx.material_colour(&d.material),
        };
        let st = self.style(c);
        self.w.add(format!("IFCSTYLEDITEM(#{solid},(#{st}),$)"));
        let rep = self.body("SweptSolid", &[solid]);
        let sh = self.shape(&[rep]);
        let g = self.guid(Some(e), &format!("e|{}", e.id));
        let id = self.w.add(format!(
            "{}({g},$,{},$,{},#{pl},#{sh},{},.{}.)",
            if column { "IFCCOLUMN" } else { "IFCBEAM" },
            text(&element_name(e)),
            text(&d.section),
            text(&e.id),
            if column { "COLUMN" } else { "BEAM" }
        ));
        self.out.members += 1;
        let length = a.distance(b);
        let props = vec![
            ("Reference".to_string(), format!("IFCIDENTIFIER({})", text(&d.section))),
            ("LoadBearing".to_string(), boolean(true)),
        ];
        let (set, qname) = if column { ("Pset_ColumnCommon", "Qto_ColumnBaseQuantities") } else { ("Pset_BeamCommon", "Qto_BeamBaseQuantities") };
        self.pset(set, &e.id, &[id], &props);
        self.qto(qname, &e.id, id, &[("Length", 'L', length)]);
        if !d.material.is_empty() {
            let m = self.material(&d.material);
            self.rel("IFCRELASSOCIATESMATERIAL", &format!("mat|{}", e.id), refs(&[id]), format!("#{m}"));
        }
        Some(id)
    }

    // ------------------------------------------------------------------ locales

    fn spaces(&mut self, items: &[Item], ents: &[Entity]) {
        let by_entity: HashMap<&str, &Item> = items.iter().map(|it| (ents[it.entity].id.as_str(), it)).collect();
        let mut per_level: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (k, r) in self.p.rooms.iter().enumerate() {
            let walls: Vec<&Item> =
                r.members.iter().filter_map(|m| by_entity.get(m.as_str()).copied()).filter(|it| it.gender == "WALL").collect();
            let Some(level) = walls.iter().filter_map(|w| w.level).min() else { continue };
            let here: Vec<&&Item> = walls.iter().filter(|w| w.level == Some(level)).collect();
            let (lo, hi) = here.iter().fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(l, h), w| (l.min(w.lo), h.max(w.hi)));
            if lo.x > hi.x {
                continue;
            }
            let (rel, z0) = self.storey_frame(Some(level));
            let (a, b) = (ifc(lo), ifc(hi));
            let (x0, x1, y0, y1) = (a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y));
            let base = lo.y - z0;
            let pc = self.w.add(format!("IFCCARTESIANPOINT(({},{}))", real((x0 + x1) / 2.0), real((y0 + y1) / 2.0)));
            let pp = self.w.add(format!("IFCAXIS2PLACEMENT2D(#{pc},$)"));
            let prof = self.w.add(format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,#{pp},{},{})", real(x1 - x0), real(y1 - y0)));
            let sol_ax = self.axis2(DVec3::new(0.0, 0.0, base), DVec3::Z, DVec3::X);
            let solid = self.w.add(format!("IFCEXTRUDEDAREASOLID(#{prof},#{sol_ax},#{},{})", self.up, real((hi.y - lo.y).max(0.1))));
            let rep = self.body("SweptSolid", &[solid]);
            let sh = self.shape(&[rep]);
            let ax = self.w.add(format!("IFCAXIS2PLACEMENT3D(#{},$,$)", self.origin));
            let pl = self.local(Some(rel), ax);
            let g = self.guid(None, &format!("space|{}|{k}", r.name));
            let space = self.w.add(format!(
                "IFCSPACE({g},$,{},$,{},#{pl},#{sh},{},.ELEMENT.,.INTERNAL.,$)",
                text(&r.name),
                if r.usage.is_empty() { "$".into() } else { text(&r.usage) },
                text(&r.name)
            ));
            for m in &r.members {
                if let Some(&w) = self.by_id.get(m) {
                    let g = self.guid(None, &format!("bound|{}|{m}", r.name));
                    self.w.add(format!("IFCRELSPACEBOUNDARY({g},$,$,$,#{space},#{w},$,.PHYSICAL.,.INTERNAL.)"));
                }
            }
            per_level.entry(level).or_default().push(space);
            self.out.spaces += 1;
            let mut props = vec![("IsExternal".to_string(), boolean(matches!(r.usage.as_str(), "balcony" | "terrace")))];
            if !r.usage.is_empty() {
                props.insert(0, ("Reference".to_string(), format!("IFCIDENTIFIER({})", text(&r.usage))));
            }
            self.pset("Pset_SpaceCommon", &format!("{}|{k}", r.name), &[space], &props);
            if !r.area.is_empty() {
                // el departamento en que está: el propio de sumi
                self.pset("sumi-designer", &format!("space|{}|{k}", r.name), &[space], &[("Apartment".to_string(), label(&r.area))]);
            }
        }
        for (l, ids) in per_level {
            if let Some(&(st, _)) = self.storeys.get(l) {
                self.rel("IFCRELAGGREGATES", &format!("spaces|{l}"), format!("#{st}"), refs(&ids));
            }
        }
    }
}

/// El material de un revestimiento: el propio, si no su nombre.
fn coat_material(p: &Project, coat: &str) -> String {
    p.coats
        .iter()
        .find(|c| c.get("Name").and_then(Value::as_str) == Some(coat))
        .and_then(|c| c.get("Material").and_then(Value::as_str))
        .filter(|m| !m.is_empty())
        .unwrap_or(coat)
        .to_string()
}

/// El nombre de un elemento: el importado, si no su tipo e id.
fn element_name(e: &Entity) -> String {
    e.extra
        .get("ifc")
        .and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| format!("{} {}", e.entity.to_lowercase(), e.id))
}

fn object_type(e: &Entity) -> String {
    match e.element() {
        Some(ElementData::PlumbFix(d)) => text(&d.kind),
        Some(ElementData::ElecBox(d)) => text(&d.kind),
        _ => "$".into(),
    }
}

/// La clase IFC como la que sale un elemento (y su PredefinedType): todos con los nueve atributos de
/// los `IfcBuildingElement` y los `IfcDistributionElement`.
fn class_of(e: &Entity) -> (&'static str, &'static str) {
    // una malla importada vuelve como lo que vino, cuando es una de éstas
    let imported = e.extra.get("ifc").and_then(|i| i.get("class")).and_then(Value::as_str).unwrap_or("");
    let by_name = |c: &str| -> Option<(&'static str, &'static str)> {
        Some(match c {
            "WALL" | "WALLSTANDARDCASE" => ("IFCWALL", ".NOTDEFINED."),
            "SLAB" | "SLABSTANDARDCASE" => ("IFCSLAB", ".NOTDEFINED."),
            "COLUMN" => ("IFCCOLUMN", ".NOTDEFINED."),
            "BEAM" => ("IFCBEAM", ".NOTDEFINED."),
            "MEMBER" => ("IFCMEMBER", ".NOTDEFINED."),
            "PLATE" => ("IFCPLATE", ".NOTDEFINED."),
            "COVERING" => ("IFCCOVERING", ".NOTDEFINED."),
            "RAILING" => ("IFCRAILING", ".NOTDEFINED."),
            "ROOF" => ("IFCROOF", ".NOTDEFINED."),
            "STAIR" => ("IFCSTAIR", ".NOTDEFINED."),
            "RAMP" => ("IFCRAMP", ".NOTDEFINED."),
            "CURTAINWALL" => ("IFCCURTAINWALL", ".NOTDEFINED."),
            "CHIMNEY" => ("IFCCHIMNEY", ".NOTDEFINED."),
            "FOOTING" => ("IFCFOOTING", ".NOTDEFINED."),
            "FURNITURE" | "FURNISHINGELEMENT" => ("IFCFURNITURE", ".NOTDEFINED."),
            "SITE" | "GEOGRAPHICELEMENT" => ("IFCGEOGRAPHICELEMENT", ".TERRAIN."),
            "TRANSPORTELEMENT" => ("IFCTRANSPORTELEMENT", ".NOTDEFINED."),
            "SHADINGDEVICE" => ("IFCSHADINGDEVICE", ".NOTDEFINED."),
            "BUILDINGELEMENTPROXY" => ("IFCBUILDINGELEMENTPROXY", ".NOTDEFINED."),
            _ => return None,
        })
    };
    if let Some(c) = by_name(imported) {
        return c;
    }
    match e.entity.as_str() {
        "FOOTING" => ("IFCFOOTING", ".PAD_FOOTING."),
        "STRIPFOOTING" => ("IFCFOOTING", ".STRIP_FOOTING."),
        "SHEARWALL" => ("IFCWALL", ".SHEAR."),
        "STAIR" => ("IFCSTAIR", ".NOTDEFINED."),
        "LIFT" => ("IFCTRANSPORTELEMENT", ".ELEVATOR."),
        "TERRAIN" => ("IFCGEOGRAPHICELEMENT", ".TERRAIN."),
        "PLUMBFIX" => ("IFCSANITARYTERMINAL", ".NOTDEFINED."),
        "PIPE" => ("IFCPIPESEGMENT", ".NOTDEFINED."),
        "AIRDUCT" => ("IFCDUCTSEGMENT", ".NOTDEFINED."),
        "ELECBOX" => ("IFCOUTLET", ".NOTDEFINED."),
        "CONDUIT" => ("IFCCABLECARRIERSEGMENT", ".CONDUITSEGMENT."),
        "WALL" => ("IFCWALL", ".STANDARD."),
        "SLAB" => ("IFCSLAB", ".FLOOR."),
        "COLUMN" => ("IFCCOLUMN", ".COLUMN."),
        "BEAM" => ("IFCBEAM", ".BEAM."),
        _ => ("IFCBUILDINGELEMENTPROXY", ".NOTDEFINED."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_numbers() {
        assert_eq!(text("Muro 'A' é\\"), "'Muro ''A'' \\X2\\00E9\\X0\\\\\\'");
        assert_eq!(real(3.0), "3.");
        assert_eq!(real(-0.25), "-0.25");
        assert_eq!(compress(0).len(), 22);
        assert_eq!(compress(u128::MAX), "3$$$$$$$$$$$$$$$$$$$$$");
        assert_ne!(guid_of("a"), guid_of("b"));
        assert_eq!(boolean(true), "IFCBOOLEAN(.T.)");
        assert_eq!((exact(3.5549999999999997), exact(3.0), exact(1e-7), exact(-0.25)), ("3.5549999999999997".into(), "3.".into(), "1.E-7".into(), "-0.25".into()));
        assert_eq!(label("x"), "IFCLABEL('x')");
    }
}
