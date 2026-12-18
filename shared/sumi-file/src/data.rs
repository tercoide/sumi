//! Los datos propios de los elementos BIM (el `Entity.xData` de Gambas, una subclase `EntityData` por tipo en
//! `.src/Smart/Data`).
//!
//! Cada struct de aquí es una de esas clases: los mismos campos, valores por omisión y nombres de archivo, `from_params`
//! es su `FromParams` (las posiciones en `fparam` / `iparam` / `sparam` de los archivos anteriores a la versión 48),
//! `to_json` / `from_json` son `EntityData.ToJson` / `FromJson` (campos en orden alfabético, los textos vacíos no se
//! escriben, un texto que falta se lee como "", los demás campos que faltan quedan en su valor por omisión).

use serde_json::{Map, Value};

/// Cómo se lee y escribe un campo.
pub trait Field: Sized {
    fn from_value(v: &Value) -> Option<Self>;
    fn to_value(&self) -> Option<Value>;
    /// En qué se convierte un campo que falta en `"data"`: "" para un texto, None (conservar el valor por omisión) en los demás casos.
    fn missing() -> Option<Self> {
        None
    }
}

impl Field for String {
    fn from_value(v: &Value) -> Option<Self> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(if *b { "True".into() } else { "False".into() }),
            _ => None,
        }
    }
    fn to_value(&self) -> Option<Value> {
        (!self.is_empty()).then(|| Value::String(self.clone()))
    }
    fn missing() -> Option<Self> {
        Some(String::new())
    }
}

impl Field for f64 {
    fn from_value(v: &Value) -> Option<Self> {
        match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            Value::Bool(b) => Some(if *b { -1.0 } else { 0.0 }),
            _ => None,
        }
    }
    fn to_value(&self) -> Option<Value> {
        Some(number(*self))
    }
}

impl Field for i64 {
    fn from_value(v: &Value) -> Option<Self> {
        match v {
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            Value::String(s) => s.trim().parse().ok(),
            // un bool fijado por nombre se guarda como 1, como en iParam
            Value::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }
    fn to_value(&self) -> Option<Value> {
        Some(Value::from(*self))
    }
}

/// Un decimal como lo escribe Gambas: los enteros sin decimales.
pub fn number(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9.0e15 {
        Value::from(f as i64)
    } else {
        Value::from(f)
    }
}

/// Lo que puede hacer toda clase de datos.
pub trait EntityData: Default + Clone {
    /// Los nombres de sus campos en el archivo, en el orden en que los lista `"data"` (alfabético, como los símbolos de clase de Gambas).
    fn fields() -> Vec<&'static str>;
    /// Cada campo y su clase: 's' texto, 'f' número, 'i' entero; en el orden de `fields()`.
    fn field_kinds() -> Vec<(&'static str, char)>;
    fn from_params(f: &[f64], i: &[i64], s: &[String]) -> Self;
    fn from_json(c: &Map<String, Value>) -> Self;
    fn to_json(&self) -> Map<String, Value>;
    /// Los campos que nombran sus nodos, en orden (`Structure.NodeId`).
    fn node_fields() -> &'static [&'static str] {
        &[]
    }
    /// Lo que la copia de un piso repetido no toma de su original (`designer.UpdateCopy`).
    fn own_fields() -> &'static [&'static str] {
        &[]
    }
}

