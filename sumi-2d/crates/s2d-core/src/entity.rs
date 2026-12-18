//! Entidades: lo que toda entidad tiene (`Entity`) y los datos propios de cada género (`EntityKind`).
//!
//! Gambas guarda los datos de una entidad en `P`, `fParam`, `iParam`, `sParam`, `pBlock` y `pData`, con constantes
//! de índice (`ipa…`, `iii…`, `sda…`). Aquí cada género tiene una estructura con campos con nombre; la ranura de
//! la que sale cada campo se anota donde no es obvia, para los lectores de DXF y `.gcd`.
//!
//! Los géneros que sólo existen mientras se construyen (ARC3POINT, RECTANGLE, POLYGON) son herramientas, no
//! entidades: terminan como ARC o LWPOLYLINE. Los registros de estructura de DXF (SEQEND, ENDBLK, VERTEX) viven
//! dentro de su dueño. TEXT se lee como MTEXT: un TEXT de DXF como en Gambas (`cadDxfText`), y el TEXT propio de
//! GambasCAD (`cadText`) también.

use glam::{DVec2, DVec3};

use crate::text::{RichText, TextFrame};
use crate::Handle;

/// Una entidad: los datos que tiene todo género, y los propios.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub handle: Handle,
    /// Nombre de la capa ("0" por defecto)
    pub layer: String,
    /// Índice de color: 0 PorBloque, 1..255, 256 PorCapa
    pub color: i32,
    /// Ancho de línea (`Lineweights`): centésimas de mm, -1 PorCapa, -2 PorBloque, -3 Por defecto
    pub line_width: i32,
    /// Nombre del tipo de línea como lo tiene la tabla LTYPE (mayúsculas); "BYLAYER" y "BYBLOCK" tal cual
    pub line_type: String,
    pub line_type_scale: f64,
    /// En una hoja de papel (código DXF 67)
    pub paper_space: bool,
    pub visible: bool,
    /// Normal del plano de la entidad (DXF 210); (0, 0, 1) para todo lo que se dibuja aquí
    pub extrusion: DVec3,
    pub kind: EntityKind,
}

/// Los datos propios de cada género. Una variante por cada género que se guarda en un archivo.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityKind {
    Line(Line),
    Ray(Ray),
    Point(Point),
    Circle(Circle),
    Arc(Arc),
    Ellipse(Ellipse),
    LwPolyline(LwPolyline),
    Polyline(Polyline),
    Spline(Spline),
    Solid(Solid),
    Face3d(Face3d),
    MText(MText),
    Attdef(Attribute),
    Attrib(Attribute),
    Insert(Insert),
    Dimension(Dimension),
    Leader(Leader),
    MultiLeader(MultiLeader),
    Hatch(Hatch),
    MLine(MLine),
    Image(Image),
    Viewport(Viewport),
    /// ACAD_TABLE: se muestra como el insert de su bloque `*T`, nunca se edita
    Table(Insert),
}

impl EntityKind {
    /// El nombre del género, como el `Gender` de Gambas y el nombre de entidad de DXF.
    pub fn gender(&self) -> &'static str {
        match self {
            EntityKind::Line(_) => "LINE",
            EntityKind::Ray(_) => "RAY",
            EntityKind::Point(_) => "POINT",
            EntityKind::Circle(_) => "CIRCLE",
            EntityKind::Arc(_) => "ARC",
            EntityKind::Ellipse(_) => "ELLIPSE",
            EntityKind::LwPolyline(_) => "LWPOLYLINE",
            EntityKind::Polyline(_) => "POLYLINE",
            EntityKind::Spline(_) => "SPLINE",
            EntityKind::Solid(_) => "SOLID",
            EntityKind::Face3d(_) => "3DFACE",
            EntityKind::MText(_) => "MTEXT",
            EntityKind::Attdef(_) => "ATTDEF",
            EntityKind::Attrib(_) => "ATTRIB",
            EntityKind::Insert(_) => "INSERT",
            EntityKind::Dimension(_) => "DIMENSION",
            EntityKind::Leader(_) => "LEADER",
            EntityKind::MultiLeader(_) => "MULTILEADER",
            EntityKind::Hatch(_) => "HATCH",
            EntityKind::MLine(_) => "MLINE",
            EntityKind::Image(_) => "IMAGE",
            EntityKind::Viewport(_) => "VIEWPORT",
            EntityKind::Table(_) => "ACAD_TABLE",
        }
    }
}

// Una línea entre dos puntos.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub start: DVec3,
    pub end: DVec3,
}

