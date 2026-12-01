//! Typed commands (`Cmd.RunText`): a command line as Gambas reads it. Each word after the command is a point
//! (`x,y` or `x,y,z`; `@dx,dy,dz` from the last point), a number, a word (ids, names) or an option (`key=value`); each
//! command takes its own form (`TEXT_HELP`) and runs the same command the assistant uses.

use serde_json::{json, Map, Value};

use super::App;

/// How each command is typed (`TextHelp`)
pub const TEXT_HELP: &[(&str, &str)] = &[
    ("LINE", "LINE x,y x,y [x,y ...]   (one line per segment)"),
    ("CIRCLE", "CIRCLE x,y radius"),
    ("ARC", "ARC x,y radius start end   (angles in degrees, counterclockwise)"),
    ("POINT", "POINT x,y [x,y ...]"),
    ("ADD", "ADD {entity JSON} | [entity JSON, ...]"),
    ("MOVE", "MOVE dx,dy | MOVE from to   [ids=a,b]"),
    ("COPY", "COPY dx,dy | COPY from to   [ids=a,b]"),
    ("ROTATE", "ROTATE angle [base]   [ids=a,b]"),
    ("SCALE", "SCALE factor [base]   [ids=a,b]"),
    ("MIRROR", "MIRROR p1 p2 [p3]   (3 points = the plane; 2 = a plane perpendicular to the drawing plane)   [ids=a,b]"),
    ("FILLET", "FILLET radius a b | FILLET radius p | FILLET radius corner p   (the edge of the MESH from a to b, the one nearest to p, or its corner at p)   [ids=ID]"),
    ("CHAMFER", "CHAMFER distance a b | CHAMFER distance p | CHAMFER distance corner p   (like FILLET, with a flat cut)   [ids=ID]"),
    ("ARRAY", "ARRAY nx,ny,nz dx,dy,dz   (copies in a box: counts and spacing along X, Y, Z; the original is the first)   [ids=a,b]"),
    ("ARRAYPOLAR", "ARRAYPOLAR n [angle] center [p2]   (n items around the axis from center to p2, default the drawing plane normal; angle between items, default 360/n)   [rotate=no] [ids=a,b]"),
    ("ARRAYPATH", "ARRAYPATH n [distance] path=ID   (n items along a line, polyline, circle, arc or spline, distance apart, default spread over the path)   [base=x,y,z] [align=yes] [ids=a,b]"),
    ("STRETCH", "STRETCH base to | STRETCH distance base p2   (cut at base, perpendicular to the direction; what is beyond moves, the cut is extruded; a negative distance removes a strip)   [ids=a,b]"),
    ("SET", "SET layer=NAME color=N linetype=NAME linewidth=N   [ids=a,b]"),
    ("DELETE", "DELETE [id id ...]   (default: selection)"),
    ("GET", "GET id"),
    ("ENTITIES", "ENTITIES [layer=NAME] [entity=TYPE] [limit=N] [x0,y0 x1,y1]"),
    ("LAYERS", "LAYERS"),
    ("INFO", "INFO"),
    ("LEVEL", "LEVEL name [elevation=Y height=H create=yes current=yes rename=NEW delete=yes]"),
    ("EXPORTE3D", "EXPORTE3D file=PATH"),
    ("DESTINATION", "DESTINATION name [p=KN_M2 current=yes create=yes rename=NEW delete=yes]"),
    ("ROOM", "ROOM [name] [create=yes use=kitchen area=APARTMENT add=ID,ID|selection remove=ID,ID rename=NEW delete=yes]   (alone: lists the rooms)"),
    ("QUANTITIES", "QUANTITIES [level=NAME]"),
    ("LIFTS", "LIFTS   (each lift: stops, shaft, car, door, pit, overhead, power, its core walls and concrete, problem; and the rules)"),
    ("LIFT", "LIFT x,y,z   [top=LEVEL width=M depth=M wall=M rotation=DEG pit=M overhead=M door_width=M car_width=M car_depth=M power=W machine=mrl|room]   (the center of the shaft at its lowest stop; it builds its concrete core)"),
    ("SHEARWALL", "SHEARWALL x,y,z x,y,z   [thickness=M openings=\"from;sill;width;height|...\" level=NAME below=M above=M]   (a concrete wall of the structure on that line, from where its storey starts up to its level)"),
    ("GRILLAGE", "GRILLAGE type=one|central|waffle width=M height=M thickness=M   [direction=x|z count=N spacing=M material=NAME ids=a,b,c,d]   (ribs as beams and the compression layer as a slab on four columns, default the selected ones)"),
    ("STAIRS", "STAIRS   (each stair: shape, levels, risers, riser, tread, 2R+T, headroom, volume, problem; and the rules)"),
    ("STAIR", "STAIR x,y,z   [shape=straight|L|U|spiral width=M turn=right|left rotation=DEG split=N risers=N riser=M tread=M landing=M gap=M radius=M top=LEVEL]   (the foot of its first riser: to the next level up; riser= and tread= fix them, 0 = worked out)"),
    ("ELECTRICAL", "ELECTRICAL [level=NAME area=NAME system=power|alarm|fire|cctv|data|intercom|tv|audio|access|automation|low]"),
    ("PLUMBING", "PLUMBING [level=NAME supply=top|bottom|combined hotwater=individual|central|none sewage=network|biodigester distribution=ceiling|roof bidet=yes|no use=NAME count=N liters=N]"),
    ("BATHROOM", "BATHROOM wall=ID along=M [side=A|B bidet=yes|no area=NAME]"),
    ("PIPE", "PIPE from=ID to=ID [system=cold|hot|drain diameter=MM]"),
    ("PIPES", "PIPES   (lays every pipe the plumbing still needs)"),
    ("CONDUIT", "CONDUIT from=ID to=ID [diameter=20 tube=pvc|corrugated|steel route=auto|ceiling|floor|slab|shaft]   (between HVAC units: system=refrigerant|condensate|heating tube=copper|pvc|pex|steel)"),
    ("HVAC", "HVAC [level=NAME]"),
    ("LOADS", "LOADS [room=NAME place=yes catalog=yes]"),
    ("TERRAIN", "TERRAIN [create=yes import=FILE order=ENZ|NEZ|PENZ|PNEZ contours=selection elevation=Z platform=auto|Z margin=0.3 site_margin=1 contour=0.5 swell=1.5 plot=ID|selection|none clear=yes pits=yes]   (alone: the report)"),
    ("WIRING", "WIRING [build=yes fit=yes]"),
    ("VIEW", "VIEW [ids=ID,ID types=WALL,SLAB levels=NAME,NAME rooms=NAME parts=Plumbing/Water title=TEXT mode=xray ghost=yes close=yes]"),
    ("TRACE", "TRACE from=ID,ID to=ID,ID|board|main|reach [system=NAME view=yes ghost=yes title=TEXT]"),
    ("CIRCUIT", "CIRCUIT name [create=yes kind=IUG|TUG|TUE|ACU|HVAC board=ID add=ID,ID remove=ID,ID breaker=A section=MM2 delete=yes]"),
    ("FLOORTYPE", "FLOORTYPE name [top=FINISH bottom=FINISH current=yes create=yes rename=NEW delete=yes]   (none for no finish)"),
    ("CORETYPE", "CORETYPE name [kind=bricks|steelframe|panels material=NAME thickness=T mass=KG_M2 r=R create=yes rename=NEW delete=yes]"),
    ("OPENINGTYPE", "OPENINGTYPE name [current=yes kind=window|door|other width=W height=H sill=S material=NAME u=U mass=KG_M2 create=yes rename=NEW delete=yes]"),
    ("WALLTYPE", "WALLTYPE name [kind=bricks|steelframe|panels material=NAME thickness=T finisha=NAME finishb=NAME color=N|auto create=yes current=yes rename=NEW delete=yes]"),
    ("FLOOR", "FLOOR name [kind=foundation|floor|roof|tanks|top storeys=N height=H elevation=Y above=FLOOR create=yes rename=NEW delete=yes]"),
    ("SECTION", "SECTION name [shape=rect|circle|I|T|L|C|RHS|CHS b= h= tw= tf= material=NAME create=yes current=yes current_beam=yes rename=NEW delete=yes]"),
    ("MATERIAL", "MATERIAL name [category=concrete|masonry|wood|metal|plaster|insulation|glass|plastic|stone|soil|other density= conductivity= specificheat= texture=NAME e= g= strength= create=yes rename=NEW delete=yes]"),
    ("COAT", "COAT name [kind=render|screed|tiles|membrane|paint|varnish|cladding|other material=NAME thickness=M texture=NAME create=yes rename=NEW delete=yes]"),
    ("FINISH", "FINISH name [create=yes rename=NEW delete=yes]   (its layers: with the Materials tab or the assistant)"),
    ("PAINT", "PAINT finish [p p ...] ids=ID   (the faces nearest the points, default all; finish \"\" removes; a bare PAINT starts the tool)"),
    ("SUPPORT", "SUPPORT free|pinned|fixed [ux=yes uy=yes ...]   [ids=a,b]   (nodes, or members: their first node)"),
    ("STRUCTURE", "STRUCTURE [limit=N analytical=yes]"),
    ("PASTE", "PASTE [scale=F layer=NAME|current elevation=Y]   (the clipboard: a GambasCAD plan goes on the current level, on layer BASE PLAN)"),
    ("FOOTING", "FOOTING x,y,z [x,y,z ...]   [b=M l=M h=M k=KN/M3 rotation=DEG]   (one per point: on the node there)"),
    ("SLAB", "SLAB x,y,z x,y,z [x,y,z x,y,z]   [thickness=M grid=M material=NAME]   (two points: a rectangle with that diagonal)"),
    ("COLUMN", "COLUMN x,y,z [x,y,z]   [section=NAME rotation=DEG]   (one point: up to the level above)"),
    ("BEAM", "BEAM x,y,z x,y,z [x,y,z ...]   [section=NAME rotation=DEG hang=no]   (more points: a chain of beams)"),
    ("PLANE", "PLANE XY|XZ|YZ   (the drawing plane: XZ is the ground)"),
    ("NURBSFIT", "NURBSFIT [density] [p p ...]   (a NURBS surface fitted to the faces of the MESH nearest to the points, or all of them)   [density_v=N degree=3 replace=yes ids=ID]"),
    ("PUSHPULL", "PUSHPULL distance p   [ids=ID]   (the face of the MESH nearest to p moves distance along its outward normal; negative pushes in)"),
    ("DIVIDE", "DIVIDE ids=a,b | DIVIDE p ids=a   (curves drawn on a face are imprinted into it; a free line or polyline is cut at p)   [keep=yes]"),
    ("BREAK", "BREAK ids=a [through=yes] [side=x,y,z] | BREAK p1 p2 ids=a   (a hole or a cut-off piece of a face; or remove a free curve between two points)"),
    ("OFFSET", "OFFSET distance   [shell=yes side=x,y,z ids=a,b]   (a copy grown by distance, negative shrinks; shell=yes hollows a MESH with that wall; side = the side for curves)"),
    ("AREA", "AREA ids=a,b | AREA p1 p2 ... ids=a,b   (the whole surface of each entity, or the face of each one nearest to its point)"),
    ("CUT", "CUT p1 p2 [p3]   (3 points = the plane; 2 = a plane perpendicular to the drawing plane)   [keep=both|front|back side=x,y,z ids=a,b]"),
    ("DISTANCE", "DISTANCE p1 p2 [p3 ...]   (the length of each segment and the total)"),
    ("ANGLE", "ANGLE a vertex b | ANGLE p1 p2 ids=A,B   (the angle at the vertex, or between the faces of A and B nearest to p1 and p2)"),
    ("REVOLVE", "REVOLVE [angle] base [p2]   (around the axis from base to p2, default vertical; angle default 360)   [segments=N ids=a,b]"),
    ("SWEEP", "SWEEP path=ID   (the selection, or ids, along the path)   [base=x,y,z align=no ids=a,b]"),
    ("UNDO", "UNDO"),
    ("REDO", "REDO"),
    ("LIST", "LIST"),
    ("options", "layer=, color=, linetype=, linewidth= also work on LINE, CIRCLE, ARC and POINT"),
];

