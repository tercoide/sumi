// The 3D view: three.js, on the person's graphics card. Turning (left drag), panning (right drag), zooming (wheel)
// and picking (a click) all happen here. It also shows the notes' pins, gives the camera as a BCF viewpoint and
// takes one back, and makes a snapshot picture for a note.

import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import type { Shape, Vec } from "./design";

/** The page's colours (style.css), so the 3D view follows light and dark mode */
function theme() {
  const css = getComputedStyle(document.documentElement);
  const get = (name: string) => css.getPropertyValue(name).trim();
  return {
    top: get("--view-top"), bottom: get("--view-bottom"), gridMajor: get("--grid-major"),
    gridMinor: get("--grid-minor"), edge: get("--edge"), picked: get("--accent"),
  };
}

/** A vertical gradient for the background, as a texture */
function sky(top: string, bottom: string) {
  const c = document.createElement("canvas");
  c.width = 2;
  c.height = 256;
  const g = c.getContext("2d")!;
  const grad = g.createLinearGradient(0, 0, 0, 256);
  grad.addColorStop(0, top);
  grad.addColorStop(1, bottom);
  g.fillStyle = grad;
  g.fillRect(0, 0, 2, 256);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}

/** A BCF perspective camera: where it is, where it looks, which way is up (Y up, as the design) */
export interface Camera {
  position: Vec;
  direction: Vec;
  up: Vec;
  fov: number;
}

export interface Pin {
  id: string;         // the note's guid
  number: number;     // shown on the pin
  point: Vec;
  color: string;      // by the note's status
}

export type Preset = "iso" | "top" | "front" | "side";

export class Viewer {
  private scene = new THREE.Scene();
  private camera = new THREE.PerspectiveCamera(45, 1, 0.05, 2000);
  private renderer = new THREE.WebGLRenderer({ antialias: true });
  private controls: OrbitControls;
  private model = new THREE.Group();
  private pins = new THREE.Group();
  private grid: THREE.GridHelper | null = null;
  private gridSize = 10;
  private byId = new Map<string, THREE.Mesh>();
  private picked: string | null = null;
  private colors = theme();
  private edges = new THREE.LineBasicMaterial({ color: this.colors.edge });
  private box = new THREE.Box3();

  /** Called with the element clicked ("" = nothing) and the point hit (null = nothing) */
  onPick: (id: string, point: Vec | null) => void = () => {};
  /** Called when a note's pin is clicked */
  onPin: (id: string) => void = () => {};

