// Review notes, as BCF topics (BIM Collaboration Format 2.1, buildingSMART): a title, type, status, priority, who
// and when, comments, and a viewpoint (the camera, what was selected and hidden, a snapshot picture). They are
// kept on the server per design (/api/notes/<design>), and go out and come in as a .bcf file (a zip of XML files)
// that other BIM tools read. Elements are named by the designer's id (BCF's AuthoringToolId) until the designer
// gives them IFC GUIDs. The pin's point and the plan/3D mode are ours: BCF has no place for them, so a note that
// comes back from another tool gets its pin at its selected element.

import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";
import type { Vec } from "./design";
import type { Camera } from "./viewer";

export const TYPES = ["Issue", "Request", "Comment", "Clash"];
export const STATUSES = ["Open", "In progress", "Resolved", "Closed"];
export const PRIORITIES = ["Low", "Normal", "High", "Critical"];

export interface Comment {
  guid: string;
  date: string;       // ISO date and time
  author: string;
  text: string;
}

export interface Viewpoint {
  guid: string;
  camera: Camera;
  selected: string[];   // element ids
  hidden: string[];     // element ids not shown
  unchecked: string[];  // the filter's unchecked keys (ours: puts the filter back as it was)
  mode: "3d" | "plan";
  storey: string;
  snapshot: string;     // a PNG as a data: address, or ""
}

export interface Note {
  guid: string;
  title: string;
  type: string;
  status: string;
  priority: string;
  assignedTo: string;
  dueDate: string;      // yyyy-mm-dd or ""
  created: string;
  author: string;
  modified: string;
  modifiedBy: string;
  description: string;
  element: string;      // the element it is about ("" = a point)
  point: Vec | null;    // where its pin is
  comments: Comment[];
  viewpoint: Viewpoint;
}

export const STATUS_COLORS: Record<string, string> = {
  "Open": "#d9480f", "In progress": "#1971c2", "Resolved": "#2b8a3e", "Closed": "#6c757d",
};

export const guid = () => crypto.randomUUID();
export const now = () => new Date().toISOString().replace(/\.\d+Z$/, "Z");

// ---- the server

/** where = the notes' address: /api/notes/<design> here, /api/projects/<id>/notes in sumi-contract (the CDE) */
export async function loadNotes(where: string): Promise<Note[]> {
  const r = await fetch(where);
  return r.ok ? r.json() : [];
}

export async function saveNote(where: string, note: Note) {
  const r = await fetch(`${where}/${note.guid}`, {
    method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify(note),
  });
  if (!r.ok) throw new Error(await r.text());
}

// ---- BCF files. BCF is Z up (as IFC); the design is Y up.

const toIfc = ([x, y, z]: Vec): Vec => [x, -z, y];
const fromIfc = ([x, y, z]: Vec): Vec => [x, z, -y];

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const el = (name: string, value: string) => (value ? `<${name}>${esc(value)}</${name}>` : "");
const xyz = (name: string, v: Vec) => `<${name}><X>${v[0]}</X><Y>${v[1]}</Y><Z>${v[2]}</Z></${name}>`;
const component = (id: string) =>
  `<Component><OriginatingSystem>sumi-designer</OriginatingSystem><AuthoringToolId>${esc(id)}</AuthoringToolId></Component>`;

/** The notes as a .bcf file */
export function exportBcf(notes: Note[], project: string): Uint8Array {
  const files: Record<string, Uint8Array> = {
    "bcf.version": strToU8(`<?xml version="1.0" encoding="UTF-8"?>\n<Version VersionId="2.1"><DetailedVersion>2.1</DetailedVersion></Version>`),
    "project.bcfp": strToU8(`<?xml version="1.0" encoding="UTF-8"?>\n<ProjectExtension><Project ProjectId="${guid()}"><Name>${esc(project)}</Name></Project><ExtensionSchema></ExtensionSchema></ProjectExtension>`),
  };
  for (const n of notes) {
    const v = n.viewpoint;
    const markup = `<?xml version="1.0" encoding="UTF-8"?>
<Markup>
<Topic Guid="${n.guid}" TopicType="${esc(n.type)}" TopicStatus="${esc(n.status)}">${el("Title", n.title)}${el("Priority", n.priority)}${el("CreationDate", n.created)}${el("CreationAuthor", n.author)}${el("ModifiedDate", n.modified)}${el("ModifiedAuthor", n.modifiedBy)}${el("DueDate", n.dueDate ? n.dueDate + "T00:00:00Z" : "")}${el("AssignedTo", n.assignedTo)}${el("Description", n.description)}</Topic>
${n.comments.map((c) => `<Comment Guid="${c.guid}">${el("Date", c.date)}${el("Author", c.author)}${el("Comment", c.text)}<Viewpoint Guid="${v.guid}"/></Comment>`).join("\n")}
<Viewpoints Guid="${v.guid}"><Viewpoint>viewpoint.bcfv</Viewpoint>${v.snapshot ? "<Snapshot>snapshot.png</Snapshot>" : ""}</Viewpoints>
</Markup>`;
    const c = v.camera;
    const visinfo = `<?xml version="1.0" encoding="UTF-8"?>
<VisualizationInfo Guid="${v.guid}">
<Components>${v.selected.length ? `<Selection>${v.selected.map(component).join("")}</Selection>` : ""}<Visibility DefaultVisibility="true">${v.hidden.length ? `<Exceptions>${v.hidden.map(component).join("")}</Exceptions>` : ""}</Visibility></Components>
<PerspectiveCamera>${xyz("CameraViewPoint", toIfc(c.position))}${xyz("CameraDirection", toIfc(c.direction))}${xyz("CameraUpVector", toIfc(c.up))}<FieldOfView>${c.fov}</FieldOfView></PerspectiveCamera>
</VisualizationInfo>`;
    files[`${n.guid}/markup.bcf`] = strToU8(markup);
    files[`${n.guid}/viewpoint.bcfv`] = strToU8(visinfo);
    if (v.snapshot.startsWith("data:image/png;base64,")) files[`${n.guid}/snapshot.png`] = base64ToBytes(v.snapshot.slice(22));
  }
  return zipSync(files);
}