pub fn help(word: &str) -> &'static str {
    TEXT_HELP.iter().find(|h| h.0 == word).map(|h| h.1).unwrap_or("")
}

/// Commands that are only commands: typed alone they still run (a drawing word alone starts its tool)
const ONLY_COMMANDS: &[&str] = &[
    "ADD", "GET", "ENTITIES", "LAYERS", "INFO", "DELETE", "SET", "UNDO", "REDO", "LIST", "LEVEL", "FLOOR", "WALLTYPE", "CORETYPE", "OPENINGTYPE", "FLOORTYPE",
    "DESTINATION", "ROOM", "SECTION", "MATERIAL", "COAT", "FINISH", "SUPPORT", "STRUCTURE", "QUANTITIES", "ELECTRICAL", "PLUMBING", "HVAC", "LOADS", "WIRING",
    "CIRCUIT", "PIPES", "PASTE", "PLANE", "DISTANCE", "ANGLE", "CUT", "TERRAIN", "STAIRS", "LIFTS", "GRILLAGE", "VIEW", "TRACE", "PUSHPULL",
];
const WITH_ARGS: &[&str] = &[
    "LINE", "CIRCLE", "ARC", "POINT", "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "FILLET", "CHAMFER", "ARRAY", "ARRAYPOLAR", "ARRAYPATH", "STRETCH", "COLUMN",
    "BEAM", "SLAB", "FOOTING", "STAIR", "LIFT", "SHEARWALL", "CONDUIT", "BATHROOM", "PIPE", "REVOLVE", "SWEEP", "AREA", "OFFSET", "DIVIDE", "BREAK", "PAINT", "NURBSFIT",
];

