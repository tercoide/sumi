# sumi-2d: buttons and flows (checked 2026-12-17)

How each button works and how its flow was checked. **T** = driven by the test `flows.rs`
(`every_tool_ends_with_the_mouse_and_the_keyboard`: clicks, typed values, Enter and picks, what it adds and that it
ends); **U** = unit test of its own; **S** = looked at on screen under Xvfb. Right click = Enter, everywhere.
A tool that draws one entity ends by itself and goes back to Select; Line, Polyline, Point, Ray, Spline, MLine,
Leader... go on until Enter or right click, which says "X ended". In Select, Enter or right click repeats the last tool.

## Status bar (everything is active but two snaps)

| Button | What it does | Check |
|---|---|---|
| Coord X / Y, arrow | shows the cursor; typed values + arrow center the view there | S |
| Units (mm...) | opens Drawing settings | S |
| Snaps: end, mid, center, quadrant, intersection, perpendicular, nearest, node/insert, **tangent** | each on/off; F3 all off/on. Tangent: from the last point to a circle or arc (new) | U (snap.rs), S |
| Snap apparent intersection, apparent center | greyed: GambasCAD has the buttons but no code behind them | — |
| Grid (F7) + size | dots at the size (x10 while closer than 8 px); with it on, a point with no snap falls on the nearest dot. Size and state are saved | S |
| Ortho (F8, Ctrl held) | the point keeps to the horizontal or vertical from the last point (after the snaps, as Gambas) | S |
| True line widths | LWDISPLAY, saved with the drawing | U |
| Scale bar | on/off, saved | S |
| Dynamic input (F6) | distance (blue box), angle (grey box, arc, horizontal) beside the segment; only the length for a radius | S |
| dX,dY | dashed legs with dX and dY | S |
| Debugging window | the log | S |

## Top bar

New, Open (+ recent files), Save, Save as, Print, Undo, Redo, Cut, Copy, Paste (entities, pictures, tables),
Zoom window, Zoom all, Layer table, Dimension styles, layer / colour / line type / width, text format
(font, height, B I S U), Caddy, Preferences, Report a problem, About: all active (U / S as listed in sumi-2d.md).

## Palette: flow of each tool (mouse / keyboard)

| Tool | Flow | Adds | Check |
|---|---|---|---|
| New selection | click an entity, or drag: right = window (blue, whole inside), left = crossing (green) | — | S |
| Select with polyline | click corners, Enter selects, C toggles inside/touching, U undoes | — | T |
| Line | start, end, end... Enter | 1 per segment | T |
| Ray | start, through point(s), Enter | 1 each | T |
| Circle | center, radius point (or typed radius) | 1 | T, S |
| Arc | center, radius, start angle/point, end angle/point (counterclockwise) | 1 | T, U |
| Arc 3 point | first, through, end | 1 | T |
| Polyline | vertices, Enter (C closes) | 1 | T |
| Multiline | vertices, J justification, S scale, C, U, Enter | 1 | T |
| Ellipse | center, major axis end, ratio, start, end (Enter = defaults) | 1 | T, U |
| Attribute definition | insertion point, angle, tag, prompt, default value | 1 | T |
| M-Text | type, click or drag to place, Enter ends, Ctrl+Enter new line; Shift+arrows select to format | 1 | U (textedit) |
| 3D text | start, height, angle, text | 1 | T |
| Leader / Multileader | points, Enter, text | 2 | T |
| Spline | control points, C, U, Enter | 1 | T |
| Rectangle | corner, opposite corner | 1 | T |
| Polygon | sides (typed), center, radius | 1 | T |
| Point | click, click..., Enter | 1 each | T |
| Solid / 3D face | 4 corners (Enter: triangle) | 1 | T |
| Pattern (hatch) | dialog; by contour (select, Enter) or by points (click inside) | 1+ | U |
| Dimensions: linear, aligned, horizontal, vertical | point 1, point 2, line position | 1 | T |
| Angle, arc | vertex / sides, position | 1 | T |
| Radius, diameter | center, point on it, text position | 1 | T |
| Ordinate | origin, point, leader end | 1 | T |
| Baseline, continue | from the last dimension: next point, Enter | 1 each | U (dimtool) |
| Create block, Insert (Blocks tab) | dialog; point(s), attribute values | — | U |
| New sheet, Viewport | sheet dialog; two corners on paper, window on the Model | 1 | U |
| Plot pens, Drawing settings | dialogs | — | S |
| Copy | select, Enter, base, point(s), Enter (M = multiple) | +selection | T |
| Move | select, Enter, base, destination | 0 | T |
| Delete | select, Enter (with a selection: at once) | -selection | T |
| Rotate | select, Enter, center, angle (click or typed) | 0 | T |
| Stretch | windows (crossing), Enter, base, destination | 0 | T, U |
| Scale | select, Enter, base, factor | 0 | T |
| Fillet / Chamfer | radius or distance (typed), first line, second line | 1 | T, U |
| Explode | click a block, dimension, polyline or hatch | pieces | T, U |
| Trim | edges (Enter: all), click the part to remove | 0 | T, U |
| Array | select, Enter, O/P, columns, dx, rows, dy (polar: count, angle, center) | n-1 per copy | T, U |
| Break | click the entity, then the point | 1 | T, U |
| Divide | click the entity, two points: the part between goes | 1 | T, U |
| Mirror | select, Enter, line point 1, 2, keep Y/N | 0 or + | T |
| Offset | distance, click entity, click side, Enter | 1 | T, U |
| Distance, angle, area | clicks; the status bar shows the result; Enter ends | — | T, U |
| Alter properties | Props tab | — | S |

## Keys

F3 snaps, F6 dynamic input, F7 grid, F8 ortho, Esc (command line, then grip, then tool, then selection),
Enter / right click, Ctrl+V paste, typed commands with completion (C, L, PL...).

## Found and fixed in this pass

- Circle, Arc, Polygon: no preview and no click for the radius ("radius" was marked typed-only for Fillet).
- Right click ending Line/Polyline gave no sign: it says "X ended" now.
- The grid, its size, ortho, dynamic input, dX/dY and tangent snap were greyed: now active.
