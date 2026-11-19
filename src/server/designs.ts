// The design's side of the CDE (2026-11-19, first step): each project keeps the versions of its sumi-designer
// design as they are published, and the review notes (BCF topics) written on them in the viewer
// (~/sumi-suite/designer-web-test-ts). In the data folder:
//   designs/<project id>/v<n>.designer-proj   a version, as published (never changed)
//   designs/<project id>/versions.json        [{version, date, who, comment, name, size}]
//   designs/<project id>/notes.json           the notes (one list for all the versions: they point at elements)
// Later sumi-designer publishes here by itself (with its 3D, plans and quantities); for now a file is uploaded.

import fs from "node:fs";
import path from "node:path";

export interface Version {
  version: number;
  date: string;      // ISO date and time
  who: string;
  comment: string;
  name: string;      // the file's name, as it came
  size: number;
}

export class Designs {
  private dir: string;
  constructor(dir: string) {
    this.dir = dir;
  }

  private folder(project: string): string {
    if (!/^p-[0-9a-z]+$/.test(project)) throw new Error("bad project id");
    return path.join(this.dir, "designs", project);
  }

  list(project: string): Version[] {
    const f = path.join(this.folder(project), "versions.json");
    return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, "utf8")) : [];
  }

  /** Keeps a new version; the text must be a sumi-designer file. Returns it, or an error */
  publish(project: string, text: string, name: string, comment: string, who: string): Version | { error: string } {
    let file: any;
    try {
      file = JSON.parse(text);
    } catch {
      return { error: "That isn't a sumi-designer file (.designer-proj)." };
    }
    if (file?.format !== "designer-e") return { error: "That isn't a sumi-designer file (.designer-proj)." };
    const folder = this.folder(project);
    fs.mkdirSync(folder, { recursive: true });
    const list = this.list(project);
    const v: Version = {
      version: (list.at(-1)?.version ?? 0) + 1, date: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
      who, comment: comment.slice(0, 500), name: path.basename(name || "design.designer-proj").slice(0, 200), size: text.length,
    };
    fs.writeFileSync(path.join(folder, `v${v.version}.designer-proj`), text);
    list.push(v);
    write(path.join(folder, "versions.json"), list);
    return v;
  }

  /** A version's file ("latest" or a number); undefined if there is none */
  file(project: string, version: string): string | undefined {
    const list = this.list(project);
    const v = version === "latest" ? list.at(-1) : list.find((x) => String(x.version) === version);
    if (!v) return undefined;
    return fs.readFileSync(path.join(this.folder(project), `v${v.version}.designer-proj`), "utf8");
  }

  notes(project: string): unknown[] {
    const f = path.join(this.folder(project), "notes.json");
    return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, "utf8")) : [];
  }

  /** Adds or replaces a note (by its guid) */
  saveNote(project: string, guid: string, note: any): string {
    if (!/^[0-9a-f-]{36}$/i.test(guid) || !note || note.guid !== guid || typeof note.title !== "string") return "Not a note.";
    const folder = this.folder(project);
    fs.mkdirSync(folder, { recursive: true });
    const all = (this.notes(project) as any[]).filter((n) => n.guid !== guid);
    all.push(note);
    write(path.join(folder, "notes.json"), all);
    return "";
  }
}

/** Written beside and renamed, so a crash never leaves half a file */
function write(file: string, value: unknown) {
  fs.writeFileSync(file + ".tmp", JSON.stringify(value, null, 1));
  fs.renameSync(file + ".tmp", file);
}