/// Infinita de un lado: desde `base` pasando por `through` (los P[0], P[1] de Gambas).
#[derive(Debug, Clone, PartialEq)]
pub struct Ray {
    pub base: DVec3,
    pub through: DVec3,
}

// Un punto (POINT).
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub at: DVec3,
    /// DXF 39; 1 cuando el archivo no tiene, como Gambas (fParam[0])
    pub thickness: f64,
}

// Un círculo.
#[derive(Debug, Clone, PartialEq)]
pub struct Circle {
    pub center: DVec3,
    pub radius: f64,
}

/// Antihorario desde `start_angle` hasta `end_angle`, como en DXF.
#[derive(Debug, Clone, PartialEq)]
pub struct Arc {
    pub center: DVec3,
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
}

// Una elipse (completa o un arco de elipse), definida por su eje mayor y la razón de ejes.
#[derive(Debug, Clone, PartialEq)]
pub struct Ellipse {
    pub center: DVec3,
    /// Extremo del eje mayor, relativo al centro (DXF 11)
    pub major_axis: DVec3,
    /// Menor / mayor (DXF 40)
    pub ratio: f64,
    /// Parámetros, radianes; 0 y 2π para una elipse entera
    pub start_param: f64,
    pub end_param: f64,
}

/// Un vértice de una LWPOLYLINE: posición, bulge del segmento que empieza aquí, anchos.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LwVertex {
    pub at: DVec2,
    /// tan(¼ del ángulo del arco); 0 = recto, > 0 antihorario
    pub bulge: f64,
    pub start_width: f64,
    pub end_width: f64,
}

// Una polilínea ligera: vértices con bulge para los tramos en arco.
#[derive(Debug, Clone, PartialEq)]
pub struct LwPolyline {
    pub vertices: Vec<LwVertex>,
    pub closed: bool,
    /// Z de cada vértice (DXF 38)
    pub elevation: f64,
    /// DXF 43; 0 = los anchos propios de los vértices
    pub constant_width: f64,
}

/// La POLYLINE vieja con sus registros VERTEX (2D, 3D, malla poliface y malla poligonal).
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    /// DXF 70: 1 cerrada, 8 3D, 16 malla poligonal, 64 malla poliface...
    pub flags: i32,
    /// Z de una polilínea 2D (el 30 de su propio punto)
    pub elevation: f64,
    /// Malla poligonal: vértices en M y N (DXF 71, 72); malla poliface: cantidad de vértices y de caras
    pub mesh_size: [i32; 2],
    pub vertices: Vec<PolyVertex>,
}

impl Polyline {
    pub fn closed(&self) -> bool {
        self.flags & 1 != 0
    }
}

/// Los parámetros de `cadVERTEX`, por sus códigos DXF.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PolyVertex {
    pub at: DVec3,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
    /// DXF 70
    pub flags: i32,
    /// DXF 50, radianes
    pub curve_direction: f64,
    /// Caras de una poliface: DXF 71..74
    pub face: [i32; 4],
}

/// El objeto `SPline` de Gambas (`pBlock`), como lo tiene DXF.
#[derive(Debug, Clone, PartialEq)]
pub struct Spline {
    pub degree: i32,
    /// DXF 70: 1 cerrada, 2 periódica, 4 racional, 8 plana, 16 lineal
    pub flags: i32,
    pub knots: Vec<f64>,
    pub knot_tolerance: f64,
    pub control_points: Vec<DVec3>,
    pub control_tolerance: f64,
    /// Vacío salvo que sea racional
    pub weights: Vec<f64>,
    pub fit_points: Vec<DVec3>,
    pub fit_tolerance: f64,
    pub start_tangent: Option<DVec3>,
    pub end_tangent: Option<DVec3>,
}

impl Spline {
    pub fn closed(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn periodic(&self) -> bool {
        self.flags & 2 != 0
    }

    pub fn rational(&self) -> bool {
        self.flags & 4 != 0
    }
}

/// Triángulo o cuadrilátero relleno, con las esquinas en el orden de DXF (la 3.ª y la 4.ª se cruzan).
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    pub corners: [DVec3; 4],
}

// Una cara 3D: cuatro esquinas, con aristas que pueden ser invisibles.
#[derive(Debug, Clone, PartialEq)]
pub struct Face3d {
    pub corners: [DVec3; 4],
    /// DXF 70: el bit n = arista n invisible
    pub invisible_edges: i32,
}

