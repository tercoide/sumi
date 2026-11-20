// The viewer's page, laid out as the app: tools on top, the filter on the left, the 3D view or a storey's plan in
// the middle, properties and review notes on the right, stats at the bottom. Read-only: nothing here changes the
// design. Notes are BCF topics (notes.ts), kept on the server and exported as .bcf.

import "./style.css";
import { readDesign, type Design, type Vec } from "./design";
import { projectAccept, projectText } from "./projfile";
import { Viewer, type Pin, type Preset } from "./viewer";
import { Plan } from "./plan";
import { CheckTree, type Node } from "./tree";
import {
  exportBcf, guid, importBcf, loadNotes, now, PRIORITIES, saveNote, STATUS_COLORS, STATUSES, TYPES, type Note,
} from "./notes";

// Two ways to run: on its own (the designs in its data folder: /api/designs, /api/notes/<design>), or inside
// sumi-contract's server, the CDE, at /viewer/?project=<id>: the project's published design versions and its notes.
const cde = new URLSearchParams(location.search).get("project");
const designUrl = (name: string) => (cde ? `/api/projects/${cde}/designs/${name}` : "/api/designs/" + encodeURIComponent(name));
const notesUrl = (name: string) => (cde ? `/api/projects/${cde}/notes` : "/api/notes/" + encodeURIComponent(name));

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, any> = {}, ...kids: (globalThis.Node | string)[]) {
  const e = document.createElement(tag);
  const { class: cls, ...rest } = props;
  if (cls) e.className = cls;
  Object.assign(e, rest);
  e.append(...kids);
  return e;
}

const fileSelect = $<HTMLSelectElement>("file");
const storeySelect = $<HTMLSelectElement>("storey");
const props = $("props");
const notesBox = $("notes");
const stats = $("stats");
const hint = $("hint");
const you = $<HTMLInputElement>("you");

let design: Design | null = null;
let notes: Note[] = [];
let shown = new Set<string>();
let mode: "3d" | "plan" = "3d";
let adding = false;               // the "+ Note" tool is on: the next click pins a note
let selected = "";
let canNote = true;               // may write notes (in the CDE, the right notes)

const viewer = new Viewer($("view"));
const plan = new Plan($("plan"));
const tree = new CheckTree($("tree"), applyFilter);

// ---- the tools

try { you.value = localStorage.getItem("sumi-viewer-you") || ""; } catch { /* no storage: fine */ }
you.addEventListener("change", () => { try { localStorage.setItem("sumi-viewer-you", you.value.trim()); } catch { /* fine */ } });

fileSelect.addEventListener("change", () => open(fileSelect.value));
$("mode3d").addEventListener("click", () => setMode("3d"));
$("modePlan").addEventListener("click", () => setMode("plan"));
storeySelect.addEventListener("change", () => { drawPlan(true); showStats(); });
const presets: [string, Preset][] = [["vIso", "iso"], ["vTop", "top"], ["vFront", "front"], ["vSide", "side"]];
for (const [id, p] of presets) {
  $(id).addEventListener("click", () => (mode === "plan" ? plan.fit() : viewer.view(p)));
}
$("addNote").addEventListener("click", () => setAdding(!adding));
$("exportBcf").addEventListener("click", exportNotes);
$<HTMLInputElement>("importBcf").addEventListener("change", (e) => importNotes((e.target as HTMLInputElement).files?.[0]));
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && adding) setAdding(false); });

viewer.onPick = picked;
plan.onPick = picked;
viewer.onPin = (id) => showNote(id, true);
plan.onPin = (id) => showNote(id, true);

start();

async function start() {
  if (cde) return startCde();
  const names: string[] = await (await fetch("/api/designs")).json();
  for (const n of names) fileSelect.add(new Option(n, n));
  if (names.length) open(names[0]);
  else stats.textContent = "No .designer-proj (or .designer-projz, .designer-projx) files in the data folder.";
}

