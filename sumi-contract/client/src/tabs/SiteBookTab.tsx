// The Site book tab (libro de obra): daily reports, service orders and requests, newest first, filtered by kind,
// contract and text; the chosen entry beside the list. A draft can be changed and issued; once issued only its
// reply and whether it is closed change (the model says so: sitebook.ts, cmd.ts entry.*). The PDF prints the
// issued entries, oldest first.

import { useState } from "react";
import { openReport } from "../api.ts";
import { Choice, DateField, Num, Row, Text } from "../fields.tsx";
import { tr } from "../tr.ts";
import { useCommand, useWork } from "../work.ts";

const KINDS = [
  { id: "daily", one: () => tr("Daily report"), add: () => tr("New daily report") },
  { id: "order", one: () => tr("Service order"), add: () => tr("New service order") },
  { id: "request", one: () => tr("Request"), add: () => tr("New request") },
];
const WEATHER = ["sunny", "cloudy", "rain", "storm", "wind", "cold", "heat"];
const kindName = (k: string) => KINDS.find((x) => x.id === k)?.one() ?? k;

export function SiteBookTab() {
  const w = useWork();
  const [kind, setKind] = useState("");
  const [contract, setContract] = useState("");
  const [text, setText] = useState("");
  const [sel, setSel] = useState("");
  const r = useCommand(w, "entry.list", { kind, contract, text });
  const cs = useCommand(w, "contract.list");
  if (!r || !cs) return <p className="muted">…</p>;
  if (r.error) return <p className="error">{r.error}</p>;
  const contracts = (cs.contracts as any[]) ?? [];
  const list = r.entries as any[];
  const days = r.days as { reports: number; workable: number; lost: number };

  const add = async (k: string) => {
    // orders and requests are to a contract: the one filtered, or the first
    const to = k === "daily" ? "" : contract || contracts[0]?.id || "";
    if (k !== "daily" && !to) {
      w.setStatus({ text: tr("Service orders and requests are to a contract: make one in the Contracts tab first."), error: true });
      return;
    }
    const x = await w.run("entry.add", { kind: k, ...(to ? { contract: to } : {}) });
    if (x.id) setSel(x.id as string);
  };

  return (
    <div>
      <div className="toolbar">
        {KINDS.map((k) => (
          <button key={k.id} onClick={() => add(k.id)}>
            {k.add()}
          </button>
        ))}
        <button
          onClick={async () => {
            const x = await openReport(w.id, { kind: "sitebook", ...(contract ? { contract } : {}) });
            if (x.error) w.setStatus({ text: x.error as string, error: true });
          }}
          title={tr("The issued entries, oldest first (one contract's when a contract is chosen)")}
        >
          {tr("PDF")}
        </button>
        <span className="grow" />
        <select value={kind} onChange={(e) => setKind(e.target.value)} aria-label={tr("Kind")}>
          <option value="">{tr("All entries")}</option>
          {KINDS.map((k) => (
            <option key={k.id} value={k.id}>
              {k.one()}
            </option>
          ))}
        </select>
        <select value={contract} onChange={(e) => setContract(e.target.value)} aria-label={tr("Contract")}>
          <option value="">{tr("All contracts")}</option>
          {contracts.map((k) => (
            <option key={k.id} value={k.id}>
              {k.code} {k.contractor}
            </option>
          ))}
        </select>
        <input className="search" placeholder={tr("Search")} value={text} onChange={(e) => setText(e.target.value)} />
      </div>
      <p className="strong">
        {tr("&1 daily reports: &2 workable days, &3 lost.", days.reports, days.workable, days.lost)}{" "}
        {tr("Orders and requests open: &1; past their date: &2.", r.open, (r.late as string[]).length)}
        {(r.late as string[]).length > 0 && <span className="error"> {(r.late as string[]).join(", ")}</span>}
      </p>
      <div className="split">
        <div>
          <table className="grid">
            <thead>
              <tr>
                <th>{tr("Date")}</th>
                <th>{tr("Entry")}</th>
                <th>{tr("Subject")}</th>
                <th>{tr("Status")}</th>
              </tr>
            </thead>
            <tbody>
              {list.map((e) => (
                <tr key={e.id} className={"link" + (e.id === sel ? " selected" : "")} onClick={() => setSel(e.id)}>
                  <td className="nowrap">{e.date}</td>
                  <td className="nowrap">
                    {kindName(e.kind)} {e.number}
                    {e.contractCode && <div className="muted small">{tr("Contract")} {e.contractCode}</div>}
                  </td>
                  <td>
                    {e.subject || <span className="muted">—</span>}
                    {e.kind === "daily" && (
                      <div className="muted small">
                        {e.weather ? tr(e.weather) + " · " : ""}
                        {e.workable ? tr("Workable day") : tr("Day lost")} · {tr("&1 people", e.people)}
                      </div>
                    )}
                  </td>
                  <td className="nowrap">
                    {e.status === "issued" ? tr("Issued") : tr("Draft")}
                    {e.kind !== "daily" && e.status === "issued" && (
                      <div className={"small " + (e.closed ? "muted" : e.due && e.due < today() ? "error" : "")}>
                        {e.closed ? tr("Closed") : e.replied ? tr("Answered") : e.due ? tr("Due &1", e.due) : tr("Open")}
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {list.length === 0 && <p className="muted">{tr("No entries yet: add a daily report, a service order or a request.")}</p>}
        </div>
        <div>{sel && list.some((e) => e.id === sel) && <Entry id={sel} contracts={contracts} onGone={() => setSel("")} />}</div>
      </div>
    </div>
  );
}

const today = () => new Date().toISOString().slice(0, 10);

function Entry({ id, onGone }: { id: string; contracts: any[]; onGone: () => void }) {
  const w = useWork();
  const r = useCommand(w, "entry.get", { id });
  const ks = useCommand(w, "contractor.list");
  if (!r || !ks) return <p className="muted">…</p>;
  if (r.error) return null;
  const e = r.entry;
  const draft = e.status !== "issued";
  const set = (field: string, v: unknown) => w.run("entry.set", { id, [field]: v });
  const contractors = (ks.contractors as any[]) ?? [];
  const crews = (e.crews as any[]).map((c) => ({ contractor: c.contractor, people: c.people }));
  const setCrews = (list: { contractor: string; people: number }[]) => set("crews", list);

  return (
    <div className="detail">
      <h3>
        {kindName(e.kind)} {e.number}
        {e.contractCode && <span className="muted"> · {tr("Contract")} {e.contractCode}</span>}
        <span className="muted"> · {draft ? tr("Draft") : tr("Issued")}</span>
      </h3>
      <p className="muted small">{tr("Written by &1.", e.author || "?")}</p>
      {draft ? (
        <>
          <Row label={tr("Date")}>
            <DateField value={e.date} onCommit={(v) => set("date", v)} />
          </Row>
          <Row label={tr("Subject")} wide>
            <Text value={e.subject} onCommit={(v) => set("subject", v)} />
          </Row>
          {e.kind === "daily" && (
            <>
              <Row label={tr("Weather")}>
                <Choice value={e.weather} choices={["", ...WEATHER]} onCommit={(v) => set("weather", v)} />
              </Row>
              <Row label={tr("Workable day")}>
                <input type="checkbox" checked={e.workable} onChange={(x) => set("workable", x.target.checked)} />
              </Row>
              <div className="row wide">
                <span>{tr("On site")}</span>
                <table className="grid">
                  <tbody>
                    {crews.map((c, i) => (
                      <tr key={i}>
                        <td>
                          <select value={c.contractor} onChange={(x) => setCrews(crews.map((y, j) => (j === i ? { ...y, contractor: x.target.value } : y)))}>
                            <option value="">{tr("Own people")}</option>
                            {contractors.map((k) => (
                              <option key={k.id} value={k.id}>
                                {k.name}
                              </option>
                            ))}
                          </select>
                        </td>
                        <td>
                          <Num value={c.people} width="5em" onCommit={(v) => setCrews(crews.map((y, j) => (j === i ? { ...y, people: v } : y)))} />
                        </td>
                        <td>
                          <button onClick={() => setCrews(crews.filter((_, j) => j !== i))} title={tr("Remove")}>
                            ×
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                <button onClick={() => setCrews([...crews, { contractor: "", people: 1 }])}>{tr("Add a crew")}</button>
              </div>
            </>
          )}
          {e.kind !== "daily" && (
            <Row label={tr("Due")}>
              <DateField value={e.due} onCommit={(v) => set("due", v)} />
            </Row>
          )}
          <Row label={e.kind === "daily" ? tr("What was done") : tr("Text")} wide>
            <Text area value={e.text} onCommit={(v) => set("text", v)} />
          </Row>
          <div className="actions">
            <button className="primary" onClick={() => set("status", "issued")} title={tr("Once issued it can't change: only its reply and whether it is closed")}>
              {tr("Issue")}
            </button>
            <button
              onClick={async () => {
                const x = await w.run("entry.delete", { id });
                if (!x.error) onGone();
              }}
            >
              {tr("Delete")}
            </button>
          </div>
        </>
      ) : (
        <>
          <dl className="facts">
            <dt>{tr("Date")}</dt>
            <dd>{e.date}</dd>
            {e.subject && (
              <>
                <dt>{tr("Subject")}</dt>
                <dd>{e.subject}</dd>
              </>
            )}
            {e.kind === "daily" && (
              <>
                <dt>{tr("Weather")}</dt>
                <dd>
                  {e.weather ? tr(e.weather) : "—"} · {e.workable ? tr("Workable day") : tr("Day lost")}
                </dd>
                <dt>{tr("On site")}</dt>
                <dd>{(e.crews as any[]).map((c) => `${c.name} ${c.people}`).join(", ") || "—"}</dd>
              </>
            )}
            {e.due && (
              <>
                <dt>{tr("Due")}</dt>
                <dd>{e.due}</dd>
              </>
            )}
          </dl>
          {e.text && <p className="pre">{e.text}</p>}
          {e.kind !== "daily" && (
            <>
              <Row label={tr("Reply")} wide>
                <Text area value={e.reply} onCommit={(v) => set("reply", v)} placeholder={tr("The other side's answer")} />
              </Row>
              {e.replied && <p className="muted small">{tr("Answered on &1.", e.replied)}</p>}
              <Row label={tr("Closed")}>
                <input type="checkbox" checked={e.closed} onChange={(x) => set("closed", x.target.checked)} />
              </Row>
            </>
          )}
        </>
      )}
    </div>
  );
}