/// MTEXT: el punto de inserción y el `rtext` de Gambas (sus tramos, ya analizados desde los códigos de formato).
#[derive(Debug, Clone, PartialEq)]
pub struct MText {
    pub at: DVec3,
    pub content: RichText,
}

/// Los campos de un TEXT de DXF, para hacer el MTEXT que se ve igual (`cadDxfText.ToMText`).
pub struct DxfText<'a> {
    pub at: DVec3,
    /// DXF 11, el punto de un texto justificado
    pub align_at: Option<DVec3>,
    pub text: &'a str,
    pub height: f64,
    pub rotation: f64,
    pub style: &'a str,
    pub width_factor: f64,
    pub oblique: f64,
    /// DXF 72: 0 izquierda, 1 centro, 2 derecha, 3 alineado, 4 medio, 5 ajustado (−1 o ausente: izquierda)
    pub h_justify: i32,
    /// DXF 73 (TEXT) o 74 (ATTRIB): 0 línea base, 1 abajo, 2 medio, 3 arriba
    pub v_justify: i32,
}

impl MText {
    /// Una línea de texto simple (sólo códigos `%%`), con su factor de ancho y ángulo oblicuo en cada tramo, y su
    /// justificación como el anclaje. Alineado y Ajustado conservan su segundo punto; se ajustan al acomodarlos.
    pub fn from_dxf_text(d: &DxfText) -> MText {
        let mut t = RichText::new();
        t.height = if d.height > 0.0 { d.height } else { 1.0 };
        t.rotation = d.rotation;
        t.style = if d.style.is_empty() { "standard".into() } else { d.style.to_lowercase() };
        t.load(d.text, true);
        t.scale_chars(if d.width_factor > 0.0 { d.width_factor } else { 1.0 }, d.oblique);
        let h = d.h_justify.max(0);
        let mut v = d.v_justify;
        let Some(second) = d.align_at else {
            // sin segundo punto es simplemente izquierda / línea base
            t.attach_row = 2;
            return MText { at: d.at, content: t };
        };
        t.attach_col = match h {
            1 | 4 => 1,
            2 => 2,
            _ => 0,
        };
        if h == 4 {
            v = 2;
        }
        if h == 3 || h == 5 {
            v = 0;
            t.frame = if h == 3 { TextFrame::Aligned { end: second } } else { TextFrame::Fit { end: second } };
        }
        // el punto de inserción: el segundo punto cuando está justificado, si no el primero
        let mut at = if h == 3 || h == 5 || (h == 0 && v == 0) { d.at } else { second };
        t.attach_row = match v {
            3 => 0,
            2 => 1,
            _ => 2,
        };
        // abajo: el MTEXT se apoya en la línea base, un tercio de la altura sobre el fondo de los descendentes
        if v == 1 {
            let up = t.height / 3.0;
            at.x -= up * t.rotation.sin();
            at.y += up * t.rotation.cos();
        }
        MText { at, content: t }
    }
}

/// ATTDEF y ATTRIB: un texto de una línea (los campos de un TEXT de DXF) con una etiqueta.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub at: DVec3,
    /// DXF 11, usado cuando el texto está justificado
    pub align_at: Option<DVec3>,
    pub text: String,
    pub style: String,
    pub height: f64,
    pub rotation: f64,
    pub width_factor: f64,
    pub oblique: f64,
    /// DXF 72 y 74 / 73 como llegaron (-1 = no está en el archivo)
    pub h_justify: i32,
    pub v_justify: i32,
    /// DXF 71
    pub generation_flags: i32,
    pub tag: String,
    /// Sólo ATTDEF
    pub prompt: String,
    /// DXF 70: 1 invisible, 2 constante, 4 verificar, 8 preestablecido
    pub flags: i32,
}

impl Attribute {
    /// El texto como un MTEXT, para dibujarlo.
    pub fn to_mtext(&self) -> MText {
        MText::from_dxf_text(&DxfText {
            at: self.at,
            align_at: self.align_at,
            text: &self.text,
            height: self.height,
            rotation: self.rotation,
            style: &self.style,
            width_factor: self.width_factor,
            oblique: self.oblique,
            h_justify: self.h_justify,
            v_justify: self.v_justify,
        })
    }
}

// Un INSERT: una copia de un bloque en un punto, con escala y giro (y filas y columnas si es un MINSERT).
#[derive(Debug, Clone, PartialEq)]
pub struct Insert {
    pub block: String,
    pub at: DVec3,
    pub scale: DVec3,
    pub rotation: f64,
    /// ATTRIB (cada uno un `EntityKind::Attrib`)
    pub attribs: Vec<Entity>,
    /// Filas y columnas del MINSERT (1 = ninguna)
    pub columns: i32,
    pub rows: i32,
    pub column_spacing: f64,
    pub row_spacing: f64,
}