  constructor(private host: HTMLElement) {
    this.scene.background = sky(this.colors.top, this.colors.bottom);
    matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => this.restyle());
    this.scene.add(new THREE.HemisphereLight("#ffffff", "#8a8070", 1.6));
    const sun = new THREE.DirectionalLight("#ffffff", 1.8);
    sun.position.set(30, 50, 20);
    this.scene.add(sun, this.model, this.pins);
    this.renderer.setPixelRatio(window.devicePixelRatio);
    this.renderer.domElement.style.display = "block";
    this.renderer.domElement.style.touchAction = "none";
    host.appendChild(this.renderer.domElement);
    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    new ResizeObserver(() => this.resize()).observe(host);
    this.resize();
    this.listenForClicks();
    this.renderer.setAnimationLoop(() => {
      if (!this.host.offsetParent) return;     // hidden (the plan is shown): don't draw
      this.controls.update();
      this.renderer.render(this.scene, this.camera);
    });
  }

  set cursor(c: string) {
    this.renderer.domElement.style.cursor = c;
  }

  private resize() {
    const w = this.host.clientWidth, h = this.host.clientHeight;
    if (!w || !h) return;
    this.renderer.setSize(w, h);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
  }

  // a click (not a drag) picks the pin or element under the pointer
  private listenForClicks() {
    const canvas = this.renderer.domElement;
    let down: [number, number] | null = null;
    canvas.addEventListener("pointerdown", (e) => { down = [e.clientX, e.clientY]; });
    canvas.addEventListener("pointerup", (e) => {
      if (!down || e.button !== 0) return;
      const moved = Math.hypot(e.clientX - down[0], e.clientY - down[1]);
      down = null;
      if (moved > 4) return;
      const r = canvas.getBoundingClientRect();
      const ndc = new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
      const ray = new THREE.Raycaster();
      ray.setFromCamera(ndc, this.camera);
      const pin = ray.intersectObjects(this.pins.children, false)[0];
      if (pin) {
        this.onPin(pin.object.userData.id);
        return;
      }
      const shown = this.model.children.filter((o) => o.visible);
      const hit = ray.intersectObjects(shown, false)[0];
      const id = hit ? (hit.object.userData.id as string) : "";
      this.select(id);
      this.onPick(id, hit ? [hit.point.x, hit.point.y, hit.point.z] : null);
    });
  }

  /** Draws these shapes instead of what was shown */
  show(shapes: Shape[]) {
    for (const o of [...this.model.children]) {
      this.model.remove(o);
      o.traverse((x: any) => { x.geometry?.dispose(); if (x.material !== this.edges) x.material?.dispose(); });
    }
    this.byId.clear();
    this.picked = null;
    for (const s of shapes) {
      let g: THREE.BufferGeometry;
      try {
        g = s.tris ? finish(s.tris) : prismGeometry(s.base!, s.push!);
      } catch (err) {
        console.warn("viewer: skipped", s.id, err);
        continue;
      }
      const mesh = new THREE.Mesh(g, new THREE.MeshStandardMaterial({
        color: s.color, roughness: 0.85, side: THREE.DoubleSide,
        polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1,
      }));
      mesh.userData = { id: s.id, color: s.color };
      mesh.add(new THREE.LineSegments(new THREE.EdgesGeometry(g, 25), this.edges));   // its edges go with it
      this.model.add(mesh);
      this.byId.set(s.id, mesh);
    }
    this.box = new THREE.Box3().setFromObject(this.model);
    this.makeGrid();
    this.view("iso");
  }

  /** Shows only the elements whose id is in the set */
  showOnly(ids: Set<string>) {
    for (const [id, mesh] of this.byId) mesh.visible = ids.has(id);
    if (this.picked && !ids.has(this.picked)) this.select("");
  }

  select(id: string) {
    const old = this.picked ? this.byId.get(this.picked) : undefined;
    if (old) (old.material as THREE.MeshStandardMaterial).color.set(old.userData.color);
    this.picked = id || null;
    const now = id ? this.byId.get(id) : undefined;
    if (now) (now.material as THREE.MeshStandardMaterial).color.set(this.colors.picked);
  }

  /** The colour of an element (to show beside its name) */
  colorOf(id: string) {
    return (this.byId.get(id)?.userData.color as string) || "";
  }

  /** The notes' pins: a numbered disc, always facing the camera, drawn over the model */
  setPins(pins: Pin[]) {
    for (const o of [...this.pins.children]) {
      this.pins.remove(o);
      const s = o as THREE.Sprite;
      s.material.map?.dispose();
      s.material.dispose();
    }
    const size = Math.max(0.35, this.box.isEmpty() ? 0.5 : this.box.getSize(new THREE.Vector3()).length() / 45);
    for (const p of pins) {
      const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map: pinTexture(p.number, p.color), depthTest: false }));
      sprite.position.set(...p.point);
      sprite.scale.set(size, size, 1);
      sprite.center.set(0.5, 0.1);
      sprite.renderOrder = 10;
      sprite.userData = { id: p.id };
      this.pins.add(sprite);
    }
  }

  /** Looks at the whole model from a side */
  view(preset: Preset) {
    if (this.box.isEmpty()) return;
    const c = this.box.getCenter(new THREE.Vector3());
    const r = this.box.getSize(new THREE.Vector3()).length() / 2;
    const d = r / Math.sin((this.camera.fov * Math.PI) / 360);
    const dir = { iso: [1, 0.75, 1], top: [0, 1, 0.0001], front: [0, 0.15, 1], side: [1, 0.15, 0] }[preset];
    this.camera.position.copy(c).add(new THREE.Vector3(...(dir as Vec)).normalize().multiplyScalar(d));
    this.camera.near = d / 100;
    this.camera.far = d * 20;
    this.camera.updateProjectionMatrix();
    this.controls.target.copy(c);
    this.controls.update();
  }

  fit() {
    this.view("iso");
  }

  /** The camera, as a BCF viewpoint */
  getCamera(): Camera {
    const dir = new THREE.Vector3().subVectors(this.controls.target, this.camera.position).normalize();
    const p = this.camera.position;
    return { position: [p.x, p.y, p.z], direction: [dir.x, dir.y, dir.z], up: [0, 1, 0], fov: this.camera.fov };
  }

  /** Back to a saved viewpoint */
  setCamera(cam: Camera) {
    this.camera.position.set(...cam.position);
    const dist = this.box.isEmpty() ? 10 : Math.max(1, this.camera.position.distanceTo(this.box.getCenter(new THREE.Vector3())));
    this.controls.target.copy(this.camera.position).add(new THREE.Vector3(...cam.direction).normalize().multiplyScalar(dist));
    this.camera.fov = cam.fov || 45;
    this.camera.updateProjectionMatrix();
    this.controls.update();
  }

  /** A picture of the view as it is now (PNG, as a data: address) */
  snapshot(): string {
    this.controls.update();
    this.renderer.render(this.scene, this.camera);
    return this.renderer.domElement.toDataURL("image/png");
  }

  private makeGrid() {
    if (this.grid) this.scene.remove(this.grid);
    if (this.box.isEmpty()) return;
    this.gridSize = Math.max(10, Math.ceil(Math.max(this.box.max.x - this.box.min.x, this.box.max.z - this.box.min.z) * 1.5));
    this.grid = new THREE.GridHelper(this.gridSize, this.gridSize, this.colors.gridMajor, this.colors.gridMinor);
    const c = this.box.getCenter(new THREE.Vector3());
    this.grid.position.set(c.x, this.box.min.y - 0.01, c.z);
    this.scene.add(this.grid);
  }

  private restyle() {
    this.colors = theme();
    (this.scene.background as THREE.Texture)?.dispose();
    this.scene.background = sky(this.colors.top, this.colors.bottom);
    this.edges.color.set(this.colors.edge);
    if (this.picked) this.select(this.picked);
    this.makeGrid();
  }
}

