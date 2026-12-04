// A storey's plan, drawn as SVG: what the storey's walls and columns occupy, cut and filled; the slabs and
// footings as light outlines; the beams above dashed. Seen from above: x to the right, z down the page.
// Wheel zooms, dragging pans, a click picks an element (or a point, to pin a note). The notes' pins of the storey.
// Approximate, as the shapes are: the designer's own plans will come with what it publishes.

import type { Design, Shape, Vec } from "./design";
import type { Pin } from "./viewer";

const NS = "http://www.w3.org/2000/svg";

export class Plan {
  private svg = document.createElementNS(NS, "svg");
  private layer = document.createElementNS(NS, "g");
  private pinLayer = document.createElementNS(NS, "g");
  private view = { x: 0, y: 0, w: 10, h: 10 };
  private byId = new Map<string, SVGElement>();
  private picked: string | null = null;
  private elevation = 0;

  onPick: (id: string, point: Vec | null) => void = () => {};
  onPin: (id: string) => void = () => {};

  constructor(private host: HTMLElement) {
    this.svg.classList.add("plan");
    this.svg.append(this.layer, this.pinLayer);
    host.appendChild(this.svg);
    this.listen();
    new ResizeObserver(() => this.applyView()).observe(host);
  }

  set cursor(c: string) {
    this.svg.style.cursor = c;
  }

  /** Draws one storey: the shapes on it that are shown */
  draw(d: Design, storey: string, shown: Set<string>) {
    this.layer.replaceChildren();
    this.byId.clear();
    this.elevation = d.elevations.get(storey) ?? 0;
    // order: slabs and footings under, then walls and columns, beams on top
    const order = ["Mesh", "Footing", "Slab", "Wall", "Column", "Beam"];
    const items = d.shapes
      .filter((s) => shown.has(s.id) && d.info.get(s.id)?.level === storey && s.base)
      .sort((a, b) => order.indexOf(d.info.get(a.id)!.kind) - order.indexOf(d.info.get(b.id)!.kind));
    for (const s of items) {
      const kind = d.info.get(s.id)!.kind;
      const el = document.createElementNS(NS, "polygon");
      el.setAttribute("points", footprint(s).map(([x, z]) => `${x},${z}`).join(" "));
      el.classList.add("p-" + kind.toLowerCase());
      el.dataset.id = s.id;
      if (kind === "Wall" || kind === "Column") el.style.fill = s.color;
      this.layer.appendChild(el);
      this.byId.set(s.id, el);
    }
    if (this.picked) this.select(this.picked);
  }

  /** Frames the whole storey */
  fit() {
    const box = this.layer.getBBox();
    if (!box.width && !box.height) return;
    const m = Math.max(box.width, box.height) * 0.08 + 0.5;
    this.view = { x: box.x - m, y: box.y - m, w: box.width + 2 * m, h: box.height + 2 * m };
    this.applyView();
  }

  select(id: string) {
    if (this.picked) this.byId.get(this.picked)?.classList.remove("picked");
    this.picked = id || null;
    if (id) this.byId.get(id)?.classList.add("picked");
  }

  /** The pins of the notes on this storey */
  setPins(pins: Pin[]) {
    this.pinLayer.replaceChildren();
    const r = Math.max(this.view.w, this.view.h) / 70;
    for (const p of pins) {
      const g = document.createElementNS(NS, "g");
      g.classList.add("pin");
      g.dataset.pin = p.id;
      const c = document.createElementNS(NS, "circle");
      c.setAttribute("cx", String(p.point[0]));
      c.setAttribute("cy", String(p.point[2]));
      c.setAttribute("r", String(r));
      c.style.fill = p.color;
      const t = document.createElementNS(NS, "text");
      t.setAttribute("x", String(p.point[0]));
      t.setAttribute("y", String(p.point[2]));
      t.setAttribute("font-size", String(r * 1.2));
      t.textContent = String(p.number);
      g.append(c, t);
      this.pinLayer.appendChild(g);
    }
  }