/** In the CDE: the project's versions, newest first; a new one can be published (until sumi-designer does it) */
async function startCde(pick = "") {
  const r = await fetch(`/api/projects/${cde}/designs`);
  if (!r.ok) {
    stats.textContent = "This project isn't on the server (or you can't see it).";
    return;
  }
  const { versions, project, can } = (await r.json()) as { versions: any[]; project: string; can?: { design: boolean; notes: boolean } };
  // what this person may do here (the rights design and notes in sumi-contract)
  canNote = can?.notes ?? true;
  $("addNote").hidden = !canNote;
  $("importBcf").parentElement!.hidden = !canNote;
  document.title = `${project || "Untitled"}: design viewer`;
  const brand = document.querySelector(".toolbar .brand")!;
  brand.replaceChildren(h("b", {}, project || "Untitled"), " · design");
  fileSelect.replaceChildren(...[...versions].reverse().map((v) =>
    new Option(`v${v.version} · ${v.date.slice(0, 10)}${v.comment ? " · " + v.comment : ""}`, String(v.version))));
  const publish = h("label", { class: "tool", title: "Publish a new version of the design (a .designer-proj from sumi-designer)" }, "Publish…");
  const input = h("input", { type: "file", accept: projectAccept, hidden: true }) as HTMLInputElement;
  publish.append(input);
  input.addEventListener("change", async () => {
    const f = input.files?.[0];
    if (!f) return;
    const comment = prompt("What changed in this version?", "") ?? "";
    const x = await fetch(`/api/projects/${cde}/designs?name=${encodeURIComponent(f.name)}&comment=${encodeURIComponent(comment)}`, { method: "POST", body: await projectText(await f.arrayBuffer()) });
    const res = await x.json();
    if (!x.ok) stats.textContent = res.error || "Not published.";
    else startCde(String(res.version));
  });
  if (can && !can.design) publish.hidden = true;
  if (!document.querySelector(".toolbar label.publish")) {
    publish.classList.add("publish");
    fileSelect.after(publish);
  }
  if (versions.length) open(pick || String(versions.at(-1).version));
  else stats.textContent = "This project has no published design yet: Publish… sends one (a .designer-proj).";
}

async function open(name: string) {
  try {
    const file = JSON.parse(await projectText(await (await fetch(designUrl(name))).arrayBuffer()));
    design = readDesign(name, file);
  } catch (err) {
    stats.textContent = `${name}: ${(err as Error).message}`;
    return;
  }
  viewer.show(design.shapes);
  tree.build(treeOf(design));
  storeySelect.replaceChildren(...design.levels.map((l) => new Option(l, l)));
  selected = "";
  fileSelect.value = name;
  notes = await loadNotes(notesUrl(name));
  applyFilter();
  showProperties("");
  listNotes();
  showPins();
  if (mode === "plan") drawPlan(true);
}

function setMode(m: "3d" | "plan") {
  mode = m;
  $("mode3d").classList.toggle("on", m === "3d");
  $("modePlan").classList.toggle("on", m === "plan");
  $("view").hidden = m !== "3d";
  $("plan").hidden = m !== "plan";
  storeySelect.disabled = m !== "plan";
  for (const id of ["vTop", "vFront", "vSide"]) ($(id) as HTMLButtonElement).disabled = m === "plan";
  if (m === "plan") drawPlan(true);
  showStats();
}

function setAdding(on: boolean) {
  adding = on;
  $("addNote").classList.toggle("on", on);
  hint.hidden = !on;
  hint.textContent = "Click an element or a point to pin the note there (Esc to stop)";
  viewer.cursor = plan.cursor = on ? "crosshair" : "";
}

// ---- the filter

// Keys: "L:Structure/Columns" a layer, "S:Level 1" a storey, "T:Column|R30x30" a type; groups have their own
function treeOf(d: Design): Node[] {
  const layers = new Set<string>(), types = new Set<string>(), levels = new Set<string>();
  const counts = new Map<string, number>();
  for (const i of d.info.values()) {
    layers.add(i.layer);
    types.add(i.kind + "|" + i.type);
    levels.add(i.level);
    for (const k of ["L:" + i.layer, "S:" + i.level, "T:" + i.kind + "|" + i.type]) counts.set(k, (counts.get(k) || 0) + 1);
  }
  const group = (items: string[], split: (s: string) => [string, string], keyOf: (s: string) => string, prefix: string) => {
    const groups = new Map<string, Node>();
    for (const s of items.sort()) {
      const [g, leaf] = split(s);
      if (!groups.has(g)) groups.set(g, { key: prefix + g, label: g, children: [] });
      groups.get(g)!.children.push({ key: keyOf(s), label: leaf, children: [] });
    }
    return [...groups.values()];
  };
  const withCounts = (n: Node): Node => {
    n.children = n.children.map(withCounts);
    n.count = n.children.length ? n.children.reduce((s, c) => s + (c.count || 0), 0) : counts.get(n.key) || 0;
    return n;
  };
  return [
    {
      key: "P", label: "Parts",
      children: group([...layers], (l) => (l.includes("/") ? [l.slice(0, l.indexOf("/")), l.slice(l.indexOf("/") + 1)] : ["Drawn", l]), (l) => "L:" + l, "P:"),
    },
    {
      key: "S", label: "Storeys",
      children: [...d.levels, "(no storeys)"].filter((l) => levels.has(l)).map((l) => ({ key: "S:" + l, label: l, children: [] })),
    },
    {
      key: "T", label: "Types",
      children: group([...types], (t) => [t.split("|")[0], t.split("|")[1] || "(no type)"], (t) => "T:" + t, "K:"),
    },
  ].map(withCounts);
}

