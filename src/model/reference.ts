// Reference prices (prices-db, ~/sumi-suite/prices-db): a month of CIFRAS's unit costs brought into a project's
// price book, and brought again every month to update it.
//
// Each CIFRAS item (code "01.01", a description, a unit, materials, execution = labor + equipment) becomes an
// analysis "CIF-01.01" with two lines of quantity 1: a material "CIF-01.01-M" and a labor "CIF-01.01-E", both
// with CIFRAS's prices typed. The items keep their codes: importing a later month finds them by code and
// changes only the two prices (ids, the budget's items and the analyses' other lines stay), and says how much
// each changed. Items no longer in CIFRAS are left alone and listed. CIFRAS's rubros go to the project's rubro
// of the same name (MOVIMIENTO DE TIERRA = MOVIMIENTO DE SUELOS...), or to a new one.

import { readCsv, toFloat } from "./library.ts";
import * as P from "./prices.ts";
import { tr } from "./text.ts";

export interface RefItem {
  code: string;
  rubro: number;
  rubroName: string;
  group: string;
  description: string;
  unit: string;
  materials: number;
  execution: number;
  total: number;
  note: string;
}

/** The files of a month: unit-costs.csv (required), typologies.csv, wages.csv... by name */
export type RefFiles = Record<string, string>;

export const PREFIX = "CIF-";

/** The rows of unit-costs.csv; null if it isn't there or has no items */
export function parseUnitCosts(text: string | undefined): RefItem[] | null {
  const rows = readCsv(text);
  if (!rows) return null;
  const out: RefItem[] = [];
  for (const r of rows) {
    const code = (r.code || "").trim();
    if (!/^\d+\.\d+$/.test(code)) continue;
    out.push({
      code, rubro: Math.round(toFloat(r.rubro)), rubroName: (r.rubro_name || "").trim(), group: (r.group || "").trim(),
      description: (r.description || "").trim(), unit: (r.unit || "").trim(),
      materials: toFloat(r.materials), execution: toFloat(r.execution), total: toFloat(r.total), note: (r.note || "").trim(),
    });
  }
  return out.length ? out : null;
}

/** A rubro's name as words to compare: no accents, upper case, no plural "S", without "Y", "DE"... */
function words(name: string): string[] {
  return name
    .normalize("NFD").replace(/[̀-ͯ]/g, "").toUpperCase()
    .split(/[^A-Z]+/).filter((w) => w.length > 2 && !["DEL", "LAS", "LOS", "PARA"].includes(w))
    .map((w) => w.replace(/(ES|S)$/, ""));
}

// names that say the same thing with other words
// (licita2003 has floors, subfloors and skirting in one rubro: SOLADOS)
const SAME: [string, string][] = [
  ["TIERRA", "SUELO"], ["CUBIERTA", "TECHO"], ["VIDRIERIA", "VIDRIO"], ["ESTRUCTURA", "HORMIGON"],
  ["SOLADO", "PISO"], ["SOLADO", "CONTRAPISO"], ["SOLADO", "ZOCALO"],
];

function similar(a: string[], b: string[]): number {
  const norm = (w: string) => SAME.reduce((s, [x, y]) => (s === y ? x : s), w);
  const A = new Set(a.map(norm)), B = b.map(norm);
  if (!A.size || !B.length) return 0;
  // the first word decides (INSTALACION needs the second too: eléctrica, sanitaria, gas)
  if (!A.has(B[0]) && !B.includes([...A][0])) return 0;
  const common = B.filter((w) => A.has(w)).length;
  if (B[0] === "INSTALACION" || [...A][0] === "INSTALACION") return common >= 2 ? common : 0;
  return common;
}

/** The project's rubro for a CIFRAS rubro: the one with the most similar name, or a new one (next free number) */
export function rubroFor(book: P.PriceBook, name: string, made: Map<string, number>): { rubro: number; isNew: boolean } {
  const done = made.get(name);
  if (done !== undefined) return { rubro: done, isNew: false };
  const w = words(name);
  let best = 0, bestScore = 0;
  for (const [n, other] of book.rubros) {
    const s = similar(words(other), w);
    if (s > bestScore) [best, bestScore] = [n, s];
  }
  if (bestScore > 0) {
    made.set(name, best);
    return { rubro: best, isNew: false };
  }
  const next = Math.max(0, ...book.rubros.keys()) + 1;
  book.rubros.set(next, name);
  made.set(name, next);
  return { rubro: next, isNew: true };
}

