// The reference prices (model/reference.ts, the commands prices.reference and prices.references): CIFRAS's unit
// costs come in as analyses, and a later month updates their prices. Made-up numbers in CIFRAS's shape (the real
// files are the company's, in prices-db). npm test

import assert from "node:assert/strict";
import { test } from "node:test";
import { PERSON } from "../src/model/change.ts";
import { run, type Args, type Session } from "../src/model/cmd.ts";
import * as Co from "../src/model/company.ts";
import * as B from "../src/model/budget.ts";
import * as P from "../src/model/prices.ts";
import { newProject, projectFromJson, projectToJson } from "../src/model/project.ts";
import { parseUnitCosts } from "../src/model/reference.ts";

const HEADER = "code,rubro,rubro_name,group,description,unit,materials,execution,total,note\n";
const NOV =
  HEADER +
  '00.01,00,HONORARIOS PROFESIONALES,,Tareas de Proyecto,%,,,,"Cifras sugiere un 6%"\n' +
  "01.01,01,PRELIMINARES DE OBRA,Trabajos,Cartel de Obra,m2,100.00,50.00,150.00,\n" +
  "02.01,02,MOVIMIENTO DE TIERRA,,Desmonte a máquina,m3,0.00,40.00,40.00,\n" +
  "16.01,16,INSTALACIÓN ELÉCTRICA ,,Boca de luz,u,30.00,20.00,50.00,\n" +
  "17.01,17,INSTALACIÓN SANITARIA / INCENDIO,Agua,Cañería de agua,m,10.00,10.00,20.00,\n" +
  "11.01,11,PISOS,,Piso cerámico,m2,20.00,10.00,30.00,\n";
const DEC =
  HEADER +
  "01.01,01,PRELIMINARES DE OBRA,Trabajos,Cartel de Obra,m2,110.00,55.00,165.00,\n" +
  "02.01,02,MOVIMIENTO DE TIERRA,,Desmonte a máquina,m3,0.00,40.00,40.00,\n" +
  "16.01,16,INSTALACIÓN ELÉCTRICA ,,Boca de luz,u,33.00,22.00,55.00,\n";

function session(months: Record<string, string> = {}): Session {
  const p = newProject("p-ref");
  // rubros as the licita2003 library has them
  p.prices.rubros.set(1, "MOVIMIENTO DE SUELOS");
  p.prices.rubros.set(8, "SOLADOS");
  p.prices.rubros.set(17, "INSTALACION ELECTRICA");
  p.prices.rubros.set(18, "INSTALACION SANITARIA");
  return {
    project: p, company: Co.newCompany(), group: "",
    who: { name: "Tester", userId: "u-tester", via: PERSON, model: "" },
    references: (source) => (source === "cifras" ? Object.keys(months).sort().reverse() : []),
    reference: (source, month) => (source === "cifras" && months[month] ? { "unit-costs.csv": months[month] } : undefined),
  };
}

function must(s: Session, command: string, args: Args = {}) {
  const r = run(s, command, args);
  assert.ok(r.ok, `${command}: ${JSON.stringify(r)}`);
  return r as Record<string, any>;
}

const byCode = (p: P.PriceBook, code: string) => [...p.analyses.values()].find((a) => a.code === code);

test("CIFRAS's unit costs are read", () => {
  const items = parseUnitCosts(NOV)!;
  assert.equal(items.length, 6);
  assert.deepEqual([items[1].code, items[1].rubro, items[1].unit, items[1].materials, items[1].execution], ["01.01", 1, "m2", 100, 50]);
  assert.equal(parseUnitCosts(HEADER), null);
  assert.equal(parseUnitCosts(undefined), null);
});