  private applyView() {
    const w = this.host.clientWidth || 1, h = this.host.clientHeight || 1;
    // keep the proportions of the window
    const v = this.view;
    const scale = Math.max(v.w / w, v.h / h);
    const cx = v.x + v.w / 2, cy = v.y + v.h / 2;
    this.view = { x: cx - (w * scale) / 2, y: cy - (h * scale) / 2, w: w * scale, h: h * scale };
    this.svg.setAttribute("viewBox", `${this.view.x} ${this.view.y} ${this.view.w} ${this.view.h}`);
  }

  private toModel(e: MouseEvent): [number, number] {
    const r = this.svg.getBoundingClientRect();
    return [this.view.x + ((e.clientX - r.left) / r.width) * this.view.w, this.view.y + ((e.clientY - r.top) / r.height) * this.view.h];
  }

  private listen() {
    this.svg.addEventListener("wheel", (e) => {
      e.preventDefault();
      const [mx, my] = this.toModel(e);
      const f = e.deltaY > 0 ? 1.15 : 1 / 1.15;
      const v = this.view;
      this.view = { x: mx - (mx - v.x) * f, y: my - (my - v.y) * f, w: v.w * f, h: v.h * f };
      this.applyView();
    }, { passive: false });
    let down: { x: number; y: number; view: { x: number; y: number; w: number; h: number } } | null = null;
    let moved = 0;
    this.svg.addEventListener("pointerdown", (e) => {
      down = { x: e.clientX, y: e.clientY, view: { ...this.view } };
      moved = 0;
      this.svg.setPointerCapture(e.pointerId);
    });
    this.svg.addEventListener("pointermove", (e) => {
      if (!down) return;
      const r = this.svg.getBoundingClientRect();
      moved = Math.max(moved, Math.hypot(e.clientX - down.x, e.clientY - down.y));
      if (moved < 4) return;
      this.view = {
        ...down.view,
        x: down.view.x - ((e.clientX - down.x) / r.width) * down.view.w,
        y: down.view.y - ((e.clientY - down.y) / r.height) * down.view.h,
      };
      this.svg.setAttribute("viewBox", `${this.view.x} ${this.view.y} ${this.view.w} ${this.view.h}`);
    });
    this.svg.addEventListener("pointerup", (e) => {
      if (!down) return;
      down = null;
      if (moved >= 4 || e.button !== 0) return;
      const target = document.elementFromPoint(e.clientX, e.clientY) as SVGElement | null;
      const pin = target?.closest<SVGGElement>(".pin");
      if (pin) {
        this.onPin(pin.dataset.pin!);
        return;
      }
      const id = target?.dataset?.id || "";
      const [x, z] = this.toModel(e);
      this.select(id);
      this.onPick(id, [x, this.elevation + 1.2, z]);
    });
  }
}

/** A prism seen from above: its base when pushed upwards; base and its pushed copy when pushed sideways (beams) */
function footprint(s: Shape): [number, number][] {
  const b = s.base!, p = s.push!;
  const pts: [number, number][] = [];
  for (let i = 0; i < b.length; i += 3) pts.push([b[i], b[i + 2]]);
  if (Math.abs(p[0]) + Math.abs(p[2]) < 1e-6) return pts;
  // a beam: the hull of the base and the base moved along the push
  const all = [...pts, ...pts.map(([x, z]) => [x + p[0], z + p[2]] as [number, number])];
  return hull(all);
}

function hull(points: [number, number][]): [number, number][] {
  const pts = [...points].sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const cross = (o: number[], a: number[], b: number[]) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const lower: [number, number][] = [], upper: [number, number][] = [];
  for (const p of pts) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) <= 0) lower.pop();
    lower.push(p);
  }
  for (const p of pts.reverse()) {
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], p) <= 0) upper.pop();
    upper.push(p);
  }
  return [...lower.slice(0, -1), ...upper.slice(0, -1)];
}