export interface ImportResult {
  report: string[];
  added: number;
  updated: number;
  /** code -> [total before, total after] of the items whose price changed */
  changes: { code: string; name: string; before: number; after: number }[];
  error?: string;
}

function codeIndex<T extends { code: string }>(m: Map<string, T>): Map<string, T> {
  const out = new Map<string, T>();
  for (const v of m.values()) out.set(v.code.toUpperCase(), v);
  return out;
}

/** Brings the items into the book (changes it); source = "CIFRAS 2026-11", day = the prices' date */
export function importReference(book: P.PriceBook, items: RefItem[], source: string, day: string): ImportResult {
  const res: ImportResult = { report: [], added: 0, updated: 0, changes: [] };
  const resources = codeIndex(book.resources), analyses = codeIndex(book.analyses);
  const rubros = new Map<string, number>();
  const newRubros: string[] = [];
  const seen = new Set<string>();
  for (const it of items) {
    if (!it.total && !it.materials && !it.execution) {
      res.report.push(tr("&1 &2: CIFRAS gives no price (skipped).", it.code, it.description));
      continue;
    }
    const code = PREFIX + it.code;
    seen.add(code.toUpperCase());
    const prices: [string, string, number, string][] = [
      [code + "-M", P.MATERIAL, it.materials, tr("materials")],
      [code + "-E", P.LABOR, it.execution, tr("execution (labor and equipment)")],
    ];
    let before = 0;
    const ids: string[] = [];
    for (const [rcode, kind, price, what] of prices) {
      let r = resources.get(rcode.toUpperCase());
      if (r) {
        before += r.price;
      } else {
        r = P.newResource();
        r.code = rcode;
        r.kind = kind;
        book.resources.set(r.id, r);
        resources.set(rcode.toUpperCase(), r);
      }
      r.name = `${it.description}: ${what}`;
      r.unit = it.unit;
      r.price = price;
      r.updated = day;
      r.source = source;
      ids.push(r.id);
    }
    let a = analyses.get(code.toUpperCase());
    if (!a) {
      a = P.newAnalysis();
      a.code = code;
      const { rubro, isNew } = rubroFor(book, it.rubroName || tr("Rubro &1", it.rubro), rubros);
      if (isNew) newRubros.push(`${rubro} ${book.rubros.get(rubro)}`);
      a.rubro = rubro;
      a.lines = ids.map((ref) => ({ isAnalysis: false, ref, qty: 1 }));
      book.analyses.set(a.id, a);
      analyses.set(code.toUpperCase(), a);
      res.added++;
    } else {
      // an analysis made before: its two CIFRAS lines are put back if someone removed them
      for (const ref of ids) if (!a.lines.some((l) => !l.isAnalysis && l.ref === ref)) a.lines.push({ isAnalysis: false, ref, qty: 1 });
      res.updated++;
      const after = it.materials + it.execution;
      if (Math.abs(after - before) > 0.005) res.changes.push({ code, name: it.description, before, after });
    }
    a.name = it.description;
    a.unit = it.unit;
    a.note = [it.group, it.note].filter(Boolean).join(". ");
  }
  const gone = [...analyses.keys()].filter((k) => k.startsWith(PREFIX) && !seen.has(k));
  res.report.unshift(tr("&1: &2 analyses added, &3 updated.", source, res.added, res.updated));
  if (newRubros.length) res.report.push(tr("New rubros: &1", newRubros.join(", ")));
  if (res.changes.length) {
    const avg = res.changes.reduce((s, c) => s + (c.before ? c.after / c.before - 1 : 0), 0) / res.changes.length;
    res.report.push(tr("&1 prices changed, &2% on average.", res.changes.length, (avg * 100).toFixed(2)));
  }
  if (gone.length) res.report.push(tr("No longer in &1 (left as they were): &2", source, gone.join(", ")));
  book.source = book.source || source;
  return res;
}
