import React, { useEffect, useState } from "react";
import { useApp } from "../context/AppContext";
import type { DocumentReviewSummary, ReviewFinding } from "@shared/types";

const statusColor: Record<string, string> = {
  PASS: "var(--success)",
  WARNING: "var(--warning)",
  FAIL: "var(--error)",
  NOT_APPLICABLE: "var(--font-disabled)",
};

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

function FindingCard({ finding }: { finding: ReviewFinding }) {
  const color = statusColor[finding.status] ?? "var(--on-surface-variant)";
  return (
    <article className="card review-finding-card" style={{ padding: 16, height: "100%", boxSizing: "border-box", display: "flex", flexDirection: "column" }} aria-label={`${finding.status}: ${finding.title}`}>
      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 8 }}>
        <span className="review-status-badge qadoc-badge" style={{ color, background: `color-mix(in srgb, ${color} 12%, transparent)` }}>{finding.status}</span>
        {finding.severity ? <span className="qadoc-small" title="Tingkat keparahan">Keparahan: {finding.severity}</span> : null}
        <span className="qadoc-small" style={{ paddingLeft: 8, borderLeft: "1px solid var(--outline-variant)" }}>{finding.section}</span>
        {finding.sourceKey ? <span style={{ marginLeft: "auto", fontFamily: "var(--font-mono)", fontSize: 12, color: "var(--on-surface-variant)" }}>{finding.sourceKey}</span> : null}
      </div>
      <h3 style={{ margin: "0 0 6px", fontSize: 14.5 }}>{finding.title}</h3>
      <p style={{ margin: "0 0 8px", color: "var(--on-surface-variant)", lineHeight: 1.5, whiteSpace: "pre-line", fontSize: 13.5 }}>{finding.description}</p>
      {(finding.validationSource || typeof finding.confidence === "number" || finding.evidence) ? (
        <div style={{ margin: "0 0 8px", display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", color: "var(--on-surface-variant)", fontSize: 12 }}>
          {finding.validationSource ? <span>Source: {finding.validationSource}</span> : null}
          {typeof finding.confidence === "number" ? <span>Confidence: {Math.round(finding.confidence * 100)}%</span> : null}
          {finding.evidence ? <span style={{ flexBasis: "100%", whiteSpace: "pre-line" }}>Evidence: {finding.evidence}</span> : null}
        </div>
      ) : null}
      {finding.recommendation ? (
        <p style={{ margin: 0, fontSize: 13 }}><strong>Recommendation:</strong> {finding.recommendation}</p>
      ) : null}
      {finding.sourceUrl ? (
        <button type="button" className="link-button" style={{ padding: 0, marginTop: "auto", paddingTop: 10, alignSelf: "flex-start" }} onClick={() => window.qaBuddy.openExternal(finding.sourceUrl!)}>
          Open source page
        </button>
      ) : null}
    </article>
  );
}

function Metric({ label, value, tone }: { label: string; value: number | string; tone?: string }) {
  return (
    <div className="card stat-card review-metric-card">
      <div className="stat-label">{label}</div>
      <div className="stat-value" style={{ color: tone }}>{value}</div>
    </div>
  );
}

