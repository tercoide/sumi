//! La ayuda al pie del panel derecho (el `UiStatus.HelpText` y `StepHelp` de GambasCAD): qué se está haciendo y qué
//! hacer en este paso. Los textos de Gambas, por herramienta y paso de sumi-2d (sus nombres difieren de los pasos de
//! Gambas); un paso sin texto propio toma el de la herramienta, y luego el general.

use s2d_core::entity::DimensionKind;

use crate::i18n::tr;
use crate::tools::{Job, Tool};

/// Si la herramienta dibuja una entidad (el `cadEntityBuilder` de Gambas): su aviso también va junto al cursor.
pub fn draws(tool: Tool) -> bool {
    use Tool::*;
    matches!(
        tool,
        Line | Polyline | Circle | Arc | Arc3 | Rectangle | Polygon | Ellipse | Point | DimLinear | DimAligned | DimAngular | DimDiameter | DimRadius | DimOrdinate | DimArc | DimHorizontal | DimVertical | DimBaseline | DimContinue | Ray | Spline | Solid
            | Face3d | MLine | Leader | MultiLeader | Attdef | Text3d | Viewport
    )
}

/// Qué hacer en el paso del trabajo (`StepHelp.Text`), "" si Gambas no tiene texto para él
pub fn step_text(job: &Job) -> &'static str {
    use Tool::*;
    let dim = crate::dimtool::kind_of(job.tool).map(|k| k.0);
    // primero por (herramienta, paso); los textos de las cotas se eligen después por su tipo
    match (job.tool, job.step) {
        (_, "select") => "Select the entities: click them or drag a window. Then press Enter or right click to go on.",
        (Fillet, "radius") => "Type the fillet radius and press Enter, or press Enter or right click to keep the one in brackets. With 0 the lines are only trimmed or extended to their corner.",
        (Fillet | Chamfer, "first") => "Click the first line, on the part that stays. A straight segment of a polyline also works: the polyline is exploded into lines and arcs.",
        (Fillet, "second") => "Click the second line, on the part that stays. Both lines are trimmed or extended to the arc. Enter or right click: finish without a fillet.",
        (Chamfer, "size") => "Type the chamfer distance, measured from the corner along each line, and press Enter, or press Enter or right click to keep the one in brackets. With 0 the lines are only trimmed or extended to their corner.",
        (Chamfer, "second") => "Click the second line, on the part that stays. Enter or right click: finish without a chamfer.",
        (Offset, "distance") => "Type the offset distance and press Enter, or press Enter or right click to keep the one in brackets.",
        (Offset, "pick") => "Click the line, polyline, circle, arc, ellipse or spline to copy. Enter or right click: finish.",
        (Offset, "side") => "Click on the side where the copy goes. Then you can pick another entity; Enter or right click: finish.",
        (Trim, "edges") => "Select the cutting edges (click them or drag a window), then press Enter or right click.",
        (Trim, _) => "Click each entity on the part to remove, or drag a crossing window to trim several. A polyline is exploded and the clicked segment is trimmed. Enter or right click: finish.",
        (Copy | Move | Stretch, "base") => "Click the base point, or type it as x,y and press Enter. Enter or right click: cancel.",
        (Copy | Move | Stretch, "final") => "Click where the base point goes, or type it as x,y or @dx,dy (from the base point) and press Enter. Enter or right click: where the mouse is.",
        (Rotate, "base") => "Click the center of the rotation, or type it as x,y and press Enter. Enter or right click: cancel.",
        (Rotate, "angle") => "Move the mouse to rotate and click, or type the angle in degrees (counterclockwise) and press Enter. Enter or right click: the angle shown.",
        (Scale, "base") => "Click the base point, the one that stays still, or type it as x,y and press Enter. Enter or right click: cancel.",
        (Scale, "factor") => "Move the mouse to scale and click, or type the scale factor and press Enter. Enter or right click: the size shown.",
        (Mirror, "first") => "Click the first point of the mirror line, or type it as x,y and press Enter. Enter or right click: cancel.",
        (Mirror, "second") => "Click the second point of the mirror line, or type its angle in degrees and press Enter. Enter or right click: 90 (a vertical line).",
        (Mirror, "keep") => "Keep the originals? Type Y or N and press Enter. Enter or right click: Y.",
        (Array, "type") => "Type O for a rectangular array (rows and columns) or P for a polar one (around a center) and press Enter. Enter or right click: the letter in brackets.",
        (Array, "columns") => "Type the number of columns and press Enter. Enter or right click: the value in brackets.",
        (Array, "dx") => "Type the distance between columns (negative goes to the left) and press Enter. Enter or right click: the value in brackets.",
        (Array, "rows") => "Type the number of rows and press Enter. Enter or right click: the value in brackets.",
        (Array, "dy") => "Type the distance between rows (negative goes down) and press Enter. Enter or right click: the value in brackets.",
        (Array, "count") => "Type the number of copies around the center and press Enter. Enter or right click: the value in brackets.",
        (Array, "angle") => "Type the angle between copies, in degrees, and press Enter. Enter or right click: the value in brackets.",
        (Array, "center") => "Click the center of the polar array, or type it as x,y and press Enter. Enter or right click: cancel.",
        (Break, "pick") => "Select one line, polyline, circle, arc, ellipse or spline, then press Enter or right click.",
        (Break, _) => "Click the point where the entity is split in two. Enter or right click: finish.",
        (Divide, "pick") => "Select one line, polyline, circle, arc, ellipse or spline, then press Enter or right click.",
        (Divide, "first") => "Click on the line the first end of the part to remove.",
        (Divide, _) => "Click on the line the other end: the part between both points is removed.",
        (Protractor, "first") => "Click a point on the first side of the angle.",
        (Protractor, "center") => "Click the vertex of the angle.",
        (Protractor, _) => "Click a point on the second side: the angle shows in the status bar. Enter or right click: finish.",
        (Ruler, "first") => "Click the first point.",
        (Ruler, _) => "Click the next point: the status bar shows the last segment and the total length. Enter or right click: finish.",
        (Area, _) => "Click the corners of the area: the status bar shows its area and perimeter. Enter or right click: finish.",
        (Erase, _) => "Select the entities to delete, then press Enter or right click.",
        (Explode, _) => "Click the entity to explode: blocks, dimensions, polylines (into lines and arcs) and hatches.",
        (Hatch, "options") => "Choose the pattern, its scale and angle, and how to give the boundary, in the dialog.",
        (Hatch, "contour") => "Select the entities that close the boundary, then press Enter or right click.",
        (Hatch, "points") => "Click inside each area to hatch, then press Enter or right click to see the options again.",
        (Text, _) => "Type the text. Click to place it, or drag from one point to another to give its width. Enter ends, Control+Enter adds a line.",
        (Line, "first") => "Click the start point, or type it as x,y and press Enter.",
        (Line, _) => "Click the end point, or type it as x,y or @dx,dy (from the start) and press Enter.",
        (Circle, "center") => "Click the center, or type it as x,y and press Enter.",
        (Circle, _) => "Move the mouse and click, or type the radius and press Enter.",
        (Arc, "center") => "Click the center of the arc, or type it as x,y and press Enter.",
        (Arc, "radius") => "Move the mouse and click, or type the radius and press Enter.",
        (Arc, "start") => "Click the start of the arc, or type its angle in degrees and press Enter.",
        (Arc, _) => "Click the end of the arc, or type its angle in degrees and press Enter. The arc goes counterclockwise from the start.",
        (Arc3, "first") => "Click the start point of the arc.",
        (Arc3, "second") => "Click a point the arc passes through.",
        (Arc3, _) => "Click the end point of the arc.",
        (Polyline, _) => "Click each vertex, or type it as x,y or @dx,dy and press Enter. The segments already drawn also snap. Enter ends the polyline. Its menu (right click) can close it, undo the last point or end it.",
        (Ellipse, "center") => "Click the center, or type it as x,y and press Enter.",
        (Ellipse, "axis") => "Click the end of the major axis: it gives its length and direction.",
        (Ellipse, "ratio") => "Move the mouse, or type the ratio of the minor to the major axis and press Enter (Enter: 0.5).",
        (Ellipse, "start") => "Type the start angle in degrees and press Enter (Enter: 0).",
        (Ellipse, _) => "Type the end angle in degrees and press Enter (Enter: 360, the whole ellipse).",
        (Rectangle, "first") => "Click a corner, or type it as x,y and press Enter.",
        (Rectangle, _) => "Click the opposite corner, or type it as x,y or @dx,dy and press Enter.",
        (Polygon, "sides") => "Type the number of sides and press Enter.",
        (Polygon, "center") => "Click the center, or type it as x,y and press Enter.",
        (Polygon, _) => "Move the mouse and click, or type the radius of the circle through its corners and press Enter.",
        (Point, _) => "Click where the point goes, or type it as x,y and press Enter.",
        (Ray, "first") => "Click where the ray starts, or type it as x,y and press Enter.",
        (Ray, _) => "Click a point the ray goes through: it goes on without end that way. More rays start from the same point; Enter or right click: finish.",
        (Spline, "first") => "Click the first control point, or type it as x,y and press Enter.",
        (Spline, _) => "Click the next control point: the curve is drawn near them, through the first and the last. C closes it, U undoes the last point, Enter or right click ends it.",
        (Solid, "first") => "Click the first corner of the solid.",
        (Solid, "second") => "Click the second corner: the first side of the solid.",
        (Solid, "third") => "Click the third corner, the one across from the first (the corners go in zigzag, as AutoCAD's SOLID).",
        (Solid, _) => "Click the fourth corner, across from the second. Enter or right click: a triangle.",
        (Face3d, "fourth") => "Click the fourth corner. Enter or right click: a triangle. I makes the edge from the next corner invisible.",
        (Face3d, _) => "Click the next corner, going around the face. I makes the edge from the next corner invisible.",
        (MLine, _) => "Click each vertex, or type it as x,y or @dx,dy and press Enter. J changes the justification, S and a number the scale (S20). C closes it, U undoes the last point, Enter or right click ends it.",
        (Leader | MultiLeader, "first") => "Click where the arrow points.",
        (Leader | MultiLeader, "text") => "Type the text and press Enter. Enter alone: no text.",
        (Leader | MultiLeader, _) => "Click the next vertex. S makes it curved or straight, U undoes the last point, Enter or right click ends the points; then its text.",
        (Attdef, "insert") => "Click the insertion point of the attribute, or type it as x,y and press Enter.",
        (Attdef | Text3d, "angle") => "Type the angle in degrees and press Enter, or click a point in that direction. Enter or right click: 0.",
        (Attdef, "tag") => "Type the tag, the attribute's name (in capitals, without spaces), and press Enter.",
        (Attdef, "prompt") => "Type what is asked for the value when the block is inserted, and press Enter. Enter alone: the tag.",
        (Attdef, _) => "Type the default value and press Enter (it may be empty).",
        (Text3d, "start") => "Click where the text starts, or type it as x,y and press Enter.",
        (Text3d, "height") => "Type the height of the letters and press Enter, or click a point at that distance. Enter or right click: the value in brackets.",
        (Text3d, _) => "Type the text and press Enter.",
        (Viewport, "paper1") => "On a paper sheet, click a corner of the viewport.",
        (Viewport, "paper2") => "Click the opposite corner of the viewport.",
        (Viewport, "model1") => "In the Model, click a corner of the window the viewport shows. Enter or right click: all the drawing.",
        (Viewport, _) => "Click the opposite corner of the window: it fits in the viewport, which goes on the paper.",
        (SelectPoly, "first") => "Click the first corner of the polygon.",
        (SelectPoly, _) => "Click the next corner. Enter or right click selects; C chooses between what is wholly inside and what it touches too; U undoes the last point.",
        _ => match (dim, job.step) {
            (Some(DimensionKind::Linear | DimensionKind::Aligned), "point1") => "Click the first point to measure (the snaps help).",
            (Some(DimensionKind::Linear | DimensionKind::Aligned), "point2") => "Click the second point to measure.",
            (Some(DimensionKind::Linear | DimensionKind::Aligned), _) => "Click where the dimension line goes.",
            (Some(DimensionKind::Angular3Point), "point1") => "Click the vertex of the angle.",
            (Some(DimensionKind::Angular3Point), "point2") => "Click a point on the first side of the angle.",
            (Some(DimensionKind::Angular3Point), "point3") => "Click a point on the second side of the angle.",
            (Some(DimensionKind::Angular3Point | DimensionKind::Arc), _) => "Click where the dimension arc goes.",
            (Some(DimensionKind::Radius | DimensionKind::Diameter), "point1") => "Click the center of the circle or arc.",
            (Some(DimensionKind::Radius | DimensionKind::Diameter), "point2") => "Click a point on the circle or arc.",
            (Some(DimensionKind::Radius | DimensionKind::Diameter), _) => "Click where the text goes.",
            (Some(DimensionKind::Ordinate), "point1") => "Click the origin the coordinates are measured from.",
            (Some(DimensionKind::Ordinate), "point2") => "Click the point to measure.",
            (Some(DimensionKind::Ordinate), _) => "Click the end of the leader: its direction decides whether X or Y is measured.",
            _ => "",
        },
    }
}