macro_rules! entity_data {
    (
        $(#[$doc:meta])*
        $name:ident {
            $( $field:ident : $ty:ty = $default:expr, $key:literal $(, $slot:ident $pos:literal)? ; )*
        }
        $(nodes: [$($node:literal),*];)?
        $(own: [$($own:literal),*];)?
        $(after_params: |$d:ident, $pf:ident, $pi:ident, $ps:ident| $fix:block)?
    ) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $( pub $field: $ty, )*
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $( $field: $default, )* }
            }
        }

        impl EntityData for $name {
            fn fields() -> Vec<&'static str> {
                let mut v = vec![$($key),*];
                v.sort_unstable_by_key(|k| k.to_lowercase());
                v
            }

            fn field_kinds() -> Vec<(&'static str, char)> {
                let mut v = vec![$(($key, match stringify!($ty) { "String" => 's', "f64" => 'f', _ => 'i' })),*];
                v.sort_unstable_by_key(|k| k.0.to_lowercase());
                v
            }

            #[allow(unused_variables)]
            fn from_params(f: &[f64], i: &[i64], s: &[String]) -> Self {
                #[allow(unused_mut)]
                let mut d = Self::default();
                $( $( if let Some(v) = entity_data!(@param $slot $pos, f, i, s) { d.$field = v; } )? )*
                $( { let ($d, $pf, $pi, $ps) = (&mut d, f, i, s); $fix } )?
                d
            }

            fn from_json(c: &Map<String, Value>) -> Self {
                let mut d = Self::default();
                $(
                    match c.get($key).filter(|v| !v.is_null()).and_then(<$ty as Field>::from_value) {
                        Some(v) => d.$field = v,
                        None => if c.get($key).is_none_or(Value::is_null) {
                            if let Some(v) = <$ty as Field>::missing() { d.$field = v; }
                        },
                    }
                )*
                d
            }

            fn to_json(&self) -> Map<String, Value> {
                let mut pairs: Vec<(&str, Value)> = Vec::new();
                $( if let Some(v) = Field::to_value(&self.$field) { pairs.push(($key, v)); } )*
                pairs.sort_by_key(|(k, _)| k.to_lowercase());
                pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
            }

            $( fn node_fields() -> &'static [&'static str] { &[$($node),*] } )?
            $( fn own_fields() -> &'static [&'static str] { &[$($own),*] } )?
        }
    };
    (@param s $pos:literal, $f:ident, $i:ident, $s:ident) => { $s.get($pos).cloned() };
    (@param f $pos:literal, $f:ident, $i:ident, $s:ident) => { $f.get($pos).copied() };
    (@param i $pos:literal, $f:ident, $i:ident, $s:ident) => { $i.get($pos).copied() };
}

fn s(v: &str) -> String {
    v.to_string()
}

entity_data! {
    /// WALL (`WallData`)
    WallData {
        type_name: String = String::new(), "TypeName", s 0;
        under: String = String::new(), "Under", s 1;
        over: String = String::new(), "Over", s 2;
        start: String = String::new(), "Start", s 3;
        end_at: String = String::new(), "EndAt", s 4;
        sign: String = String::new(), "Sign", s 5;
        openings: String = String::new(), "Openings", s 6;
        exterior: String = s("interior"), "Exterior", s 7;
        height: f64 = 0.0, "Height", f 0;
    }
    own: ["Under", "Over", "Start", "EndAt", "Sign"];
}

entity_data! {
    /// COLUMN y BEAM (`MemberData`); `Material` es propio (versión 49: una sección es sólo geometría)
    MemberData {
        section: String = String::new(), "Section", s 0;
        material: String = String::new(), "Material";
        node_i: String = String::new(), "NodeI", s 1;
        node_j: String = String::new(), "NodeJ", s 2;
        rotation: f64 = 0.0, "Rotation", f 0;
        flip: i64 = 0, "Flip", i 0;
        release_i: i64 = 0, "ReleaseI", i 1;
        release_j: i64 = 0, "ReleaseJ", i 2;
        hang: i64 = 1, "Hang", i 3;
    }
    nodes: ["NodeI", "NodeJ"];
    // una columna no tiene voladizo
    after_params: |d, _f, i, _s| { if i.len() <= 3 { d.hang = 0; } }
}

entity_data! {
    /// SLAB (`SlabData`)
    SlabData {
        material: String = s("H21"), "Material", s 0;
        node1: String = String::new(), "Node1", s 1;
        node2: String = String::new(), "Node2", s 2;
        node3: String = String::new(), "Node3", s 3;
        node4: String = String::new(), "Node4", s 4;
        floor_type: String = String::new(), "FloorType", s 5;
        sign: String = String::new(), "Sign", s 6;
        destination: String = String::new(), "Destination", s 7;
        ducts: String = String::new(), "Ducts", s 8;
        thickness: f64 = 0.12, "Thickness", f 0;
        grid: f64 = 0.5, "Grid", f 1;
        g: f64 = 0.0, "G", f 2;
        p: f64 = 0.0, "P", f 3;
        lightened: f64 = 1.0, "Lightened", f 4;
        hang: i64 = 1, "Hang", i 0;
        show_grid: i64 = 1, "ShowGrid", i 1;
    }
    nodes: ["Node1", "Node2", "Node3", "Node4"];
    own: ["Sign", "Ducts"];
}

