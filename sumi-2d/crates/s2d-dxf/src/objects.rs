//! The OBJECTS section (`ReadDxfObject`): the LAYOUTs become the drawing's sheets (`objLayout.ImportDXF`), the
//! MLINESTYLEs the multiline styles, the IMAGEDEFs give the images their files. The rest is dropped, as Gambas does.

use std::collections::HashMap;

use glam::DVec2;
use s2d_core::tables::{MLineElement, MLineStyle};
use s2d_core::{Drawing, Handle, Sheet};

use crate::tags::{self, records, Record, Tag};

/// A sheet and the handle of the BLOCK_RECORD its LAYOUT names (330), to find its block afterwards.
pub struct Layout {
    pub sheet: Sheet,
    pub record: u64,
}

/// What the rest of the reading needs from OBJECTS.
#[derive(Default)]
pub struct Objects {
    pub layouts: Vec<Layout>,
    /// IMAGEDEF handle → the image's file, as written
    pub image_defs: HashMap<u64, String>,
}

pub fn read(section: &[Tag], drw: &mut Drawing, warnings: &mut Vec<String>) -> Objects {
    let mut out = Objects::default();
    for r in records(section) {
        match r.kind {
            "LAYOUT" => match layout(&r, drw) {
                Some(l) => out.layouts.push(l),
                None => warnings.push(format!("A LAYOUT without layout data (handle {}) was not read", r.str(5))),
            },
            "IMAGEDEF" if r.has(5) && r.has(1) => {
                out.image_defs.insert(tags::handle(r.str(5)), r.str(1).to_string());
            }
            "MLINESTYLE" => {
                let m = mline_style(&r);
                drw.mline_styles.insert(m.name.clone(), m);
            }
            _ => {}
        }
    }
    out
}

/// MLINESTYLE: flags 70 (1 fill, 2 miters, 16/32/64 start square / inner arcs / round, 256/512/1024 the same at
/// the end), fill colour 62, angles 51 and 52, then per element (71) offset 49, colour 62, line type 6.
fn mline_style(r: &Record) -> MLineStyle {
    let flags = r.i32(70);
    let bit = |b: i32| flags & (1 << b) != 0;
    let start = r.tags.iter().position(|t| t.code == 71).map_or(r.tags.len(), |i| i + 1);
    let mut elements: Vec<MLineElement> = Vec::new();
    for t in &r.tags[start..] {
        match t.code {
            49 => elements.push(MLineElement { offset: t.f64(), color: 256, line_type: "BYLAYER".into() }),
            62 => {
                if let Some(e) = elements.last_mut() {
                    e.color = t.i32();
                }
            }
            6 => {
                if let Some(e) = elements.last_mut() {
                    e.line_type = t.value.clone();
                }
            }
            _ => {}
        }
    }
    let head = Record { kind: r.kind, tags: &r.tags[..start.min(r.tags.len())] };
    MLineStyle {
        handle: Handle(tags::handle(r.str(5))),
        name: r.str(2).to_string(),
        description: head.str(3).to_string(),
        fill_on: bit(0),
        fill_color: if head.has(62) { head.i32(62) } else { 256 },
        show_miters: bit(1),
        start_square_cap: bit(4),
        start_inner_arc: bit(5),
        start_round: bit(6),
        end_square_cap: bit(8),
        end_inner_arc: bit(9),
        end_round: bit(10),
        start_angle: head.f64(51).to_radians(),
        end_angle: head.f64(52).to_radians(),
        elements,
    }
}

/// The tags after a subclass marker up to the next marker.
fn part<'a>(r: &Record<'a>, marker: &str) -> Record<'a> {
    let start = r.tags.iter().position(|t| t.is(100, marker)).map_or(r.tags.len(), |i| i + 1);
    let len = r.tags[start..].iter().position(|t| t.code == 100).unwrap_or(r.tags.len() - start);
    Record { kind: r.kind, tags: &r.tags[start..start + len] }
}

fn layout(r: &Record, drw: &mut Drawing) -> Option<Layout> {
    let plot = part(r, "AcDbPlotSettings");
    let lay = part(r, "AcDbLayout");
    if lay.tags.is_empty() {
        return None;
    }
    let mut name = lay.str(1).to_string();
    if name.is_empty() {
        name = plot.str(6).to_string();
    }
    if name.is_empty() {
        name = format!("Sheet {}", drw.sheets.len());
    }
    let is_model = matches!(name.to_lowercase().as_str(), "model" | "model3d");
    // the plot colour style is one for the whole drawing: a paper sheet's table says it (the Model's is
    // usually acad.ctb)
    let style_sheet = plot.str(7).to_lowercase();
    if !style_sheet.is_empty() && !is_model {
        drw.settings.plot_color_style = if style_sheet.contains("monochrome") {
            0
        } else if style_sheet.contains("grayscale") || style_sheet.contains("greyscale") {
            1
        } else {
            2
        };
    }
    let (min, max) = (DVec2::new(lay.f64(10), lay.f64(20)), DVec2::new(lay.f64(11), lay.f64(21)));
    let sheet = Sheet {
        name,
        handle: Handle(tags::handle(r.str(5))),
        is_model,
        block: String::new(),
        tab_order: lay.i32(71),
        layout_flags: if lay.has(70) { lay.i32(70) } else { 1 },
        paper_width: plot.f64(44),
        paper_height: plot.f64(45),
        limits: (max.x > min.x && max.y > min.y).then_some((min, max)),
        plot_settings: plot.tags.iter().map(|t| (t.code, t.value.clone())).collect(),
    };
    Some(Layout { sheet, record: tags::handle(lay.str(330)) })
}