/** The notes in a .bcf file (from this viewer or another BIM tool) */
export function importBcf(data: Uint8Array): Note[] {
  const files = unzipSync(data);
  const xml = (name: string) => (files[name] ? new DOMParser().parseFromString(strFromU8(files[name]), "application/xml") : null);
  const text = (node: Element | Document | null, sel: string) => node?.querySelector(sel)?.textContent?.trim() || "";
  const vec = (node: Element | null): Vec => [Number(text(node, "X")), Number(text(node, "Y")), Number(text(node, "Z"))];
  const ids = (node: Element | null) => [...(node?.querySelectorAll("Component") || [])]
    .map((c) => c.querySelector("AuthoringToolId")?.textContent?.trim() || c.getAttribute("IfcGuid") || "").filter(Boolean);
  const notes: Note[] = [];
  for (const name of Object.keys(files).filter((f) => f.endsWith("/markup.bcf"))) {
    const folder = name.slice(0, -"markup.bcf".length);
    const m = xml(name)!;
    const t = m.querySelector("Topic");
    if (!t) continue;
    const vps = m.querySelector("Viewpoints");
    const vfile = text(vps, "Viewpoint") || "viewpoint.bcfv";
    const v = xml(folder + vfile);
    const pc = v?.querySelector("PerspectiveCamera") || null;
    const snapName = text(vps, "Snapshot");
    const snap = snapName && files[folder + snapName] ? "data:image/png;base64," + bytesToBase64(files[folder + snapName]) : "";
    const selected = ids(v?.querySelector("Selection") || null);
    notes.push({
      guid: t.getAttribute("Guid") || guid(),
      title: text(t, "Title"),
      type: t.getAttribute("TopicType") || "Issue",
      status: t.getAttribute("TopicStatus") || "Open",
      priority: text(t, "Priority") || "Normal",
      assignedTo: text(t, "AssignedTo"),
      dueDate: text(t, "DueDate").slice(0, 10),
      created: text(t, "CreationDate"),
      author: text(t, "CreationAuthor"),
      modified: text(t, "ModifiedDate"),
      modifiedBy: text(t, "ModifiedAuthor"),
      description: text(t, "Description"),
      element: selected[0] || "",
      point: null,
      comments: [...m.querySelectorAll("Comment[Guid]")].map((c) => ({
        guid: c.getAttribute("Guid") || guid(), date: text(c, "Date"), author: text(c, "Author"),
        text: c.querySelector(":scope > Comment")?.textContent?.trim() || "",
      })),
      viewpoint: {
        guid: vps?.getAttribute("Guid") || guid(),
        camera: pc
          ? { position: fromIfc(vec(pc.querySelector("CameraViewPoint"))), direction: fromIfc(vec(pc.querySelector("CameraDirection"))),
              up: fromIfc(vec(pc.querySelector("CameraUpVector"))), fov: Number(text(pc, "FieldOfView")) || 45 }
          : { position: [10, 10, 10], direction: [-1, -1, -1], up: [0, 1, 0], fov: 45 },
        selected,
        hidden: ids(v?.querySelector("Visibility > Exceptions") || null),
        unchecked: [], mode: "3d", storey: "", snapshot: snap,
      },
    });
  }
  return notes;
}

function base64ToBytes(b64: string) {
  const s = atob(b64);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

function bytesToBase64(bytes: Uint8Array) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