entity_data! {
    /// NODE (`NodeData`): restricciones ux..rz como las rX..rmZ de Estru3D
    NodeData {
        level: String = String::new(), "Level", s 0;
        label: String = String::new(), "Label", s 1;
        ux: i64 = 0, "Ux", i 0;
        uy: i64 = 0, "Uy", i 1;
        uz: i64 = 0, "Uz", i 2;
        rx: i64 = 0, "Rx", i 3;
        ry: i64 = 0, "Ry", i 4;
        rz: i64 = 0, "Rz", i 5;
    }
}

impl NodeData {
    pub fn restraints(&self) -> [i64; 6] {
        [self.ux, self.uy, self.uz, self.rx, self.ry, self.rz]
    }

    pub fn set_restraints(&mut self, r: [i64; 6]) {
        [self.ux, self.uy, self.uz, self.rx, self.ry, self.rz] = r;
    }
}

entity_data! {
    /// FOOTING (`FootingData`)
    FootingData {
        material: String = s("H21"), "Material", s 0;
        node: String = String::new(), "Node", s 1;
        b: f64 = 1.0, "B", f 0;
        l: f64 = 1.0, "L", f 1;
        h: f64 = 0.4, "H", f 2;
        k: f64 = 0.0, "K", f 3;
        dx: f64 = 0.0, "Dx", f 4;
        dz: f64 = 0.0, "Dz", f 5;
        rotation: f64 = 0.0, "Rotation", f 6;
        depth: f64 = 0.0, "Depth", f 7;
    }
    nodes: ["Node"];
}

entity_data! {
    /// PLUMBFIX (`PlumbFixData`): artefactos sanitarios, equipos y unidades de climatización
    PlumbFixData {
        kind: String = s("toilet"), "Kind", s 0;
        wall: String = String::new(), "Wall", s 1;
        side: String = s("A"), "Side", s 2;
        area: String = String::new(), "Area", s 3;
        label: String = String::new(), "Label", s 4;
        sign: String = String::new(), "Sign", s 5;
        problem: String = String::new(), "Problem", s 6;
        outdoor: String = String::new(), "Outdoor", s 7;
        along: f64 = 0.0, "Along", f 0;
        rotation: f64 = 0.0, "Rotation", f 1;
        width: f64 = 0.0, "Width", f 2;
        depth: f64 = 0.0, "Depth", f 3;
        height: f64 = 0.0, "Height", f 4;
        liters: f64 = 0.0, "Liters", f 5;
        x: f64 = 0.0, "X", f 6;
        y: f64 = 0.0, "Y", f 7;
        z: f64 = 0.0, "Z", f 8;
        lift: f64 = 0.0, "Lift", f 9;
        base: f64 = 0.0, "Base", f 10;
        power: f64 = 0.0, "Power", f 11;
        cooling: f64 = 0.0, "Cooling", f 12;
        heating: f64 = 0.0, "Heating", f 13;
        phases: i64 = 1, "Phases", i 0;
    }
    own: ["X", "Y", "Z", "Base"];
}

entity_data! {
    /// DUCT (`DuctData`): un conducto vertical para cañerías, cables o aire; `usage` es el `Usage` del archivo (`use` en las propiedades)
    DuctData {
        bottom: String = String::new(), "Bottom", s 0;
        top: String = String::new(), "Top", s 1;
        label: String = String::new(), "Label", s 2;
        problem: String = String::new(), "Problem", s 3;
        usage: String = s("plumbing"), "Usage", s 4;
        width: f64 = 0.6, "Width", f 0;
        depth: f64 = 0.4, "Depth", f 1;
        rotation: f64 = 0.0, "Rotation", f 2;
        accesses: i64 = 0, "Accesses", i 0;
    }
    after_params: |d, _f, _i, _s| { if d.usage.is_empty() { d.usage = s("plumbing"); } }
}

entity_data! {
    /// PIPE (`PipeData`)
    PipeData {
        system: String = s("cold"), "System", s 0;
        from_id: String = String::new(), "FromId", s 1;
        to_id: String = String::new(), "ToId", s 2;
        way: String = String::new(), "Way", s 3;
        problem: String = String::new(), "Problem", s 4;
        diameter: f64 = 0.0, "Diameter", f 0;
        length: f64 = 0.0, "Length", f 1;
        auto: i64 = 0, "Auto", i 0;
        elbows: i64 = 0, "Elbows", i 1;
    }
}

