// A sumi-designer file (.designer-proj, JSON) turned into shapes the viewer draws: each element of the model is a
// prism (a flat base polygon pushed along a vector) or a list of triangles, with what the side panel shows.
// The same rules as the Gambas test's Design.module, line for line, so the two can be compared.
// The geometry is approximate on purpose (walls without openings, rising to the next level; beams hanging from
// their axis): this is a test of the viewer, not the designer's own 3D.

export type Vec = [number, number, number];

export interface Shape {
  id: string;
  color: string;
  base?: number[];    // a prism: the base polygon, x y z of each point...
  push?: Vec;         // ...and the vector it is pushed along
  tris?: number[];    // or triangles: three points each
}

export interface Info {
  kind: string;       // Column, Beam, Wall...
  layer: string;      // Structure/Columns
  type: string;       // the section or wall type: R30x30, Brick 18
  level: string;      // the storey
  size: string;       // its measures, as text
  concrete: number;   // m³ of concrete (structure), for the totals
  area: number;       // m² (walls, slabs, meshes)
}

export interface Design {
  name: string;
  shapes: Shape[];
  info: Map<string, Info>;
  levels: string[];   // the storeys, low to high
  elevations: Map<string, number>;  // storey -> its elevation
  skipped: number;    // elements not understood
}

// ---- vectors

const add = (a: Vec, b: Vec): Vec => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const mul = (a: Vec, f: number): Vec => [a[0] * f, a[1] * f, a[2] * f];
const cross = (a: Vec, b: Vec): Vec => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const len = (a: Vec) => Math.hypot(a[0], a[1], a[2]);
const unit = (a: Vec): Vec => (len(a) ? mul(a, 1 / len(a)) : [0, 0, 0]);
const UP: Vec = [0, 1, 0];

const m = (n: number, digits = 2) => n.toFixed(digits);

