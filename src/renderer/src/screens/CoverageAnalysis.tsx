import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { GapPanel, MatrixTable, ScenarioTable, SummaryCards } from "../components/CoverageReportView";
import { checkProjectCode } from "@shared/qaProject";
import { CSV_FILE, analyzeBlocker, applyOverride, applySaved, buildCsv, buildMatrixRows, type CsvKind, type MatrixFilter } from "@shared/qaCoverage";
import type { QaCoverageApi, QaCovLevel, QaCovPath, QaCovReport, QaCovScenario, QaCovSuggestion } from "@shared/types";

/**
 * Langkah Coverage: analisis scenario di page SIT Scenario terhadap requirement dari page BRD
 * (bagian Kebutuhan Fungsional, Alur Proses Bisnis, Fungsi Fungsi yang diharapkan). Hanya membaca Confluence.
 * Tetap terpasang saat pindah langkah, jadi hasil dan isian tidak hilang.
 */

type Api = QaCoverageApi & { qaGetProject: () => Promise<string | null> };
const api = () => window.qaBuddy as unknown as Api;

interface Saved {
  brd: string;
  sit: string;
  pengembang: string;
  anchor: string;
}
const EMPTY: Saved = { brd: "", sit: "", pengembang: "", anchor: "" };
const storeKey = (project: string) => `qa-cov:${project}`;

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

const CSV_KINDS: { kind: CsvKind; label: string }[] = [
  { kind: "matrix", label: "Matriks" },
  { kind: "summary", label: "Ringkasan" },
  { kind: "gaps", label: "Celah" },
  { kind: "suggestions", label: "Usulan" },
];

