//! El dibujo: tablas, bloques, hojas (el Modelo y los papeles) y ajustes.
//!
//! Las entidades viven en el bloque que las contiene, en orden de dibujo, y se encuentran por handle. El Modelo y
//! cada hoja de papel tienen su propio bloque (`*Model_Space`, `*Paper_Space…`), como en DXF y Gambas.

use glam::DVec3;
use indexmap::IndexMap;

use crate::entity::{Entity, EntityKind};
use crate::tables::{DimStyle, Layer, LineType, MLineStyle, TextStyle};
use crate::{Handle, RawRecord};

// El dibujo entero. Es el único dueño de todo lo que contiene.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub settings: Settings,
    /// Por nombre, en el orden del archivo
    pub layers: IndexMap<String, Layer>,
    pub line_types: IndexMap<String, LineType>,
    pub text_styles: IndexMap<String, TextStyle>,
    pub dim_styles: IndexMap<String, DimStyle>,
    pub mline_styles: IndexMap<String, MLineStyle>,
    /// Todos los bloques, incluidos los propios de las hojas, por nombre
    pub blocks: IndexMap<String, Block>,
    /// Primero el Modelo, luego las hojas de papel en el orden de sus pestañas
    pub sheets: Vec<Sheet>,
    /// Los registros VIEW, UCS, APPID y VPORT, que el programa no usa: se escriben como se leyeron
    pub raw_tables: Vec<(String, Vec<RawRecord>)>,
    /// El próximo handle libre ($HANDSEED)
    pub next_handle: u64,
    /// Las plumillas de trazado: mm para cada color 1..255, 0 el ancho propio de la entidad; vacío si no hay
    /// (`plot_pens`)
    pub plot_pens: Vec<f64>,
    /// De dónde salieron las plumillas (un .ctb de AutoCAD), que se muestra en su diálogo
    pub plot_pens_file: String,
}

impl Drawing {
    /// Un dibujo vacío; sus handles empiezan donde los de Gambas (`HandSeed` = 128 × 128).
    pub fn new() -> Drawing {
        Drawing { next_handle: 128 * 128, ..Default::default() }
    }

    /// Un dibujo nuevo y vacío como lo hace Archivo › Nuevo: capa "0", CONTINUOUS, los estilos de texto y de cota
    /// estándar, y el Modelo.
    pub fn blank() -> Drawing {
        use crate::tables::{DimStyle, Layer, LineType, TextStyle};
        let mut d = Drawing::new();
        // el tipo de línea continuo y la capa 0 (blanca, ancho por defecto)
        let h = d.new_handle();
        d.line_types.insert("CONTINUOUS".into(), LineType { handle: h, name: "CONTINUOUS".into(), description: "Solid line".into(), flags: 0, dashes: vec![], shapes: vec![] });
        let h = d.new_handle();
        d.layers.insert(
            "0".into(),
            Layer { handle: h, name: "0".into(), color: 7, line_type: "CONTINUOUS".into(), line_width: crate::lineweights::BY_DEFAULT, visible: true, frozen: false, locked: false, printable: true },
        );
        // el estilo de texto estándar con la fuente de trazos romans
        let h = d.new_handle();
        d.text_styles.insert(
            "standard".into(),
            TextStyle {
                handle: h,
                name: "standard".into(),
                font_file: "romans".into(),
                big_font: String::new(),
                font_name: "romans".into(),
                fixed_height: 0.0,
                last_height: 2.5,
                width_factor: 1.0,
                oblique: 0.0,
                flags: 0,
                generation: 0,
                bold: false,
                italic: false,
            },
        );
        // el estilo de cota estándar, el bloque del Modelo y su hoja
        let h = d.new_handle();
        d.dim_styles.insert("standard".into(), DimStyle { handle: h, name: "standard".into(), ..Default::default() });
        let (h, r) = (d.new_handle(), d.new_handle());
        d.blocks.insert("*Model_Space".into(), Block { name: "*Model_Space".into(), handle: h, record: r, ..Default::default() });
        d.sheets.push(Sheet { name: "Model".into(), is_model: true, block: "*Model_Space".into(), layout_flags: 1, ..Default::default() });
        d
    }