export default function DocumentationReview() {
  const { loading, activeView } = useApp();
  const [pageId, setPageId] = useState("");
  const [jiraProjectKey, setJiraProjectKey] = useState("");
  const [result, setResult] = useState<DocumentReviewSummary | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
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

  const runReview = async () => {
    const value = pageId.trim();
    if (!value) {
      setError("Masukkan Confluence Page ID.");
      return;
    }
    if (!/^\d+$/.test(value)) {
      setError("Page ID hanya boleh berisi angka.");
      return;
    }
    const projectKey = jiraProjectKey.trim().toUpperCase();
    if (!projectKey) {
      setError("Masukkan Jira Project Key untuk review ini.");
      return;
    }
    setBusy(true);
    setError(null);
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
      setError(err instanceof Error ? err.message : String(err));
      setProgressMessage(null);
      setProgressStep(null);
    } finally {
      setBusy(false);
    }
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
  }) ?? [];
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
      <form className="card rv-bar" onSubmit={(event) => { event.preventDefault(); void runReview(); }} aria-label="Review halaman Confluence">
        <div className="rv-bar-fields">
          <div className="qadoc-field">
            <label htmlFor="review-page-id">Confluence Page ID</label>
            <input
              id="review-page-id"
              value={pageId}
              onChange={(event) => { setPageId(event.target.value.replace(/\D/g, "")); if (error) setError(null); }}
              inputMode="numeric"
              pattern="[0-9]*"
              placeholder="Angka dari URL halaman"
              aria-describedby="review-page-id-help"
              aria-invalid={error ? true : undefined}
            />
          </div>
          <div className="qadoc-field">
            <label htmlFor="review-jira-project-key">Jira Project Key</label>
            <input
              id="review-jira-project-key"
              value={jiraProjectKey}
              onChange={(event) => { setJiraProjectKey(event.target.value.toUpperCase().replace(/[^A-Z0-9_-]/g, "")); if (error) setError(null); }}
              placeholder="Contoh: UQA26"
              aria-invalid={error ? true : undefined}
            />
          </div>
          <button type="submit" className="primary-button rv-run" disabled={busy}>
            {busy ? "Reviewing..." : "Run Review"}
          </button>
        </div>
        <p id="review-page-id-help" className="qadoc-small rv-note">
          Review bersifat read-only. Tidak ada perubahan yang dikirim ke Confluence atau Jira.
        </p>
        {error ? <p role="alert" className="app-banner error" style={{ margin: 0 }}>{error}</p> : null}
      </form>      {result ? (
        <>
           <div className="review-metrics" aria-live="polite">
            <Metric label="Score" value={`${result.score}/100`} tone={result.score >= 80 ? "var(--success)" : result.score >= 60 ? "var(--warning)" : "var(--error)"} />
            <Metric label="Overall status" value={result.overallStatus} tone={statusColor[result.overallStatus]} />
            <Metric label="Pass" value={result.passCount} tone="var(--success)" />
            <Metric label="Warning" value={result.warningCount} tone="var(--warning)" />
            <Metric label="Fail" value={result.failCount} tone="var(--error)" />
          </div>

           <div className="review-actions">
            <button type="button" className="secondary-button" onClick={() => { void exportReviewXlsx(); }}>Export XLSX</button>
            <button type="button" className="secondary-button" onClick={exportReviewCsv}>Export CSV</button>
          </div>

           <div className="review-tabs" role="tablist" aria-label="Review result sections" style={{ width: "fit-content", maxWidth: "100%" }}>
             {([["overview", "Overview"], ["findings", `Findings (${result.findings.length})`], ["reconciliation", "Reconciliation"]] as const).map(([tab, label]) => (
               <button key={tab} type="button" role="tab" aria-selected={resultTab === tab} className={resultTab === tab ? "review-tab active" : "review-tab"} onClick={() => setResultTab(tab)}>
                 {label}
               </button>
             ))}
           </div>

           {resultTab === "overview" ? <div className="card review-document-card" style={{ marginBottom: 24, padding: 20 }}>
            <div style={{ display: "flex", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
              <div>
                <div style={{ color: "var(--on-surface-variant)", fontSize: 12 }}>Document type</div>
                <h2 style={{ margin: "4px 0" }}>{result.documentType}</h2>
                <p style={{ margin: 0, color: "var(--on-surface-variant)" }}>{result.rootPageTitle}</p>
              </div>
              <div style={{ textAlign: "right" }}>
                <div style={{ color: "var(--on-surface-variant)", fontSize: 12 }}>Pages reviewed</div>
                <strong style={{ fontSize: 24 }}>{result.pages.length}</strong>
              </div>
            </div>
            {result.pages.length > 0 ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 6, marginTop: 16 }}>
                {result.pages.map((page) => (
                  <button key={page.pageId} type="button" className="link-button" style={{ textAlign: "left", padding: 0 }} onClick={() => window.qaBuddy.openExternal(page.url)}>
                    {page.documentType}: {page.title}
                  </button>
                ))}
              </div>
            ) : null}
           </div> : null}

           {reconciliation && (resultTab === "overview" || resultTab === "reconciliation") ? (
            <div className="card" style={{ marginBottom: 24 }}>
              <h2 style={{ marginTop: 0 }}>Test Measures Reconciliation</h2>
               <p style={{ color: "var(--on-surface-variant)" }}>Official metrics from Jira/Xray API. DONE and SELESAI executions are included.</p>
              <div style={{ display: "flex", gap: 12, flexWrap: "wrap" }}>
                <Metric label="Confluence executed" value={reconciliation.confluenceExecuted ?? "-"} />
                <Metric label="Jira executed" value={reconciliation.jiraExecuted} tone={reconciliation.isMatch ? "var(--success)" : "var(--error)"} />
                <Metric label="Jira total" value={reconciliation.jiraTotal} />
                <Metric label="PASS" value={reconciliation.jiraPass} tone="var(--success)" />
                <Metric label="FAIL" value={reconciliation.jiraFail} tone="var(--error)" />
              </div>
              <p style={{ marginBottom: 0, fontFamily: "var(--font-mono)", fontSize: 12 }}>Executions: {reconciliation.jiraExecutionKeys.join(", ")}</p>
            </div>
          ) : null}

           {result.jiraExecutions.length > 0 && resultTab === "overview" ? (
            <div className="card" style={{ marginBottom: 24, overflowX: "auto" }}>
              <h2 style={{ marginTop: 0 }}>Jira Test Executions</h2>
              <table style={{ width: "100%", borderCollapse: "collapse" }}>
                <thead><tr>{["Key", "Summary", "Project", "Status", "Total", "Executed", "Included"].map((head) => <th key={head} style={{ textAlign: "left", padding: "8px 6px", borderBottom: "1px solid var(--outline-variant)" }}>{head}</th>)}</tr></thead>
                <tbody>{result.jiraExecutions.map((execution) => <tr key={execution.key}>
                  <td style={{ padding: "8px 6px", fontFamily: "var(--font-mono)" }}>{execution.key}</td>
                  <td style={{ padding: "8px 6px" }}>{execution.summary}</td>
                  <td style={{ padding: "8px 6px" }}>{execution.projectKey}</td>
                   <td style={{ padding: "8px 6px", color: ["done", "selesai"].includes(execution.status.toLowerCase()) ? "var(--success)" : "var(--warning)" }}>{execution.status}</td>
                  <td style={{ padding: "8px 6px" }}>{execution.total}</td>
                  <td style={{ padding: "8px 6px" }}>{execution.executed}</td>
                  <td style={{ padding: "8px 6px" }}>{execution.included ? "Yes" : "No"}</td>
                </tr>)}</tbody>
              </table>
            </div>
          ) : null}

           {resultTab === "findings" ? <div className="review-findings-section">
             <div className="review-findings-header">
               <div><h2 style={{ margin: 0 }}>Findings</h2><span>{filteredFindings.length} dari {result.findings.length} temuan</span></div>
               <div className="review-finding-tools">
                 <input aria-label="Cari finding" value={findingSearch} onChange={(event) => setFindingSearch(event.target.value)} placeholder="Cari finding..." />
                 <select aria-label="Filter tipe dokumen finding" value={findingType} onChange={(event) => setFindingType(event.target.value)}>
                   <option value="ALL">Semua tipe</option>
                   {findingTypes.map((type) => <option key={type} value={type}>{type}</option>)}
                 </select>
                 <select aria-label="Filter tingkat keparahan finding" value={findingSeverity} onChange={(event) => setFindingSeverity(event.target.value)}>
                   <option value="ALL">Semua keparahan</option>
                   {findingSeverities.map((severity) => <option key={severity} value={severity}>{severity}</option>)}
                 </select>
                 <select aria-label="Filter status finding" value={findingFilter} onChange={(event) => setFindingFilter(event.target.value)}>
                   <option value="ALL">Semua status</option><option value="FAIL">Fail</option><option value="WARNING">Warning</option><option value="PASS">Pass</option><option value="NOT_APPLICABLE">Not applicable</option>
                 </select>
               </div>
             </div>
             <div className="rv-findings-grid">
               {filteredFindings.map((finding, index) => <FindingCard key={`${finding.section}-${finding.title}-${index}`} finding={finding} />)}
             </div>
             {filteredFindings.length === 0 ? <div className="card review-empty-filter">Tidak ada finding yang cocok dengan filter.</div> : null}
           </div> : null}
        </>
      ) : (
        <div className="card rv-result" aria-live="polite">
          {busy || liveFindings.length > 0 ? (
            <div className="rv-progress">
              <div className="rv-progress-head">
                <strong>{busy ? "Review berjalan..." : "Pengecekan selesai"}</strong>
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
                  <p className="qadoc-small" style={{ margin: 0 }}>{progressMessage ?? "Memproses..."}</p>
                </>
              ) : null}
              {liveFindings.length > 0 ? (
                <div className="rv-live">
                  <strong>Temuan sejauh ini ({liveFindings.length})</strong>
                  <div className="rv-findings-grid">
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
              <p>Isi Page ID dan Jira Project Key di atas, lalu klik Run Review. Hasilnya muncul di sini:</p>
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