function applyFilter() {
  if (!design) return;
  shown = new Set<string>();
  for (const [id, i] of design.info) {
    if (tree.isChecked("L:" + i.layer) && tree.isChecked("S:" + i.level) && tree.isChecked("T:" + i.kind + "|" + i.type)) shown.add(id);
  }
  viewer.showOnly(shown);
  if (mode === "plan") drawPlan(false);
  showStats();
}

function drawPlan(fit: boolean) {
  if (!design) return;
  plan.draw(design, storeySelect.value, shown);
  if (fit) plan.fit();
  plan.select(selected);
  showPins();
}

// ---- picking and properties

function picked(id: string, point: Vec | null) {
  if (adding) {
    if (!point && !id) return;
    setAdding(false);
    newNote(id, point || centerOf(id));
    return;
  }
  selected = id;
  viewer.select(id);
  plan.select(id);
  showProperties(id);
  showStats();
}

function showProperties(id: string) {
  const i = id ? design?.info.get(id) : undefined;
  props.replaceChildren();
  if (!i) {
    props.append(h("div", { class: "empty" }, design ? "Click an element to see its properties." : ""));
    return;
  }
  const swatch = h("span", { class: "swatch" });
  swatch.style.background = viewer.colorOf(id);
  const dl = h("dl");
  for (const [k, v] of [["Type", i.type], ["Layer", i.layer], ["Storey", i.level], ["Size", i.size], ["Id", id]]) {
    if (v) dl.append(h("dt", {}, k), h("dd", {}, v));
  }
  const about = notes.filter((n) => n.element === id);
  const add = h("button", { type: "button", class: "tool accent" }, "+ Note on it");
  add.addEventListener("click", () => newNote(id, centerOf(id)));
  add.hidden = !canNote;
  const actions = h("div", { class: "actions" }, add);
  if (about.length) {
    const see = h("button", { type: "button", class: "tool" }, `Its notes (${about.length})`);
    see.addEventListener("click", () => showNote(about[0].guid, true));
    actions.append(see);
  }
  props.append(h("div", { class: "name" }, swatch, `${i.kind} ${id}`), dl, actions);
}

/** The middle of an element's shape (where a note about it gets its pin) */
function centerOf(id: string): Vec {
  const s = design?.shapes.find((x) => x.id === id);
  const p = s?.base || s?.tris;
  if (!s || !p) return [0, 0, 0];
  let x = 0, y = 0, z = 0;
  const n = p.length / 3;
  for (let i = 0; i < p.length; i += 3) { x += p[i]; y += p[i + 1]; z += p[i + 2]; }
  const push = s.push || [0, 0, 0];
  return [x / n + push[0] / 2, y / n + push[1] / 2, z / n + push[2] / 2];
}

/** The storey a point is on: the highest level at or below it */
function storeyOf(y: number) {
  if (!design?.levels.length) return "";
  let best = design.levels[0];
  for (const l of design.levels) if ((design.elevations.get(l) ?? 0) <= y + 0.05) best = l;
  return best;
}

// ---- notes

function showPins() {
  const pins: Pin[] = notes
    .map((n, i) => ({ n, i }))
    .filter(({ n }) => n.point)
    .map(({ n, i }) => ({ id: n.guid, number: i + 1, point: n.point!, color: STATUS_COLORS[n.status] || STATUS_COLORS.Open }));
  viewer.setPins(pins);
  if (mode === "plan") plan.setPins(pins.filter((p) => storeyOf(p.point[1]) === storeySelect.value));
}

