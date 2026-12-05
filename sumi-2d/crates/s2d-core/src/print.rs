//! What a print puts on the page (Gambas' `fPrint.PrintModel`, `PrintSheet` and `PaintPlot`): the Model scaled
//! onto a sheet of paper, or a paper sheet 1:1 with the Model seen through its viewports. Everything is in
//! millimetres of the page, y upwards from its lower left corner; `pdf` writes it and the preview paints it.

use glam::DVec2;

use crate::entity::Viewport;
use crate::geometry::{self, Shapes};
use crate::{color, Drawing, EntityKind, Handle};

/// What part of the Model is printed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Area {
    /// All the drawing (its extents)
    All,
    /// A window of the drawing: the view on screen, or one picked
    Window(DVec2, DVec2),
}

/// Where the printed area goes on the page when it isn't fitted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placing {
    Center,
    TopLeft,
    /// mm from the page's left and top edges to the area's left and top
    Custom(f64, f64),
}

/// Gambas' `PrintStyle`, what a Model print uses of it.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintStyle {
    /// Page size in mm, as it is printed (landscape: wider than high)
    pub paper: DVec2,
    /// Fit the area to the page (Gambas' `PrintScale = -1`); else `paper_units` mm of paper for
    /// `drawing_units` units of the drawing
    pub fit: bool,
    pub paper_units: f64,
    pub drawing_units: f64,
    pub area: Area,
    pub placing: Placing,
    /// 0 black, 1 grays, 2 colour (the drawing's `plot_color_style`)
    pub color_style: i32,
}

impl Default for PrintStyle {
    fn default() -> Self {
        PrintStyle { paper: DVec2::new(297.0, 210.0), fit: true, paper_units: 1.0, drawing_units: 1.0, area: Area::All, placing: Placing::Center, color_style: 0 }
    }
}

/// A line on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageStroke {
    pub points: Vec<DVec2>,
    pub rgb: [u8; 3],
    /// mm
    pub width: f64,
}

/// What is drawn inside one clip rectangle (a viewport), or on the whole page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    pub clip: Option<(DVec2, DVec2)>,
    pub fills: Vec<(Vec<[DVec2; 3]>, [u8; 3])>,
    pub strokes: Vec<PageStroke>,
    /// IMAGEs: each picture's file and its corners on the page (mm), printed under the rest as Gambas does
    pub pictures: Vec<(String, [DVec2; 4])>,
}

/// A printed page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    /// mm
    pub size: DVec2,
    pub groups: Vec<Group>,
}

/// Millimetres in a unit of the drawing (`DrawingSettings.MMPerUnit`): by $INSUNITS; unitless drawings are
/// taken as metres, as Gambas does.
pub fn mm_per_unit(units: i32) -> f64 {
    match units {
        1 => 25.4,
        2 => 304.8,
        4 => 1.0,
        5 => 10.0,
        6 => 1000.0,
        _ => 1000.0,
    }
}

/// The colour a CAD colour prints with (`PlotColor`): black in black and white; whites print black; grays no
/// lighter than 153.
pub fn plot_color(rgb: [u8; 3], style: i32) -> [u8; 3] {
    if style == 0 {
        return [0; 3];
    }
    let [r, g, b] = rgb;
    if r > 230 && g > 230 && b > 230 {
        return [0; 3];
    }
    if style == 1 {
        let gray = (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64).round().min(153.0) as u8;
        return [gray; 3];
    }
    rgb
}

/// The layers that don't print (off, frozen or not to plot) besides `more`.
fn not_printed(drw: &Drawing, more: &[String]) -> Vec<String> {
    let mut v: Vec<String> = drw.layers.values().filter(|l| !l.printable).map(|l| l.name.clone()).collect();
    v.extend(more.iter().cloned());
    v
}