/// Whether the line is for the commands and not to start a tool (`HandlesText`)
pub fn handles(line: &str) -> bool {
    let tok = split_words(line);
    let Some(w) = tok.first() else { return false };
    let w = w.to_uppercase();
    // any other command of this version: typed with its options
    let other = super::cmd::LIST.iter().any(|c| c.0 == w) && !WITH_ARGS.contains(&w.as_str());
    ONLY_COMMANDS.contains(&w.as_str()) || other || (WITH_ARGS.contains(&w.as_str()) && tok.len() > 1)
}

/// The words of a line; what is between quotes is one word
fn split_words(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut have) = (Vec::new(), String::new(), false, false);
    for ch in line.trim().chars() {
        match ch {
            '"' => {
                quote = !quote;
                have = true;
            }
            ' ' | '\t' if !quote => {
                if have {
                    out.push(std::mem::take(&mut cur));
                }
                have = false;
            }
            _ => {
                cur.push(ch);
                have = true;
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

/// Plain numbers only (this line may come from outside too)
fn number(s: &str) -> Option<f64> {
    if !s.starts_with(|c: char| "+-.0123456789".contains(c)) {
        return None;
    }
    s.parse().ok()
}

/// x,y or x,y,z (with @ or not), as written
fn point(s: &str) -> Option<[f64; 3]> {
    let s = s.strip_prefix('@').unwrap_or(s);
    let parts: Vec<&str> = s.split(',').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut f = [0.0; 3];
    for (i, p) in parts.iter().enumerate() {
        f[i] = number(p.trim())?;
    }
    Some(f)
}

fn option_value(key: &str, v: &str) -> Value {
    if key == "ids" {
        return json!(v.split(',').collect::<Vec<_>>());
    }
    if v.contains(',') && key != "layer" && key != "linetype" {
        if let Some(p) = point(v) {
            return json!(p);
        }
    }
    match v.to_lowercase().as_str() {
        "yes" | "y" | "true" | "si" | "s" => return json!(true),
        "no" | "n" | "false" => return json!(false),
        _ => {}
    }
    if key != "layer" && key != "linetype" {
        if let Some(f) = number(v) {
            return json!(f);
        }
    }
    json!(v)
}

/// A line's parts (`ParseTokens`)
#[derive(Default)]
struct Parsed {
    points: Vec<[f64; 3]>,
    raw: Vec<[f64; 3]>,
    numbers: Vec<f64>,
    words: Vec<String>,
    options: Map<String, Value>,
}

impl App {
    /// Runs a typed line (`RunText`): the reply as the command gives it
    pub fn run_text(&mut self, line: &str) -> Value {
        let tok = split_words(line);
        let Some(first) = tok.first() else { return json!({"ok": false, "error": "Empty command"}) };
        let word = first.to_uppercase();
        // ADD takes its JSON as it is
        if word == "ADD" {
            let rest = line.trim()[first.len()..].trim();
            return match serde_json::from_str::<Value>(rest) {
                Ok(Value::Array(a)) => self.cmd("ADD", &json!({"entities": a})),
                Ok(Value::Object(c)) if c.get("entity").is_some_and(Value::is_string) => self.cmd("ADD", &json!({"entity": c})),
                Ok(v @ Value::Object(_)) => self.cmd("ADD", &v),
                _ => json!({"ok": false, "error": format!("ADD needs an entity JSON: {}", help("ADD"))}),
            };
        }
        let ids_words = word == "DELETE" || word == "GET";
        let mut p = Parsed::default();
        for t in &tok[1..] {
            if let Some(eq) = t.find('=').filter(|&k| k > 0) {
                let k = t[..eq].to_lowercase();
                let v = option_value(&k, &t[eq + 1..]);
                p.options.insert(k, v);
            } else if t.starts_with('@') || t.contains(',') {
                let Some(raw) = point(t) else {
                    return json!({"ok": false, "error": format!("Bad point {t}: use x,y or x,y,z, and @dx,dy for relative")});
                };
                let mut f = raw;
                if t.starts_with('@') {
                    for k in 0..3 {
                        f[k] += self.last_typed[k];
                    }
                }
                p.raw.push(raw);
                p.points.push(f);
                self.last_typed = f;
            } else if let Some(n) = number(t).filter(|_| !ids_words) {
                p.numbers.push(n);
            } else {
                p.words.push(t.clone());
            }
        }
        self.run_parsed(&word, p)
    }

    fn run_parsed(&mut self, word: &str, p: Parsed) -> Value {
        let usage = || json!({"ok": false, "error": format!("Usage: {}", help(word))});
        let mut args = Value::Object(p.options.clone());
        let (np, nn, nw) = (p.points.len(), p.numbers.len(), p.words.len());
        let ent = |g: &str| -> Value {
            let mut c = json!({"entity": g});
            for k in ["layer", "linetype", "color", "linewidth"] {
                if let Some(v) = p.options.get(k) {
                    c[k] = v.clone();
                }
            }
            c
        };
        let with_props = |mut c: Value, keys: &[&str]| -> Value {
            for k in keys {
                if let Some(v) = p.options.get(*k) {
                    c["props"][*k] = v.clone();
                }
            }
            c
        };
        let pt = |i: usize| json!(p.points[i]);
        let diff = |a: usize, b: usize| json!([p.points[b][0] - p.points[a][0], p.points[b][1] - p.points[a][1], p.points[b][2] - p.points[a][2]]);
        // the plane through p1 and p2 square to the drawing plane, or through three points
        let plane_normal = |plane: glam::DVec3| -> Option<[f64; 3]> {
            let v = |i: usize| glam::DVec3::from(p.points[i]);
            let n = if np == 3 { (v(1) - v(0)).cross(v(2) - v(0)) } else { (v(1) - v(0)).cross(plane) };
            n.try_normalize().map(|n| n.to_array())
        };
        match word {
            "LINE" => {
                if np < 2 || nn + nw > 0 {
                    return usage();
                }
                let list: Vec<Value> = (0..np - 1).map(|i| { let mut c = ent("LINE"); c["p"] = json!([p.points[i][0], p.points[i][1], p.points[i + 1][0], p.points[i + 1][1]]); c }).collect();
                self.cmd("ADD", &json!({"entities": list}))
            }
            "POINT" => {
                if np < 1 || nn + nw > 0 {
                    return usage();
                }
                let list: Vec<Value> = p.points.iter().map(|f| { let mut c = ent("POINT"); c["p"] = json!([f[0], f[1]]); c }).collect();
                self.cmd("ADD", &json!({"entities": list}))
            }
            "CIRCLE" | "ARC" => {
                let want = if word == "CIRCLE" { 1 } else { 3 };
                if np != 1 || nn != want || nw > 0 {
                    return usage();
                }
                if p.numbers[0] <= 0.0 {
                    return json!({"ok": false, "error": "The radius must be > 0"});
                }
                let mut c = ent(word);
                c["p"] = json!([p.points[0][0], p.points[0][1]]);
                c["props"] = if word == "CIRCLE" { json!({"radius": p.numbers[0]}) } else { json!({"radius": p.numbers[0], "start": p.numbers[1], "end": p.numbers[2]}) };
                self.cmd("ADD", &json!({"entity": c}))
            }
            "MOVE" | "COPY" => {
                if nn + nw > 0 {
                    return usage();
                }
                match np {
                    1 => {
                        args["dx"] = json!(p.raw[0][0]);
                        args["dy"] = json!(p.raw[0][1]);
                        args["dz"] = json!(p.raw[0][2]);
                    }
                    2 => {
                        let d = diff(0, 1);
                        args["dx"] = d[0].clone();
                        args["dy"] = d[1].clone();
                        args["dz"] = d[2].clone();
                    }
                    _ if args.get("dx").is_none() && args.get("dy").is_none() => return usage(),
                    _ => {}
                }
                self.cmd(word, &args)
            }
            "ROTATE" | "SCALE" => {
                if nn > 1 || np > if word == "ROTATE" { 2 } else { 1 } || nw > 0 {
                    return usage();
                }
                if nn == 1 {
                    args[if word == "ROTATE" { "angle" } else { "factor" }] = json!(p.numbers[0]);
                }
                if np >= 1 {
                    args["base"] = pt(0);
                }
                if np == 2 {
                    args["axis"] = diff(0, 1);
                }
                self.cmd(word, &args)
            }
            "MIRROR" | "CUT" => {
                if nw + nn > 0 || !(2..=3).contains(&np) {
                    return usage();
                }
                let Some(n) = plane_normal(self.plane.normal()) else { return json!({"ok": false, "error": "The points do not define a plane"}) };
                args["base"] = pt(0);
                args["normal"] = json!(n);
                self.cmd(word, &args)
            }
            "FILLET" | "CHAMFER" => {
                if nn != 1 || !(1..=2).contains(&np) || nw > 1 {
                    return usage();
                }
                if nw == 1 && (!p.words[0].eq_ignore_ascii_case("corner") || np != 1) {
                    return usage();
                }
                args[if word == "CHAMFER" { "distance" } else { "radius" }] = json!(p.numbers[0]);
                if nw == 1 {
                    args["corner"] = pt(0);
                } else if np == 1 {
                    args["at"] = pt(0);
                } else {
                    args["a"] = pt(0);
                    args["b"] = pt(1);
                }
                self.cmd(word, &args)
            }
            "STRETCH" => {
                if np != 2 || nn > 1 || nw > 0 {
                    return usage();
                }
                args["base"] = pt(0);
                if nn == 1 {
                    args["axis"] = diff(0, 1);
                    args["distance"] = json!(p.numbers[0]);
                } else {
                    args["to"] = pt(1);
                }
                self.cmd(word, &args)
            }
            "ARRAY" => {
                if np != 2 || nn + nw > 0 {
                    return usage();
                }
                args["nx"] = json!(p.points[0][0]);
                args["ny"] = json!(p.points[0][1].max(1.0));
                args["nz"] = json!(p.points[0][2].max(1.0));
                args["dx"] = json!(p.points[1][0]);
                args["dy"] = json!(p.points[1][1]);
                args["dz"] = json!(p.points[1][2]);
                for k in ["nx", "ny", "nz"] {
                    args[k] = json!(args[k].as_f64().unwrap_or(1.0) as u64);
                }
                self.cmd(word, &args)
            }
            "ARRAYPOLAR" => {
                if !(1..=2).contains(&nn) || !(1..=2).contains(&np) || nw > 0 {
                    return usage();
                }
                args["n"] = json!(p.numbers[0] as u64);
                if nn == 2 {
                    args["angle"] = json!(p.numbers[1]);
                }
                args["base"] = pt(0);
                if np == 2 {
                    args["axis"] = diff(0, 1);
                }
                self.cmd(word, &args)
            }
            "ARRAYPATH" => {
                if !(1..=2).contains(&nn) || np + nw > 0 {
                    return usage();
                }
                args["n"] = json!(p.numbers[0] as u64);
                if nn == 2 {
                    args["distance"] = json!(p.numbers[1]);
                }
                self.cmd(word, &args)
            }
            "NURBSFIT" => {
                if nn > 1 || nw > 0 {
                    return usage();
                }
                if nn == 1 {
                    args["density"] = json!(p.numbers[0]);
                }
                if np > 0 {
                    args["at"] = json!(p.points);
                }
                self.cmd(word, &args)
            }
            "PUSHPULL" => {
                if nn != 1 || np != 1 || nw > 0 {
                    return usage();
                }
                args["distance"] = json!(p.numbers[0]);
                args["at"] = pt(0);
                self.cmd(word, &args)
            }
            "DIVIDE" => {
                if nn + nw > 0 || np > 1 {
                    return usage();
                }
                if np == 1 {
                    args["at"] = pt(0);
                }
                self.cmd(word, &args)
            }
            "BREAK" => {
                if nn + nw > 0 || np == 1 || np > 2 {
                    return usage();
                }
                if np == 2 {
                    args["at"] = json!(p.points);
                }
                self.cmd(word, &args)
            }
            "OFFSET" => {
                if nn != 1 || np + nw > 0 {
                    return usage();
                }
                args["distance"] = json!(p.numbers[0]);
                self.cmd(word, &args)
            }
            "AREA" => {
                if nn + nw > 0 {
                    return usage();
                }
                if np > 0 {
                    args["at"] = json!(p.points);
                }
                self.cmd(word, &args)
            }
            "DISTANCE" => {
                if np < 2 || nn + nw > 0 {
                    return usage();
                }
                args["points"] = json!(p.points);
                self.cmd(word, &args)
            }
            "ANGLE" => {
                if nn + nw > 0 {
                    return usage();
                }
                if args.get("ids").is_some() {
                    if np != 2 {
                        return usage();
                    }
                    args["at"] = json!(p.points);
                } else {
                    if np != 3 {
                        return usage();
                    }
                    args["points"] = json!(p.points);
                }
                self.cmd(word, &args)
            }
            "PLANE" => {
                if nw > 1 || nn + np > 0 {
                    return usage();
                }
                if nw == 1 {
                    args["plane"] = json!(p.words[0]);
                }
                self.cmd(word, &args)
            }
            "REVOLVE" => {
                if nn > 1 || !(1..=2).contains(&np) || nw > 0 {
                    return usage();
                }
                if nn == 1 {
                    args["angle"] = json!(p.numbers[0]);
                }
                args["base"] = pt(0);
                if np == 2 {
                    args["to"] = pt(1);
                }
                self.cmd(word, &args)
            }
            "SWEEP" => {
                if nn + np + nw > 0 || args.get("path").is_none() {
                    return usage();
                }
                if let Some(f) = args["path"].as_f64() {
                    args["path"] = json!(format!("{f}"));
                }
                self.cmd(word, &args)
            }
            "DELETE" | "GET" => {
                if np > 0 {
                    return usage();
                }
                if nw > 0 {
                    if word == "GET" {
                        args["ids"] = json!([p.words[0]]);
                    } else {
                        args["ids"] = json!(p.words);
                    }
                }
                if word == "GET" && args.get("ids").is_none() {
                    return usage();
                }
                self.cmd(word, &args)
            }
            "ENTITIES" => {
                if nn + nw > 0 || (np != 0 && np != 2) {
                    return usage();
                }
                if np == 2 {
                    let (a, b) = (p.points[0], p.points[1]);
                    args["bbox"] = json!([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]);
                }
                self.cmd(word, &args)
            }
            "SET" | "LAYERS" | "INFO" | "UNDO" | "REDO" => {
                if np + nn + nw > 0 {
                    return usage();
                }
                // SET's other options are the named properties
                if word == "SET" {
                    let mut props = Map::new();
                    let o = args.as_object_mut().unwrap();
                    for k in o.keys().cloned().collect::<Vec<_>>() {
                        if !["ids", "layer", "color", "linetype", "linewidth", "props"].contains(&k.as_str()) {
                            props.insert(k.clone(), o.remove(&k).unwrap());
                        }
                    }
                    if !props.is_empty() {
                        args["props"] = Value::Object(props);
                    }
                }
                self.cmd(word, &args)
            }
            "PAINT" => {
                if nw > 1 || nn > 0 {
                    return usage();
                }
                args["finish"] = json!(p.words.first().cloned().unwrap_or_default());
                if np > 0 {
                    args["at"] = json!(p.points);
                }
                self.cmd(word, &args)
            }
            "LEVEL" | "FLOOR" | "WALLTYPE" | "CORETYPE" | "OPENINGTYPE" | "FLOORTYPE" | "DESTINATION" | "SECTION" | "MATERIAL" | "COAT" | "FINISH" | "CIRCUIT" => {
                if nw != 1 || np + nn > 0 {
                    return usage();
                }
                args["name"] = json!(p.words[0]);
                self.cmd(word, &args)
            }
            "ROOM" => {
                if nw > 1 || np + nn > 0 {
                    return usage();
                }
                if nw == 1 {
                    args["name"] = json!(p.words[0]);
                }
                self.cmd(word, &args)
            }
            "QUANTITIES" | "ELECTRICAL" | "CONDUIT" | "PLUMBING" | "HVAC" | "LOADS" | "WIRING" | "BATHROOM" | "PIPE" | "PIPES" | "TERRAIN" | "STAIRS" | "LIFTS"
            | "GRILLAGE" | "VIEW" | "TRACE" => {
                if nw + np + nn > 0 {
                    return usage();
                }
                self.cmd(word, &args)
            }
            "SUPPORT" => {
                if nw > 1 || np + nn > 0 {
                    return usage();
                }
                if nw == 1 {
                    args["kind"] = json!(p.words[0].to_lowercase());
                }
                self.cmd(word, &args)
            }
            "STRUCTURE" => {
                if np + nw > 0 {
                    return usage();
                }
                self.cmd(word, &args)
            }
            "PASTE" => {
                if np + nw + nn > 0 {
                    return usage();
                }
                // the text given; else the window's paste (Ctrl+V) brings the clipboard
                match args["text"].as_str().map(String::from) {
                    Some(t) => self.paste_text(&t),
                    None => json!({"ok": false, "error": "Paste with Ctrl+V (or give text=...)"}),
                }
            }
            "COLUMN" => {
                if !(1..=2).contains(&np) || nn + nw > 0 {
                    return usage();
                }
                let a = p.points[0];
                let b = if np == 2 { p.points[1] } else { [a[0], self.column_top(a[1]), a[2]] };
                let mut c = ent("COLUMN");
                c["pts"] = json!([a[0], a[1], a[2], b[0], b[1], b[2]]);
                let c = with_props(c, &["section", "rotation", "flip", "releasei", "releasej"]);
                self.cmd("ADD", &json!({"entity": c}))
            }
            "BEAM" => {
                if np < 2 || nn + nw > 0 {
                    return usage();
                }
                let list: Vec<Value> = (0..np - 1)
                    .map(|i| {
                        let (a, b) = (p.points[i], p.points[i + 1]);
                        let mut c = ent("BEAM");
                        c["pts"] = json!([a[0], a[1], a[2], b[0], b[1], b[2]]);
                        with_props(c, &["section", "rotation", "flip", "releasei", "releasej", "hang"])
                    })
                    .collect();
                self.cmd("ADD", &json!({"entities": list}))
            }
            "LIFT" | "STAIR" => {
                if np != 1 || nn + nw > 0 {
                    return usage();
                }
                let mut c = ent(word);
                c["pts"] = pt(0);
                let keys: &[&str] = if word == "LIFT" {
                    &["bottom", "top", "machine", "label", "material", "width", "depth", "wall", "rotation", "pit", "overhead", "door_width", "door_height", "car_width", "car_depth", "power", "foot_b", "foot_h", "k", "persons", "phases"]
                } else {
                    &["material", "shape", "bottom", "top", "turn", "label", "width", "riser", "tread", "waist", "landing", "gap", "rotation", "radius", "g", "p", "risers", "split"]
                };
                let c = with_props(c, keys);
                self.cmd("ADD", &json!({"entities": [c]}))
            }
            "SHEARWALL" => {
                if np != 2 || nn + nw > 0 {
                    return usage();
                }
                let mut c = ent("SHEARWALL");
                let (a, b) = (p.points[0], p.points[1]);
                c["pts"] = json!([a[0], a[1], a[2], b[0], b[1], b[2]]);
                let c = with_props(c, &["material", "level", "openings", "label", "thickness", "below", "above"]);
                self.cmd("ADD", &json!({"entities": [c]}))
            }
            "FOOTING" => {
                if np < 1 || nn + nw > 0 {
                    return usage();
                }
                let list: Vec<Value> = p.points.iter().map(|a| { let mut c = ent("FOOTING"); c["pts"] = json!(a); with_props(c, &["material", "b", "l", "h", "k", "dx", "dz", "rotation", "depth"]) }).collect();
                self.cmd("ADD", &json!({"entities": list}))
            }
            "SLAB" => {
                if (np != 2 && np != 4) || nn + nw > 0 {
                    return usage();
                }
                let mut c = ent("SLAB");
                c["pts"] = if np == 2 {
                    let (f, g) = (p.points[0], p.points[1]);
                    json!([f[0], f[1], f[2], g[0], f[1], f[2], g[0], f[1], g[2], f[0], f[1], g[2]])
                } else {
                    json!(p.points.iter().flatten().collect::<Vec<_>>())
                };
                c["props"] = json!({});
                let mut c = with_props(c, &["material", "thickness", "grid", "g", "p", "lightened", "hang", "showgrid", "floortype", "destination"]);
                // typed by hand it also starts with the standard ones, unless its load was given
                let d = self.doc.as_ref().unwrap();
                if c["props"].get("floortype").is_none() && c["props"].get("g").is_none() {
                    c["props"]["floortype"] = json!(d.project.current.extra.get("floor_type").and_then(Value::as_str).unwrap_or(""));
                }
                if c["props"].get("destination").is_none() && c["props"].get("p").is_none() {
                    c["props"]["destination"] = json!(d.project.current.extra.get("destination").and_then(Value::as_str).unwrap_or(""));
                }
                self.cmd("ADD", &json!({"entity": c}))
            }
            "LIST" => json!({"ok": true, "usage": TEXT_HELP.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>()}),
            // a command without its own form (FIXTUREMODEL...): its options, and a word as its name
            w if super::cmd::LIST.iter().any(|c| c.0 == w) => {
                if np + nn > 0 || nw > 1 {
                    return json!({"ok": false, "error": format!("Usage: {w} key=value ...")});
                }
                if nw == 1 {
                    args["name"] = json!(p.words[0]);
                }
                self.cmd(w, &args)
            }
            _ => json!({"ok": false, "error": format!("Unknown command {word}")}),
        }
    }

    /// A column typed with one point goes up to the level above it (`cadColumn.TopOf`)
    fn column_top(&self, y: f64) -> f64 {
        let d = self.doc.as_ref().unwrap();
        let mut el: Vec<f64> = d.project.levels.iter().map(|l| l.elevation).collect();
        el.sort_by(f64::total_cmp);
        el.into_iter().find(|e| *e > y + 1e-6).unwrap_or(y + 3.0)
    }
}
