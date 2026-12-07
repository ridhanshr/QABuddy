import React, { useCallback, useEffect, useMemo, useState } from "react";
import type {
  QaDraftRequest,
  QaDraftResult,
  QaInputForm,
  QaSourcesReport,
  QaSourceSelection,
  QaTemplateBaseline,
  QaTemplateOption,
  QaTemplateRef,
  QaWfAuditEvent,
  QaWfCoverageMatrix,
  QaWfDecision,
  QaWfDocView,
  QaWfDocument,
  QaWfField,
  QaWfReviewCase,
  QaWfReviewFinding,
  QaWfReviewRequirement,
  QaWfTransition,
} from "@shared/types";
import { checkProjectCode, suggestTitle } from "@shared/qaProject";
import ConfluencePageView from "../components/ConfluencePageView";

/**
 * FR-015/016 field-level preview with accept / edit / keep / remove / reject, plus review,
 * versions, approval, publication and audit (FR-018..025).
 * The backend decides what is allowed; the buttons here only mirror `permissions` and `blockers`.
 */

const EDITABLE = ["Draft", "AI Generated", "Revision Required", "Approved", "Approved for Publication", "Published"];

const tone = (s: string): string => {
  if (["Confirmed", "Approved", "Published", "Accepted", "Edited", "ok"].includes(s)) return "var(--success)";
  if (["Missing", "Rejected", "Publication Failed", "failed", "denied", "High"].includes(s)) return "var(--error)";
  if (["Suggested", "Requires Confirmation", "Pending", "Under Review", "Revision Required", "Medium", "Publishing"].includes(s)) return "var(--warning)";
  return "var(--on-surface-variant)";
};

function Badge({ text, title }: { text: string; title?: string }) {
  const c = tone(text);
  return (
    <span
      className="qadoc-badge"
      title={title}
      style={{ color: c, background: `color-mix(in srgb, ${c} 12%, transparent)` }}
    >
      {text}
    </span>
  );
}

/** Marks what changed between two texts: common start and end are plain, the middle is marked. */
function InlineDiff({ before, after }: { before: string; after: string }) {
  let s = 0;
  while (s < before.length && s < after.length && before[s] === after[s]) s++;
  let e = 0;
  while (e < before.length - s && e < after.length - s && before[before.length - 1 - e] === after[after.length - 1 - e]) e++;
  const cut = (t: string) => [t.slice(0, s), t.slice(s, t.length - e), t.slice(t.length - e)];
  // Without a proposal nothing replaces the current text, so it is shown plain, not struck through.
  const hasProposal = after.trim() !== "";
  const [bh, bm, bt] = hasProposal ? cut(before) : [before, "", ""];
  const [ah, am, at] = cut(after);
  return (
    <div className="qadoc-diff">
      <div>
        <div className="qadoc-diff-label">Saat ini</div>
        <div style={{ whiteSpace: "pre-wrap" }}>
          {bh}
          {bm ? <del style={{ background: "color-mix(in srgb, var(--error) 18%, transparent)" }}>{bm}</del> : null}
          {bt}
          {!before ? <em className="secondary-text">(kosong)</em> : null}
        </div>
      </div>
      <div>
        <div className="qadoc-diff-label">Usulan</div>
        <div style={{ whiteSpace: "pre-wrap" }}>
          {ah}
          {am ? <ins style={{ background: "color-mix(in srgb, var(--success) 20%, transparent)", textDecoration: "none" }}>{am}</ins> : null}
          {at}
          {!after ? <em className="secondary-text">(tidak ada usulan)</em> : null}
        </div>
      </div>
    </div>
  );
}