/// Shapes placed by `to_page` into a group: widths are the pens' when they have one, else the entities'
/// (at least 0.05 mm, `UnitsFromMM`); POINTs are round dots.
fn place(shapes: &Shapes, to_page: impl Fn(DVec2) -> DVec2, style: i32, clip: Option<(DVec2, DVec2)>, skip: &[Handle]) -> Group {
    let mut g = Group { clip, ..Default::default() };
    // what lies wholly outside the clip is left out (a viewport shows a piece of the whole Model)
    let (c_lo, c_hi) = clip.map_or((DVec2::splat(f64::MIN), DVec2::splat(f64::MAX)), |(a, b)| (a.min(b), a.max(b)));
    let inside = |pts: &[DVec2]| {
        let lo = pts.iter().fold(DVec2::splat(f64::MAX), |a, p| a.min(*p));
        let hi = pts.iter().fold(DVec2::splat(f64::MIN), |a, p| a.max(*p));
        hi.x >= c_lo.x && lo.x <= c_hi.x && hi.y >= c_lo.y && lo.y <= c_hi.y
    };
    for p in shapes.pictures.iter().filter(|p| !skip.contains(&p.owner)) {
        let corners = p.corners.map(&to_page);
        if inside(&corners) {
            g.pictures.push((p.path.clone(), corners));
        }
    }
    for f in shapes.fills.iter().filter(|f| !skip.contains(&f.owner)) {
        let tris: Vec<[DVec2; 3]> = f.triangles.iter().map(|t| t.map(&to_page)).filter(|t| inside(t)).collect();
        if !tris.is_empty() {
            g.fills.push((tris, plot_color(f.rgb, style)));
        }
    }
    for s in shapes.strokes.iter().filter(|s| !skip.contains(&s.owner)) {
        let points: Vec<DVec2> = s.points.iter().map(|p| to_page(*p)).collect();
        if !inside(&points) {
            continue;
        }
        let width = if s.pen > 0.0 { s.pen } else { s.width }.max(0.05);
        g.strokes.push(PageStroke { points, rgb: plot_color(s.rgb, style), width });
    }
    for d in &shapes.dots {
        let p = to_page(d.at);
        if inside(&[p]) {
            g.strokes.push(PageStroke { points: vec![p, p], rgb: plot_color(d.rgb, style), width: 0.25 });
        }
    }
    g
}

/// The Model on a sheet of paper (`PrintModel`). None when there is nothing to print.
pub fn model_page(drw: &Drawing, ps: &PrintStyle) -> Option<Page> {
    let model = drw.sheets.iter().find(|s| s.is_model)?.block.clone();
    let shapes = geometry::shapes_hiding(drw, &model, &not_printed(drw, &[]));
    let (lo, hi) = match ps.area {
        Area::All => {
            let mut all = shapes.strokes.clone();
            all.extend(shapes.fills.iter().map(|f| geometry::Stroke { points: f.triangles.iter().flatten().copied().collect(), rgb: f.rgb, owner: f.owner, width: 0.0, pen: 0.0 }));
            geometry::bounds(&all)?
        }
        Area::Window(a, b) => (a.min(b), a.max(b)),
    };
    let span = hi - lo;
    if span.x <= 0.0 || span.y <= 0.0 || ps.paper.x <= 0.0 || ps.paper.y <= 0.0 {
        return None;
    }
    let page = ps.paper;
    // mm of paper a unit of the drawing, and where the area's lower left corner goes
    let (k, at) = if ps.fit {
        // centred, at 85 % of what fills the page, as Gambas
        let k = (page.x / span.x).min(page.y / span.y) * 0.85;
        (k, page / 2.0 - span * k / 2.0)
    } else {
        let k = ps.paper_units / ps.drawing_units.max(1e-12) * mm_per_unit(drw.settings.units);
        let at = match ps.placing {
            Placing::Center => page / 2.0 - span * k / 2.0,
            Placing::TopLeft => DVec2::new(0.0, page.y - span.y * k),
            Placing::Custom(left, top) => DVec2::new(left, page.y - top - span.y * k),
        };
        (k, at)
    };
    let to_page = |p: DVec2| at + (p - lo) * k;
    // a window prints only what falls in it
    let clip = matches!(ps.area, Area::Window(..)).then(|| (to_page(lo), to_page(hi)));
    Some(Page { size: page, groups: vec![place(&shapes, to_page, ps.color_style, clip, &[])] })
}