function pinTexture(n: number, color: string) {
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d")!;
  g.fillStyle = color;
  g.strokeStyle = "#ffffff";
  g.lineWidth = 4;
  g.beginPath();
  g.arc(32, 26, 22, 0, Math.PI * 2);
  g.fill();
  g.stroke();
  g.beginPath();
  g.moveTo(24, 44);
  g.lineTo(32, 62);
  g.lineTo(40, 44);
  g.fill();
  g.fillStyle = "#ffffff";
  g.font = "bold 24px system-ui, sans-serif";
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(String(n), 32, 27);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}

function prismGeometry(base: number[], push: number[]) {
  const n = base.length / 3;
  const pts: THREE.Vector3[] = [];
  for (let i = 0; i < n; i++) pts.push(new THREE.Vector3(base[i * 3], base[i * 3 + 1], base[i * 3 + 2]));
  const e = new THREE.Vector3(push[0], push[1], push[2]);
  // the base's plane: its normal and two directions in it, to triangulate it as a flat shape
  const normal = new THREE.Vector3();
  for (let i = 0; i < n; i++) normal.add(new THREE.Vector3().crossVectors(pts[i], pts[(i + 1) % n]));
  normal.normalize();
  const u = new THREE.Vector3().subVectors(pts[1], pts[0]).normalize();
  const w = new THREE.Vector3().crossVectors(normal, u);
  const flat = pts.map((p) => new THREE.Vector2(p.clone().sub(pts[0]).dot(u), p.clone().sub(pts[0]).dot(w)));
  const tris = THREE.ShapeUtils.triangulateShape(flat, []);
  const pos: number[] = [];
  const put = (p: THREE.Vector3) => pos.push(p.x, p.y, p.z);
  const top = pts.map((p) => p.clone().add(e));
  for (const [a, b, c] of tris) {
    put(pts[a]); put(pts[c]); put(pts[b]);
    put(top[a]); put(top[b]); put(top[c]);
  }
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    put(pts[i]); put(pts[j]); put(top[j]);
    put(pts[i]); put(top[j]); put(top[i]);
  }
  return finish(pos);
}

function finish(pos: number[]) {
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.computeVertexNormals();
  return g;
}