/// Todo tipo de DIMENSION. Sus partes visibles se arman en un bloque anónimo (`*D…`), como hace Gambas.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    pub kind: DimensionKind,
    pub style: String,
    /// El bloque anónimo con las líneas, flechas y texto ("" hasta que se arma)
    pub block: String,
    /// El bloque vino con el archivo y se muestra tal cual hasta que se edita la cota; falso: lo arma el programa
    /// (`rdim.regen`)
    pub keep_file_block: bool,
    /// Los puntos DXF por código: `points[i]` es el código `10 + i` (el P[i] de Gambas). Lo que significa cada uno
    /// depende del tipo (lineal: 10 en la línea de cota, 11 el texto, 13 y 14 los puntos medidos).
    pub points: [DVec3; 8],
    /// El `rdim` de Gambas; ángulos en radianes
    pub rotation: f64,
    pub oblique: f64,
    pub measure: f64,
    pub text_rotation: f64,
    pub horizontal_direction: f64,
    /// DXF 40 de las cotas de radio y de diámetro
    pub leader_length: f64,
    /// DXF 40, 41 de ARC_DIMENSION
    pub arc_start: f64,
    pub arc_end: f64,
    /// DXF 40 de LARGE_RADIAL_DIMENSION
    pub jog_angle: f64,
    /// DXF 71, 1..9 (5 = centro medio)
    pub attachment: i32,
    /// "" = la medida; "<>" dentro representa la medida; " " = sin texto
    pub text_override: String,
    /// El usuario puso el texto en el punto 11 (DXF 70 bit 128)
    pub user_text_position: bool,
    /// Una cota ordenada que mide X (DXF 70 bit 64)
    pub ordinate_x: bool,
    /// Sobrescrituras de DIMSTYLE por entidad (XDATA DSTYLE): nombre de la variable → valor como texto
    pub overrides: Vec<(String, String)>,
}

// Los tipos de cota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimensionKind {
    Linear,
    Aligned,
    Angular3Point,
    Radius,
    Diameter,
    Ordinate,
    Arc,
    LargeRadial,
}

// Una guía (LEADER): una línea quebrada con flecha que señala algo, y su anotación.
#[derive(Debug, Clone, PartialEq)]
pub struct Leader {
    pub points: Vec<DVec3>,
    pub style: String,
    pub arrow: bool,
    /// Trayecto spline en vez de segmentos rectos (DXF 72)
    pub spline: bool,
    /// DXF 73: 0 texto, 1 tolerancia, 2 bloque, 3 ninguna
    pub creation: i32,
    /// DXF 74 y 75 (-1 = no está en el archivo)
    pub hook_direction: i32,
    pub hook: i32,
    pub text_height: f64,
    pub text_width: f64,
    /// El MTEXT que anota
    pub annotation: Handle,
}

/// El `MLeader` de Gambas; las flechas, líneas y texto se dibujan a partir de estos datos.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiLeader {
    pub style: String,
    /// El punto de inserción del texto (contexto 12)
    pub text_at: DVec3,
    /// La cadena del MTEXT, con sus códigos de formato ("" = sin texto)
    pub text: String,
    pub text_height: f64,
    /// 1..9 como el 71 del MTEXT
    pub text_attachment: i32,
    pub text_direction: DVec2,
    pub arrow_size: f64,
    pub landing_gap: f64,
    pub dogleg_length: f64,
    pub scale: f64,
    pub has_dogleg: bool,
    pub has_landing: bool,
    /// 0 invisible, 1 recta, 2 spline
    pub leader_type: i32,
    pub branches: Vec<LeaderBranch>,
}

/// Una rama de un MULTILEADER: dónde se une al texto (su descanso) y sus líneas guía.
#[derive(Debug, Clone, PartialEq)]
pub struct LeaderBranch {
    pub connection: DVec3,
    pub dogleg_direction: DVec2,
    pub dogleg_length: f64,
    /// Cada línea guía desde su flecha hacia la conexión (que aquí no se repite)
    pub lines: Vec<Vec<DVec3>>,
}

