// The design's versions and notes kept by the server for each project (server/designs.ts, the first step of the
// CDE): publishing keeps every version, only sumi-designer files are taken, notes are added or replaced by guid.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { Designs } from "../src/server/designs.ts";

const design = (n: number) => JSON.stringify({ format: "designer-e", version: 42, Models: [], n });

test("versions are kept, numbered, and read back", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "sumi-designs-"));
  const d = new Designs(dir);
  assert.deepEqual(d.list("p-abc"), []);
  assert.equal(d.file("p-abc", "latest"), undefined);
  const v1 = d.publish("p-abc", design(1), "casa.designer-proj", "first", "Ana");
  const v2 = d.publish("p-abc", design(2), "/some/path/casa.designer-proj", "fire detection added", "Ana");
  assert.ok(!("error" in v1) && !("error" in v2));
  assert.deepEqual(d.list("p-abc").map((v) => [v.version, v.comment, v.name]), [[1, "first", "casa.designer-proj"], [2, "fire detection added", "casa.designer-proj"]]);
  assert.equal(JSON.parse(d.file("p-abc", "latest")!).n, 2);
  assert.equal(JSON.parse(d.file("p-abc", "1")!).n, 1);
  assert.ok("error" in d.publish("p-abc", "not json", "x", "", "Ana"));
  assert.ok("error" in d.publish("p-abc", JSON.stringify({ format: "other" }), "x", "", "Ana"));
  assert.equal(d.list("p-abc").length, 2, "what was refused isn't kept");
  assert.throws(() => d.list("../etc"), "a project id can't reach another folder");
  fs.rmSync(dir, { recursive: true });
});

test("notes: added and replaced by guid", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "sumi-designs-"));
  const d = new Designs(dir);
  const g = "3b0f0d81-5180-4fa8-a098-b1eb55fa8a17";
  assert.equal(d.saveNote("p-abc", g, { guid: g, title: "Missing detector", status: "Open" }), "");
  assert.equal(d.saveNote("p-abc", g, { guid: g, title: "Missing detector", status: "Resolved" }), "");
  assert.deepEqual((d.notes("p-abc") as any[]).map((n) => n.status), ["Resolved"]);
  assert.ok(d.saveNote("p-abc", "nope", { guid: "nope", title: "x" }), "a guid is required");
  assert.ok(d.saveNote("p-abc", g, { guid: "other", title: "x" }), "the guid must match");
  fs.rmSync(dir, { recursive: true });
});

test("the budget takes the published design's quantities (design.load {version}); the new rights", async () => {
  const { run } = await import("../src/model/cmd.ts");
  const { PERSON } = await import("../src/model/change.ts");
  const Co = await import("../src/model/company.ts");
  const { newProject } = await import("../src/model/project.ts");
  const { rightsOf, ROLES } = await import("../src/model/roles.ts");
  const file = JSON.stringify({ format: "designer-e", version: 42, quantities: { date: "2026-11-19", rows: [{ key: "Structure|H21, columns", group: "Structure", item: "H21, columns", unit: "m3", qty: 1.62 }] }, analyses: {} });
  const s: any = {
    project: newProject("p-pub"), company: Co.newCompany(), group: "",
    who: { name: "Ana", userId: "u-ana", via: PERSON, model: "" },
    published: (v: string) => (v === "latest" || v === "1" ? { name: "v1 casa.designer-proj", text: file } : undefined),
  };
  const r: any = run(s, "design.load", { version: "latest" });
  assert.ok(r.ok, JSON.stringify(r));
  assert.equal(r.rows, 1);
  assert.ok("error" in run(s, "design.load", { version: "7" }), "a version that doesn't exist");
  assert.ok("error" in run({ ...s, published: undefined }, "design.load", { version: "latest" }), "nothing published");
  assert.ok(!JSON.stringify(s.project.changes.at(-1)).includes("H21, columns\\\""), "the file isn't kept in the log");
  // the advisor writes notes and nothing else; the designer publishes
  assert.deepEqual([...rightsOf(["reviewer"])], ["notes"]);
  assert.ok(rightsOf(["designer"]).has("design") && !rightsOf(["estimator"]).has("design"));
  assert.ok(ROLES.find((x) => x.id === "admin")!.rights.includes("design"));
});
