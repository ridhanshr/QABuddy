import React, { useMemo, useState } from "react";
import type { QaWfField } from "@shared/types";
import {
  type FieldMark, type SEl, type SNode, elChildren, locateFields, macroName, macroParams, norm, parseStorage, textOf,
} from "@shared/confluenceStorage";

/**
 * Confluence-like view of a storage body. The body is untrusted: it is parsed into a tree and every
 * element is rebuilt through the whitelists below. There is no innerHTML, no script, no event
 * attribute, no iframe, no image or other network load, and only http(s)/mailto links.
 */

const HTML_TAGS = new Set([
  "p", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "table", "thead", "tbody", "tfoot", "tr", "th", "td",
  "strong", "b", "em", "i", "u", "s", "del", "strike", "sub", "sup", "code", "pre", "blockquote", "small", "span", "div",
]);
/** Dropped together with their content. Any other unknown tag keeps its text. */
const DROP = new Set([
  "script", "style", "iframe", "object", "embed", "link", "meta", "base", "form", "input", "button", "select", "textarea",
  "svg", "math", "img", "video", "audio", "source", "noscript", "template", "frame", "frameset", "applet",
]);

const COLOR = /^(#[0-9a-f]{3,8}|rgba?\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*(,\s*[\d.]+\s*)?\)|[a-z]{3,20})$/i;
const LENGTH = /^\d{1,4}(\.\d+)?(px|%)$/i;
const safeColor = (v: string | undefined): string | undefined => (v && COLOR.test(v.trim()) ? v.trim() : undefined);

/** Only colour, background, alignment, width and bold/italic survive from a style attribute. */
export function safeStyle(style: string | undefined): React.CSSProperties {
  const out: React.CSSProperties = {};
  for (const decl of (style ?? "").split(";")) {
    const i = decl.indexOf(":");
    if (i < 0) continue;
    const prop = decl.slice(0, i).trim().toLowerCase();
    const val = decl.slice(i + 1).trim();
    if (prop === "color" && safeColor(val)) out.color = val;
    else if ((prop === "background-color" || prop === "background") && safeColor(val)) out.backgroundColor = val;
    else if (prop === "text-align" && /^(left|right|center|justify)$/i.test(val)) out.textAlign = val.toLowerCase() as React.CSSProperties["textAlign"];
    else if (prop === "width" && LENGTH.test(val)) out.width = val;
    else if (prop === "font-weight" && /^(bold|normal|[1-9]00)$/i.test(val)) out.fontWeight = val;
    else if (prop === "font-style" && /^(italic|normal)$/i.test(val)) out.fontStyle = val.toLowerCase() as React.CSSProperties["fontStyle"];
    else if (prop === "text-decoration" && /^(underline|line-through|none)$/i.test(val)) out.textDecoration = val.toLowerCase();
  }
  return out;
}

/** http(s) and mailto only; everything else (javascript:, data:, vbscript:, relative) is not a link. */
export function safeHref(href: string | undefined): string | undefined {
  const h = (href ?? "").replace(/[\u0000-\u0020\u007f-\u009f]/g, "");
  return /^(https?:\/\/[^\s"'<>\\]+|mailto:[^\s"'<>\\]+)$/i.test(h) ? h : undefined;
}

const STATUS_COLORS: Record<string, { bg: string; fg: string }> = {
  grey: { bg: "#dfe1e6", fg: "#42526e" },
  gray: { bg: "#dfe1e6", fg: "#42526e" },
  red: { bg: "#ffebe6", fg: "#bf2600" },
  yellow: { bg: "#fffae6", fg: "#7a5b00" },
  green: { bg: "#e3fcef", fg: "#006644" },
  blue: { bg: "#deebff", fg: "#0747a6" },
  purple: { bg: "#eae6ff", fg: "#403294" },
};

const BOX: Record<string, { cls: string; name: string }> = {
  info: { cls: "info", name: "Info" },
  note: { cls: "note", name: "Catatan" },
  warning: { cls: "warning", name: "Peringatan" },
  tip: { cls: "tip", name: "Tips" },
  panel: { cls: "panel", name: "" },
};

const MARK_TEXT: Record<FieldMark["kind"], string> = { missing: "Missing", suggested: "Usulan", accepted: "Diterima", removed: "Dihapus" };

interface Ctx {
  marks: Map<SEl, FieldMark>;
  showMarks: boolean;
  onField: (fieldId: string) => void;
  openExternal: (url: string) => void;
}

const posInt = (v: string | undefined) => {
  const n = parseInt(v ?? "", 10);
  return Number.isFinite(n) && n > 1 ? Math.min(n, 64) : undefined;
};

function Badge({ mark, ctx }: { mark: FieldMark; ctx: Ctx }) {
  return (
    <button
      type="button"
      className={`cpv-badge cpv-badge-${mark.kind}`}
      aria-label={`${MARK_TEXT[mark.kind]}: ${mark.label}. Buka kartu field`}
      onClick={(e) => {
        e.stopPropagation();
        ctx.onField(mark.fieldId);
      }}
    >
      {MARK_TEXT[mark.kind]}
    </button>
  );
}

/** Props and extra children that put the field overlay on an element. */
function overlay(el: SEl, ctx: Ctx): { props: Record<string, unknown>; extra: React.ReactNode } {
  const mark = ctx.showMarks ? ctx.marks.get(el) : undefined;
  if (!mark) return { props: {}, extra: null };
  return {
    props: { className: `cpv-mark cpv-mark-${mark.kind}`, "data-field-id": mark.fieldId, onClick: () => ctx.onField(mark.fieldId) },
    extra: (
      <>
        {mark.kind === "suggested" && mark.proposal ? <span className="cpv-proposal"><span className="cpv-proposal-label">Usulan: </span>{mark.proposal}</span> : null}
        <Badge mark={mark} ctx={ctx} />
      </>
    ),
  };
}

const join = (...c: (string | undefined)[]) => c.filter(Boolean).join(" ") || undefined;

function kids(el: SEl, ctx: Ctx): React.ReactNode[] {
  return el.children.map((c, i) => renderNode(c, ctx, i));
}

function Unknown({ name }: { name: string }) {
  return <span className="cpv-unknown" role="note">Makro: {name || "tidak dikenal"}</span>;
}

function macroBody(el: SEl): SEl | undefined {
  return elChildren(el).find((c) => c.name === "ac:rich-text-body");
}

function renderMacro(el: SEl, ctx: Ctx, key: number): React.ReactNode {
  const name = macroName(el).toLowerCase();
  const p = macroParams(el);
  const ov = overlay(el, ctx);
  const body = macroBody(el);
  switch (name) {
    case "status": {
      const c = STATUS_COLORS[(p.colour ?? p.color ?? "grey").toLowerCase()] ?? STATUS_COLORS.grey;
      return (
        <span key={key} className={join("cpv-status", ov.props.className as string | undefined)} style={{ background: c.bg, color: c.fg }}>
          {p.title || p.colour || "STATUS"}
        </span>
      );
    }
    case "jira": {
      const label = p.key ? p.key : p.jqlQuery ? `JQL: ${p.jqlQuery}` : "Jira";
      return (
        <span key={key} {...ov.props} className={join("cpv-jira", ov.props.className as string | undefined)} title={p.jqlQuery ? "Jira JQL" : "Jira issue"}>
          <span aria-hidden="true" className="cpv-jira-dot" />
          {label}
          {ov.extra}
        </span>
      );
    }
    case "info": case "note": case "warning": case "tip": case "panel": {
      const b = BOX[name];
      return (
        <div key={key} className={`cpv-box cpv-box-${b.cls}`} role="group" aria-label={p.title || b.name || "Panel"}>
          {p.title ? <div className="cpv-box-title">{p.title}</div> : b.name ? <div className="cpv-box-title">{b.name}</div> : null}
          <div>{body ? kids(body, ctx) : null}</div>
        </div>
      );
    }
    case "expand":
      return (
        <details key={key} className="cpv-expand" open={body ? hasMarkDeep(body, ctx) : false}>
          <summary>{p.title || "Klik untuk membuka"}</summary>
          <div>{body ? kids(body, ctx) : null}</div>
        </details>
      );
    case "code": {
      const code = elChildren(el).find((c) => c.name === "ac:plain-text-body");
      return (
        <div key={key} className="cpv-code">
          {p.title ? <div className="cpv-box-title">{p.title}</div> : null}
          <pre tabIndex={0}><code>{code ? code.children.map((c) => (c.t === "text" ? c.v : "")).join("") : ""}</code></pre>
        </div>
      );
    }
    case "toc":
      return <div key={key} className="cpv-placeholder">Daftar isi (dibuat otomatis oleh Confluence)</div>;
    case "children":
      return <div key={key} className="cpv-placeholder">Daftar child page (dibuat otomatis oleh Confluence)</div>;
    default:
      return <Unknown key={key} name={macroName(el)} />;
  }
}

function hasMarkDeep(el: SEl, ctx: Ctx): boolean {
  return ctx.showMarks && (ctx.marks.has(el) || elChildren(el).some((c) => hasMarkDeep(c, ctx)));
}

function renderLink(el: SEl, ctx: Ctx, key: number): React.ReactNode {
  const target = elChildren(el).find((c) => c.name.startsWith("ri:"));
  const body = elChildren(el).find((c) => c.name === "ac:plain-text-link-body" || c.name === "ac:link-body");
  const shown = body ? norm(textOf(body)) : "";
  if (target?.name === "ri:user") return <span key={key} className="cpv-user">@user</span>;
  if (target?.name === "ri:attachment") {
    return <span key={key} className="cpv-link" title="Lampiran Confluence (tidak dibuka dari tampilan ini)">{shown || target.attrs["ri:filename"] || "lampiran"}</span>;
  }
  if (target?.name === "ri:page") {
    return <span key={key} className="cpv-link" title="Link ke page Confluence">{shown || target.attrs["ri:content-title"] || "page"}</span>;
  }
  if (target?.name === "ri:url") return <span key={key} className="cpv-link">{shown || target.attrs["ri:value"] || "link"}</span>;
  return <span key={key} className="cpv-link">{shown || el.attrs["ac:anchor"] || "link"}</span>;
}

function renderTable(el: SEl, ctx: Ctx, key: number): React.ReactNode {
  return (
    <div key={key} className="cpv-table-wrap" role="region" aria-label="Tabel, dapat digulir ke samping" tabIndex={0}>
      <table className="cpv-table">{kids(el, ctx)}</table>
    </div>
  );
}

function renderRow(el: SEl, ctx: Ctx, key: number): React.ReactNode {
  const cells = elChildren(el);
  const allTh = cells.length > 0 && cells.every((c) => c.name === "th");
  return <tr key={key}>{el.children.map((c, i) => renderNode(c, ctx, i, allTh ? "col" : "row"))}</tr>;
}

function renderNode(node: SNode, ctx: Ctx, key: number, thScope?: "col" | "row"): React.ReactNode {
  if (node.t === "text") return node.v;
  const name = node.name;
  if (DROP.has(name)) return null;
  switch (name) {
    case "ac:structured-macro": return renderMacro(node, ctx, key);
    case "ac:link": return renderLink(node, ctx, key);
    case "ac:parameter": case "ac:plain-text-body": case "ac:placeholder": case "ri:page": case "ri:attachment": case "ri:user": case "ri:url": return null;
    case "ac:image": {
      const att = elChildren(node).find((c) => c.name === "ri:attachment");
      const file = att?.attrs["ri:filename"] || node.attrs["ac:alt"] || "gambar";
      return <span key={key} className="cpv-image" role="img" aria-label={`Gambar: ${file}`}>Gambar: {file}</span>;
    }
    case "ac:task-list":
      return (
        <ul key={key} className="cpv-tasks">
          {elChildren(node).filter((c) => c.name === "ac:task").map((t, i) => {
            const done = norm(textOf({ t: "el", name: "x", attrs: {}, children: elChildren(t).filter((c) => c.name === "ac:task-status") })).toLowerCase() === "complete";
            const bodyEl = elChildren(t).find((c) => c.name === "ac:task-body");
            const ov = bodyEl ? overlay(bodyEl, ctx) : { props: {}, extra: null };
            return (
              <li key={i}>
                <input type="checkbox" checked={done} disabled readOnly aria-label={done ? "Selesai" : "Belum selesai"} />
                <span {...ov.props}>{bodyEl ? kids(bodyEl, ctx) : null}{ov.extra}</span>
              </li>
            );
          })}
        </ul>
      );
    case "ac:emoticon": return node.attrs["ac:emoji-fallback"] ?? "";
    case "ac:layout": case "ac:layout-section": case "ac:layout-cell": return <div key={key} className={`cpv-${name.slice(3)}`}>{kids(node, ctx)}</div>;
    case "time": return <span key={key}>{node.attrs.datetime ?? textOf(node)}</span>;
    case "br": return <br key={key} />;
    case "hr": return <hr key={key} />;
    case "colgroup": return <colgroup key={key}>{kids(node, ctx)}</colgroup>;
    case "col": {
      const style = safeStyle(node.attrs.style);
      return <col key={key} style={style.width ? { width: style.width } : undefined} />;
    }
    case "table": return renderTable(node, ctx, key);
    case "tr": return renderRow(node, ctx, key);
    case "a": {
      const href = safeHref(node.attrs.href);
      const ov = overlay(node, ctx);
      if (!href) return <span key={key}>{kids(node, ctx)}</span>;
      return (
        <a key={key} {...ov.props} href={href} rel="noopener noreferrer" className={join("cpv-a", ov.props.className as string | undefined)}
          onClick={(e) => {
            e.preventDefault();
            ctx.openExternal(href);
          }}>
          {kids(node, ctx)}
          {ov.extra}
        </a>
      );
    }
    case "td": case "th": {
      const ov = overlay(node, ctx);
      const style = safeStyle(node.attrs.style);
      const hl = safeColor(node.attrs["data-highlight-colour"]);
      const bg = hl ?? (style.backgroundColor as string | undefined);
      const props: Record<string, unknown> = {
        ...ov.props,
        colSpan: posInt(node.attrs.colspan),
        rowSpan: posInt(node.attrs.rowspan),
        style: { ...style, ...(bg ? { backgroundColor: bg, color: style.color ?? "#172b4d" } : null) },
        className: join(bg ? "cpv-hl" : undefined, ov.props.className as string | undefined),
      };
      if (name === "th") {
        const sc = ["row", "col", "rowgroup", "colgroup"].includes(node.attrs.scope) ? node.attrs.scope : thScope;
        props.scope = sc;
      }
      return React.createElement(name, { key, ...props }, ...kids(node, ctx), ov.extra);
    }
    default:
  }
  if (HTML_TAGS.has(name)) {
    const ov = overlay(node, ctx);
    const style = safeStyle(node.attrs.style);
    const props: Record<string, unknown> = { ...ov.props };
    if (Object.keys(style).length) props.style = style;
    const void0 = name === "p" && node.children.length === 0;
    return React.createElement(name, { key, ...props }, ...(void0 ? [<br key="b" />] : kids(node, ctx)), ov.extra);
  }
  // Unknown or unsupported element: keep its text, never its attributes.
  return <React.Fragment key={key}>{kids(node, ctx)}</React.Fragment>;
}

export interface ConfluencePageViewProps {
  title: string;
  /** The storage body that publish would write. */
  body: string;
  fields: QaWfField[];
  onFieldClick?: (fieldId: string) => void;
  openExternal?: (url: string) => void;
  /** Initial state of the marks toggle. */
  initialShowMarks?: boolean;
}

export default function ConfluencePageView({ title, body, fields, onFieldClick, openExternal, initialShowMarks = true }: ConfluencePageViewProps) {
  const [showMarks, setShowMarks] = useState(initialShowMarks);
  const tree = useMemo(() => parseStorage(body), [body]);
  const marks = useMemo(() => locateFields(tree, fields), [tree, fields]);
  const ctx: Ctx = {
    marks,
    showMarks,
    onField: onFieldClick ?? (() => undefined),
    openExternal: openExternal ?? ((u) => void (window as unknown as { qaBuddy?: { openExternal?: (u: string) => void } }).qaBuddy?.openExternal?.(u)),
  };
  const count = { missing: 0, suggested: 0, accepted: 0, removed: 0 };
  for (const m of marks.values()) count[m.kind]++;
  return (
    <div className="cpv" aria-label="Tampilan halaman">
      <div className="cpv-toolbar">
        <button type="button" className="secondary-button" aria-pressed={showMarks} onClick={() => setShowMarks((v) => !v)}>
          Tampilkan penanda
        </button>
        {showMarks ? (
          <ul className="cpv-legend" aria-label="Keterangan penanda">
            <li><span className="cpv-swatch cpv-mark-suggested" aria-hidden="true" />Usulan (belum diterima) {count.suggested}</li>
            <li><span className="cpv-swatch cpv-mark-accepted" aria-hidden="true" />Diterima / diedit {count.accepted}</li>
            <li><span className="cpv-swatch cpv-mark-missing" aria-hidden="true" />Missing (perlu diisi) {count.missing}</li>
            {count.removed ? <li><span className="cpv-swatch cpv-mark-removed" aria-hidden="true" />Dihapus {count.removed}</li> : null}
          </ul>
        ) : (
          <span className="secondary-text" style={{ fontSize: 12 }}>Halaman bersih, seperti hasil publikasi.</span>
        )}
      </div>
      <article className="cpv-page">
        <h1 className="cpv-title">{title}</h1>
        <div className="cpv-content">{tree.children.map((c, i) => renderNode(c, ctx, i))}</div>
      </article>
    </div>
  );
}