/// La ayuda (`UiStatus.HelpText`): sin nada en marcha, cómo empezar; si no, qué se está haciendo (el aviso), qué hacer
/// en este paso, y Esc. `message` es lo último que dijo sumi-2d, primero.
pub fn help_text(job: &Job, prompt: &str, message: &str) -> String {
    let mut s = String::new();
    if !message.is_empty() {
        s.push_str(message);
        s.push_str("\n\n");
    }
    if job.tool == Tool::Select {
        s.push_str(&tr("Ready."));
        s.push_str("\n\n");
        for t in [
            "Click a tool on the left, or type its name and press Enter.",
            "Click an entity to select it, or drag a window: to the right it selects what is fully inside, to the left also what it crosses.",
            "Del erases the selection; Esc clears what was typed, then the selection.",
        ] {
            s.push_str(&tr(t));
            s.push_str("\n\n");
        }
        s.push_str(&tr("Mouse wheel: zoom. Middle button: pan."));
        return s;
    }
    if !prompt.is_empty() {
        s.push_str(prompt);
        s.push_str("\n\n");
    }
    let step = step_text(job);
    let step = if step.is_empty() { tr("Type a value and press Enter to give it exactly. Enter or right click: finish.") } else { tr(step) };
    s.push_str(&step);
    s.push('\n');
    if draws(job.tool) {
        s.push('\n');
    }
    s.push_str(&tr("Esc: cancel."));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_for_each_step() {
        let mut job = Job::start(Tool::Line, None);
        assert_eq!(step_text(&job), "Click the start point, or type it as x,y and press Enter.");
        job.step = "next";
        assert!(step_text(&job).starts_with("Click the end point"));
        let h = help_text(&job, "Line: next point", "");
        assert!(h.starts_with("Line: next point\n\nClick the end point") && h.ends_with("Esc: cancel."), "{h}");
        assert!(help_text(&Job::default(), "", "Saved x").starts_with("Saved x\n\nReady."));
        // un paso sin texto: el general
        let mut job = Job::default();
        job.tool = Tool::Insert;
        job.step = "place";
        assert!(help_text(&job, "", "").contains("Type a value and press Enter"));
        // toda herramienta que arranca tiene un texto para su primer paso, salvo aquellas para las que Gambas no tiene
        for t in Tool::ALL {
            let j = Job::start(t, None);
            if !matches!(t, Tool::Select | Tool::Insert | Tool::Copy | Tool::Move | Tool::Rotate | Tool::Scale | Tool::Stretch | Tool::Array) {
                assert!(!step_text(&j).is_empty(), "{t:?} {}", j.step);
            }
        }
    }
}
