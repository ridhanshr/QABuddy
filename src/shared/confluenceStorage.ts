/**
 * Tolerant reader for Confluence Storage Format (XHTML + ac:/ri: elements) and the field overlay.
 * No DOM and no innerHTML: the output is a plain tree that the renderer turns into React elements
 * through a whitelist, so untrusted markup can never reach the page as HTML.
 *
 * shortcut: field placement for plain text cells is by text, then by label and occurrence taken
 * from the field key ("section|Kind|label|n"). Upgrade to offsets recorded by the Rust parser if
 * a field lands on the wrong cell.
 */
import type { QaWfField } from "./types";

export interface SText { t: "text"; v: string }
export interface SEl { t: "el"; name: string; attrs: Record<string, string>; children: SNode[] }
export type SNode = SText | SEl;

const MAX_INPUT = 3_000_000;
const MAX_DEPTH = 120;
const VOID = new Set(["br", "hr", "col", "img", "input", "meta", "link", "area", "base", "wbr"]);

const NAMED: Record<string, string> = {
  amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: "\u00a0", ndash: "\u2013", mdash: "\u2014",
  lsquo: "\u2018", rsquo: "\u2019", ldquo: "\u201c", rdquo: "\u201d", hellip: "\u2026", bull: "\u2022",
  middot: "\u00b7", laquo: "\u00ab", raquo: "\u00bb", times: "\u00d7", copy: "\u00a9", reg: "\u00ae", rarr: "\u2192", larr: "\u2190",
};

export function decodeEntities(s: string): string {
  if (!s.includes("&")) return s;
  return s.replace(/&(#x[0-9a-f]{1,6}|#\d{1,7}|[a-z]{2,8});/gi, (m, e: string) => {
    if (e[0] === "#") {
      const cp = e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      return cp > 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff) ? String.fromCodePoint(cp) : m;
    }
    return NAMED[e.toLowerCase()] ?? m;
  });
}

/** Parse a storage fragment. Never throws; broken markup is closed where it ends. */
export function parseStorage(src: string): SEl {
  const root: SEl = { t: "el", name: "#root", attrs: {}, children: [] };
  const input = src.length > MAX_INPUT ? src.slice(0, MAX_INPUT) : src;
  const n = input.length;
  const stack: SEl[] = [root];
  const top = () => stack[stack.length - 1];
  const pushText = (v: string) => {
    if (v) top().children.push({ t: "text", v });
  };
  let i = 0;
  while (i < n) {
    const lt = input.indexOf("<", i);
    if (lt < 0) {
      pushText(decodeEntities(input.slice(i)));
      break;
    }
    if (lt > i) pushText(decodeEntities(input.slice(i, lt)));
    if (input.startsWith("<!--", lt)) {
      const e = input.indexOf("-->", lt + 4);
      i = e < 0 ? n : e + 3;
    } else if (input.startsWith("<![CDATA[", lt)) {
      const e = input.indexOf("]]>", lt + 9);
      pushText(input.slice(lt + 9, e < 0 ? n : e));
      i = e < 0 ? n : e + 3;
    } else if (input[lt + 1] === "?" || input[lt + 1] === "!") {
      const e = input.indexOf(">", lt);
      i = e < 0 ? n : e + 1;
    } else if (input[lt + 1] === "/") {
      const e = input.indexOf(">", lt);
      const end = e < 0 ? n : e;
      const name = input.slice(lt + 2, end).trim().toLowerCase();
      for (let d = stack.length - 1; d > 0; d--) {
        if (stack[d].name === name) {
          stack.length = d;
          break;
        }
      }
      i = e < 0 ? n : e + 1;
    } else {
      const m = /^<([A-Za-z][\w:.-]*)/.exec(input.slice(lt, lt + 80));
      if (!m) {
        pushText("<");
        i = lt + 1;
        continue;
      }
      const name = m[1].toLowerCase();
      const attrs: Record<string, string> = {};
      let p = lt + m[0].length;
      let selfClose = false;
      while (p < n) {
        while (p < n && /\s/.test(input[p])) p++;
        if (input[p] === ">") {
          p++;
          break;
        }
        if (input[p] === "/") {
          selfClose = input[p + 1] === ">";
          p += selfClose ? 2 : 1;
          if (selfClose) break;
          continue;
        }
        const a0 = p;
        while (p < n && !/[\s=/>]/.test(input[p])) p++;
        const an = input.slice(a0, p).toLowerCase();
        while (p < n && /\s/.test(input[p])) p++;
        let val = "";
        if (input[p] === "=") {
          p++;
          while (p < n && /\s/.test(input[p])) p++;
          const q = input[p];
          if (q === '"' || q === "'") {
            const e = input.indexOf(q, p + 1);
            val = input.slice(p + 1, e < 0 ? n : e);
            p = e < 0 ? n : e + 1;
          } else {
            const v0 = p;
            while (p < n && !/[\s>]/.test(input[p])) p++;
            val = input.slice(v0, p);
          }
        }
        if (an && !(an in attrs)) attrs[an] = decodeEntities(val);
      }
      i = p;
      const el: SEl = { t: "el", name, attrs, children: [] };
      top().children.push(el);
      if (!selfClose && !VOID.has(name) && stack.length < MAX_DEPTH) stack.push(el);
    }
  }
  return root;
}

