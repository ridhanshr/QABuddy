import React, { useEffect, useState } from "react";
import { useApp } from "../context/AppContext";
import type { DocumentReviewSummary, ReviewFinding } from "@shared/types";

function triggerDownload(blob: Blob, filename: string) {
  const url = window.URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.setAttribute("download", filename);
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  window.URL.revokeObjectURL(url);
}

function csvField(value: unknown): string {
  if (value === null || value === undefined) return "";
  const text = String(value);
  if (/[",\n\r]/.test(text)) return `"${text.replace(/"/g, '""')}"`;
  return text;
}

const statusLabel: Record<string, string> = {
  PASS: "Lulus",
  WARNING: "Peringatan",
  FAIL: "Gagal",
  NOT_APPLICABLE: "Tidak berlaku",
};

const statusClass: Record<string, string> = {
  PASS: "is-pass",
  WARNING: "is-warning",
  FAIL: "is-fail",
  NOT_APPLICABLE: "is-na",
};

function FindingCard({ finding }: { finding: ReviewFinding }) {
  const label = statusLabel[finding.status] ?? finding.status;
  // Gagal dan Peringatan terbuka supaya langsung terbaca; Lulus dan Tidak berlaku diringkas.
  const openByDefault = finding.status === "FAIL" || finding.status === "WARNING";
  return (
    <details className={`rv-row ${statusClass[finding.status] ?? "is-na"}`} open={openByDefault}>
      <summary className="rv-row-sum">
        <span className={`rv-badge ${statusClass[finding.status] ?? "is-na"}`}>{label}</span>
        <span className="rv-row-title">{finding.title}</span>
        <span className="rv-row-where">
          {finding.section}
          {finding.sourceKey ? <span className="rv-source-key">{finding.sourceKey}</span> : null}
        </span>
      </summary>
      <div className="rv-row-body">
        <p className="rv-finding-desc">{finding.description}</p>
        {(finding.severity || finding.validationSource || typeof finding.confidence === "number" || finding.evidence) ? (
          <dl className="rv-finding-meta">
            {finding.severity ? <div><dt>Keparahan</dt><dd>{finding.severity}</dd></div> : null}
            {finding.validationSource ? <div><dt>Sumber validasi</dt><dd>{finding.validationSource}</dd></div> : null}
            {typeof finding.confidence === "number" ? <div><dt>Keyakinan</dt><dd>{Math.round(finding.confidence * 100)}%</dd></div> : null}
            {finding.evidence ? <div className="rv-evidence"><dt>Bukti</dt><dd>{finding.evidence}</dd></div> : null}
          </dl>
        ) : null}
        {finding.recommendation ? (
          <p className="rv-finding-reco"><strong>Rekomendasi:</strong> {finding.recommendation}</p>
        ) : null}
        {finding.sourceUrl ? (
          <button type="button" className="link-button" onClick={() => window.qaBuddy.openExternal(finding.sourceUrl!)}>
            Buka halaman sumber
          </button>
        ) : null}
      </div>
    </details>
  );
}

const statusOrder: Record<string, number> = { FAIL: 0, WARNING: 1, PASS: 2, NOT_APPLICABLE: 3 };

function Verdict({ result, onXlsx, onCsv }: { result: DocumentReviewSummary; onXlsx: () => void; onCsv: () => void }) {
  const parts = [
    { key: "FAIL", label: "Gagal", count: result.failCount },
    { key: "WARNING", label: "Peringatan", count: result.warningCount },
    { key: "PASS", label: "Lulus", count: result.passCount },
    { key: "NOT_APPLICABLE", label: "Tidak berlaku", count: result.notApplicableCount },
  ];
  const total = parts.reduce((sum, part) => sum + part.count, 0);
  const tone = result.score >= 80 ? "var(--success)" : result.score >= 60 ? "var(--warning)" : "var(--error)";
  return (
    <section className="card rv-verdict" aria-label="Ringkasan hasil review">
      <div className="rv-score">
        <div className="rv-score-line">
          <span className="rv-score-num" style={{ color: tone }}>{result.score}</span>
          <span className="rv-score-of">/100</span>
        </div>
        <span className="rv-score-status">Status: <strong>{statusLabel[result.overallStatus] ?? result.overallStatus}</strong></span>
      </div>
      <div className="rv-split">
        <div className="rv-stack" role="img" aria-label={`Komposisi ${total} pemeriksaan: ${parts.map((part) => `${part.count} ${part.label.toLowerCase()}`).join(", ")}`}>
          {parts.filter((part) => part.count > 0).map((part) => (
            <span key={part.key} className={`rv-seg ${statusClass[part.key]}`} style={{ flexGrow: part.count }} />
          ))}
        </div>
        <ul className="rv-legend">
          {parts.map((part) => (
            <li key={part.key}>
              <span className={`rv-dot ${statusClass[part.key]}`} aria-hidden="true" />
              {part.label} <strong>{part.count}</strong>
            </li>
          ))}
        </ul>
      </div>
      <div className="rv-verdict-actions">
        <button type="button" className="secondary-button" onClick={onXlsx}>Unduh XLSX</button>
        <button type="button" className="secondary-button" onClick={onCsv}>Unduh CSV</button>
      </div>
    </section>
  );
}

export default function DocumentationReview() {
  const { loading, activeView } = useApp();
  const [pageId, setPageId] = useState("");
  const [jiraProjectKey, setJiraProjectKey] = useState("");
  const [result, setResult] = useState<DocumentReviewSummary | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [errorField, setErrorField] = useState<"page" | "project" | null>(null);
  const [progressMessage, setProgressMessage] = useState<string | null>(null);
  const [progressStep, setProgressStep] = useState<{ current: number; total: number } | null>(null);
  const [liveFindings, setLiveFindings] = useState<ReviewFinding[]>([]);
  const [resultTab, setResultTab] = useState<"overview" | "findings" | "reconciliation">("overview");
  const [findingFilter, setFindingFilter] = useState("ALL");
  const [findingSearch, setFindingSearch] = useState("");
  const [findingType, setFindingType] = useState("ALL");
  const [findingSeverity, setFindingSeverity] = useState("ALL");

  useEffect(() => {
    return window.qaBuddy.onDocumentReviewProgress((progress) => {
      if (progress.stage === "finding") {
        if (progress.finding) setLiveFindings((prev) => [...prev, progress.finding!]);
        return;
      }
      setProgressMessage(progress.message);
      if (progress.total > 0) setProgressStep({ current: progress.current, total: progress.total });
    });
  }, []);

  if (loading || activeView !== "document-review" && activeView !== "qa-documentation") return null;

  const failField = (field: "page" | "project", message: string) => {
    setError(message);
    setErrorField(field);
    document.getElementById(field === "page" ? "review-page-id" : "review-jira-project-key")?.focus();
  };

  const runReview = async () => {
    const value = pageId.trim();
    if (!value) {
      failField("page", "ID halaman belum diisi. Salin angka dari URL halaman Confluence.");
      return;
    }
    if (!/^\d+$/.test(value)) {
      failField("page", "ID halaman hanya boleh angka. Hapus huruf dan simbol.");
      return;
    }
    const projectKey = jiraProjectKey.trim().toUpperCase();
    if (!projectKey) {
      failField("project", "Kode project Jira belum diisi. Contoh: UQA26.");
      return;
    }
    setBusy(true);
    setError(null);
    setErrorField(null);
    setResult(null);
    setResultTab("overview");
    setFindingFilter("ALL");
    setFindingType("ALL");
    setFindingSeverity("ALL");
    setFindingSearch("");
    setLiveFindings([]);
    setProgressMessage("Menyiapkan review...");
    setProgressStep(null);
    try {
      setResult(await window.qaBuddy.reviewDocument(value, projectKey));
      setProgressMessage(null);
      setProgressStep(null);
      setLiveFindings([]);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(/^review gagal/i.test(message) ? message : `Review gagal: ${message}`);
      setErrorField(null);
      setProgressMessage(null);
      setProgressStep(null);
    } finally {
      setBusy(false);
    }
  };

  const pageIdInvalid = !!error && errorField === "page";
  const projectKeyInvalid = !!error && errorField === "project";
  const resultTabs = [
    ["overview", "Ringkasan"],
    ["findings", `Temuan (${result?.findings.length ?? 0})`],
    ["reconciliation", "Rekonsiliasi"],
  ] as const;
  const onTabKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>, index: number) => {
    const last = resultTabs.length - 1;
    let next = -1;
    if (event.key === "ArrowRight") next = index === last ? 0 : index + 1;
    else if (event.key === "ArrowLeft") next = index === 0 ? last : index - 1;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = last;
    if (next < 0) return;
    event.preventDefault();
    setResultTab(resultTabs[next][0]);
    document.getElementById(`rv-tab-${resultTabs[next][0]}`)?.focus();
  };
  const reconciliation = result?.reconciliation;
  const findingTypes = [...new Set(result?.findings.map((finding) => finding.documentType) ?? [])];
  const findingSeverities = [...new Set(result?.findings.map((finding) => finding.severity).filter(Boolean) ?? [])];
  const filteredFindings = result?.findings.filter((finding) => {
    const matchesType = findingType === "ALL" || finding.documentType === findingType;
    const matchesStatus = findingFilter === "ALL" || finding.status === findingFilter;
    const matchesSeverity = findingSeverity === "ALL" || finding.severity === findingSeverity;
    const query = findingSearch.trim().toLowerCase();
    const matchesSearch = !query || [finding.title, finding.description, finding.section, finding.recommendation].filter(Boolean).join(" ").toLowerCase().includes(query);
    return matchesType && matchesStatus && matchesSeverity && matchesSearch;
  }).sort((a, b) => (statusOrder[a.status] ?? 9) - (statusOrder[b.status] ?? 9)) ?? [];
  const statusCounts = (result?.findings ?? []).reduce<Record<string, number>>((acc, finding) => {
    acc[finding.status] = (acc[finding.status] ?? 0) + 1;
    return acc;
  }, {});
  const statusChips = [["ALL", "Semua"], ["FAIL", "Gagal"], ["WARNING", "Peringatan"], ["PASS", "Lulus"], ["NOT_APPLICABLE", "Tidak berlaku"]] as const;
  const exportReviewXlsx = async () => {
    if (!result) return;
    const XLSX = await import("xlsx");
    const summaryRows = [
      { Field: "Document Type", Value: result.documentType },
      { Field: "Project", Value: result.project },
      { Field: "Root Page Title", Value: result.rootPageTitle },
      { Field: "Root Page ID", Value: result.rootPageId },
      { Field: "Score", Value: result.score },
      { Field: "Overall Status", Value: result.overallStatus },
      { Field: "Pass Count", Value: result.passCount },
      { Field: "Warning Count", Value: result.warningCount },
      { Field: "Fail Count", Value: result.failCount },
      { Field: "Not Applicable Count", Value: result.notApplicableCount },
    ];
    const pageRows = result.pages.map((page) => ({
      "Document Type": page.documentType,
      Title: page.title,
      "Page ID": page.pageId,
      "Parent ID": page.parentPageId ?? "",
      URL: page.url,
    }));
    const execRows = result.jiraExecutions.map((execution) => ({
      Key: execution.key,
      Summary: execution.summary,
      "Issue Type": execution.issueType,
      Project: execution.projectKey,
      Status: execution.status,
      Total: execution.total,
      Executed: execution.executed,
      Pass: execution.pass,
      Fail: execution.fail,
      Blocked: execution.blocked,
      "Not Executed": execution.notExecuted,
      Included: execution.included ? "Yes" : "No",
    }));
    const findingRows = result.findings.map((finding) => ({
      "Document Type": finding.documentType,
      Section: finding.section,
      Status: finding.status,
      Severity: finding.severity,
      Title: finding.title,
      Description: finding.description,
      Recommendation: finding.recommendation,
      "Source Key": finding.sourceKey ?? "",
      Expected: finding.expectedValue ?? "",
      Actual: finding.actualValue ?? "",
      URL: finding.sourceUrl ?? "",
      Confidence: typeof finding.confidence === "number" ? finding.confidence : "",
      Evidence: finding.evidence ?? "",
      "Validation Source": finding.validationSource ?? "",
    }));
    const reconciliationRows = result.reconciliation
      ? [{
          "Jira Keys": result.reconciliation.jiraExecutionKeys.join(", "),
          "Confluence Total": result.reconciliation.confluenceTotal ?? "",
          "Jira Total": result.reconciliation.jiraTotal,
          "Confluence Executed": result.reconciliation.confluenceExecuted ?? "",
          "Jira Executed": result.reconciliation.jiraExecuted,
          "Confluence Pass": result.reconciliation.confluencePass ?? "",
          "Jira Pass": result.reconciliation.jiraPass,
          "Confluence Fail": result.reconciliation.confluenceFail ?? "",
          "Jira Fail": result.reconciliation.jiraFail,
          "Confluence Blocked": result.reconciliation.confluenceBlocked ?? "",
          "Jira Blocked": result.reconciliation.jiraBlocked,
          "Confluence Not Executed": result.reconciliation.confluenceNotExecuted ?? "",
          "Jira Not Executed": result.reconciliation.jiraNotExecuted,
          Difference: result.reconciliation.difference,
          "Is Match": result.reconciliation.isMatch ? "Yes" : "No",
        }]
      : [];
    const workbook = XLSX.utils.book_new();
    XLSX.utils.book_append_sheet(workbook, XLSX.utils.json_to_sheet(summaryRows), "Summary");
    XLSX.utils.book_append_sheet(workbook, XLSX.utils.json_to_sheet(pageRows), "Pages");
    XLSX.utils.book_append_sheet(workbook, XLSX.utils.json_to_sheet(execRows), "Jira Executions");
    XLSX.utils.book_append_sheet(workbook, XLSX.utils.json_to_sheet(findingRows), "Findings");
    if (reconciliationRows.length) {
      XLSX.utils.book_append_sheet(workbook, XLSX.utils.json_to_sheet(reconciliationRows), "Reconciliation");
    }
    const buffer = XLSX.write(workbook, { bookType: "xlsx", type: "array" });
    triggerDownload(
      new Blob([buffer], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" }),
      `QABuddy_Review_${result.rootPageId}.xlsx`
    );
  };

  const exportReviewCsv = () => {
    if (!result) return;
    const header = [
      "Document Type", "Section", "Status", "Severity", "Title", "Description",
      "Recommendation", "Source Key", "Expected", "Actual", "URL", "Confidence",
      "Evidence", "Validation Source",
    ];
    const lines = [header.join(",")];
    for (const finding of result.findings) {
      lines.push(
        [
          csvField(finding.documentType),
          csvField(finding.section),
          csvField(finding.status),
          csvField(finding.severity),
          csvField(finding.title),
          csvField(finding.description),
          csvField(finding.recommendation),
          csvField(finding.sourceKey ?? ""),
          csvField(finding.expectedValue ?? ""),
          csvField(finding.actualValue ?? ""),
          csvField(finding.sourceUrl ?? ""),
          csvField(typeof finding.confidence === "number" ? finding.confidence : ""),
          csvField(finding.evidence ?? ""),
          csvField(finding.validationSource ?? ""),
        ].join(",")
      );
    }
    triggerDownload(
      new Blob(["\uFEFF", lines.join("\r\n")], { type: "text/csv;charset=utf-8;" }),
      `QABuddy_Review_Findings_${result.rootPageId}.csv`
    );
  };
  return (
    <section className="review-page rv">
      <form className="card rv-bar" aria-busy={busy} onSubmit={(event) => { event.preventDefault(); void runReview(); }} aria-label="Review halaman Confluence">
        <div className="rv-bar-fields">
          <div className="qadoc-field">
            <label htmlFor="review-page-id">ID halaman Confluence</label>
            <input
              id="review-page-id"
              value={pageId}
              onChange={(event) => { setPageId(event.target.value.replace(/\D/g, "")); if (error) { setError(null); setErrorField(null); } }}
              inputMode="numeric"
              pattern="[0-9]*"
              placeholder="Angka dari URL halaman Confluence"
              aria-describedby={pageIdInvalid ? "review-page-id-help review-error" : "review-page-id-help"}
              aria-invalid={pageIdInvalid ? true : undefined}
            />
          </div>
          <div className="qadoc-field">
            <label htmlFor="review-jira-project-key">Kode project Jira</label>
            <input
              id="review-jira-project-key"
              value={jiraProjectKey}
              onChange={(event) => { setJiraProjectKey(event.target.value.toUpperCase().replace(/[^A-Z0-9_-]/g, "")); if (error) { setError(null); setErrorField(null); } }}
              placeholder="Contoh: UQA26"
              aria-describedby={projectKeyInvalid ? "review-error" : undefined}
              aria-invalid={projectKeyInvalid ? true : undefined}
            />
          </div>
          <button type="submit" className="primary-button rv-run" disabled={busy}>
            {busy ? "Memeriksa..." : "Jalankan review"}
          </button>
        </div>
        <p id="review-page-id-help" className="qadoc-small rv-note">
          Review bersifat read-only. Tidak ada perubahan yang dikirim ke Confluence atau Jira.
        </p>
        {error ? <p id="review-error" role="alert" className="app-banner error rv-error">{error}</p> : null}
      </form>

      {result ? (
        <>
          <Verdict result={result} onXlsx={() => { void exportReviewXlsx(); }} onCsv={exportReviewCsv} />

          <div className="review-tabs rv-tabs" role="tablist" aria-label="Bagian hasil review">
            {resultTabs.map(([tab, label], index) => (
              <button
                key={tab}
                type="button"
                role="tab"
                id={`rv-tab-${tab}`}
                aria-selected={resultTab === tab}
                aria-controls="rv-tabpanel"
                tabIndex={resultTab === tab ? 0 : -1}
                className={resultTab === tab ? "review-tab active" : "review-tab"}
                onClick={() => setResultTab(tab)}
                onKeyDown={(event) => onTabKeyDown(event, index)}
              >
                {label}
              </button>
            ))}
          </div>

          <div id="rv-tabpanel" className="rv-panel" role="tabpanel" aria-labelledby={`rv-tab-${resultTab}`} tabIndex={0}>
            {resultTab === "overview" ? (
              <div className="card rv-doc-card">
                <div className="rv-doc-head">
                  <div>
                    <div className="rv-label">Jenis dokumen</div>
                    <h2>{result.documentType}</h2>
                    <p>{result.rootPageTitle}</p>
                  </div>
                  <div>
                    <div className="rv-label">Halaman direview</div>
                    <strong className="rv-big-number">{result.pages.length}</strong>
                  </div>
                </div>
                {result.pages.length > 0 ? (
                  <div className="rv-page-links">
                    {result.pages.map((page) => (
                      <button key={page.pageId} type="button" className="link-button" onClick={() => window.qaBuddy.openExternal(page.url)}>
                        {page.documentType}: {page.title}
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>
            ) : null}

            {reconciliation && (resultTab === "overview" || resultTab === "reconciliation") ? (
              <div className="card rv-recon">
                <h2>Rekonsiliasi hitungan test</h2>
                <p className="rv-recon-note">Angka resmi dari Jira/Xray. Eksekusi berstatus DONE dan SELESAI ikut dihitung.</p>
                <table className="rv-table rv-compare">
                  <caption className="rv-sr-only">Perbandingan hitungan Confluence dan Jira</caption>
                  <thead>
                    <tr><th scope="col">Hitungan</th><th scope="col">Confluence</th><th scope="col">Jira</th><th scope="col">Hasil</th></tr>
                  </thead>
                  <tbody>
                    {([
                      ["Total", reconciliation.confluenceTotal, reconciliation.jiraTotal],
                      ["Dieksekusi", reconciliation.confluenceExecuted, reconciliation.jiraExecuted],
                      ["Lulus", reconciliation.confluencePass, reconciliation.jiraPass],
                      ["Gagal", reconciliation.confluenceFail, reconciliation.jiraFail],
                      ["Blocked", reconciliation.confluenceBlocked, reconciliation.jiraBlocked],
                      ["Belum dieksekusi", reconciliation.confluenceNotExecuted, reconciliation.jiraNotExecuted],
                    ] as const).map(([name, fromConfluence, fromJira]) => {
                      const known = fromConfluence !== null && fromConfluence !== undefined;
                      return (
                        <tr key={name}>
                          <th scope="row">{name}</th>
                          <td>{known ? fromConfluence : "-"}</td>
                          <td>{fromJira}</td>
                          <td className={!known ? "is-open" : fromConfluence === fromJira ? "is-done" : "is-diff"}>{!known ? "Tidak ada di Confluence" : fromConfluence === fromJira ? "Sama" : "Beda"}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
                <p className="rv-recon-keys">Eksekusi: {reconciliation.jiraExecutionKeys.join(", ")}</p>
              </div>
            ) : null}

            {resultTab === "reconciliation" && !reconciliation ? (
              <div className="card review-empty-filter">Belum ada data rekonsiliasi untuk review ini.</div>
            ) : null}

            {result.jiraExecutions.length > 0 && resultTab === "overview" ? (
              <div className="card rv-jira" role="region" aria-label="Tabel Test Execution di Jira" tabIndex={0}>
                <table className="rv-table">
                  <caption>Test Execution di Jira</caption>
                  <thead>
                    <tr>{["Kunci", "Ringkasan", "Project", "Status", "Total", "Dieksekusi", "Dihitung"].map((head) => <th key={head} scope="col">{head}</th>)}</tr>
                  </thead>
                  <tbody>
                    {result.jiraExecutions.map((execution) => (
                      <tr key={execution.key}>
                        <td className="rv-key">{execution.key}</td>
                        <td>{execution.summary}</td>
                        <td>{execution.projectKey}</td>
                        <td className={["done", "selesai"].includes(execution.status.toLowerCase()) ? "is-done" : "is-open"}>{execution.status}</td>
                        <td>{execution.total}</td>
                        <td>{execution.executed}</td>
                        <td>{execution.included ? "Ya" : "Tidak"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : null}

            {resultTab === "findings" ? (
              <div className="review-findings-section">
                <div className="review-findings-header">
                  <div>
                    <h2 className="rv-findings-title">Temuan</h2>
                    <span aria-live="polite">{filteredFindings.length} dari {result.findings.length} temuan</span>
                  </div>
                  <div className="review-finding-tools">
                    <input type="search" aria-label="Cari temuan" value={findingSearch} onChange={(event) => setFindingSearch(event.target.value)} placeholder="Cari temuan..." />
                    <select aria-label="Filter tipe dokumen" value={findingType} onChange={(event) => setFindingType(event.target.value)}>
                      <option value="ALL">Semua tipe</option>
                      {findingTypes.map((type) => <option key={type} value={type}>{type}</option>)}
                    </select>
                    <select aria-label="Filter tingkat keparahan" value={findingSeverity} onChange={(event) => setFindingSeverity(event.target.value)}>
                      <option value="ALL">Semua keparahan</option>
                      {findingSeverities.map((severity) => <option key={severity} value={severity}>{severity}</option>)}
                    </select>
                  </div>
                </div>
                <div className="rv-chips" role="group" aria-label="Filter status">
                  {statusChips.map(([key, label]) => (
                    <button key={key} type="button" aria-pressed={findingFilter === key} className={findingFilter === key ? "rv-chip active" : "rv-chip"} onClick={() => setFindingFilter(key)}>
                      {label} <span className="rv-chip-count">{key === "ALL" ? result.findings.length : statusCounts[key] ?? 0}</span>
                    </button>
                  ))}
                </div>
                <div className="rv-rows">
                  {filteredFindings.map((finding, index) => <FindingCard key={`${finding.section}-${finding.title}-${index}`} finding={finding} />)}
                </div>
                {filteredFindings.length === 0 ? <div className="card review-empty-filter">Tidak ada temuan yang cocok. Ubah atau kosongkan pencarian dan filter di atas.</div> : null}
              </div>
            ) : null}
          </div>        </>
      ) : (
        <div className="card rv-result">
          {busy || liveFindings.length > 0 ? (
            <div className="rv-progress">
              <div className="rv-progress-head">
                <strong>{busy ? "Review berjalan" : "Pemeriksaan selesai"}</strong>
                <span className="qadoc-small rv-mono">
                  {progressStep && progressStep.total > 0 ? `${Math.min(progressStep.current, progressStep.total)}/${progressStep.total} pemeriksaan` : ""}
                </span>
              </div>
              {busy ? (
                <>
                  <div className="review-progress-track" role="progressbar" aria-label="Progres review" aria-valuemin={0} aria-valuemax={progressStep && progressStep.total > 0 ? progressStep.total : undefined} aria-valuenow={progressStep && progressStep.total > 0 ? Math.min(progressStep.current, progressStep.total) : undefined}>
                    <div
                      className={progressStep && progressStep.total > 0 ? "review-progress-bar" : "review-progress-bar indeterminate"}
                      style={progressStep && progressStep.total > 0 ? { transform: `scaleX(${Math.min(1, progressStep.current / progressStep.total)})` } : undefined}
                    />
                  </div>
                  <p className="qadoc-small rv-progress-msg" role="status" aria-live="polite">{progressMessage ?? "Memproses..."}</p>
                </>
              ) : null}
              {liveFindings.length > 0 ? (
                <div className="rv-live">
                  <strong role="status" aria-live="polite">Temuan sejauh ini ({liveFindings.length})</strong>
                  <div className="rv-rows">
                    {liveFindings.map((finding, index) => (
                      <FindingCard key={`${finding.section}-${finding.title}-${index}`} finding={finding} />
                    ))}
                  </div>
                </div>
              ) : null}
            </div>
          ) : (
            <div className="rv-empty">
              <h2>Belum ada hasil review</h2>
              <p>Isi ID halaman dan kode project di atas, lalu pilih Jalankan review. Hasil yang muncul di sini:</p>
              <ul>
                <li>Skor dan status keseluruhan dokumen</li>
                <li>Daftar temuan dengan status dan tingkat keparahan, bisa difilter</li>
                <li>Rekonsiliasi hitungan test dengan Jira/Xray</li>
              </ul>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