// Un achurado (HATCH): sus contornos, su patrón y los puntos semilla con que se eligió.
#[derive(Debug, Clone, PartialEq)]
pub struct Hatch {
    pub pattern: String,
    pub solid: bool,
    pub associative: bool,
    pub angle: f64,
    pub scale: f64,
    /// DXF 76: 0 del usuario, 1 predefinido, 2 personalizado
    pub pattern_type: i32,
    /// DXF 75: 0 paridad impar, 1 más externo, 2 ignorar
    pub style: i32,
    pub loops: Vec<HatchLoop>,
    /// Las líneas del patrón, como las da el archivo (DXF 53...)
    pub pattern_lines: Vec<PatternLine>,
    pub seed_points: Vec<DVec2>,
}

// Un contorno de un achurado: una lista de bordes.
#[derive(Debug, Clone, PartialEq)]
pub struct HatchLoop {
    /// DXF 92: 1 externo, 2 polilínea, 16 más externo...
    pub flags: i32,
    pub edges: Vec<HatchEdge>,
    /// Entidades de las que se hizo, cuando es asociativo
    pub sources: Vec<Handle>,
}

// Un borde de un contorno de achurado.
#[derive(Debug, Clone, PartialEq)]
pub enum HatchEdge {
    /// Un contorno de polilínea es un solo borde
    Polyline { vertices: Vec<LwVertex>, closed: bool },
    Line { start: DVec2, end: DVec2 },
    /// Ángulos como los tiene el archivo: un borde horario (`ccw` falso) los tiene espejados, como lo escribe AutoCAD
    Arc { center: DVec2, radius: f64, start_angle: f64, end_angle: f64, ccw: bool },
    Ellipse { center: DVec2, major_axis: DVec2, ratio: f64, start_angle: f64, end_angle: f64, ccw: bool },
    Spline(Spline),
}

/// Una familia de líneas de un patrón de achurado.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternLine {
    pub angle: f64,
    pub base: DVec2,
    pub offset: DVec2,
    /// Largos de los trazos: > 0 se dibuja, < 0 hueco, 0 un punto
    pub dashes: Vec<f64>,
}

// Una multilínea (MLINE): una polilínea que se dibuja con varias líneas paralelas según su estilo.
#[derive(Debug, Clone, PartialEq)]
pub struct MLine {
    pub style: String,
    pub scale: f64,
    /// 0 arriba, 1 cero, 2 abajo
    pub justification: i32,
    /// DXF 71: 1 tiene vértices, 2 cerrada...
    pub flags: i32,
    pub vertices: Vec<MLineVertex>,
}

// Un vértice de una multilínea con su dirección, su inglete y los parámetros de cada elemento.
#[derive(Debug, Clone, PartialEq)]
pub struct MLineVertex {
    pub at: DVec3,
    pub direction: DVec3,
    pub miter: DVec3,
    /// Por elemento: los parámetros de segmento y de relleno (DXF 41, 42) como los da el archivo
    pub element_params: Vec<Vec<f64>>,
    pub fill_params: Vec<Vec<f64>>,
}

// Una imagen (IMAGE) puesta en el dibujo.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub at: DVec3,
    /// El paso de un píxel a lo largo de las filas y columnas de la imagen (DXF 11, 12)
    pub u: DVec3,
    pub v: DVec3,
    pub width_px: i32,
    pub height_px: i32,
    /// El archivo de la imagen (el de su IMAGEDEF), buscado junto al dibujo cuando no está donde dice el archivo
    pub path: String,
    /// DXF 70: 1 visible, 2 se muestra si no está alineada, 8 transparencia
    pub flags: i32,
}

/// Una ventana de una hoja de papel al Modelo. El viewport 1 es el papel mismo.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// DXF 69
    pub id: i32,
    /// Su rectángulo en el papel
    pub min: DVec2,
    pub max: DVec2,
    /// Lo que muestra: papel = modelo × `scale` + `pan`
    pub pan: DVec2,
    pub scale: f64,
    /// DXF 68: 0 apagado, > 0 encendido
    pub status: i32,
    /// DXF 90: 0x20000 = apagado, otros (perspectiva, recorte, rejilla...) como AutoCAD
    pub flags: i32,
    /// Capas congeladas sólo en este viewport, por nombre
    pub frozen_layers: Vec<String>,
}

impl Viewport {
    /// Apagado: la bandera 0x20000; los archivos sin banderas (R12) lo dicen con status 0. AutoCAD escribe status 0
    /// para los viewports de layouts aún no mostrados, que están encendidos: Gambas (`cadViewport.ImportDXF`) los
    /// toma como apagados.
    pub fn visible(&self) -> bool {
        if self.flags != 0 { self.flags & 0x20000 == 0 } else { self.status != 0 }
    }
}
