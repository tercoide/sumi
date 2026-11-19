// The test page: a sumi-designer file shown in 3D (read-only), with a tree of checkboxes beside it to choose what
// is shown, like the designer's Parts panel: parts (discipline > layer), storeys, and types (kind > section or wall
// type). An element is shown when its part, its storey and its type are all checked. A click in the view shows
// the element's details. Everything happens in the browser: the server only hands out the files.

import "./style.css";
import { readDesign, type Design } from "./design";
import { Viewer } from "./viewer";
import { CheckTree, type Node } from "./tree";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const fileSelect = $<HTMLSelectElement>("file");
const info = $("info");
const status = $("status");

let design: Design | null = null;

const viewer = new Viewer($("view"), showInfo);
const tree = new CheckTree($("tree"), applyFilter);
$("fit").addEventListener("click", () => viewer.fit());
fileSelect.addEventListener("change", () => open(fileSelect.value));

start();

async function start() {
  const names: string[] = await (await fetch("/api/designs")).json();
  for (const n of names) fileSelect.add(new Option(n, n));
  if (names.length) open(names[0]);
  else status.textContent = "No .designer-proj files in the data folder.";
}

async function open(name: string) {
  const t = performance.now();
  try {
    const file = await (await fetch("/api/designs/" + encodeURIComponent(name))).json();
    design = readDesign(name, file);
  } catch (err) {
    status.textContent = `${name}: ${(err as Error).message}`;
    return;
  }
  viewer.show(design.shapes);
  tree.build(treeOf(design));
  info.textContent = "Click an element in the view to see what it is.";
  status.textContent = `${name}: ${design.shapes.length} elements` +
    (design.skipped ? `, ${design.skipped} not understood` : "") +
    ` (read and drawn in ${((performance.now() - t) / 1000).toFixed(3)} s)`;
}

// Keys: "L:Structure/Columns" a layer, "S:Level 1" a storey, "T:Column|R30x30" a type; groups have their own
function treeOf(d: Design): Node[] {
  const layers = new Set<string>(), types = new Set<string>(), levels = new Set<string>();
  for (const i of d.info.values()) {
    layers.add(i.layer);
    types.add(i.kind + "|" + i.type);
    levels.add(i.level);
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
  ];
}

function applyFilter() {
  if (!design) return;
  const shown = new Set<string>();
  for (const [id, i] of design.info) {
    if (tree.isChecked("L:" + i.layer) && tree.isChecked("S:" + i.level) && tree.isChecked("T:" + i.kind + "|" + i.type)) shown.add(id);
  }
  viewer.showOnly(shown);
  status.textContent = `${design.name}: ${shown.size} of ${design.shapes.length} elements shown`;
}

function showInfo(id: string) {
  const i = id ? design?.info.get(id) : undefined;
  if (!i) {
    info.textContent = "Nothing there.";
    return;
  }
  info.replaceChildren();
  const title = document.createElement("b");
  title.textContent = `${i.kind} ${id}`;
  const lines = [i.type ? `Type: ${i.type}` : "", `Layer: ${i.layer} · ${i.level}`, i.size].filter(Boolean);
  info.append(title, ...lines.flatMap((l) => [document.createElement("br"), l]));
}