function download(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: "text/csv;charset=utf-8" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = `${name}.csv`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

export default function CoverageAnalysis({ active = true }: { active?: boolean }) {
  const [project, setProject] = useState("");
  const [projectError, setProjectError] = useState("");
  const [src, setSrc] = useState<Saved>(EMPTY);
  const [report, setReport] = useState<QaCovReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const [info, setInfo] = useState("");
  const [stale, setStale] = useState(false);
  const [filter, setFilter] = useState<MatrixFilter>("all");
  const run = useRef("");
  const touched = useRef(false);

  // Project from the session (set in the Generate step) unless the user typed one here.
  useEffect(() => {
    if (!active || touched.current) return;
    api().qaGetProject().then((p) => { if (p && !touched.current) setProject(p); }).catch(() => undefined);
  }, [active]);

  // Remembered page inputs per project.
  useEffect(() => {
    if (!project) return;
    try {
      const raw = localStorage.getItem(storeKey(project));
      setSrc(raw ? { ...EMPTY, ...(JSON.parse(raw) as Partial<Saved>) } : EMPTY);
    } catch {
      setSrc(EMPTY);
    }
  }, [project]);
  const update = (patch: Partial<Saved>) => {
    setSrc((prev) => {
      const next = { ...prev, ...patch };
      if (project) {
        try { localStorage.setItem(storeKey(project), JSON.stringify(next)); } catch { /* storage full or blocked: inputs just are not remembered */ }
      }
      return next;
    });
  };

  const commitProject = (raw: string) => {
    touched.current = true;
    const c = checkProjectCode(raw);
    if (!raw.trim()) {
      setProjectError("");
      return;
    }
    if (!c.ok) return setProjectError(c.error);
    setProjectError("");
    setProject(c.project);
  };

  const blocker = analyzeBlocker({ brdPage: src.brd, sitPage: src.sit }) ?? (project ? null : "Kode project belum diisi.");

  const analyze = async () => {
    if (blocker || busy) return;
    const runId = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    run.current = runId;
    setBusy(true);
    setWorking(true);
    setError("");
    setInfo("");
    try {
      const r = await api().qaCovAnalyze({ project, runId, brdPage: src.brd, sitPage: src.sit, pengembangPage: src.pengembang.trim() || undefined });
      if (run.current !== runId) return;
      setReport(r);
      setStale(false);
      setFilter("all");
    } catch (e) {
      if (run.current !== runId) return;
      const m = errText(e);
      if (m === "Dibatalkan") setInfo("Analisis dibatalkan. Hasil sebelumnya tidak diubah.");
      else setError(m);
    } finally {
      if (run.current === runId) {
        setBusy(false);
        setWorking(false);
      }
    }
  };

  const cancel = () => {
    api().qaCovCancel(run.current).catch(() => undefined);
  };

  const discover = async () => {
    if (!src.anchor.trim() || busy) return;
    setBusy(true);
    setError("");
    setInfo("");
    try {
      const d = await api().qaCovDiscover(src.anchor);
      update({ brd: d.brd?.pageId ?? src.brd, sit: d.sit?.pageId ?? src.sit, pengembang: d.pengembang?.pageId ?? src.pengembang });
      const found = [d.brd && "BRD", d.sit && "SIT Scenario", d.pengembang && "Pengembangan"].filter(Boolean).join(", ");
      setInfo([found ? `Ditemukan: ${found}. Periksa lalu ubah bila perlu.` : "Tidak ada page yang cocok. Isi manual.", ...d.notes].join(" "));
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const onOverride = async (s: QaCovScenario, path: QaCovPath, level: QaCovLevel) => {
    if (!report) return;
    try {
      await api().qaCovSaveOverride(project, report.sitPageId, s.testCaseNo, path, level);
      setReport((r) => (r ? applyOverride(r, s.testCaseNo, path, level) : r));
      setStale(true);
    } catch (e) {
      setError(errText(e));
    }
  };

  const onAdd = async (s: QaCovSuggestion) => {
    if (!report) return;
    setBusy(true);
    setError("");
    try {
      const st = await api().qaCovAddSuggestion(project, report.sitPageId, s);
      setReport((r) => (r ? applySaved(r, st.suggestions) : r));
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const onRemove = async (key: string) => {
    if (!report) return;
    setBusy(true);
    setError("");
    try {
      const st = await api().qaCovRemoveSuggestion(project, report.sitPageId, key);
      setReport((r) => (r ? applySaved(r, st.suggestions) : r));
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const rows = useMemo(() => (report ? buildMatrixRows(report) : []), [report]);
  const exportCsv = useCallback((kind: CsvKind) => report && download(`${CSV_FILE[kind]}_${project}`, buildCsv(kind, report)), [report, project]);

  return (
    <section className="cov" aria-label="Coverage dari scenario SIT">
      <div className="card cov-form">
        <div className="qadoc-grid">
        <div className="qadoc-field">
          <label htmlFor="cov-project">Kode project</label>
          <input id="cov-project" value={project} placeholder="mis. CCPIABKKA" onChange={(e) => { touched.current = true; setProject(e.target.value.toUpperCase()); }} onBlur={(e) => commitProject(e.target.value)} />
          {projectError ? <span role="alert" className="cov-warn">{projectError}</span> : null}
        </div>
        <div className="qadoc-field">
          <label htmlFor="cov-brd">Page BRD (ID atau URL)</label>
          <input id="cov-brd" value={src.brd} onChange={(e) => update({ brd: e.target.value })} />
        </div>
        <div className="qadoc-field">
          <label htmlFor="cov-sit">Page SIT Scenario (ID atau URL)</label>
          <input id="cov-sit" value={src.sit} onChange={(e) => update({ sit: e.target.value })} />
        </div>
        <div className="qadoc-field">
          <label htmlFor="cov-dev">Page Pengembangan (opsional)</label>
          <input id="cov-dev" value={src.pengembang} onChange={(e) => update({ pengembang: e.target.value })} />
        </div>
        <div className="qadoc-field cov-anchor">
          <label htmlFor="cov-anchor">Cari otomatis dari page induk project</label>
          <div className="qadoc-pair">
            <input id="cov-anchor" value={src.anchor} placeholder="Page ID atau URL page induk" onChange={(e) => update({ anchor: e.target.value })} />
            <button type="button" className="secondary-button" disabled={busy || !src.anchor.trim()} onClick={discover}>Cari page</button>
          </div>
        </div>
        </div>
        <div className="qadoc-bar-meta">
          <span className="qadoc-meta" role="status">{working ? "Menganalisis..." : blocker ?? "Hanya membaca Confluence. Tidak ada yang ditulis."}</span>
          <span className="qadoc-row" style={{ flex: "0 0 auto" }}>
            {working ? <button type="button" className="secondary-button" onClick={cancel}>Batal</button> : null}
            <button type="button" className="primary-button" disabled={!!blocker || busy} onClick={analyze}>{report ? "Analisis ulang" : "Analisis"}</button>
          </span>
        </div>
      </div>

      {error ? <div role="alert" className="cov-error">{error}</div> : null}
      {info ? <div role="status" className="qadoc-small">{info}</div> : null}

      {report ? (
        <div className="cov-result">
          {report.notices.length > 0 ? (
            <ul className="cov-notices" aria-label="Catatan analisis">
              {report.notices.map((n, i) => <li key={i}>{n}</li>)}
            </ul>
          ) : null}
          {stale ? <div className="cov-warn" role="status">Tipe jalur atau level diubah. Angka sebaran sudah diperbarui; klik Analisis ulang untuk menghitung ulang celah dan draf.</div> : null}
          <div className="qadoc-small">
            Sumber: {report.pages.map((p) => `${p.role.toUpperCase()} ${p.title || p.pageId}`).join(" | ")}
          </div>
          <div className="qadoc-row" role="group" aria-label="Ekspor CSV">
            <span className="qadoc-small">Ekspor CSV:</span>
            {CSV_KINDS.map((k) => <button key={k.kind} type="button" className="secondary-button" onClick={() => exportCsv(k.kind)}>{k.label}</button>)}
          </div>
          <SummaryCards report={report} />
          <MatrixTable rows={rows} filter={filter} onFilter={setFilter} />
          <ScenarioTable scenarios={report.scenarios} orphans={report.orphanScenarios} onOverride={onOverride} />
          <GapPanel report={report} onAdd={onAdd} onRemove={onRemove} busy={busy} />
        </div>
      ) : !busy && !error ? (
        <div className="qadoc-empty">
          <h2>Belum ada hasil</h2>
          <p>Isi page BRD dan page SIT Scenario project, lalu klik Analisis. Requirement diambil dari bagian Fungsi Fungsi yang diharapkan di page BRD (tabel Feature dan Acceptance Criteria).</p>
        </div>
      ) : null}
    </section>
  );
}
