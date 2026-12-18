//! Las tablas del DXF: capas, tipos de línea, estilos de texto, estilos de cota, estilos de multilínea.
//! Las tablas que el programa no usa (VIEW, UCS, APPID, VPORT) se guardan en bruto en `Drawing`.

use crate::Handle;

// Una capa. `visible` falso es "apagada"; congelada y bloqueada son aparte.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub handle: Handle,
    pub name: String,
    pub color: i32,
    pub line_type: String,
    pub line_width: i32,
    /// Apagada (un color negativo en DXF)
    pub visible: bool,
    pub frozen: bool,
    pub locked: bool,
    pub printable: bool,
}

// Un tipo de línea: la secuencia de trazos y huecos (con textos o formas opcionales dentro).
#[derive(Debug, Clone, PartialEq)]
pub struct LineType {
    pub handle: Handle,
    pub name: String,
    pub description: String,
    pub flags: i32,
    /// Trazos: > 0 se dibuja, < 0 hueco, 0 un punto; vacío = continua
    pub dashes: Vec<f64>,
    /// Texto o forma dentro de un trazo, por trazo (None = simple)
    pub shapes: Vec<Option<LineTypeShape>>,
}

/// Un texto o forma dibujado dentro del trazo de un tipo de línea (DXF 74, 75, 340, 46, 50, 44, 45, 9).
#[derive(Debug, Clone, PartialEq)]
pub struct LineTypeShape {
    pub kind: i32,
    pub shape_number: i32,
    pub style: Handle,
    pub text: String,
    pub scale: f64,
    pub rotation: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

// Un estilo de texto: la fuente y cómo se estira o inclina.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub handle: Handle,
    pub name: String,
    /// Archivo de la fuente (DXF 3) y fuente grande (4)
    pub font_file: String,
    pub big_font: String,
    /// La familia de fuente a usar (XDATA o hallada a partir del archivo)
    pub font_name: String,
    /// 0 = no fija
    pub fixed_height: f64,
    pub last_height: f64,
    pub width_factor: f64,
    pub oblique: f64,
    pub flags: i32,
    /// DXF 71: 2 al revés (de atrás hacia adelante), 4 boca abajo
    pub generation: i32,
    pub bold: bool,
    pub italic: bool,
}

/// El valor de una variable de cota, para acceder por nombre o por código DXF (sobrescrituras, el diálogo, los
/// archivos).
#[derive(Debug, Clone, PartialEq)]
pub enum DimValue {
    Int(i32),
    Float(f64),
    Text(String),
}

/// Declara una sola vez las variables de cota: el campo, su código DXF y su valor por defecto (los de GambasCAD, ISO).
/// Los indicadores siguen siendo `i32` como en Gambas (0 / 1).
macro_rules! dim_vars {
    ($($field:ident : $ty:ident = $default:expr, $code:expr;)*) => {
        /// Un estilo de cota: las variables DIMxxx que usa GambasCAD, con el nombre de DXF (en minúsculas).
        #[derive(Debug, Clone, PartialEq)]
        pub struct DimStyle {
            pub handle: Handle,
            pub name: String,
            pub flags: i32,
            $(pub $field: dim_vars!(@ty $ty),)*
        }

        impl Default for DimStyle {
            fn default() -> Self {
                DimStyle { handle: Handle(0), name: String::new(), flags: 0, $($field: dim_vars!(@val $ty $default),)* }
            }
        }

        impl DimStyle {
            /// Las variables en el orden en que se escriben en la tabla DIMSTYLE: (nombre, código DXF).
            pub const VARS: &'static [(&'static str, i32)] = &[$((stringify!($field), $code),)*];

            /// El valor de una variable por su nombre (None si no existe).
            pub fn get(&self, name: &str) -> Option<DimValue> {
                match name.to_ascii_lowercase().as_str() {
                    $(stringify!($field) => Some(dim_vars!(@get $ty self.$field)),)*
                    _ => None,
                }
            }

            /// Fija una variable desde su texto (como llega en un archivo). Falso si el nombre se desconoce o el
            /// valor no se puede leer.
            pub fn set_text(&mut self, name: &str, value: &str) -> bool {
                match name.to_ascii_lowercase().as_str() {
                    $(stringify!($field) => dim_vars!(@set $ty self.$field, value),)*
                    _ => false,
                }
            }
        }
    };
    (@ty int) => { i32 };
    (@ty float) => { f64 };
    (@ty text) => { String };
    (@val int $d:expr) => { $d };
    (@val float $d:expr) => { $d };
    (@val text $d:expr) => { String::from($d) };
    (@get int $f:expr) => { DimValue::Int($f) };
    (@get float $f:expr) => { DimValue::Float($f) };
    (@get text $f:expr) => { DimValue::Text($f.clone()) };
    // los enteros llegan como "1" o "1.0" (Gambas: CInt(CFloat(...)))
    (@set int $f:expr, $v:expr) => { match $v.trim().parse::<f64>() { Ok(x) => { $f = x as i32; true } Err(_) => false } };
    (@set float $f:expr, $v:expr) => { match $v.trim().parse::<f64>() { Ok(x) => { $f = x; true } Err(_) => false } };
    (@set text $f:expr, $v:expr) => { { $f = $v.to_string(); true } };
}

