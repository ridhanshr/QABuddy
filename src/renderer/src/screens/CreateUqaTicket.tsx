import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type {
  CreateUqaTicketInput,
  CreateUqaTicketResult,
  JiraUserOption,
  UqaFormMetadata,
} from "@shared/types";

interface Props {
  /** PN user yang login — dipakai backend untuk cek role. */
  pn: string;
  onOpenProjectManagement: () => void;
}

interface FormState {
  jiraKey: string;
  title: string;
  projectSize: string;
  qaTeam: string;
  qaSubTeam: string;
  devTeam: string;
  assignee: JiraUserOption | null;
  testers: JiraUserOption[];
}

const emptyForm: FormState = {
  jiraKey: "",
  title: "",
  projectSize: "",
  qaTeam: "",
  qaSubTeam: "",
  devTeam: "",
  assignee: null,
  testers: [],
};

const KEY_PATTERN = /^[A-Z0-9]+$/;

/** BR-02: `QA_QCM` → `QCM`. */
function qaCode(qaTeam: string): string {
  return qaTeam.startsWith("QA_") ? qaTeam.slice(3) : qaTeam;
}

// ── User picker (debounce 300 ms, min 3 karakter) ────────────────────────────

function UserPicker({
  pn,
  selected,
  multi,
  onChange,
  disabled,
  placeholder,
}: {
  pn: string;
  selected: JiraUserOption[];
  multi: boolean;
  onChange: (users: JiraUserOption[]) => void;
  disabled?: boolean;
  placeholder?: string;
}) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<JiraUserOption[]>([]);
  const [open, setOpen] = useState(false);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const seq = useRef(0);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const q = query.trim();
    if (q.length < 3) {
      setResults([]);
      setError(null);
      return;
    }
    const id = ++seq.current;
    const t = setTimeout(async () => {
      setSearching(true);
      try {
        const r = await window.qaBuddy.searchJiraUsers(pn, q);
        if (id === seq.current) {
          setResults(r);
          setError(null);
        }
      } catch (e) {
        if (id === seq.current) setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (id === seq.current) setSearching(false);
      }
    }, 300);
    return () => clearTimeout(t);
  }, [query, pn]);

  useEffect(() => {
    const onDoc = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onDoc);
    return () => document.removeEventListener("mousedown", onDoc);
  }, []);

  const pick = (u: JiraUserOption) => {
    if (multi) {
      if (!selected.some((s) => s.name === u.name)) onChange([...selected, u]);
    } else {
      onChange([u]);
    }
    setQuery("");
    setResults([]);
    setOpen(false);
  };

  return (
    <div ref={wrapRef} style={{ position: "relative" }}>
      {selected.length > 0 && (
        <div style={{ display: "flex", flexWrap: "wrap", gap: 6, marginBottom: 6 }}>
          {selected.map((u) => (
            <span
              key={u.name}
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: 4,
                padding: "3px 8px",
                borderRadius: 999,
                fontSize: 12,
                background: "var(--surface-container)",
              }}
            >
              {u.displayName} <span style={{ opacity: 0.6 }}>({u.name})</span>
              {!disabled && (
                <button
                  type="button"
                  className="ghost-button"
                  style={{ padding: 0, lineHeight: 1 }}
                  onClick={() => onChange(selected.filter((s) => s.name !== u.name))}
                  title="Hapus"
                >
                  <span className="material-symbols" style={{ fontSize: 14 }}>close</span>
                </button>
              )}
            </span>
          ))}
        </div>
      )}
      {(multi || selected.length === 0) && (
        <input
          className="input"
          value={query}
          disabled={disabled}
          placeholder={placeholder ?? "Ketik minimal 3 karakter untuk mencari user"}
          onChange={(e) => {
            setQuery(e.target.value);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
        />
      )}
      {open && query.trim().length >= 3 && (
        <div
          className="card"
          style={{
            position: "absolute",
            zIndex: 50,
            left: 0,
            right: 0,
            top: "100%",
            marginTop: 4,
            padding: 4,
            maxHeight: 240,
            overflowY: "auto",
          }}
        >
          {searching && <div style={{ padding: 8, fontSize: 12 }}>Mencari...</div>}
          {error && <div style={{ padding: 8, fontSize: 12, color: "var(--error)" }}>{error}</div>}
          {!searching && !error && results.length === 0 && (
            <div style={{ padding: 8, fontSize: 12 }}>User tidak ditemukan.</div>
          )}
          {results.map((u) => (
            <button
              key={u.name}
              type="button"
              className="ghost-button"
              style={{ display: "block", width: "100%", textAlign: "left", padding: "6px 8px" }}
              onClick={() => pick(u)}
            >
              {u.displayName} <span style={{ opacity: 0.6 }}>({u.name})</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

// ── Screen ───────────────────────────────────────────────────────────────────

export default function CreateUqaTicket({ pn, onOpenProjectManagement }: Props) {
  const [meta, setMeta] = useState<UqaFormMetadata | null>(null);
  const [metaLoading, setMetaLoading] = useState(true);
  const [metaError, setMetaError] = useState<string | null>(null);
  const [form, setForm] = useState<FormState>(emptyForm);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [duplicate, setDuplicate] = useState<CreateUqaTicketResult | null>(null);
  const [created, setCreated] = useState<CreateUqaTicketResult | null>(null);
  const [retryingDb, setRetryingDb] = useState(false);
  // Penjaga double-click yang tidak menunggu re-render (BR-11).
  const inFlight = useRef(false);

  const loadMeta = useCallback(async () => {
    setMetaLoading(true);
    setMetaError(null);
    try {
      setMeta(await window.qaBuddy.getUqaFormMetadata(pn));
    } catch (e) {
      setMetaError(e instanceof Error ? e.message : String(e));
    } finally {
      setMetaLoading(false);
    }
  }, [pn]);

  useEffect(() => {
    loadMeta();
  }, [loadMeta]);

  const patch = (p: Partial<FormState>) => setForm((f) => ({ ...f, ...p }));

  const key = form.jiraKey.trim().toUpperCase();
  const title = form.title.trim();
  const summary = useMemo(
    () => (form.qaTeam && key && title ? `${qaCode(form.qaTeam)} - ${key} - ${title}` : ""),
    [form.qaTeam, key, title]
  );

  // Pesan validasi per field (AC-08)
  const issues = useMemo(() => {
    const out: string[] = [];
    if (!key) out.push("Jira Key Project wajib diisi.");
    else if (!KEY_PATTERN.test(key) || key.length > 30)
      out.push("Jira Key Project hanya boleh berisi huruf kapital dan angka tanpa spasi (maks. 30).");
    if (!title) out.push("Judul Project wajib diisi.");
    else if (title.length > 200) out.push("Judul Project maksimal 200 karakter.");
    if (!form.projectSize) out.push("Project Size wajib diisi.");
    if (!form.qaTeam) out.push("QA Team wajib diisi.");
    if (!form.qaSubTeam) out.push("QA Sub Team wajib diisi.");
    if (!form.devTeam) out.push("Dev Team wajib diisi.");
    if (!form.assignee) out.push("Assignee wajib diisi.");
    if (form.testers.length === 0) out.push("Product Tester wajib diisi (minimal 1).");
    if (summary.length > 255) out.push(`Judul terlalu panjang. Kurangi ${summary.length - 255} karakter.`);
    return out;
  }, [key, title, form, summary]);

  const buildInput = (): CreateUqaTicketInput => ({
    jiraKeyProject: key,
    projectTitle: title,
    projectSize: form.projectSize,
    qaTeam: form.qaTeam,
    qaSubTeam: form.qaSubTeam,
    devTeam: form.devTeam,
    assignee: form.assignee!,
    productTesters: form.testers,
  });

  const submit = async (confirmed: boolean) => {
    if (inFlight.current || issues.length > 0) return;
    inFlight.current = true;
    setSubmitting(true);
    setError(null);
    setDuplicate(null);
    try {
      const res = await window.qaBuddy.createUqaTicket(pn, buildInput(), confirmed);
      if (res.status === "duplicate") setDuplicate(res);
      else setCreated(res);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      setError(msg);
    } finally {
      inFlight.current = false;
      setSubmitting(false);
    }
  };

  const retryDb = async () => {
    if (!created?.issueKey || !form.assignee) return;
    setRetryingDb(true);
    try {
      await window.qaBuddy.saveUqaTicketToDb(pn, {
        issueKey: created.issueKey,
        summary: created.summary,
        assignee: form.assignee.displayName || form.assignee.name,
        productTester: form.testers.map((t) => t.displayName || t.name).join(", "),
        status: "",
      });
      setCreated({ ...created, dbSaved: true, dbError: null });
    } catch (e) {
      setCreated({ ...created, dbError: e instanceof Error ? e.message : String(e) });
    } finally {
      setRetryingDb(false);
    }
  };

  const reset = () => {
    setForm(emptyForm);
    setCreated(null);
    setDuplicate(null);
    setError(null);
  };

  const formDisabled = submitting || !meta;

  // ── Hasil sukses ──
  if (created) {
    return (
      <div className="card" style={{ padding: 24, maxWidth: 720 }}>
        <h3 style={{ marginTop: 0 }}>
          <span className="material-symbols" style={{ color: "var(--success)", verticalAlign: "middle" }}>
            check_circle
          </span>{" "}
          Tiket {created.issueKey} berhasil dibuat
        </h3>
        <p style={{ fontSize: 13 }}>{created.summary}</p>
        {!created.dbSaved && (
          <div className="defect-banner defect-banner-error" style={{ marginBottom: 12 }}>
            Tiket {created.issueKey} berhasil dibuat di Jira, tetapi belum tersimpan di QA Buddy.
            Data akan ikut tersinkronisasi pada sinkronisasi Project Management berikutnya, atau coba simpan ulang sekarang.
            {created.dbError ? <div style={{ opacity: 0.8, marginTop: 4 }}>{created.dbError}</div> : null}
            <div style={{ marginTop: 8 }}>
              <button className="ghost-button" type="button" onClick={retryDb} disabled={retryingDb}>
                {retryingDb ? "Menyimpan..." : "Simpan ulang ke QA Buddy"}
              </button>
            </div>
          </div>
        )}
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          {created.issueUrl && (
            <button className="ghost-button" type="button" onClick={() => window.qaBuddy.openExternal(created.issueUrl!)}>
              Buka di Jira
            </button>
          )}
          <button className="ghost-button" type="button" onClick={onOpenProjectManagement}>
            Lihat di Project Management
          </button>
          <button className="primary-button" type="button" onClick={reset}>
            Buat Tiket Lain
          </button>
        </div>
      </div>
    );
  }

  return (
    <div style={{ maxWidth: 860 }}>
      {metaLoading && <div className="card" style={{ padding: 20 }}>Memuat metadata form dari Jira...</div>}

      {metaError && (
        <div className="defect-banner defect-banner-error" style={{ marginBottom: 12 }}>
          {metaError}
          <div style={{ marginTop: 8 }}>
            <button className="ghost-button" type="button" onClick={loadMeta}>Coba Lagi</button>
          </div>
        </div>
      )}

      {meta && meta.unhandledRequiredFields.length > 0 && (
        <div className="defect-banner defect-banner-error" style={{ marginBottom: 12 }}>
          Layar create issue type {meta.issueType} memiliki field wajib yang belum ada di form ini:{" "}
          <strong>{meta.unhandledRequiredFields.join(", ")}</strong>. Pembuatan tiket kemungkinan ditolak Jira.
        </div>
      )}

      {!metaLoading && (
        <form
          className="card"
          style={{ padding: 20, opacity: meta ? 1 : 0.6 }}
          onSubmit={(e) => {
            e.preventDefault();
            submit(false);
          }}
        >
          <p style={{ marginTop: 0, fontSize: 12, opacity: 0.75 }}>
            Tiket dibuat di project <strong>{meta?.projectKey ?? "UQA26"}</strong> dengan issue type{" "}
            <strong>{meta?.issueType ?? "UAT"}</strong> atas nama akun Jira Anda.
          </p>

          <div className="defect-form-grid">
            <label className="defect-field">
              <span>Jira Key Project *</span>
              <input
                className="input"
                value={form.jiraKey}
                disabled={formDisabled}
                maxLength={30}
                onChange={(e) => patch({ jiraKey: e.target.value.toUpperCase().replace(/\s+/g, "") })}
                placeholder="CCEICKBDPD"
              />
            </label>

            <label className="defect-field">
              <span>Judul Project *</span>
              <input
                className="input"
                value={form.title}
                disabled={formDisabled}
                maxLength={200}
                onChange={(e) => patch({ title: e.target.value })}
                placeholder="Enhancement Inquiry CIF ke BRInet"
              />
            </label>

            <label className="defect-field">
              <span>Project Size *</span>
              <select
                className="input"
                value={form.projectSize}
                disabled={formDisabled}
                onChange={(e) => patch({ projectSize: e.target.value })}
              >
                <option value="">-- Pilih --</option>
                {meta?.projectSizes.map((s) => <option key={s} value={s}>{s}</option>)}
              </select>
            </label>

            <label className="defect-field">
              <span>Dev Team *</span>
              {meta && meta.devTeams.length > 0 ? (
                <select
                  className="input"
                  value={form.devTeam}
                  disabled={formDisabled}
                  onChange={(e) => patch({ devTeam: e.target.value })}
                >
                  <option value="">-- Pilih --</option>
                  {meta.devTeams.map((s) => <option key={s} value={s}>{s}</option>)}
                </select>
              ) : (
                <input
                  className="input"
                  value={form.devTeam}
                  disabled={formDisabled}
                  onChange={(e) => patch({ devTeam: e.target.value.replace(/\s+/g, "") })}
                  placeholder="DEV_CDP"
                />
              )}
            </label>

            <label className="defect-field">
              <span>QA Team *</span>
              <input
                className="input"
                value={form.qaTeam}
                disabled={formDisabled}
                onChange={(e) => patch({ qaTeam: e.target.value.replace(/\s+/g, "") })}
                placeholder="QA_QCM"
              />
            </label>

            <label className="defect-field">
              <span>QA Sub Team *</span>
              <input
                className="input"
                value={form.qaSubTeam}
                disabled={formDisabled}
                onChange={(e) => patch({ qaSubTeam: e.target.value.replace(/\s+/g, "") })}
                placeholder="QCM_CREDIT"
              />
            </label>

            <div className="defect-field">
              <span>Assignee *</span>
              <UserPicker
                pn={pn}
                multi={false}
                disabled={formDisabled}
                selected={form.assignee ? [form.assignee] : []}
                onChange={(u) => patch({ assignee: u[0] ?? null })}
              />
            </div>

            <div className="defect-field">
              <span>Product Tester * (minimal 1)</span>
              <UserPicker
                pn={pn}
                multi
                disabled={formDisabled}
                selected={form.testers}
                onChange={(u) => patch({ testers: u })}
              />
            </div>

            <div className="defect-field defect-field-wide">
              <span>Preview Summary</span>
              <div
                style={{
                  padding: "10px 12px",
                  borderRadius: 8,
                  background: "var(--surface-container)",
                  fontSize: 13,
                  fontFamily: "monospace",
                  minHeight: 20,
                }}
              >
                {summary || <span style={{ opacity: 0.5 }}>&lt;Kode QA&gt; - &lt;Jira Key Project&gt; - &lt;Judul Project&gt;</span>}
              </div>
            </div>
          </div>

          {error && (
            <div className="defect-banner defect-banner-error" style={{ marginTop: 14 }}>
              {error}
            </div>
          )}

          {issues.length > 0 && (
            <ul style={{ margin: "14px 0 0", paddingLeft: 18, fontSize: 12, opacity: 0.75 }}>
              {issues.map((m) => <li key={m}>{m}</li>)}
            </ul>
          )}

          <div className="defect-create-actions">
            <button className="ghost-button" type="button" onClick={reset} disabled={submitting}>
              Reset
            </button>
            <button className="primary-button" type="submit" disabled={submitting || !meta || issues.length > 0}>
              {submitting ? "Membuat tiket..." : "Create"}
            </button>
          </div>
        </form>
      )}

      {duplicate &&
        createPortal(
          <div className="dialog-overlay" onClick={() => setDuplicate(null)} style={{ zIndex: 310 }}>
            <div className="dialog defect-warning-dialog" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true">
              <div className="dialog-header defect-create-dialog-header">
                <div className="dialog-header-info">
                  <h3 className="dialog-title">Tiket UQA sudah ada</h3>
                  <p className="dialog-subtitle">
                    Jira Key Project <strong>{key}</strong> sudah memiliki tiket UQA. Lanjutkan hanya jika memang perlu tiket tambahan.
                  </p>
                </div>
              </div>
              <div className="dialog-body" style={{ overflowY: "auto", maxHeight: 320 }}>
                {duplicate.existing.map((t) => (
                  <div key={t.key} style={{ padding: "6px 0", fontSize: 13 }}>
                    <strong>{t.key}</strong> — {t.summary}
                  </div>
                ))}
              </div>
              <div className="defect-warning-actions" style={{ padding: 16 }}>
                <button className="ghost-button" type="button" onClick={() => setDuplicate(null)}>Batal</button>
                <button className="primary-button" type="button" onClick={() => submit(true)} disabled={submitting}>
                  Tetap Buat
                </button>
              </div>
            </div>
          </div>,
          document.body
        )}
    </div>
  );
}