entity_data! {
    /// AIRDUCT (`AirDuctData`)
    AirDuctData {
        shape: String = s("rect"), "Shape", s 0;
        system: String = s("supply"), "System", s 1;
        from_id: String = String::new(), "FromId", s 2;
        to_id: String = String::new(), "ToId", s 3;
        label: String = String::new(), "Label", s 4;
        cuts: String = String::new(), "Cuts", s 5;
        problem: String = String::new(), "Problem", s 6;
        width: f64 = 0.3, "Width", f 0;
        height: f64 = 0.2, "Height", f 1;
        length: f64 = 0.0, "Length", f 2;
        area: f64 = 0.0, "Area", f 3;
        elbows: i64 = 0, "Elbows", i 0;
    }
}

entity_data! {
    /// ELECBOX (`ElecBoxData`): cajas y dispositivos de fuerza y corrientes débiles
    ElecBoxData {
        kind: String = s("outlet"), "Kind", s 0;
        host: String = String::new(), "Host", s 1;
        side: String = s("A"), "Side", s 2;
        area: String = String::new(), "Area", s 3;
        label: String = String::new(), "Label", s 4;
        sign: String = String::new(), "Sign", s 5;
        problem: String = String::new(), "Problem", s 6;
        system: String = s("power"), "System", s 7;
        device: String = String::new(), "Device", s 8;
        along: f64 = 0.0, "Along", f 0;
        height: f64 = 0.0, "Height", f 1;
        width: f64 = 0.0, "Width", f 2;
        tall: f64 = 0.0, "Tall", f 3;
        depth: f64 = 0.0, "Depth", f 4;
        x: f64 = 0.0, "X", f 5;
        y: f64 = 0.0, "Y", f 6;
        z: f64 = 0.0, "Z", f 7;
        rotation: f64 = 0.0, "Rotation", f 8;
        power: f64 = 0.0, "Power", f 9;
        phases: i64 = 1, "Phases", i 0;
    }
    own: ["X", "Y", "Z", "Rotation"];
}

entity_data! {
    /// CONDUIT (`ConduitData`): entre cajas, o una línea de climatización entre unidades
    ConduitData {
        tube: String = s("pvc"), "Tube", s 0;
        from_id: String = String::new(), "FromId", s 1;
        to_id: String = String::new(), "ToId", s 2;
        problem: String = String::new(), "Problem", s 3;
        system: String = s("power"), "System", s 4;
        wires: String = String::new(), "Wires", s 5;
        diameter: f64 = 20.0, "Diameter", f 0;
        length: f64 = 0.0, "Length", f 1;
        fill: f64 = 0.0, "Fill", f 2;
        auto: i64 = 0, "Auto", i 0;
        curves: i64 = 0, "Curves", i 1;
        connectors: i64 = 0, "Connectors", i 2;
        couplings: i64 = 0, "Couplings", i 3;
    }
    own: ["Fill", "Wires"];
}

entity_data! {
    /// STAIR (`StairData`)
    StairData {
        material: String = s("H21"), "Material", s 0;
        shape: String = s("straight"), "Shape", s 1;
        bottom: String = String::new(), "Bottom", s 2;
        top: String = String::new(), "Top", s 3;
        turn: String = s("right"), "Turn", s 4;
        problem: String = String::new(), "Problem", s 5;
        label: String = String::new(), "Label", s 6;
        width: f64 = 1.2, "Width", f 0;
        tread: f64 = 0.0, "Tread", f 1;
        waist: f64 = 0.15, "Waist", f 2;
        landing: f64 = 0.0, "Landing", f 3;
        gap: f64 = 0.1, "Gap", f 4;
        rotation: f64 = 0.0, "Rotation", f 5;
        radius: f64 = 0.2, "Radius", f 6;
        sweep: f64 = 0.0, "Sweep", f 7;
        g: f64 = 1.0, "G", f 8;
        p: f64 = 4.0, "P", f 9;
        height: f64 = 0.0, "Height", f 10;
        riser: f64 = 0.0, "Riser", f 11;
        blondel: f64 = 0.0, "Blondel", f 12;
        headroom: f64 = 0.0, "Headroom", f 13;
        risers: i64 = 0, "Risers", i 0;
        split: i64 = 0, "Split", i 1;
        count: i64 = 0, "Count", i 2;
        // la contrahuella y huella propias del usuario, no las de Gambas (0 = desde los niveles y 2R + H = 0,63 de Blondel)
        riser_set: f64 = 0.0, "RiserSet";
        tread_set: f64 = 0.0, "TreadSet";
    }
}