/** Reads a design; throws if it isn't a sumi-designer file */
export function readDesign(name: string, file: any): Design {
  if (!file || file.format !== "designer-e") throw new Error("Not a sumi-designer file");

  const sections = new Map<string, [number, number]>();
  for (const s of file.sections || []) sections.set(s.Name, [Number(s.B), Number(s.H)]);
  const walls = new Map<string, number>();
  for (const w of file.wall_types || []) walls.set(w.Name, Number(w.Thickness));
  const lv = (file.levels || []).map((l: any) => ({ name: String(l.Name), elevation: Number(l.Elevation) }));
  lv.sort((a: any, b: any) => a.elevation - b.elevation);

  const d: Design = {
    name, shapes: [], info: new Map(), levels: lv.map((l: any) => l.name), skipped: 0,
    elevations: new Map(lv.map((l: any) => [l.name, l.elevation])),
  };

  // the storey an element belongs to: the highest level at or below its lowest point
  // (the lowest level for what is below them all, such as footings)
  const levelOf = (y: number) => {
    if (!lv.length) return "(no storeys)";
    for (let i = lv.length - 1; i >= 0; i--) if (lv[i].elevation <= y + 0.05) return lv[i].name;
    return lv[0].name;
  };

  const describe = (e: any, kind: string, type: string, size: string, minY: number, concrete = 0, area = 0) =>
    d.info.set(e.id, { kind, layer: e.layer || "0", type, level: levelOf(minY), size, concrete, area });

  // a prism: returns its volume = the base's area vector · the push
  const prism = (e: any, color: string, base: Vec[], push: Vec) => {
    let area: Vec = [0, 0, 0];
    let minY = base[0][1];
    base.forEach((p, i) => {
      area = add(area, mul(cross(p, base[(i + 1) % base.length]), 0.5));
      minY = Math.min(minY, p[1], p[1] + push[1]);
    });
    d.shapes.push({ id: e.id, color, base: base.flat(), push });
    return { volume: Math.abs(area[0] * push[0] + area[1] * push[1] + area[2] * push[2]), minY };
  };

  const pt = (e: any, i: number): Vec => [Number(e.pts[i * 3]), Number(e.pts[i * 3 + 1]), Number(e.pts[i * 3 + 2])];
  const fp = (e: any, i: number, dflt: number) => (e.fparam && i < e.fparam.length ? Number(e.fparam[i]) : dflt);
  const sp = (e: any, i: number) => (e.sparam && i < e.sparam.length && e.sparam[i] != null ? String(e.sparam[i]) : "");

  const member = (e: any) => {
    const a = pt(e, 0), b = pt(e, 1), axis = sub(b, a);
    const section = sp(e, 0);
    const [B, H] = sections.get(section) || [0.2, 0.2];
    if (e.entity === "COLUMN") {
      // a column: its section turned by its angle around the vertical, centred on the axis
      const ang = (fp(e, 0, 0) * Math.PI) / 180;
      const u: Vec = [Math.cos(ang), 0, Math.sin(ang)], w: Vec = [-Math.sin(ang), 0, Math.cos(ang)];
      const base = [[1, 1], [-1, 1], [-1, -1], [1, -1]].map(([i, j]) => add(a, add(mul(u, (i * B) / 2), mul(w, (j * H) / 2))));
      const r = prism(e, "#8d939c", base, axis);
      describe(e, "Column", section, `Height ${m(len(axis))} m, concrete ${m(r.volume, 3)} m³`, r.minY, r.volume);
    } else {
      // a beam: its top on the axis, as wide as the section across it
      let u = unit(cross(axis, UP));
      if (!len(u)) u = [1, 0, 0];
      const base = [add(a, mul(u, B / 2)), add(a, mul(u, -B / 2)), add(add(a, mul(u, -B / 2)), mul(UP, -H)), add(add(a, mul(u, B / 2)), mul(UP, -H))];
      const r = prism(e, "#a7adb6", base, axis);
      describe(e, "Beam", section, `Span ${m(len(axis))} m, concrete ${m(r.volume, 3)} m³`, r.minY, r.volume);
    }
  };

  const footing = (e: any) => {
    const p = pt(e, 0), B = fp(e, 0, 1), L = fp(e, 1, 1), H = fp(e, 2, 0.4), y = p[1] - H;
    const base: Vec[] = [[p[0] - B / 2, y, p[2] - L / 2], [p[0] + B / 2, y, p[2] - L / 2], [p[0] + B / 2, y, p[2] + L / 2], [p[0] - B / 2, y, p[2] + L / 2]];
    const r = prism(e, "#7f7569", base, [0, H, 0]);
    describe(e, "Footing", sp(e, 0), `${m(B)} × ${m(L)} × ${m(H)} m, concrete ${m(B * L * H, 3)} m³`, r.minY, B * L * H);
  };

  const slab = (e: any) => {
    const t = fp(e, 0, 0.12);
    const base: Vec[] = [];
    for (let i = 0; i < e.pts.length / 3; i++) {
      const p = pt(e, i);
      base.push([p[0], p[1] - t, p[2]]);
    }
    const r = prism(e, "#cbc5b8", base, [0, t, 0]);
    describe(e, "Slab", sp(e, 0), `Area ${m(r.volume / t)} m², ${m(t)} m thick, concrete ${m(r.volume, 3)} m³`, r.minY + t, r.volume, r.volume / t);   // a slab is the floor of the storey on it
  };

  const wall = (e: any) => {
    const a = pt(e, 0), b = pt(e, 1), type = sp(e, 0);
    const t = walls.get(type) ?? 0.15;
    // up to the next level
    const next = lv.find((l: any) => l.elevation > a[1] + 0.01);
    const h = next ? next.elevation - a[1] : 3;
    const n = mul(unit(cross(sub(b, a), UP)), t / 2);
    const r = prism(e, "#d4a27c", [add(a, n), add(b, n), sub(b, n), sub(a, n)], [0, h, 0]);
    const length = len(sub(b, a));
    describe(e, "Wall", type, `Length ${m(length)} m, height ${m(h)} m, ${m(t)} m thick, ${m(length * h)} m² (openings not subtracted)`, r.minY, 0, length * h);
  };

  const mesh = (e: any) => {
    if (!e.faces) return;
    const tris: number[] = [];
    let area = 0, minY = Infinity;
    for (const f of e.faces) {
      const p = (i: number): Vec => [Number(f[i * 3]), Number(f[i * 3 + 1]), Number(f[i * 3 + 2])];
      for (let i = 1; i < f.length / 3 - 1; i++) {
        const [p0, p1, p2] = [p(0), p(i), p(i + 1)];
        tris.push(...p0, ...p1, ...p2);
        area += len(cross(sub(p1, p0), sub(p2, p0))) / 2;
        minY = Math.min(minY, p0[1], p1[1], p2[1]);
      }
    }
    if (!tris.length) return;
    d.shapes.push({ id: e.id, color: "#9db6c8", tris });
    describe(e, "Mesh", "", `Surface ${m(area)} m²`, minY, 0, area);
  };

  for (const model of file.Models || []) {
    if (!model.IsModel) continue;
    for (const e of model.entities || []) {
      try {
        switch (e.entity) {
          case "COLUMN": case "BEAM": member(e); break;
          case "FOOTING": footing(e); break;
          case "SLAB": slab(e); break;
          case "WALL": wall(e); break;
          case "MESH": mesh(e); break;
        }
      } catch {
        d.skipped++;
      }
    }
  }
  return d;
}