// Las variables de cota con su tipo, valor por defecto y código DXF.
dim_vars! {
    dimpost: text = "", 3;
    dimapost: text = "", 4;
    dimblk: text = "", 5;
    dimblk1: text = "", 6;
    dimblk2: text = "", 7;
    dimscale: float = 1.0, 40;
    dimasz: float = 2.5, 41;
    dimexo: float = 0.625, 42;
    dimdli: float = 3.75, 43;
    dimexe: float = 1.25, 44;
    dimrnd: float = 0.0, 45;
    dimdle: float = 0.0, 46;
    dimtp: float = 0.0, 47;
    dimtm: float = 0.0, 48;
    dimtxt: float = 2.5, 140;
    dimcen: float = 2.5, 141;
    dimtsz: float = 0.0, 142;
    dimaltf: float = 25.4, 143;
    dimlfac: float = 1.0, 144;
    dimtvp: float = 0.0, 145;
    dimtfac: float = 1.0, 146;
    dimgap: float = 0.625, 147;
    dimaltrnd: float = 0.0, 148;
    dimtol: int = 0, 71;
    dimlim: int = 0, 72;
    dimtih: int = 0, 73;
    dimtoh: int = 0, 74;
    dimse1: int = 0, 75;
    dimse2: int = 0, 76;
    dimtad: int = 1, 77;
    dimzin: int = 8, 78;
    dimazin: int = 0, 79;
    dimalt: int = 0, 170;
    dimaltd: int = 2, 171;
    dimtofl: int = 0, 172;
    dimsah: int = 0, 173;
    dimtix: int = 0, 174;
    dimsoxd: int = 0, 175;
    dimclrd: int = 0, 176;
    dimclre: int = 0, 177;
    dimclrt: int = 0, 178;
    dimadec: int = 0, 179;
    dimunit: int = 2, 270;
    dimdec: int = 2, 271;
    dimtdec: int = 2, 272;
    dimaltu: int = 2, 273;
    dimalttd: int = 2, 274;
    dimaunit: int = 0, 275;
    dimfrac: int = 0, 276;
    dimlunit: int = 2, 277;
    dimdsep: int = 46, 278;
    dimtmove: int = 0, 279;
    dimjust: int = 0, 280;
    dimsd1: int = 0, 281;
    dimsd2: int = 0, 282;
    dimtolj: int = 1, 283;
    dimtzin: int = 0, 284;
    dimaltz: int = 0, 285;
    dimalttz: int = 0, 286;
    dimfit: int = 3, 287;
    dimupt: int = 0, 288;
    dimatfit: int = 3, 289;
    dimlwd: int = -2, 371;
    dimlwe: int = -2, 372;
    // código 0: en el archivo van por un handle (340, 341), no por un código simple
    dimtxsty: text = "standard", 0;
    dimldrblk: text = "", 0;
}

