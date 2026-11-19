// The site book (model/sitebook.ts, the commands entry.*, the sitebook PDF): daily reports, service orders and
// requests; numbering, the lock once issued, replies, what is open or late, the days lost. npm test

import assert from "node:assert/strict";
import { test } from "node:test";
import { PERSON } from "../src/model/change.ts";
import { run, type Args, type Session } from "../src/model/cmd.ts";
import * as Co from "../src/model/company.ts";
import { newProject, projectFromJson, projectToJson } from "../src/model/project.ts";
import { makeReport } from "../src/model/reports.ts";

function session(): Session {
  return {
    project: newProject("p-book"), company: Co.newCompany(), group: "",
    who: { name: "Ana", userId: "u-ana", via: PERSON, model: "" },
  };
}

function must(s: Session, command: string, args: Args = {}) {
  const r = run(s, command, args);
  assert.ok(r.ok, `${command}: ${JSON.stringify(r)}`);
  return r as Record<string, any>;
}

const fails = (s: Session, command: string, args: Args) => assert.ok("error" in run(s, command, args), `${command} ${JSON.stringify(args)} should fail`);

function withContract() {
  const s = session();
  const k = must(s, "contractor.add", { name: "Hormigones del Sur" }).id;
  const c = must(s, "contract.add", { contractor: k, title: "Estructura" });
  return { s, contractor: k as string, contract: c.id as string };
}

test("daily reports: numbered, crews, workable and lost days", () => {
  const { s, contractor } = withContract();
  const a = must(s, "entry.add", { kind: "daily", date: "2026-11-10", weather: "sunny", crews: [{ contractor, people: 6 }, { contractor: "", people: 2 }], text: "Excavación de zapatas" });
  const b = must(s, "entry.add", { kind: "daily", date: "2026-11-11", weather: "rain", workable: false });
  assert.deepEqual([a.number, b.number], [1, 2]);
  fails(s, "entry.add", { kind: "daily", weather: "snow" });
  fails(s, "entry.add", { kind: "daily", crews: [{ contractor: "nobody", people: 1 }] });
  const l = must(s, "entry.list", {});
  assert.deepEqual(l.days, { reports: 2, workable: 1, lost: 1 });
  assert.equal(l.entries[0].number, 2, "newest first");
  assert.equal(l.entries[1].people, 8);
  const got = must(s, "entry.get", { id: a.id }).entry;
  assert.equal(got.crews[0].name, "Hormigones del Sur");
  assert.equal(got.author, "Ana");
});

test("orders and requests: per contract, locked once issued, replied, closed", () => {
  const { s, contract } = withContract();
  fails(s, "entry.add", { kind: "order", contract: "C-99" });
  const o = must(s, "entry.add", { kind: "order", contract, subject: "Retirar escombros", due: "2026-11-01" });
  const r = must(s, "entry.add", { kind: "request", contract, subject: "Ampliación de plazo" });
  assert.deepEqual([o.number, r.number], [1, 1], "each kind has its own numbers");
  must(s, "entry.set", { id: o.id, text: "Antes del viernes" });
  must(s, "entry.set", { id: o.id, status: "issued" });
  fails(s, "entry.set", { id: o.id, text: "otra cosa" });
  fails(s, "entry.delete", { id: o.id });
  let l = must(s, "entry.list", { kind: "order" });
  assert.equal(l.entries.length, 1);
  assert.equal(l.late.length, 1, "issued, open and past its date");
  must(s, "entry.set", { id: o.id, reply: "Hecho" });
  assert.match(must(s, "entry.get", { id: o.id }).entry.replied, /^\d{4}-\d\d-\d\d$/, "the reply gets its date");
  fails(s, "entry.set", { id: o.id, status: "draft" });
  must(s, "entry.set", { id: o.id, closed: true });
  l = must(s, "entry.list", {});
  assert.equal(l.open, 0, "the draft request isn't open: it isn't issued");
  // a draft can go, if it is the last of its numbering; undo brings it back
  must(s, "entry.delete", { id: r.id });
  assert.equal(must(s, "entry.list", { kind: "request" }).entries.length, 0);
  must(s, "undo");
  assert.equal(must(s, "entry.list", { kind: "request" }).entries.length, 1);
  // and the file keeps them
  const back = projectFromJson(JSON.parse(JSON.stringify(projectToJson(s.project!))), "p-book");
  assert.equal(back.siteBook.length, 2);
  assert.equal(back.siteBook.find((e) => e.kind === "order")!.reply, "Hecho");
});

test("the site book's PDF: the issued entries", () => {
  const { s, contract, contractor } = withContract();
  assert.ok(makeReport(s.project!, s.company, "sitebook").error, "nothing issued yet");
  const d = must(s, "entry.add", { kind: "daily", date: "2026-11-10", weather: "cloudy", crews: [{ contractor, people: 4 }], text: "Hormigonado de vigas. ".repeat(30) });
  must(s, "entry.set", { id: d.id, status: "issued" });
  const o = must(s, "entry.add", { kind: "order", contract, subject: "Ensayo de probetas" });
  must(s, "entry.set", { id: o.id, status: "issued" });
  must(s, "entry.add", { kind: "request", contract, subject: "Un borrador" });
  const r = makeReport(s.project!, s.company, "sitebook");
  assert.ok(r.pdf && !r.error, r.error);
  assert.ok(String.fromCharCode(...r.pdf!.slice(0, 8)).startsWith("%PDF-1.4"));
  const one = makeReport(s.project!, s.company, "sitebook", "C-01");
  assert.ok(one.pdf && !one.error, "one contract's: " + one.error);
  assert.ok(makeReport(s.project!, s.company, "sitebook", "C-99").error);
});