function newNote(element: string, point: Vec) {
  const dialog = $<HTMLDialogElement>("noteDialog");
  const fill = (id: string, list: string[], value: string) =>
    $<HTMLSelectElement>(id).replaceChildren(...list.map((v) => new Option(v, v, v === value, v === value)));
  fill("nType", TYPES, "Issue");
  fill("nPriority", PRIORITIES, "Normal");
  for (const id of ["nTitle", "nAssigned", "nDue", "nText"]) ($(id) as HTMLInputElement).value = "";
  const i = element ? design?.info.get(element) : undefined;
  $("noteWhere").textContent = i ? `On ${i.kind} ${element} (${i.type || i.layer}, ${i.level})` : `At a point on ${storeyOf(point[1]) || "the model"}`;
  if (element) {
    selected = element;
    viewer.select(element);
    plan.select(element);
  }
  // the picture is taken now, before the dialog covers the view
  const snapshot = mode === "3d" ? viewer.snapshot() : "";
  const camera = viewer.getCamera();
  const unchecked = tree.unchecked();
  const hidden = design ? [...design.info.keys()].filter((id) => !shown.has(id)) : [];
  $("nCancel").onclick = () => dialog.close();
  $("noteForm").onsubmit = async (e) => {
    e.preventDefault();
    const title = $<HTMLInputElement>("nTitle").value.trim();
    if (!title || !design) return;
    const who = you.value.trim() || "(no name)";
    const t = now();
    const note: Note = {
      guid: guid(), title, type: $<HTMLSelectElement>("nType").value, status: "Open",
      priority: $<HTMLSelectElement>("nPriority").value, assignedTo: $<HTMLInputElement>("nAssigned").value.trim(),
      dueDate: $<HTMLInputElement>("nDue").value, created: t, author: who, modified: t, modifiedBy: who,
      description: $<HTMLTextAreaElement>("nText").value.trim(), element, point,
      comments: [],
      viewpoint: {
        guid: guid(), camera, selected: element ? [element] : [], hidden, unchecked,
        mode, storey: mode === "plan" ? storeySelect.value : storeyOf(point[1]), snapshot,
      },
    };
    try {
      await saveNote(notesUrl(design.name), note);
    } catch (err) {
      $("noteWhere").textContent = "The note wasn't saved: " + (err as Error).message;
      return;
    }
    dialog.close();
    notes.push(note);
    showPins();
    showNote(note.guid, false);
    showStats();
  };
  dialog.showModal();
  $("nTitle").focus();
}

function listNotes() {
  $("notesTitle").textContent = `Notes (${notes.length})`;
  notesBox.replaceChildren();
  if (!notes.length) {
    notesBox.append(h("div", { class: "empty" }, "No notes yet. Use “+ Note” and click where it goes."));
    return;
  }
  notes.forEach((n, i) => {
    const num = h("span", { class: "num" }, String(i + 1));
    num.style.background = STATUS_COLORS[n.status] || STATUS_COLORS.Open;
    const item = h("div", { class: "note-item" }, num,
      h("div", { class: "what" }, h("div", { class: "title" }, n.title),
        h("div", { class: "meta" }, `${n.status} · ${n.type} · ${n.author}${n.comments.length ? ` · ${n.comments.length} replies` : ""}`)));
    item.addEventListener("click", () => showNote(n.guid, true));
    notesBox.append(item);
  });
}

function showNote(id: string, go: boolean) {
  const n = notes.find((x) => x.guid === id);
  if (!n || !design) return;
  if (go) goTo(n);
  const back = h("button", { type: "button", class: "linkish" }, "‹ All notes");
  back.addEventListener("click", listNotes);
  const status = h("select", { disabled: !canNote }, ...STATUSES.map((s) => new Option(s, s, s === n.status, s === n.status)));
  status.addEventListener("change", () => update(n, () => { n.status = status.value; }));
  const dl = h("dl");
  const el = n.element ? design.info.get(n.element) : undefined;
  for (const [k, v] of [
    ["Type", n.type], ["Priority", n.priority], ["By", `${n.author}, ${n.created.slice(0, 10)}`],
    ["For", n.assignedTo], ["Due", n.dueDate], ["On", el ? `${el.kind} ${n.element}` : n.element ? `${n.element} (not in this design)` : "a point"],
  ]) {
    if (v) dl.append(h("dt", {}, k), h("dd", {}, v));
  }
  const goBtn = h("button", { type: "button", class: "tool" }, "Show as it was seen");
  goBtn.addEventListener("click", () => goTo(n));
  const box = h("div", { class: "note-detail" }, back, h("h3", {}, n.title), h("label", { class: "muted" }, "Status ", status), dl);
  if (n.description) box.append(h("div", { class: "text" }, n.description));
  if (n.viewpoint.snapshot) box.append(h("img", { src: n.viewpoint.snapshot, alt: "The view when the note was written" }));
  box.append(goBtn);
  for (const c of n.comments) {
    box.append(h("div", { class: "comment" }, h("div", { class: "meta" }, `${c.author}, ${c.date.slice(0, 16).replace("T", " ")}`), h("p", {}, c.text)));
  }
  const reply = h("textarea", { rows: 3, placeholder: "Reply…" });
  const send = h("button", { type: "button", class: "tool accent" }, "Reply");
  send.addEventListener("click", () => {
    const text = reply.value.trim();
    if (!text) return;
    update(n, () => n.comments.push({ guid: guid(), date: now(), author: you.value.trim() || "(no name)", text }));
  });
  if (canNote) box.append(reply, send);
  $("notesTitle").textContent = "Note " + (notes.indexOf(n) + 1);
  notesBox.replaceChildren(box);
}