test("a month comes in as analyses, in the rubros of the same name", () => {
  const s = session({ "2026-11": NOV });
  assert.deepEqual(must(s, "prices.references").months, ["2026-11"]);
  const r = must(s, "prices.reference", {});
  assert.equal(r.added, 5, "the item without a price is skipped");
  assert.equal(byCode(s.project!.prices, "CIF-11.01")!.rubro, 8, "PISOS go to licita's SOLADOS");
  const book = s.project!.prices;
  const a = byCode(book, "CIF-01.01")!;
  assert.equal(P.direct(book, a), 150, "materials + execution");
  assert.equal(a.lines.length, 2);
  assert.equal(book.resources.get(a.lines[1].ref)!.kind, P.LABOR);
  assert.equal(book.resources.get(a.lines[0].ref)!.source, "CIFRAS 2026-11");
  assert.equal(byCode(book, "CIF-02.01")!.rubro, 1, "MOVIMIENTO DE TIERRA = MOVIMIENTO DE SUELOS");
  assert.equal(byCode(book, "CIF-16.01")!.rubro, 17, "INSTALACIÓN ELÉCTRICA");
  assert.equal(byCode(book, "CIF-17.01")!.rubro, 18, "INSTALACIÓN SANITARIA / INCENDIO");
  const pre = byCode(book, "CIF-01.01")!.rubro;
  assert.ok(pre > 18 && book.rubros.get(pre) === "PRELIMINARES DE OBRA", "a rubro the project lacks is made");
  assert.match(r.report.join("\n"), /skipped/);
  // it is one change, undone at once
  must(s, "undo");
  assert.equal(byCode(s.project!.prices, "CIF-01.01"), undefined);
});

test("a later month changes only the prices", () => {
  const s = session({ "2026-11": NOV, "2026-12": DEC });
  must(s, "prices.reference", { month: "2026-11" });
  const book0 = s.project!.prices;
  const a = byCode(book0, "CIF-01.01")!;
  const ids = a.lines.map((l) => l.ref);
  // the project uses it, and someone added a line of their own
  must(s, "item.add", { analysis: a.id, qty: 10 });
  const extra = P.newResource();
  extra.code = "MAT-X";
  extra.price = 5;
  book0.resources.set(extra.id, extra);
  a.lines.push({ isAnalysis: false, ref: extra.id, qty: 2 });
  const r = must(s, "prices.reference", {});                     // the newest: December
  assert.equal(r.added, 0);
  assert.equal(r.updated, 3);
  assert.deepEqual(r.changes.map((c: any) => c.code), ["CIF-01.01", "CIF-16.01"]);
  const book = s.project!.prices;
  const b = byCode(book, "CIF-01.01")!;
  assert.equal(b.id, a.id);
  assert.deepEqual(b.lines.slice(0, 2).map((l) => l.ref), ids, "the same resources");
  assert.equal(P.direct(book, b), 165 + 10, "December's prices, and the line of its own");
  assert.equal(B.itemTotal(s.project!, s.project!.budget.items[0]) > 0, true);
  assert.match(r.report.join("\n"), /CIF-17\.01/, "the item no longer there is listed");
  assert.ok(byCode(book, "CIF-17.01"), "and left as it was");
  // and the file keeps it
  const back = projectFromJson(JSON.parse(JSON.stringify(projectToJson(s.project!))), "p-ref");
  assert.equal(P.direct(back.prices, byCode(back.prices, "CIF-01.01")!), 175);
});

test("uploaded files, and what fails", () => {
  const s = session();
  assert.ok("error" in run(s, "prices.reference", {}), "no months");
  assert.ok("error" in run(s, "prices.reference", { month: "2030-01" }));
  assert.ok("error" in run(s, "prices.reference", { files: { "other.csv": "a,b\n" } }));
  const r = must(s, "prices.reference", { files: { "unit-costs.csv": NOV }, name: "CIFRAS 2026-11" });
  assert.equal(r.added, 5);
  // the files' text isn't kept in the log
  assert.equal(JSON.stringify(s.project!.changes.at(-1)).includes("Cartel"), false);
});
