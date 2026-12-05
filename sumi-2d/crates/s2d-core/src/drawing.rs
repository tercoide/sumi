//! The drawing: tables, blocks, sheets (Model and paper layouts) and settings.
//!
//! Entities live in the block that contains them, in drawing order, found by handle. The Model and each paper
//! sheet have their own block (`*Model_Space`, `*Paper_Space…`), as in DXF and Gambas.

use glam::DVec3;
use indexmap::IndexMap;

use crate::entity::{Entity, EntityKind};
use crate::tables::{DimStyle, Layer, LineType, MLineStyle, TextStyle};
use crate::{Handle, RawRecord};

#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub settings: Settings,
    /// By name, in file order
    pub layers: IndexMap<String, Layer>,
    pub line_types: IndexMap<String, LineType>,
    pub text_styles: IndexMap<String, TextStyle>,
    pub dim_styles: IndexMap<String, DimStyle>,
    pub mline_styles: IndexMap<String, MLineStyle>,
    /// Every block, the sheets' own included, by name
    pub blocks: IndexMap<String, Block>,
    /// Model first, then the paper sheets in tab order
    pub sheets: Vec<Sheet>,
    /// VIEW, UCS, APPID and VPORT records, which the program doesn't use: written back as read
    pub raw_tables: Vec<(String, Vec<RawRecord>)>,
    /// The next free handle ($HANDSEED)
    pub next_handle: u64,
    /// The plot pens: mm for each colour 1..255, 0 the entity's own width; empty when none (`plot_pens`)
    pub plot_pens: Vec<f64>,
    /// Where the pens came from (an AutoCAD .ctb), shown in their dialog
    pub plot_pens_file: String,
}

impl Drawing {
    /// An empty drawing; its handles start where Gambas' do (`HandSeed` = 128 × 128).
    pub fn new() -> Drawing {
        Drawing { next_handle: 128 * 128, ..Default::default() }
    }

    /// A new, empty drawing as File › New makes it: layer "0", CONTINUOUS, the standard text and dimension
    /// styles, and the Model.
    pub fn blank() -> Drawing {
        use crate::tables::{DimStyle, Layer, LineType, TextStyle};
        let mut d = Drawing::new();
        let h = d.new_handle();
        d.line_types.insert("CONTINUOUS".into(), LineType { handle: h, name: "CONTINUOUS".into(), description: "Solid line".into(), flags: 0, dashes: vec![], shapes: vec![] });
        let h = d.new_handle();
        d.layers.insert(
            "0".into(),
            Layer { handle: h, name: "0".into(), color: 7, line_type: "CONTINUOUS".into(), line_width: crate::lineweights::BY_DEFAULT, visible: true, frozen: false, locked: false, printable: true },
        );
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
        let h = d.new_handle();
        d.dim_styles.insert("standard".into(), DimStyle { handle: h, name: "standard".into(), ..Default::default() });
        let (h, r) = (d.new_handle(), d.new_handle());
        d.blocks.insert("*Model_Space".into(), Block { name: "*Model_Space".into(), handle: h, record: r, ..Default::default() });
        d.sheets.push(Sheet { name: "Model".into(), is_model: true, block: "*Model_Space".into(), layout_flags: 1, ..Default::default() });
        d
    }

    /// A new handle, never used before in this drawing.
    pub fn new_handle(&mut self) -> Handle {
        self.next_handle += 1;
        Handle(self.next_handle)
    }

    /// A copy of an entity with new handles (its attributes' too). A dimension that has its own block gets a copy
    /// of it under a new name, returned to be added with the entity.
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

    /// A block name `prefix` + a number no block has yet ("*D12").
    pub fn anonymous_name(&self, prefix: &str) -> String {
        let n = self
            .blocks
            .keys()
            .filter_map(|k| k.strip_prefix(prefix).and_then(|r| r.parse::<u64>().ok()))
            .max()
            .map_or(1, |m| m + 1);
        format!("{prefix}{n}")
    }

    /// Whether some entity, of any block, is on the layer (Gambas won't delete such a layer).
    pub fn layer_in_use(&self, name: &str) -> bool {
        self.blocks.values().flat_map(|b| b.entities.values()).any(|e| e.layer == name || attribs(e).iter().any(|a| a.layer == name))
    }

    /// Renames a layer and everything that names it: entities (and their ATTRIBs) of every block, blocks,
    /// viewports' frozen layers, the current layer. Its place in the table stays. False if `old` isn't a layer
    /// or `new` already is one.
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

/// An insert's ATTRIBs (none for other entities).
fn attribs(e: &Entity) -> &[Entity] {
    match &e.kind {
        EntityKind::Insert(i) | EntityKind::Table(i) => &i.attribs,
        _ => &[],
    }
}

#[derive(Debug, Clone, Default)]
pub struct Block {
    /// The BLOCK entity's handle
    pub handle: Handle,
    /// Its BLOCK_RECORD's handle: entities name their block by it (code 330)
    pub record: Handle,
    /// The LAYOUT of a sheet's block (BLOCK_RECORD code 340)
    pub layout: Handle,
    pub name: String,
    pub description: String,
    pub base: DVec3,
    /// DXF 70: 1 anonymous, 2 has attributes, 4 external reference...
    pub flags: i32,
    pub layer: String,
    pub units: i32,
    pub explodable: bool,
    pub scale_uniformly: bool,
    /// Its entities in drawing order, by handle
    pub entities: IndexMap<Handle, Entity>,
}

/// The Model or a paper sheet (a LAYOUT object).
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub name: String,
    /// The LAYOUT object's handle
    pub handle: Handle,
    pub is_model: bool,
    /// Its block (`*Model_Space`, `*Paper_Space`...)
    pub block: String,
    pub tab_order: i32,
    /// LAYOUT 70
    pub layout_flags: i32,
    /// Paper size (plot settings 44, 45), in the paper's units
    pub paper_width: f64,
    pub paper_height: f64,
    /// The LAYOUT limits (the sheet's border), when the file gives a valid box
    pub limits: Option<(glam::DVec2, glam::DVec2)>,
    /// The plot settings of this sheet (Gambas' `PrintStyle`, the AcDbPlotSettings part), as read; typed in
    /// phase 4
    pub plot_settings: RawRecord,
}

/// Gambas' `DrawingSettings`: what the program uses of the DXF header. Everything else is dropped.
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
    /// The paper sheets' colour style (written as the layouts' `.ctb`)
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