function FieldCard({
  field,
  canEdit,
  busy,
  onDecide,
}: {
  field: QaWfField;
  canEdit: boolean;
  busy: boolean;
  onDecide: (d: QaWfDecision) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(field.finalValue || field.suggestedValue || field.currentValue);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const off = !canEdit || busy;
  const decided = field.reviewStatus !== "Pending";
  const canAccept = field.contextStatus !== "Missing" && field.suggestedValue.trim() !== "";
  return (
    <article className="card qadoc-field-card" aria-label={`Field ${field.label}`} data-card-id={field.fieldId}>
      <div className="qadoc-row">
        <h3>{field.label}</h3>
        {field.elementType ? <span className="qadoc-small">{field.elementType}</span> : null}
        <Badge text={field.reviewStatus} />
        <Badge text={field.contextStatus} title="Context status" />
        <Badge text={`Origin: ${field.origin}`} />
        <span className="qadoc-small">{field.classification}</span>
      </div>
      <InlineDiff before={field.currentValue} after={field.suggestedValue} />
      {field.reason ? <div className="secondary-text" style={{ fontSize: 12 }}>Alasan: {field.reason}</div> : null}
      <div style={{ fontSize: 12 }}>
        {field.sourceReferences.length === 0 ? (
          <span className="secondary-text">Tidak ada sumber (status Missing).</span>
        ) : (
          field.sourceReferences.map((s, i) => (
            <div key={`${s.chunkId ?? s.sourceDocumentId}-${i}`}>
              Sumber: {s.sourceDocumentId}
              {s.sourceSection ? ` / ${s.sourceSection}` : ""}
              {typeof s.similarityScore === "number" ? ` (skor ${s.similarityScore.toFixed(2)})` : ""}
            </div>
          ))
        )}
      </div>
      {decided ? (
        <div style={{ fontSize: 13 }}>
          <span className="secondary-text">Nilai akhir: </span>
          {field.finalValue || <em className="secondary-text">(kosong)</em>}
        </div>
      ) : null}
      {editing ? (
        <div style={{ display: "grid", gap: 8 }}>
          <textarea
            aria-label={`Edit ${field.label}`}
            value={text}
            onChange={(e) => setText(e.target.value)}
            rows={3}
            style={{ width: "100%", boxSizing: "border-box" }}
          />
          <div style={{ display: "flex", gap: 8 }}>
            <button
              type="button"
              className="primary-button"
              disabled={off || !text.trim()}
              onClick={() => {
                onDecide({ kind: "edit", value: text });
                setEditing(false);
              }}
            >
              Simpan edit
            </button>
            <button type="button" className="secondary-button" onClick={() => setEditing(false)}>Batal</button>
          </div>
        </div>
      ) : (
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
          <button type="button" className="primary-button" disabled={off || !canAccept} title={canAccept ? undefined : "Belum ada usulan. Pakai Edit untuk mengisi sendiri."} onClick={() => onDecide({ kind: "accept" })}>Accept</button>
          <button type="button" className="secondary-button" disabled={off} onClick={() => setEditing(true)}>Edit</button>
          <button type="button" className="secondary-button" disabled={off} onClick={() => onDecide({ kind: "keep" })}>Keep</button>
          <button type="button" className="secondary-button" disabled={off} onClick={() => onDecide({ kind: "reject" })}>Reject</button>
          {confirmRemove ? (
            <>
              <span style={{ fontSize: 12 }}>Hapus isi contoh template?</span>
              <button
                type="button"
                className="secondary-button"
                disabled={off}
                onClick={() => {
                  setConfirmRemove(false);
                  onDecide({ kind: "remove", confirmed: true });
                }}
              >
                Ya, hapus
              </button>
              <button type="button" className="ghost-button" onClick={() => setConfirmRemove(false)}>Batal</button>
            </>
          ) : (
            <button type="button" className="secondary-button" disabled={off} onClick={() => setConfirmRemove(true)}>Remove</button>
          )}
          {(field.reviewStatus === "Accepted" || field.reviewStatus === "Edited") && field.contextStatus !== "Confirmed" ? (
            <button type="button" className="secondary-button" disabled={off} onClick={() => onDecide({ kind: "confirm" })} title="Tandai nilai ini sudah divalidasi">
              Confirm
            </button>
          ) : null}
        </div>
      )}
    </article>
  );
}

/** Task C's generator commands exist on `window.qaBuddy` at runtime but are not in `DesktopApi` yet. */
interface GeneratorApi {
  qaGenerateDraft: (request: QaDraftRequest) => Promise<QaDraftResult>;
  qaPrepareSources: (sources: QaSourceSelection) => Promise<QaSourcesReport>;
  qaLoadTemplate: (template: QaTemplateRef) => Promise<QaTemplateBaseline>;
  qaListTemplates: () => Promise<QaTemplateOption[]>;
  qaListProjects: () => Promise<string[]>;
  qaSelectProject: (projectId: string) => Promise<string>;
  qaGetProject: () => Promise<string | null>;
  qaSuggestDocumentId: (projectId: string, documentType: string) => Promise<string>;
}

const gen = () => window.qaBuddy as unknown as GeneratorApi;

/** CSV cell: quoted, inner quotes doubled, and a leading formula character neutralised. */
const csvCell = (v: string | number): string => {
  const s = String(v);
  return `"${(/^[=+\-@]/.test(s) ? `'${s}` : s).replace(/"/g, '""')}"`;
};

const DRAFT_LABEL = { documentId: "ID dokumen", title: "Judul", documentType: "Tipe dokumen", templateId: "ID template", templateVersion: "Versi template", targetPageId: "Page ID Confluence tujuan" } as const;

function ImportDraft({ user, project, disabled, act, onSelect }: { user: string; project: string; disabled: boolean; act: (fn: () => Promise<unknown>, ok?: string) => Promise<void>; onSelect: (documentId: string) => void }) {
  const [f, setF] = useState({ documentId: "", title: "", targetPageId: "" });
  const [templates, setTemplates] = useState<QaTemplateOption[] | null>(null);
  const [templateId, setTemplateId] = useState("");
  const [useLlm, setUseLlm] = useState(false);
  const [running, setRunning] = useState("");
  // Generate sources: developer page + BRD page. The last two IDs are remembered per project.
  const [src, setSrc] = useState({ pengembang: "", brd: "" });
  const [withBrdKids, setWithBrdKids] = useState(false);
  const [report, setReport] = useState<QaSourcesReport | null>(null);
  const [manualNote, setManualNote] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const srcKey = `qa-sources:${project}`;
  useEffect(() => {
    setReport(null);
    setWithBrdKids(false);
    try {
      const saved = JSON.parse(localStorage.getItem(srcKey) ?? "null") as { pengembang?: string; brd?: string } | null;
      setSrc({ pengembang: saved?.pengembang ?? "", brd: saved?.brd ?? "" });
    } catch {
      setSrc({ pengembang: "", brd: "" });
    }
  }, [srcKey]);
  const setSource = (k: "pengembang" | "brd") => (e: React.ChangeEvent<HTMLInputElement>) => {
    setSrc({ ...src, [k]: e.target.value });
    setReport(null);
    setWithBrdKids(false);
  };
  const selection: QaSourceSelection = { pengembangPageId: src.pengembang.trim(), brdPageId: src.brd.trim(), includeBrdChildren: withBrdKids };
  const remember = () => localStorage.setItem(srcKey, JSON.stringify({ pengembang: src.pengembang.trim(), brd: src.brd.trim() }));
  const check = async () => {
    setChecking(true);
    try {
      setReport(await gen().qaPrepareSources(selection));
      remember();
    } finally {
      setChecking(false);
    }
  };
  useEffect(() => {
    gen()
      .qaListTemplates()
      .then((t) => {
        setTemplates(t);
        setTemplateId(t[0]?.templateId ?? "");
      })
      .catch(() => setTemplates([]));
  }, []);
  const tpl = templates?.find((t) => t.templateId === templateId);
  const documentTypes = [...new Set((templates ?? []).map((t) => t.documentType))];
  // Choosing a document type preselects its template.
  const pickType = (type: string) => setTemplateId(templates?.find((t) => t.documentType === type)?.templateId ?? "");
  // ID and title are suggested from project + type; once the user types in one, it is left alone (until cleared).
  const [edited, setEdited] = useState({ documentId: false, title: false });
  const [suggestNonce, setSuggestNonce] = useState(0);
  const docType = tpl?.documentType ?? "";
  useEffect(() => {
    if (!project || !docType) return;
    let live = true;
    gen()
      .qaSuggestDocumentId(project, docType)
      .then((id) => live && !edited.documentId && setF((p) => ({ ...p, documentId: id })))
      .catch(() => undefined);
    if (!edited.title) setF((p) => ({ ...p, title: suggestTitle(project, docType) }));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- recompute only when project, type or nonce change
  }, [project, docType, suggestNonce]);
  const set = (k: keyof typeof f) => (e: React.ChangeEvent<HTMLInputElement>) => {
    setF({ ...f, [k]: e.target.value });
    if (k === "documentId" || k === "title") setEdited({ ...edited, [k]: e.target.value !== "" });
  };
  const ready = !!project && !!tpl && Object.values(f).every((v) => v.trim() !== "") && (src.pengembang.trim() !== "" || src.brd.trim() !== "");
  const run = async () => {
    if (!tpl) return;
    const template: QaTemplateRef = { documentType: tpl.documentType, templateId: tpl.templateId, templateVersion: tpl.version };
    const requestId = `qa-draft-${Date.now()}`;
    setRunning(useLlm ? requestId : "");
    let draft: QaDraftResult;
    let baseline: QaTemplateBaseline;
    try {
      [draft, baseline] = await Promise.all([gen().qaGenerateDraft({ template, targetPageId: f.targetPageId, sources: selection, useLlm, requestId }), gen().qaLoadTemplate(template)]);
    } finally {
      setRunning("");
    }
    remember();
    setReport(draft.preview.sourcePages);
    setManualNote(draft.preview.manualNote ?? null);
    // Screen Capture page: filled by hand, so there is no draft to register or publish.
    if (draft.preview.manualNote) return;
    const doc = await window.qaBuddy.qaWfRegisterDraft(user, {
      documentId: f.documentId,
      projectId: project,
      documentType: tpl.documentType.toUpperCase(),
      title: f.title,
      confluencePageId: f.targetPageId,
      templateId: tpl.templateId,
      templateVersion: tpl.version,
      baselineStorage: baseline.storage,
      fields: draft.report.fields,
      embeddingModel: draft.report.fields.flatMap((x) => x.sources.map((s) => s.embeddingModel)).find(Boolean) ?? null,
      llmModel: draft.preview.llmModel,
    });
    onSelect(doc.documentId);
    // The id is now taken: offer the next free one.
    setEdited((e) => ({ ...e, documentId: false }));
    setSuggestNonce((n) => n + 1);
  };
  return (
    <section className="card qadoc-draft" aria-labelledby="qa-draft-title">
      <h2 id="qa-draft-title" className="qadoc-draft-title">Buat draft dari halaman Confluence</h2>
      <fieldset className="qadoc-sec">
      <legend><span className="qadoc-sec-no" aria-hidden="true">1</span>Dokumen yang dibuat</legend>
      <div className="qadoc-grid">
        {(["documentId", "title"] as const).map((k) => (
          <div className="qadoc-field" key={k}>
            <label htmlFor={`qa-draft-${k}`}>{DRAFT_LABEL[k]}</label>
            <input id={`qa-draft-${k}`} value={f[k]} onChange={set(k)} />
          </div>
        ))}
        {templates && templates.length > 0 ? (
          <>
            <div className="qadoc-field">
              <label htmlFor="qa-draft-documentType">{DRAFT_LABEL.documentType}</label>
              <select id="qa-draft-documentType" value={tpl?.documentType ?? ""} onChange={(e) => pickType(e.target.value)}>
                {documentTypes.map((t) => (
                  <option key={t} value={t}>{t.toUpperCase()}</option>
                ))}
              </select>
            </div>
            <div className="qadoc-field">
              <label htmlFor="qa-draft-templateId">{DRAFT_LABEL.templateId}</label>
              <select id="qa-draft-templateId" value={templateId} onChange={(e) => setTemplateId(e.target.value)}>
                {templates.map((t) => (
                  <option key={t.templateId} value={t.templateId}>{t.label}</option>
                ))}
              </select>
            </div>
            <div className="qadoc-field">
              <label htmlFor="qa-draft-templateVersion">{DRAFT_LABEL.templateVersion}</label>
              <input id="qa-draft-templateVersion" value={tpl?.version ?? ""} readOnly />
            </div>
          </>
        ) : null}
        <div className="qadoc-field">
          <label htmlFor="qa-draft-targetPageId">{DRAFT_LABEL.targetPageId}</label>
          <input id="qa-draft-targetPageId" value={f.targetPageId} onChange={set("targetPageId")} />
        </div>
      </div>
      </fieldset>
      <fieldset className="qadoc-sec">
        <legend><span className="qadoc-sec-no" aria-hidden="true">2</span>Sumber draft (hanya dibaca, tidak menulis ke Confluence)</legend>
        <div className="qadoc-grid">
        <div className="qadoc-field">
          <label htmlFor="qa-draft-brd">Page ID BRD</label>
          <input id="qa-draft-brd" value={src.brd} onChange={setSource("brd")} aria-describedby="qa-draft-src-help" />
        </div>
        <div className="qadoc-field">
          <label htmlFor="qa-draft-pengembang">Page ID Pengembang</label>
          <input id="qa-draft-pengembang" value={src.pengembang} onChange={setSource("pengembang")} aria-describedby="qa-draft-src-help" />
        </div>
        <p id="qa-draft-src-help" className="qadoc-small">Isi angka page ID atau tempel URL halaman Confluence. Child page Pengembang selalu dibaca.</p>
        <div className="qadoc-check">
          <input id="qa-draft-brd-kids" type="checkbox" checked={withBrdKids} onChange={(e) => { setWithBrdKids(e.target.checked); setReport(null); }} disabled={disabled || !(report && report.brdChildren.length > 0)} />
          <label htmlFor="qa-draft-brd-kids">ikut child page</label>
          <span className="qadoc-small"> BRD saja secara default. Pilihan aktif setelah sumber dicek dan BRD punya child page.</span>
        </div>
        <button type="button" className="secondary-button" disabled={disabled || checking || !project || (src.pengembang.trim() === "" && src.brd.trim() === "")} onClick={() => void act(check, "Sumber dicek dan diindeks.")}>Cek sumber</button>
        </div>
      </fieldset>
      {manualNote ? <p className="qadoc-small" role="status">{manualNote}</p> : null}
      {report ? (
        <div className="qadoc-small" role="status" aria-live="polite">
          <p>Halaman yang dipakai:</p>
          <ul>
            {report.roots.map((r) => (
              <li key={r.pageId}>{r.role === "brd" ? "BRD" : "Pengembang"}: {r.title} (ID {r.pageId}, versi {r.version ?? "?"}, {r.childCount} child page)</li>
            ))}
          </ul>
          {report.failures.length > 0 ? (
            <>
              <p>Tidak terbaca:</p>
              <ul>
                {report.failures.map((x, i) => (
                  <li key={i}>{x.role === "brd" ? "BRD" : "Pengembang"} {x.input ? `"${x.input}"` : ""}: {x.message}</li>
                ))}
              </ul>
            </>
          ) : null}
          {report.notes.map((n, i) => (
            <p key={i}>{n}</p>
          ))}
          <p>Status indeks:</p>
          <ul>
            {report.pages.map((p) => (
              <li key={p.pageId}>{p.title} ({p.pageId}): {p.indexStatus}{p.indexNote ? `, ${p.indexNote}` : ""}</li>
            ))}
          </ul>
        </div>
      ) : null}
      {templates && templates.length === 0 ? (
        <p role="alert" className="qadoc-small">Registry template kosong. Isi Template registry di Settings (RAG) sebelum membuat draft.</p>
      ) : null}
      <fieldset className="qadoc-sec">
      <legend><span className="qadoc-sec-no" aria-hidden="true">3</span>Hasilkan draft</legend>
      <div className="qadoc-check">
        <input id="qa-draft-use-llm" type="checkbox" checked={useLlm} onChange={(e) => setUseLlm(e.target.checked)} disabled={disabled} aria-describedby="qa-draft-use-llm-help" />
        <label htmlFor="qa-draft-use-llm">Rapikan dengan LLM lokal</label>
        <p id="qa-draft-use-llm-help" className="qadoc-small">Tahap L3, opsional. Bisa puluhan detik per field.</p>
      </div>
      <p className="qadoc-small qadoc-draft-note">
        Project: {project || "(pilih project dulu)"}. Draft dibuat tanpa menulis ke Confluence. Isi halaman dan versinya dibaca server saat draft didaftarkan.
      </p>
      <div className="qadoc-row">
        <button type="button" className="primary-button" disabled={disabled || !ready} onClick={() => void act(run, "Draft terdaftar. Belum ada yang dikirim ke Confluence.")}>Generate dan daftarkan draft</button>
        {running ? (
          <button type="button" className="secondary-button" onClick={() => window.qaBuddy.cancelRequest(running)}>Batalkan LLM</button>
        ) : null}
      </div>
      </fieldset>
    </section>
  );
}

/** Langkah di QaDocumentationHub. Tanpa `section`, layar menampilkan semuanya (perilaku lama). */
export type QaSection = "generate" | "review" | "coverage" | "history" | "publish";
type QaTab = "preview" | "page" | "review" | "coverage" | "versions" | "audit";
const SECTION_TABS: Record<QaSection, QaTab[]> = {
  generate: ["preview", "page"],
  review: ["review"],
  coverage: ["coverage"],
  history: ["versions", "audit"],
  publish: [],
};
const TAB_LABEL: Record<QaTab, string> = { preview: "Preview per field", page: "Tampilan halaman", review: "Hasil review", coverage: "Coverage", versions: "Versi", audit: "Audit" };

export default function QaDocumentAssistant({ user, section }: { user: string; section?: QaSection }) {
  const [docs, setDocs] = useState<QaWfDocument[]>([]);
  const [selected, setSelected] = useState<string>("");
  const [view, setView] = useState<QaWfDocView | null>(null);
  const [tab, setTab] = useState<QaTab>(section ? SECTION_TABS[section][0] ?? "preview" : "preview");
  const [typeFilter, setTypeFilter] = useState("ALL");
  const show = (s: QaSection) => !section || section === s;
  const allowedTabs: QaTab[] = section ? SECTION_TABS[section] : ["preview", "page", "review", "coverage", "versions", "audit"];
  const activeTab = allowedTabs.includes(tab) ? tab : null;
  useEffect(() => {
    if (section && SECTION_TABS[section].length > 0) setTab(SECTION_TABS[section][0]);
  }, [section]);
  const [audit, setAudit] = useState<QaWfAuditEvent[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const [comment, setComment] = useState("");
  const [pageId, setPageId] = useState("");
  const [spaceKey, setSpaceKey] = useState("");
  const [reqs, setReqs] = useState<QaWfReviewRequirement[]>([]);
  const [cases, setCases] = useState<QaWfReviewCase[]>([]);
  const [diff, setDiff] = useState<{ remoteVersion: number; remoteBody: string; localBody: string } | null>(null);
  const [projects, setProjects] = useState<string[]>([]);
  const [project, setProject] = useState("");
  const [projectInput, setProjectInput] = useState("");
  const [projectError, setProjectError] = useState("");
  const [matrix, setMatrix] = useState<QaWfCoverageMatrix | null>(null);

  const api = window.qaBuddy;

  useEffect(() => {
    Promise.all([gen().qaListProjects(), gen().qaGetProject()])
      .then(([list, current]) => {
        setProjects(list);
        setProject(current ?? "");
        setProjectInput(current ?? "");
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, []);

  /** FR-001: the session project is the only scope; the list never mixes projects. */
  const chooseProject = async (raw: string) => {
    const p = raw ? await gen().qaSelectProject(raw) : "";
    setProject(p);
    setProjectInput(p);
    setProjectError("");
    if (p) gen().qaListProjects().then(setProjects).catch(() => undefined);
    setSelected("");
    setTypeFilter("ALL");
    setMatrix(null);
  };

  /** Enter, blur or the Pakai button. Not on every keystroke. A blank box on blur is left alone. */
  const commitProject = (fromBlur = false) => {
    if (fromBlur && !projectInput.trim()) {
      setProjectError("");
      setProjectInput(project);
      return;
    }
    const c = checkProjectCode(projectInput);
    if (!c.ok) return setProjectError(c.error);
    setProjectError("");
    setProjectInput(c.project);
    if (c.project === project) return;
    chooseProject(c.project).catch((err) => setProjectError(err instanceof Error ? err.message : String(err)));
  };

  const loadList = useCallback(async () => {
    const list = project ? await api.qaWfList(user, project) : [];
    setDocs(list);
    return list;
  }, [api, user, project]);

  const loadDoc = useCallback(
    async (id: string) => {
      if (!id) {
        setView(null);
        return;
      }
      setView(await api.qaWfGet(user, id));
    },
    [api, user],
  );

  /** Runs one action, then refreshes. Backend errors (denied, blocked) are shown as they are. */
  const act = useCallback(
    async (fn: () => Promise<unknown>, okText = "") => {
      setBusy(true);
      setError("");
      setNote("");
      try {
        await fn();
        if (okText) setNote(okText);
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        try {
          await loadList();
          if (selected) await loadDoc(selected);
        } catch (e) {
          setError(e instanceof Error ? e.message : String(e));
        }
        setBusy(false);
      }
    },
    [loadDoc, loadList, selected],
  );

  useEffect(() => {
    loadList().catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [loadList]);

  useEffect(() => {
    setDiff(null);
    setMatrix(null);
    loadDoc(selected).catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [selected, loadDoc]);

  useEffect(() => {
    if (activeTab === "audit" && selected) {
      api.qaWfAudit(user, selected).then(setAudit).catch((e) => setError(e instanceof Error ? e.message : String(e)));
    }
  }, [activeTab, selected, view?.document.version, view?.document.status, api, user]);

  const doc = view?.document;
  /** Page view -> field card: open "Preview per field", then scroll to and focus the card. */
  const jumpToField = (fieldId: string) => {
    if (!allowedTabs.includes("preview")) return;
    setTab("preview");
    window.setTimeout(() => {
      const card = Array.from(document.querySelectorAll<HTMLElement>("[data-card-id]")).find((e) => e.dataset.cardId === fieldId);
      card?.setAttribute("tabindex", "-1");
      card?.scrollIntoView({ block: "center" });
      card?.focus();
    }, 50);
  };
  const perms = view?.permissions;
  const canEditDoc = !!perms?.edit && !!doc && EDITABLE.includes(doc.status);
  const transition = (t: QaWfTransition, okText: string) =>
    act(async () => {
      await api.qaWfTransition(user, selected, t, comment);
      setComment("");
    }, okText);
  const lastFailure = useMemo(() => view?.publications.filter((p) => p.status === "Publication Failed").at(-1), [view]);
  const published = view?.publications.find((p) => p.status === "Published");

  return (
    <div style={{ display: "grid", gap: 16 }}>
      <div className="card qadoc-bar qadoc-context" role="group" aria-label="Konteks kerja: project dan dokumen">
        <div className="qadoc-field">
          <label htmlFor="qa-project-input">Kode project</label>
          <div className="qadoc-pair">
            <input
              id="qa-project-input"
              list="qa-project-list"
              value={projectInput}
              disabled={busy}
              autoComplete="off"
              maxLength={40}
              aria-invalid={!!projectError}
              aria-describedby="qa-project-help"
              onChange={(e) => { setProjectInput(e.target.value); setProjectError(""); }}
              onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); commitProject(); } }}
              onBlur={() => commitProject(true)}
            />
            <datalist id="qa-project-list">
              {projects.map((p) => (
                <option key={p} value={p} />
              ))}
            </datalist>
            <button type="button" className="secondary-button" disabled={busy || !projectInput.trim()} onClick={() => commitProject()}>Pakai</button>
          </div>
          <span id="qa-project-help" className="qadoc-small">contoh: CCPIABKKA, sesuai kode di judul dokumen QA</span>
          {projectError ? <span role="alert" className="qadoc-small" style={{ color: "var(--error)" }}>{projectError}</span> : null}
        </div>
        <div className="qadoc-field">
          <label htmlFor="qa-type-select">Tipe dokumen</label>
          <select id="qa-type-select" value={typeFilter} onChange={(e) => { setTypeFilter(e.target.value); setSelected(""); }} disabled={busy || !project}>
            <option value="ALL">Semua tipe</option>
            {[...new Set(docs.map((d) => d.documentType))].map((t) => (
              <option key={t} value={t}>{t}</option>
            ))}
          </select>
        </div>
        <div className="qadoc-field qadoc-field-wide">
          <label htmlFor="qa-doc-select">Dokumen</label>
          <select id="qa-doc-select" value={selected} onChange={(e) => setSelected(e.target.value)} disabled={busy || !project}>
            <option value="">{project ? "Pilih dokumen" : "Pilih project dulu"}</option>
            {docs.filter((d) => typeFilter === "ALL" || d.documentType === typeFilter).map((d) => (
              <option key={d.documentId} value={d.documentId}>
                {d.projectId} / {d.title} (v{d.version}, {d.status})
              </option>
            ))}
          </select>
        </div>
        <div className="qadoc-bar-meta">
          <span className="qadoc-meta">{doc ? `Peran Anda: ${view?.role} (diverifikasi server)` : "Belum ada dokumen dipilih."}</span>
          <button
            type="button"
            className="secondary-button"
            disabled={busy}
            onClick={() =>
              act(async () => {
                const r = await api.qaWfDemoStart(user);
                // The demo belongs to its own project; switch the session to it.
                await chooseProject(r.document.projectId);
                setReqs(r.requirements);
                setCases(r.testCases);
                setSelected(r.document.documentId);
              }, "Demo dimulai dengan data contoh. Tidak memakai server AI dan tidak menulis ke Confluence.")
            }
          >
            Mulai demo (data contoh)
          </button>
        </div>
      </div>

      {show("generate") ? <ImportDraft user={user} project={project} disabled={busy} act={act} onSelect={setSelected} /> : null}

      {error ? <div role="alert" className="app-banner error"><span>{error}</span></div> : null}
      {note ? <div role="status" className="app-banner success"><span>{note}</span></div> : null}

      {doc && view ? (
        <>
          <div className="card" style={{ padding: 16, display: "grid", gap: 12 }}>
            <div className="qadoc-head">
              <div className="qadoc-head-title">
                <strong>{doc.title}</strong>
                <Badge text={doc.status} />
                <Badge text={`Publikasi: ${doc.publicationStatus}`} title="Status publikasi" />
              </div>
              <span className="qadoc-meta">
                v{doc.version}, template {doc.templateId} {doc.templateVersion}
                {doc.confluencePageId ? `, Page ID ${doc.confluencePageId}` : ""}
              </span>
            </div>

            {view.blockers.length > 0 ? (
              <div className="app-banner" style={{ margin: 0, background: "var(--warning-container)", color: "var(--on-warning-container)", display: "block" }}>
                <strong style={{ fontSize: 13 }}>Belum bisa disetujui atau dipublikasikan:</strong>
                <ul aria-label="Penghalang approval dan publish" className="qadoc-blockers" style={{ marginTop: 4, color: "inherit" }}>
                  {view.blockers.map((b) => <li key={b}>{b}</li>)}
                </ul>
              </div>
            ) : (
              <div className="qadoc-ok">Tidak ada penghalang.</div>
            )}

            {show("review") ? <div className="qadoc-group" role="group" aria-label="Review dan approval">
              <h3 className="qadoc-group-title">Review dan approval</h3>
              <div className="qadoc-row">
              <button
                type="button"
                className="secondary-button"
                disabled={busy || !perms?.review}
                onClick={() => act(async () => { await api.qaWfReview(user, selected, reqs, cases); setTab("review"); }, "Review selesai.")}
              >
                Jalankan review
              </button>
              <button
                type="button"
                className="secondary-button"
                disabled={busy || !perms?.edit || !["Draft", "AI Generated", "Revision Required"].includes(doc.status)}
                onClick={() => transition("submit_for_review", "Dikirim untuk review.")}
              >
                Kirim untuk review
              </button>
              <input
                aria-label="Komentar atau alasan"
                placeholder="Alasan (wajib untuk revisi / tolak)"
                value={comment}
                onChange={(e) => setComment(e.target.value)}
                style={{ minWidth: 220 }}
              />
              <button type="button" className="primary-button" disabled={busy || !perms?.approve || doc.status !== "Under Review"} onClick={() => transition("approve", "Disetujui.")}>
                Approve
              </button>
              <button type="button" className="secondary-button" disabled={busy || !perms?.approve || doc.status !== "Under Review" || !comment.trim()} onClick={() => transition("request_revision", "Revisi diminta.")}>
                Minta revisi
              </button>
              <button type="button" className="secondary-button" disabled={busy || !perms?.approve || doc.status !== "Under Review" || !comment.trim()} onClick={() => transition("reject", "Ditolak.")}>
                Tolak
              </button>
              </div>
            </div> : null}

            {show("publish") ? <div className="qadoc-group" role="group" aria-label="Publikasi ke Confluence">
              <h3 className="qadoc-group-title">Publikasi ke Confluence</h3>
              <div className="qadoc-row">
              <input aria-label="Page ID Confluence" placeholder="Page ID (update halaman)" value={pageId} onChange={(e) => setPageId(e.target.value)} />
              <input aria-label="Space key Confluence" placeholder="Space key (halaman baru)" value={spaceKey} onChange={(e) => setSpaceKey(e.target.value)} />
              <button
                type="button"
                className="secondary-button"
                disabled={busy || !canEditDoc || (!pageId.trim() && !spaceKey.trim())}
                onClick={() => act(() => api.qaWfSetTarget(user, selected, pageId || undefined, spaceKey || undefined), "Tujuan diubah. Dokumen kembali ke Draft dan perlu review ulang.")}
              >
                Set tujuan
              </button>
              <button
                type="button"
                className="secondary-button"
                disabled={busy || !perms?.publish || doc.status !== "Approved"}
                onClick={() => transition("confirm_for_publication", "Siap dipublikasikan.")}
              >
                Konfirmasi publikasi
              </button>
              <button
                type="button"
                className="primary-button"
                disabled={busy || !perms?.publish || doc.status !== "Approved for Publication" || doc.publicationStatus === "Publishing"}
                onClick={() => act(async () => { const p = await api.qaWfPublish(user, selected); if (p.status === "Publication Failed" && p.error) setError(p.error); }, "Publikasi diproses.")}
              >
                {lastFailure ? "Coba publish lagi" : "Publish ke Confluence"}
              </button>
              {perms?.publish && (doc.publicationStatus === "Publishing" || doc.publicationStatus === "Publication Failed") ? (
                <button type="button" className="secondary-button" disabled={busy} onClick={() => act(() => api.qaWfCancelPublication(user, selected), "Publikasi dibatalkan.")}>
                  Batalkan publikasi
                </button>
              ) : null}
            </div>

            {published?.confluenceUrl ? (
              <div style={{ fontSize: 13 }}>
                Terpublikasi. Page ID {published.confluencePageId},{" "}
                <button type="button" className="link-button" onClick={() => window.qaBuddy.openExternal(published.confluenceUrl!)}>
                  {published.confluenceUrl}
                </button>
              </div>
            ) : null}
            {lastFailure?.error ? (
              <div role="alert" style={{ fontSize: 13, color: "var(--error)", display: "grid", gap: 6 }}>
                <div>Publikasi gagal (percobaan {lastFailure.attempt}): {lastFailure.error}</div>
                <div style={{ display: "flex", gap: 8 }}>
                  <button type="button" className="secondary-button" disabled={busy || !perms?.review} onClick={() => act(async () => setDiff(await api.qaWfRemoteDiff(user, selected)))}>
                    Lihat versi terbaru di Confluence
                  </button>
                  <button type="button" className="secondary-button" disabled={busy || !perms?.edit} onClick={() => act(() => api.qaWfRebase(user, selected), "Versi dasar diperbarui. Review dan approval ulang diperlukan.")}>
                    Ambil versi terbaru dan review ulang
                  </button>
                </div>
              </div>
            ) : null}
            {diff ? (
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 12 }}>
                <label style={{ display: "grid", gap: 4, fontSize: 12 }}>
                  Confluence (versi {diff.remoteVersion})
                  <textarea readOnly rows={8} value={diff.remoteBody} />
                </label>
                <label style={{ display: "grid", gap: 4, fontSize: 12 }}>
                  Draft lokal
                  <textarea readOnly rows={8} value={diff.localBody} />
                </label>
              </div>
            ) : null}
            </div> : null}
          </div>

          {allowedTabs.length > 1 ? <div role="tablist" aria-label="Tampilan dokumen" className="review-tabs qadoc-tabs">
            {allowedTabs.map((t) => (
              <button key={t} role="tab" aria-selected={tab === t} type="button" className={tab === t ? "review-tab active" : "review-tab"} onClick={() => setTab(t)}>
                {TAB_LABEL[t]}
              </button>
            ))}
          </div> : null}

          {activeTab === "preview" ? (
            <div style={{ display: "grid", gap: 12 }}>
              {!canEditDoc ? <div className="secondary-text" style={{ fontSize: 12 }}>Anda tidak dapat mengubah dokumen ini (peran atau status).</div> : null}
              {doc.fields.map((f, i) => (
                <React.Fragment key={`${f.fieldId}-${doc.version}`}>
                {f.group && f.group !== doc.fields[i - 1]?.group ? <h2 className="qadoc-group" style={{ fontSize: 15, margin: "12px 0 0" }}>{f.group}</h2> : null}
                <FieldCard
                  field={f}
                  canEdit={canEditDoc}
                  busy={busy}
                  onDecide={(d) => act(() => api.qaWfDecide(user, selected, f.fieldId, d))}
                />
                </React.Fragment>
              ))}
            </div>
          ) : null}

          {activeTab === "page" ? <ConfluencePageView title={doc.title} body={view.body} fields={doc.fields} onFieldClick={jumpToField} /> : null}

          {activeTab === "review" ? (
            <div style={{ display: "grid", gap: 8 }}>
              {view.review === null ? (
                <div className="qadoc-empty"><p>Review belum dijalankan pada versi ini. Klik Jalankan review di langkah Review.</p></div>
              ) : view.review.findings.length === 0 ? (
                <div className="qadoc-ok">Tidak ada temuan.</div>
              ) : (
                view.review.findings.map((f: QaWfReviewFinding, i) => (
                  <article key={`${f.area}-${f.location}-${i}`} className="card" style={{ padding: 12 }}>
                    <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                      <Badge text={f.severity} />
                      <strong>{f.area}</strong>
                      <span className="secondary-text" style={{ fontSize: 12 }}>{f.location}</span>
                      <span className="secondary-text" style={{ fontSize: 12, marginLeft: "auto" }}>{f.followUpStatus}</span>
                    </div>
                    <div style={{ fontSize: 13, marginTop: 6 }}>{f.finding}</div>
                    <div className="secondary-text" style={{ fontSize: 12 }}>Risiko: {f.risk}</div>
                    <div style={{ fontSize: 12 }}>Rekomendasi: {f.recommendation}</div>
                  </article>
                ))
              )}
            </div>
          ) : null}

          {activeTab === "coverage" ? (
            <div style={{ display: "grid", gap: 8 }}>
              <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                <button
                  type="button"
                  className="secondary-button"
                  disabled={busy || reqs.length === 0}
                  onClick={() => act(async () => setMatrix(await api.qaWfCoverage(user, selected, reqs, cases)))}
                >
                  Hitung coverage
                </button>
                <button
                  type="button"
                  className="secondary-button"
                  disabled={!matrix}
                  onClick={() => {
                    if (!matrix) return;
                    const rows = [
                      ["requirement_id", "test_case_id", "source", "score", "status"],
                      ...matrix.links.map((l) => [l.requirementId, l.testCaseId, l.source, l.score.toFixed(3), l.status]),
                      ...matrix.gaps.map((g) => [g, "", "", "", "Gap"]),
                    ];
                    const blob = new Blob([rows.map((r) => r.map(csvCell).join(",")).join("\r\n")], { type: "text/csv;charset=utf-8" });
                    const url = URL.createObjectURL(blob);
                    const a = document.createElement("a");
                    a.href = url;
                    a.download = `coverage_${doc.documentId}_v${doc.version}.csv`;
                    a.click();
                    setTimeout(() => URL.revokeObjectURL(url), 0);
                  }}
                >
                  Ekspor CSV
                </button>
                {reqs.length === 0 ? <span className="qadoc-small">Belum ada requirement. Mulai demo untuk data contoh.</span> : null}
              </div>
              {matrix ? (
                <div className="qadoc-table-wrap"><table className="data-table" style={{ width: "100%", fontSize: 13 }} aria-label="Matriks traceability">
                  <thead><tr><th align="left">Requirement</th><th align="left">Test case</th><th align="left">Sumber link</th><th align="left">Skor</th><th align="left">Status</th></tr></thead>
                  <tbody>
                    {matrix.links.map((l) => (
                      <tr key={`${l.requirementId}-${l.testCaseId}`}>
                        <td>{l.requirementId}</td><td>{l.testCaseId}</td><td>{l.source === "Id" ? "ID" : "Kemiripan"}</td><td>{l.score.toFixed(2)}</td><td><Badge text={l.status} /></td>
                      </tr>
                    ))}
                    {matrix.gaps.map((g) => (
                      <tr key={`gap-${g}`}><td>{g}</td><td colSpan={3}><em>tidak ada test case</em></td><td><Badge text="Missing" /></td></tr>
                    ))}
                  </tbody>
                </table></div>
              ) : reqs.length > 0 ? <p className="qadoc-small" style={{ margin: 0 }}>Klik Hitung coverage untuk menghubungkan requirement ke test case.</p> : null}
            </div>
          ) : null}

          {activeTab === "versions" ? (
            <div className="qadoc-table-wrap"><table className="data-table" style={{ width: "100%", fontSize: 13 }}>
              <thead><tr><th align="left">Versi</th><th align="left">Status</th><th align="left">Oleh</th><th align="left">Waktu</th><th align="left">Catatan</th></tr></thead>
              <tbody>
                {view.versions.map((v) => (
                  <tr key={v.version}><td>v{v.version}</td><td>{v.status}</td><td>{v.createdBy}</td><td>{v.createdAt}</td><td>{v.note}</td></tr>
                ))}
              </tbody>
            </table></div>
          ) : null}

          {activeTab === "audit" ? (
            <div className="qadoc-table-wrap"><table className="data-table" style={{ width: "100%", fontSize: 12 }}>
              <thead><tr><th align="left">Waktu</th><th align="left">User</th><th align="left">Aksi</th><th align="left">Hasil</th><th align="left">Detail</th></tr></thead>
              <tbody>
                {audit.map((e) => (
                  <tr key={e.eventId}>
                    <td>{e.timestamp}</td>
                    <td>{e.user} ({e.role})</td>
                    <td>{e.action}</td>
                    <td><Badge text={e.outcome} /></td>
                    <td>
                      {[e.documentProjectId && `ditolak: diminta dari project ${e.projectId}`, e.approval, e.publicationStatus && `publikasi: ${e.publicationStatus}`, e.confluenceUrl, e.error, e.models?.embeddingModel && `embedding: ${e.models.embeddingModel}`, e.origins.length ? `origin: ${[...new Set(e.origins)].join(", ")}` : null]
                        .filter(Boolean)
                        .join(" | ")}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table></div>
          ) : null}
        </>
      ) : (
        <div className="qadoc-empty">
          <h2>{project ? "Belum ada dokumen dipilih" : "Belum ada project dipilih"}</h2>
          <p>
            {project
              ? "Pilih dokumen di atas. Untuk dokumen baru, buat draft dari generator. Untuk mencoba alur lengkap, mulai demo dengan data contoh."
              : "Pilih project di atas untuk melihat dokumennya, atau mulai demo dengan data contoh."}
          </p>
        </div>
      )}
    </div>
  );
}