export const norm = (s: string): string => s.replace(/[\s\u00a0]+/g, " ").trim();

/** Visible text of a node. Code payloads (plain-text-body) and parameters are not page text. */
export function textOf(node: SNode): string {
  if (node.t === "text") return node.v;
  if (node.name === "ac:parameter" || node.name === "ac:plain-text-body" || node.name === "ac:placeholder" || node.name === "script" || node.name === "style") return "";
  if (node.name === "br") return " ";
  return node.children.map(textOf).join("");
}

export const elChildren = (n: SEl): SEl[] => n.children.filter((c): c is SEl => c.t === "el");
export const macroName = (n: SEl): string => n.attrs["ac:name"] ?? "";
export function macroParams(n: SEl): Record<string, string> {
  const out: Record<string, string> = {};
  for (const c of elChildren(n)) {
    if (c.name === "ac:parameter" && c.attrs["ac:name"] && !(c.attrs["ac:name"] in out)) out[c.attrs["ac:name"]] = norm(textOf({ ...c, name: "span" }));
  }
  return out;
}

// ---- field overlay ----------------------------------------------------------------------------

export type MarkKind = "missing" | "suggested" | "accepted" | "removed";
export interface FieldMark {
  fieldId: string;
  label: string;
  kind: MarkKind;
  /** Proposal text for a Suggested field that is not in the page yet. */
  proposal?: string;
}

const BLOCK = new Set(["td", "th", "p", "li", "h1", "h2", "h3", "h4", "h5", "h6", "ac:task-body"]);
const KIND_TAGS: Record<string, string[]> = {
  tablecell: ["td"], tableheader: ["th", "td"], paragraph: ["p"], listitem: ["li"], checklistitem: ["ac:task-body"],
  heading: ["h1", "h2", "h3", "h4", "h5", "h6"],
};

/** What the page view shows for a field: only decided values are applied, the rest are proposals. */
export function markKind(f: QaWfField): MarkKind | null {
  if (f.reviewStatus === "Accepted" || f.reviewStatus === "Edited") return "accepted";
  if (f.reviewStatus === "Removed") return "removed";
  if (f.reviewStatus === "Rejected" || f.reviewStatus === "Kept") return null;
  if (f.suggestedValue.trim() !== "" && f.contextStatus !== "Missing") return "suggested";
  if (f.contextStatus === "Missing" || (f.suggestedValue.trim() === "" && f.currentValue.trim() === "")) return "missing";
  return null;
}

interface Walk {
  order: SEl[]; // document order
  post: SEl[]; // children before parents
  parent: Map<SEl, SEl | null>;
  section: Map<SEl, string[]>; // heading path in force at each element
  label: Map<SEl, string>; // column header of a td
}

function walkTree(root: SEl): Walk {
  const w: Walk = { order: [], post: [], parent: new Map(), section: new Map(), label: new Map() };
  const heads: { level: number; text: string }[] = [];
  const visit = (el: SEl, parent: SEl | null) => {
    w.parent.set(el, parent);
    w.order.push(el);
    const lv = /^h([1-6])$/.exec(el.name);
    if (lv) {
      const level = Number(lv[1]);
      while (heads.length && heads[heads.length - 1].level >= level) heads.pop();
      heads.push({ level, text: norm(textOf(el)) });
    }
    w.section.set(el, heads.map((h) => h.text));
    if (el.name === "table") labelColumns(el, w);
    for (const c of elChildren(el)) visit(c, el);
    w.post.push(el);
  };
  visit(root, null);
  return w;
}

const span = (el: SEl, a: string) => Math.min(64, Math.max(1, parseInt(el.attrs[a] ?? "1", 10) || 1));