    /// Un handle nuevo, nunca usado antes en este dibujo.
    pub fn new_handle(&mut self) -> Handle {
        self.next_handle += 1;
        Handle(self.next_handle)
    }

    /// Una copia de una entidad con handles nuevos (también los de sus atributos). Una cota que tiene su propio
    /// bloque recibe una copia de él con otro nombre, que se devuelve para agregarla junto con la entidad.
    pub fn duplicate(&mut self, e: &Entity) -> (Entity, Option<Block>) {
        let mut out = e.clone();
        out.handle = self.new_handle();
        let mut block = None;
        match &mut out.kind {
            EntityKind::Insert(i) | EntityKind::Table(i) => {
                for a in &mut i.attribs {
                    a.handle = self.new_handle();
                }
            }
            EntityKind::Dimension(d) if d.block.starts_with('*') => {
                if let Some(b) = self.blocks.get(&d.block).cloned() {
                    let mut copy = b;
                    copy.name = self.anonymous_name("*D");
                    copy.handle = self.new_handle();
                    copy.record = self.new_handle();
                    let olds: Vec<Entity> = copy.entities.values().cloned().collect();
                    copy.entities = olds
                        .into_iter()
                        .map(|mut x| {
                            x.handle = self.new_handle();
                            (x.handle, x)
                        })
                        .collect();
                    d.block = copy.name.clone();
                    block = Some(copy);
                }
            }
            _ => {}
        }
        (out, block)
    }

    /// Un nombre de bloque `prefix` + un número que ningún bloque tiene aún ("*D12").
    pub fn anonymous_name(&self, prefix: &str) -> String {
        let n = self
            .blocks
            .keys()
            .filter_map(|k| k.strip_prefix(prefix).and_then(|r| r.parse::<u64>().ok()))
            .max()
            .map_or(1, |m| m + 1);
        format!("{prefix}{n}")
    }

    /// Si alguna entidad, de cualquier bloque, está en la capa (Gambas no borra una capa así).
    pub fn layer_in_use(&self, name: &str) -> bool {
        self.blocks.values().flat_map(|b| b.entities.values()).any(|e| e.layer == name || attribs(e).iter().any(|a| a.layer == name))
    }

    /// Renombra una capa y todo lo que la nombra: las entidades (y sus ATTRIB) de todos los bloques, los bloques,
    /// las capas congeladas de los viewports, la capa actual. Su lugar en la tabla se mantiene. Falso si `old` no es
    /// una capa o `new` ya lo es.
    pub fn rename_layer(&mut self, old: &str, new: &str) -> bool {
        if old == new {
            return self.layers.contains_key(old);
        }
        if self.layers.contains_key(new) {
            return false;
        }
        let Some(index) = self.layers.get_index_of(old) else { return false };
        let (_, mut layer) = self.layers.shift_remove_index(index).expect("the index was just found");
        layer.name = new.to_string();
        self.layers.shift_insert(index, new.to_string(), layer);
        let rename = |s: &mut String| {
            if s == old {
                *s = new.to_string();
            }
        };
        for b in self.blocks.values_mut() {
            rename(&mut b.layer);
            for e in b.entities.values_mut() {
                rename(&mut e.layer);
                match &mut e.kind {
                    EntityKind::Insert(i) | EntityKind::Table(i) => i.attribs.iter_mut().for_each(|a| rename(&mut a.layer)),
                    EntityKind::Viewport(v) => v.frozen_layers.iter_mut().for_each(|l| rename(l)),
                    _ => {}
                }
            }
        }
        rename(&mut self.settings.current_layer);
        true
    }
}