/// A paper sheet 1:1 (`PrintSheet`, `DrawPaperSheet`): the sheet's box fills the page, the Model shows through
/// each viewport that is on (clipped to it, without the layers frozen there), then the sheet's own entities.
/// `mm_per_unit`: millimetres in a unit of the sheet; `frame`: the viewport that is the sheet itself (not drawn).
pub fn sheet_page(drw: &Drawing, sheet: usize, sheet_box: (DVec2, DVec2), mm_per_unit: f64, frame: Option<Handle>, color_style: i32) -> Option<Page> {
    let s = drw.sheets.get(sheet)?;
    let model = drw.sheets.iter().find(|s| s.is_model)?.block.clone();
    let (lo, hi) = sheet_box;
    let to_page = |p: DVec2| (p - lo) * mm_per_unit;
    let mut page = Page { size: (hi - lo) * mm_per_unit, groups: vec![] };
    let block = drw.blocks.get(&s.block)?;
    let viewports: Vec<(Handle, &Viewport)> =
        block.entities.values().filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some((e.handle, v)) } else { None }).collect();
    for (h, vp) in &viewports {
        if Some(*h) == frame || !vp.visible() || vp.scale == 0.0 {
            continue;
        }
        let shapes = geometry::shapes_hiding(drw, &model, &not_printed(drw, &vp.frozen_layers));
        // paper = Model × scale + pan
        let (scale, pan) = (vp.scale, vp.pan);
        let clip = (to_page(vp.min.min(vp.max)), to_page(vp.min.max(vp.max)));
        page.groups.push(place(&shapes, |p| to_page(p * scale + pan), color_style, Some(clip), &[]));
    }
    let own = geometry::shapes_hiding(drw, &s.block, &not_printed(drw, &[]));
    let skip: Vec<Handle> = frame.into_iter().collect();
    page.groups.push(place(&own, to_page, color_style, None, &skip));
    Some(page)
}

/// The colour of a CAD colour index as printed (for tests and callers without shapes).
pub fn plot_color_of(index: i32, style: i32) -> [u8; 3] {
    plot_color(color::rgb(index), style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::Line;
    use crate::Entity;
    use glam::DVec3;

    fn drawing_with_line() -> Drawing {
        let mut drw = Drawing::blank();
        drw.settings.units = 4; // mm
        let h = drw.new_handle();
        let e = Entity {
            handle: h,
            layer: "0".into(),
            color: 1,
            line_width: 50,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind: EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::new(100.0, 50.0, 0.0) }),
        };
        let model = drw.sheets[0].block.clone();
        drw.blocks.get_mut(&model).unwrap().entities.insert(h, e);
        drw
    }

    #[test]
    fn colours() {
        assert_eq!(plot_color_of(1, 0), [0, 0, 0]);
        assert_eq!(plot_color_of(1, 2), [255, 0, 0]);
        assert_eq!(plot_color_of(7, 2), [0, 0, 0], "white prints black");
        assert_eq!(plot_color_of(2, 1), [153; 3], "yellow is light: as gray as 153 at most");
    }

    #[test]
    fn model_fitted_scaled_and_placed() {
        let mut drw = drawing_with_line();
        let mut ps = PrintStyle { paper: DVec2::new(200.0, 200.0), ..Default::default() };
        // fitted: 85 % of the page, centred
        let page = model_page(&drw, &ps).unwrap();
        let s = &page.groups[0].strokes[0];
        assert!((s.points[0] - DVec2::new(15.0, 57.5)).length() < 1e-9, "{:?}", s.points);
        assert!((s.points[1] - DVec2::new(185.0, 142.5)).length() < 1e-9);
        assert_eq!((s.width, s.rgb), (0.5, [0, 0, 0]));
        // 1:2, top left
        ps.fit = false;
        ps.drawing_units = 2.0;
        ps.placing = Placing::TopLeft;
        let s = &model_page(&drw, &ps).unwrap().groups[0].strokes[0];
        assert!((s.points[0] - DVec2::new(0.0, 175.0)).length() < 1e-9, "{:?}", s.points);
        assert!((s.points[1] - DVec2::new(50.0, 200.0)).length() < 1e-9);
        // a pen for red
        drw.plot_pens = vec![0.0; 256];
        drw.plot_pens[1] = 0.7;
        let s = &model_page(&drw, &ps).unwrap().groups[0].strokes[0];
        assert_eq!(s.width, 0.7);
        // a layer that doesn't print
        drw.layers.get_mut("0").unwrap().printable = false;
        assert!(model_page(&drw, &ps).is_none());
    }
}