async function update(n: Note, change: () => void) {
  if (!design) return;
  const before = JSON.stringify(n);
  change();
  n.modified = now();
  n.modifiedBy = you.value.trim() || "(no name)";
  try {
    await saveNote(notesUrl(design.name), n);
  } catch (err) {
    Object.assign(n, JSON.parse(before));
    stats.textContent = "Not saved: " + (err as Error).message;
    return;
  }
  showPins();
  showNote(n.guid, false);
  showStats();
}

/** Puts the view back as the note's writer saw it: filter, mode, storey, camera, selection */
function goTo(n: Note) {
  const v = n.viewpoint;
  if (v.unchecked.length || !v.hidden.length) tree.setUnchecked(v.unchecked);
  applyFilter();
  if (!v.unchecked.length && v.hidden.length) {
    // a note from another BCF tool: only its list of hidden elements
    const hidden = new Set(v.hidden);
    shown = new Set([...shown].filter((id) => !hidden.has(id)));
    viewer.showOnly(shown);
  }
  if (v.mode === "plan" && v.storey) {
    storeySelect.value = v.storey;
    setMode("plan");
  } else {
    setMode("3d");
    viewer.setCamera(v.camera);
  }
  const id = v.selected[0] || "";
  selected = id;
  viewer.select(id);
  plan.select(id);
  showProperties(id);
  showStats();
}

function exportNotes() {
  if (!design) return;
  const bytes = exportBcf(notes, design.name);
  const a = h("a", { href: URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" })), download: design.name + ".bcf" });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

async function importNotes(file: File | undefined) {
  if (!file || !design) return;
  let incoming: Note[];
  try {
    incoming = importBcf(new Uint8Array(await file.arrayBuffer()));
  } catch (err) {
    stats.textContent = "That isn't a BCF file: " + (err as Error).message;
    return;
  }
  for (const n of incoming) {
    if (!n.point && n.element) n.point = centerOf(n.element);
    if (!n.viewpoint.storey && n.point) n.viewpoint.storey = storeyOf(n.point[1]);
    await saveNote(notesUrl(design.name), n);
    const i = notes.findIndex((x) => x.guid === n.guid);
    if (i >= 0) notes[i] = n;
    else notes.push(n);
  }
  $<HTMLInputElement>("importBcf").value = "";
  showPins();
  listNotes();
  showStats();
}

// ---- the stats bar

function showStats() {
  if (!design) return;
  let concrete = 0, walls = 0;
  for (const id of shown) {
    const i = design.info.get(id)!;
    concrete += i.concrete;
    if (i.kind === "Wall") walls += i.area;
  }
  const open = notes.filter((n) => n.status === "Open" || n.status === "In progress").length;
  const sel = selected ? design.info.get(selected) : undefined;
  const parts: [string, string][] = [
    ["", cde ? "v" + design.name : design.name],
    ["Shown ", `${shown.size} of ${design.shapes.length}`],
    ["Concrete ", `${concrete.toFixed(2)} m³`],
    ["Walls ", `${walls.toFixed(1)} m²`],
    ["Storeys ", String(design.levels.length)],
    ["Notes ", `${open} open of ${notes.length}`],
    ["Selected ", sel ? `${sel.kind} ${selected}` : "nothing"],
    ["", mode === "plan" ? `Plan · ${storeySelect.value}` : "3D"],
  ];
  stats.replaceChildren(...parts.map(([k, v]) => h("span", {}, k, h("b", {}, v))));
}