/// Los ATTRIB de un insert (ninguno para las demás entidades).
fn attribs(e: &Entity) -> &[Entity] {
    match &e.kind {
        EntityKind::Insert(i) | EntityKind::Table(i) => &i.attribs,
        _ => &[],
    }
}

// Un bloque: un grupo de entidades con nombre, que se inserta en otros o es el contenido de una hoja.
#[derive(Debug, Clone, Default)]
pub struct Block {
    /// El handle de la entidad BLOCK
    pub handle: Handle,
    /// El handle de su BLOCK_RECORD: las entidades nombran su bloque con él (código 330)
    pub record: Handle,
    /// El LAYOUT del bloque de una hoja (código 340 del BLOCK_RECORD)
    pub layout: Handle,
    pub name: String,
    pub description: String,
    pub base: DVec3,
    /// DXF 70: 1 anónimo, 2 tiene atributos, 4 referencia externa...
    pub flags: i32,
    pub layer: String,
    pub units: i32,
    pub explodable: bool,
    pub scale_uniformly: bool,
    /// Sus entidades en orden de dibujo, por handle
    pub entities: IndexMap<Handle, Entity>,
}

/// El Modelo o una hoja de papel (un objeto LAYOUT).
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub name: String,
    /// El handle del objeto LAYOUT
    pub handle: Handle,
    pub is_model: bool,
    /// Su bloque (`*Model_Space`, `*Paper_Space`...)
    pub block: String,
    pub tab_order: i32,
    /// LAYOUT 70
    pub layout_flags: i32,
    /// Tamaño del papel (ajustes de trazado 44, 45), en las unidades del papel
    pub paper_width: f64,
    pub paper_height: f64,
    /// Los límites del LAYOUT (el borde de la hoja), cuando el archivo da una caja válida
    pub limits: Option<(glam::DVec2, glam::DVec2)>,
    /// Los ajustes de trazado de esta hoja (el `PrintStyle` de Gambas, la parte AcDbPlotSettings), como se leyeron;
    /// con tipos en la fase 4
    pub plot_settings: RawRecord,
}

/// Los `DrawingSettings` de Gambas: lo que el programa usa del encabezado DXF. Todo lo demás se descarta.
#[derive(Debug, Clone)]
pub struct Settings {
    /// $INSUNITS
    pub units: i32,
    /// $MEASUREMENT
    pub metric: bool,
    pub text_height: f64,
    pub line_type_scale: f64,
    pub show_line_widths: bool,
    pub fillet_radius: f64,
    pub chamfer_distance1: f64,
    pub chamfer_distance2: f64,
    pub mline_style: String,
    pub mline_scale: f64,
    pub mline_justification: i32,
    pub dim_arrow: String,
    /// El estilo de color de las hojas de papel (se escribe como el `.ctb` de los layouts)
    pub plot_color_style: i32,
    pub current_layer: String,
    pub current_line_type: String,
    pub current_text_style: String,
    pub current_dim_style: String,
    pub current_color: i32,
    pub current_line_width: i32,
    /// $FINGERPRINTGUID
    pub guid: String,
}

// Los valores con que empieza un dibujo nuevo (los de Gambas).
impl Default for Settings {
    fn default() -> Self {
        Settings {
            units: 4,
            metric: true,
            text_height: 2.5,
            line_type_scale: 1.0,
            show_line_widths: false,
            fillet_radius: 0.0,
            chamfer_distance1: 0.0,
            chamfer_distance2: 0.0,
            mline_style: "Standard".into(),
            mline_scale: 1.0,
            mline_justification: 0,
            dim_arrow: String::new(),
            plot_color_style: 0,
            current_layer: "0".into(),
            current_line_type: String::new(),
            current_text_style: String::new(),
            current_dim_style: String::new(),
            current_color: 256,
            current_line_width: -1,
            guid: String::new(),
        }
    }
}