/** Column header per td, honouring colspan/rowspan like the Rust parser does. */
function labelColumns(table: SEl, w: Walk): void {
  const rows: SEl[] = [];
  const collect = (el: SEl) => {
    for (const c of elChildren(el)) {
      if (c.name === "tr") rows.push(c);
      else if (c.name === "tbody" || c.name === "thead" || c.name === "tfoot") collect(c);
    }
  };
  collect(table);
  const headers: string[] = [];
  const occupied: number[] = [];
  /** Columns named by a real `th` (a full-width banner does not count): their `td` cells are data. */
  const realTh: boolean[] = [];
  let seenTd = false;
  const bold = (el: SEl): boolean => elChildren(el).some((c) => c.name === "strong" || c.name === "b" || bold(c));
  const MAX_TD_HEADER_LEN = 60; // as the Rust parser
  for (const tr of rows) {
    const covered = occupied.map((x) => x > 0);
    for (let k = 0; k < occupied.length; k++) occupied[k] = Math.max(0, occupied[k] - 1);
    let col = 0;
    for (const cell of elChildren(tr)) {
      if (cell.name !== "td" && cell.name !== "th") continue;
      while (covered[col]) col++;
      const cs = span(cell, "colspan");
      const rs = span(cell, "rowspan");
      for (let k = col; k < col + cs; k++) occupied[k] = Math.max(occupied[k] ?? 0, rs - 1);
      const text = norm(textOf(cell));
      const banner = cs >= 2 && col === 0 && cs === occupied.length;
      if (cell.name === "th") {
        if (!banner) for (let k = col; k < col + cs; k++) realTh[k] = true;
        if (!seenTd) for (let k = col; k < col + cs; k++) headers[k] = text;
      } else if (banner && bold(cell) && text) {
        // a bold full-width cell names the block under it; the row below may be its header row
        seenTd = false;
        for (let k = col; k < col + cs; k++) headers[k] = text;
      } else if ((bold(cell) || text.endsWith("*")) && text && text.length <= MAX_TD_HEADER_LEN && !seenTd && !realTh[col]) {
        // a column header written as a bold (or starred) `td`: structure, and the name of the cells below
        for (let k = col; k < col + cs; k++) headers[k] = text;
      } else if (col === 0 && text.endsWith("*") && text.length <= MAX_TD_HEADER_LEN && !realTh[col]) {
        // a starred first cell is a row label: structure
      } else {
        seenTd = true;
        w.label.set(cell, headers[col] ?? "");
      }
      col += cs;
    }
  }
}

const isEmptyCell = (el: SEl) => norm(textOf(el)) === "";

/** Map each field to the element it sits in. Fields that cannot be placed are left out. */
export function locateFields(root: SEl, fields: QaWfField[]): Map<SEl, FieldMark> {
  const w = walkTree(root);
  const out = new Map<SEl, FieldMark>();
  const jira = w.order.filter((e) => e.name === "ac:structured-macro" && macroName(e) === "jira");
  const links = w.order.filter((e) => e.name === "a" && e.attrs.href !== undefined);
  const claim = (el: SEl | undefined, mark: FieldMark): boolean => {
    if (!el || out.has(el)) return false;
    out.set(el, mark);
    return true;
  };
  /** A paragraph inside a table cell is marked as the cell. */
  const lift = (el: SEl): SEl => {
    if (el.name !== "p") return el;
    for (let p = w.parent.get(el); p; p = w.parent.get(p) ?? null) if (p.name === "td" || p.name === "th") return p;
    return el;
  };

  for (const f of fields) {
    const kind = markKind(f);
    if (!kind) continue;
    const mark: FieldMark = {
      fieldId: f.fieldId,
      label: f.label,
      kind,
      proposal: kind === "suggested" ? f.suggestedValue : undefined,
    };
    const t = f.target;
    if (t) {
      if (t.kind === "jiraParam") claim(jira[t.ordinal], mark);
      else if (t.kind === "linkHref" || t.kind === "linkText") claim(links[t.ordinal], mark);
      else if (t.kind === "anchoredCell") {
        // the first value cell after the cell named by the anchor (a row name or a column header)
        const want = norm(t.anchor);
        const cells = w.order.filter((e) => e.name === "td" || e.name === "th");
        const at = cells.findIndex((e) => norm(textOf(e).replace(/\*/g, "")) === want);
        const value = at >= 0 ? cells.slice(at + 1).find((e) => e.name === "td") : undefined;
        if (value) claim(value, mark);
      } else {
        const needle = norm(t.prefix);
        const hit = w.post.find((e) => BLOCK.has(e.name) && !out.has(lift(e)) && norm(textOf(e)).includes(needle));
        if (hit) claim(lift(hit), mark);
      }
      continue;
    }
    const [section = "", kindName = "", label = "", nth = "0"] = f.fieldId.split("#")[0].split("|");
    const tags = KIND_TAGS[kindName.toLowerCase()] ?? [...BLOCK];
    const needle = norm(kind === "accepted" ? f.finalValue : f.currentValue);
    let placed = false;
    if (needle) {
      const cands = w.post.filter((e) => tags.includes(e.name));
      const pick =
        cands.find((e) => !out.has(e) && norm(textOf(e)) === needle) ??
        cands.find((e) => !out.has(e) && norm(textOf(e)).includes(needle));
      placed = claim(pick && (kindName.toLowerCase() === "paragraph" ? pick : lift(pick)), mark);
    }
    if (!placed && tags.includes("td") && label) {
      const key = section ? section.split(" > ") : [];
      const same = w.order.filter(
        (e) => e.name === "td" && w.label.get(e) === label && (w.section.get(e) ?? []).every((s, k) => key[k] === s),
      );
      const byIndex = same[Number(nth) || 0];
      const pick = byIndex && isEmptyCell(byIndex) && !out.has(byIndex) ? byIndex : same.find((e) => isEmptyCell(e) && !out.has(e));
      claim(pick, mark);
    }
  }
  return out;
}