entity_data! {
    /// LIFT (`LiftData`)
    LiftData {
        bottom: String = String::new(), "Bottom", s 0;
        top: String = String::new(), "Top", s 1;
        machine: String = s("mrl"), "Machine", s 2;
        label: String = String::new(), "Label", s 3;
        problem: String = String::new(), "Problem", s 4;
        material: String = s("H21"), "Material", s 5;
        width: f64 = 1.6, "Width", f 0;
        depth: f64 = 1.8, "Depth", f 1;
        wall: f64 = 0.2, "Wall", f 2;
        rotation: f64 = 0.0, "Rotation", f 3;
        pit: f64 = 1.4, "Pit", f 4;
        overhead: f64 = 3.6, "Overhead", f 5;
        door_width: f64 = 0.9, "DoorWidth", f 6;
        door_height: f64 = 2.1, "DoorHeight", f 7;
        car_width: f64 = 1.1, "CarWidth", f 8;
        car_depth: f64 = 1.4, "CarDepth", f 9;
        power: f64 = 7500.0, "Power", f 10;
        foot_b: f64 = 0.8, "FootB", f 11;
        foot_h: f64 = 0.5, "FootH", f 12;
        k: f64 = 0.0, "K", f 13;
        persons: i64 = 8, "Persons", i 0;
        phases: i64 = 3, "Phases", i 1;
        stops: i64 = 0, "Stops", i 2;
    }
}

entity_data! {
    /// SHEARWALL (`ShearWallData`)
    ShearWallData {
        material: String = s("H21"), "Material", s 0;
        level: String = String::new(), "Level", s 1;
        openings: String = s("none"), "Openings", s 2;
        lift: String = String::new(), "Lift", s 3;
        problem: String = String::new(), "Problem", s 4;
        label: String = String::new(), "Label", s 5;
        thickness: f64 = 0.2, "Thickness", f 0;
        below: f64 = 0.0, "Below", f 1;
        above: f64 = 0.0, "Above", f 2;
        height: f64 = 0.0, "Height", f 3;
        length: f64 = 0.0, "Length", f 4;
    }
}

entity_data! {
    /// STRIPFOOTING (`StripFootingData`)
    StripFootingData {
        material: String = s("H21"), "Material", s 0;
        wall: String = String::new(), "Wall", s 1;
        lift: String = String::new(), "Lift", s 2;
        problem: String = String::new(), "Problem", s 3;
        b: f64 = 0.6, "B", f 0;
        h: f64 = 0.4, "H", f 1;
        k: f64 = 0.0, "K", f 2;
        ext: f64 = 0.2, "Ext", f 3;
        length: f64 = 0.0, "Length", f 4;
    }
}

entity_data! {
    /// TERRAIN (`TerrainData`)
    TerrainData {
        plot: String = s("none"), "Plot", s 0;
        platform: f64 = 0.0, "Platform", f 0;
        margin: f64 = 0.3, "Margin", f 1;
        site_margin: f64 = 1.0, "SiteMargin", f 2;
        contour: f64 = 0.5, "Contour", f 3;
        swell: f64 = 1.5, "Swell", f 4;
        auto: i64 = 1, "Auto", i 0;
        points: i64 = 0, "Points", i 1;
    }
}

/// Los datos de un elemento, según su clase.
#[derive(Debug, Clone, PartialEq)]
pub enum ElementData {
    Wall(WallData),
    Member(MemberData),
    Slab(SlabData),
    Node(NodeData),
    Footing(FootingData),
    PlumbFix(PlumbFixData),
    Duct(DuctData),
    Pipe(PipeData),
    AirDuct(AirDuctData),
    ElecBox(ElecBoxData),
    Conduit(ConduitData),
    Stair(StairData),
    Lift(LiftData),
    ShearWall(ShearWallData),
    StripFooting(StripFootingData),
    Terrain(TerrainData),
}