impl DimStyle {
    /// El nombre de la variable de un código DXF ("" si GambasCAD no la usa).
    pub fn var_for_code(code: i32) -> &'static str {
        if code == 0 {
            return "";
        }
        Self::VARS.iter().find(|(_, c)| *c == code).map_or("", |(n, _)| n)
    }

    /// Lo que tiene un estilo leído de un DXF donde el registro omite un código: los valores de referencia del DXF
    /// (acad.dwt, pulgadas), no los ISO de GambasCAD. ODA y AutoCAD no escriben los valores iguales a éstos
    /// (`SetDxfDefaults`).
    pub fn set_dxf_defaults(&mut self) {
        self.dimasz = 0.18;
        self.dimcen = 0.09;
        self.dimdli = 0.38;
        self.dimexe = 0.18;
        self.dimexo = 0.0625;
        self.dimgap = 0.09;
        self.dimtxt = 0.18;
        self.dimtad = 0;
        self.dimtih = 1;
        self.dimtoh = 1;
        self.dimdec = 4;
        self.dimtdec = 4;
        self.dimzin = 0;
    }

    /// Las variables que difieren de `base`, como texto, para guardarlas como sobrescrituras de una cota
    /// (`Differences`).
    pub fn differences(&self, base: &DimStyle) -> Vec<(String, String)> {
        Self::VARS
            .iter()
            .filter_map(|(name, _)| {
                let (mine, theirs) = (self.get(name)?, base.get(name)?);
                (mine != theirs).then(|| {
                    let text = match mine {
                        DimValue::Int(i) => i.to_string(),
                        DimValue::Float(f) => f.to_string(),
                        DimValue::Text(t) => t,
                    };
                    (name.to_string(), text)
                })
            })
            .collect()
    }

    /// Los marcadores que un estilo puede elegir, con sus nombres para la gente (`MarkerList`); "" es el cerrado
    /// relleno.
    pub const MARKERS: [(&'static str, &'static str); 16] = [
        ("", "Closed filled"),
        ("_CLOSEDBLANK", "Closed blank"),
        ("_CLOSED", "Closed"),
        ("_OPEN", "Open"),
        ("_OPEN30", "Open 30°"),
        ("_OPEN90", "Right angle"),
        ("_OBLIQUE", "Oblique (tick)"),
        ("_ARCHTICK", "Architectural tick"),
        ("_DOT", "Dot"),
        ("_DOTSMALL", "Dot small"),
        ("_DOTBLANK", "Dot blank"),
        ("_ORIGIN", "Origin indicator"),
        ("_BOXFILLED", "Box filled"),
        ("_BOXBLANK", "Box blank"),
        ("_INTEGRAL", "Integral"),
        ("_NONE", "None"),
    ];

    /// El marcador del extremo 1 o 2 (`Marker`): marcas oblicuas cuando DIMTSZ > 0, si no DIMBLK, o DIMBLK1 / DIMBLK2.
    pub fn marker(&self, end: i32) -> String {
        if self.dimtsz > 0.0 {
            return "_OBLIQUE".into();
        }
        if self.dimsah != 0 {
            return if end == 1 { self.dimblk1.clone() } else { self.dimblk2.clone() };
        }
        self.dimblk.clone()
    }

    /// Nombres de flechas en mayúsculas, "" para la cerrada rellena; un bloque del usuario conserva su nombre
    /// (`NormalizeMarker`).
    pub fn normalize_marker(name: &str) -> String {
        let upper = name.trim().to_uppercase();
        if upper == "_CLOSEDFILLED" || upper == "CLOSEDFILLED" {
            return String::new();
        }
        if upper.starts_with('_') {
            return upper;
        }
        // los nombres viejos de GambasCAD
        if upper == "OBLIQUE" {
            return "_OBLIQUE".into();
        }
        name.trim().to_string()
    }
}

// Un estilo de multilínea: sus líneas (elementos) con su desplazamiento, color y tipo, y cómo se rematan.
#[derive(Debug, Clone, PartialEq)]
pub struct MLineStyle {
    pub handle: Handle,
    pub name: String,
    pub description: String,
    pub fill_on: bool,
    pub fill_color: i32,
    pub show_miters: bool,
    pub start_square_cap: bool,
    pub start_inner_arc: bool,
    pub start_round: bool,
    pub end_square_cap: bool,
    pub end_inner_arc: bool,
    pub end_round: bool,
    pub start_angle: f64,
    pub end_angle: f64,
    pub elements: Vec<MLineElement>,
}

// Una línea de un estilo de multilínea.
#[derive(Debug, Clone, PartialEq)]
pub struct MLineElement {
    pub offset: f64,
    pub color: i32,
    pub line_type: String,
}
