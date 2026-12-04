// The tree of checkboxes, like sumi-designer's Parts panel: a branch's arrow opens and closes it, a checkbox takes
// its children along, and a parent shows checked, unchecked or half (some children on).

export interface Node {
  key: string;
  label: string;
  children: Node[];
  count?: number;     // how many elements it holds, shown beside it
}

export class CheckTree {
  private boxes = new Map<string, HTMLInputElement>();
  private parent = new Map<string, string>();
  private kids = new Map<string, string[]>();

  /** onChange runs after any checkbox changes */
  constructor(private host: HTMLElement, private onChange: () => void) {}

  build(roots: Node[]) {
    this.host.replaceChildren();
    this.boxes.clear();
    this.parent.clear();
    this.kids.clear();
    const list = document.createElement("ul");
    list.className = "tree";
    for (const r of roots) list.appendChild(this.row(r, "", true));
    this.host.appendChild(list);
  }

  /** The leaves not checked (to keep with a note and put back later) */
  unchecked(): string[] {
    return [...this.boxes].filter(([k, b]) => !b.checked && !this.kids.get(k)!.length).map(([k]) => k);
  }

  /** Checks everything except these leaves */
  setUnchecked(keys: string[]) {
    const off = new Set(keys);
    for (const [k, b] of this.boxes) {
      if (!this.kids.get(k)!.length) b.checked = !off.has(k);
    }
    for (const [k] of this.boxes) {
      if (!this.kids.get(k)!.length) this.updateParents(this.parent.get(k)!);
    }
  }

  isChecked(key: string) {
    return this.boxes.get(key)?.checked ?? false;
  }

  private row(node: Node, parentKey: string, open: boolean): HTMLLIElement {
    const li = document.createElement("li");
    const line = document.createElement("div");
    line.className = "tree-line";
    const arrow = document.createElement("button");
    arrow.className = "tree-arrow";
    arrow.type = "button";
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = true;
    box.id = "tree-" + node.key;
    const label = document.createElement("label");
    label.htmlFor = box.id;
    label.textContent = node.label;
    line.append(arrow, box, label);
    if (node.count !== undefined) {
      const n = document.createElement("span");
      n.className = "count";
      n.textContent = String(node.count);
      line.append(n);
    }
    li.appendChild(line);

    this.boxes.set(node.key, box);
    this.parent.set(node.key, parentKey);
    this.kids.set(node.key, node.children.map((c) => c.key));

    if (node.children.length) {
      const sub = document.createElement("ul");
      for (const c of node.children) sub.appendChild(this.row(c, node.key, false));
      li.appendChild(sub);
      const setOpen = (o: boolean) => {
        sub.hidden = !o;
        arrow.textContent = o ? "▾" : "▸";
        arrow.setAttribute("aria-label", (o ? "Close " : "Open ") + node.label);
      };
      setOpen(open);
      arrow.addEventListener("click", () => setOpen(sub.hidden));
    } else {
      arrow.disabled = true;
    }

    box.addEventListener("change", () => {
      this.setBranch(node.key, box.checked);
      this.updateParents(parentKey);
      this.onChange();
    });
    return li;
  }

  private setBranch(key: string, on: boolean) {
    const b = this.boxes.get(key)!;
    b.checked = on;
    b.indeterminate = false;
    for (const k of this.kids.get(key)!) this.setBranch(k, on);
  }

  private updateParents(key: string) {
    if (!key) return;
    const kids = this.kids.get(key)!.map((k) => this.boxes.get(k)!);
    const all = kids.every((b) => b.checked && !b.indeterminate);
    const some = kids.some((b) => b.checked || b.indeterminate);
    const box = this.boxes.get(key)!;
    box.checked = all;
    box.indeterminate = some && !all;
    this.updateParents(this.parent.get(key)!);
  }
}