macro_rules! dispatch {
    ($gender:expr, |$t:ident, $wrap:ident| $body:expr) => {
        match $gender {
            "WALL" => {
                type $t = WallData;
                let $wrap = ElementData::Wall;
                Some($body)
            }
            "COLUMN" | "BEAM" => {
                type $t = MemberData;
                let $wrap = ElementData::Member;
                Some($body)
            }
            "SLAB" => {
                type $t = SlabData;
                let $wrap = ElementData::Slab;
                Some($body)
            }
            "NODE" => {
                type $t = NodeData;
                let $wrap = ElementData::Node;
                Some($body)
            }
            "FOOTING" => {
                type $t = FootingData;
                let $wrap = ElementData::Footing;
                Some($body)
            }
            "PLUMBFIX" => {
                type $t = PlumbFixData;
                let $wrap = ElementData::PlumbFix;
                Some($body)
            }
            "DUCT" => {
                type $t = DuctData;
                let $wrap = ElementData::Duct;
                Some($body)
            }
            "PIPE" => {
                type $t = PipeData;
                let $wrap = ElementData::Pipe;
                Some($body)
            }
            "AIRDUCT" => {
                type $t = AirDuctData;
                let $wrap = ElementData::AirDuct;
                Some($body)
            }
            "ELECBOX" => {
                type $t = ElecBoxData;
                let $wrap = ElementData::ElecBox;
                Some($body)
            }
            "CONDUIT" => {
                type $t = ConduitData;
                let $wrap = ElementData::Conduit;
                Some($body)
            }
            "STAIR" => {
                type $t = StairData;
                let $wrap = ElementData::Stair;
                Some($body)
            }
            "LIFT" => {
                type $t = LiftData;
                let $wrap = ElementData::Lift;
                Some($body)
            }
            "SHEARWALL" => {
                type $t = ShearWallData;
                let $wrap = ElementData::ShearWall;
                Some($body)
            }
            "STRIPFOOTING" => {
                type $t = StripFootingData;
                let $wrap = ElementData::StripFooting;
                Some($body)
            }
            "TERRAIN" => {
                type $t = TerrainData;
                let $wrap = ElementData::Terrain;
                Some($body)
            }
            _ => None,
        }
    };
}

impl ElementData {
    /// `EntityBase.NewData`: las clases que tienen datos (las demás conservan sus arreglos).
    pub fn has_data(gender: &str) -> bool {
        dispatch!(gender, |_T, _w| ()).is_some()
    }

    /// Los campos de los datos de una clase y sus tipos (ver [`EntityData::field_kinds`]).
    pub fn field_kinds(gender: &str) -> Option<Vec<(&'static str, char)>> {
        dispatch!(gender, |T, _w| T::field_kinds())
    }

    pub fn new(gender: &str) -> Option<Self> {
        dispatch!(gender, |T, w| w(T::default()))
    }

    /// Los campos que nombran los nodos de una clase (`NodeFields`): los dos de un miembro, los cuatro de una losa, el de una zapata.
    pub fn node_fields(gender: &str) -> &'static [&'static str] {
        dispatch!(gender, |T, _w| T::node_fields()).unwrap_or(&[])
    }

    /// Lo que la copia de un piso repetido conserva como propio (`OwnFields`): dónde está, su base...
    pub fn own_fields(gender: &str) -> &'static [&'static str] {
        dispatch!(gender, |T, _w| T::own_fields()).unwrap_or(&[])
    }

    pub fn from_params(gender: &str, f: &[f64], i: &[i64], s: &[String]) -> Option<Self> {
        dispatch!(gender, |T, w| w(T::from_params(f, i, s)))
    }

    pub fn from_json(gender: &str, c: &Map<String, Value>) -> Option<Self> {
        dispatch!(gender, |T, w| w(T::from_json(c)))
    }

    pub fn to_json(&self) -> Map<String, Value> {
        match self {
            Self::Wall(d) => d.to_json(),
            Self::Member(d) => d.to_json(),
            Self::Slab(d) => d.to_json(),
            Self::Node(d) => d.to_json(),
            Self::Footing(d) => d.to_json(),
            Self::PlumbFix(d) => d.to_json(),
            Self::Duct(d) => d.to_json(),
            Self::Pipe(d) => d.to_json(),
            Self::AirDuct(d) => d.to_json(),
            Self::ElecBox(d) => d.to_json(),
            Self::Conduit(d) => d.to_json(),
            Self::Stair(d) => d.to_json(),
            Self::Lift(d) => d.to_json(),
            Self::ShearWall(d) => d.to_json(),
            Self::StripFooting(d) => d.to_json(),
            Self::Terrain(d) => d.to_json(),
        }
    }
}
