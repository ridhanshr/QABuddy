import React from "react";
import {
  DIMENSION_LABEL,
  LEVEL_LABEL,
  PATH_LABEL,
  SECTION_LABEL,
  filterRows,
  formatPct,
  type MatrixFilter,
  type MatrixRow,
} from "../../../shared/qaCoverage";
import type { QaCovLevel, QaCovPath, QaCovReport, QaCovScenario, QaCovShare, QaCovSuggestion } from "../../../shared/types";

/** Presentational parts of the Coverage step. No state beyond what the parent passes in. */

const TONE: Record<string, string> = { Confirmed: "var(--success)", Suggested: "var(--warning)", Gap: "var(--error)", Usulan: "var(--primary)", Draf: "var(--on-surface-variant)" };

export function CovBadge({ text }: { text: string }) {
  const c = TONE[text] ?? "var(--on-surface-variant)";
  return (
    <span className="qadoc-badge" style={{ color: c, background: `color-mix(in srgb, ${c} 12%, transparent)` }}>
      {text}
    </span>
  );
}

function Segments({ label, parts }: { label: string; parts: { name: string; share: QaCovShare; color: string }[] }) {
  const total = parts.reduce((n, p) => n + p.share.count, 0);
  return (
    <div className="cov-card" role="group" aria-label={label}>
      <h3 className="cov-card-title">{label}</h3>
      <div className="cov-bar" aria-hidden="true">
        {total === 0 ? <span className="cov-bar-empty" /> : parts.filter((p) => p.share.count > 0).map((p) => <span key={p.name} style={{ flex: p.share.count, background: p.color }} />)}
      </div>
      <ul className="cov-legend">
        {parts.map((p) => (
          <li key={p.name}>
            <span className="cov-dot" style={{ background: p.color }} aria-hidden="true" />
            <span>{p.name}</span>
            <strong>{p.share.count}</strong>
            <span className="qadoc-small">{formatPct(p.share.pct)}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function SummaryCards({ report }: { report: QaCovReport }) {
  const s = report.summary;
  return (
    <div className="cov-cards" aria-label="Ringkasan metrik">
      <div className="cov-card cov-lead" role="group" aria-label="Requirement Coverage">
        <h3 className="cov-card-title">Requirement Coverage</h3>
        <div className="cov-big">{formatPct(s.coveragePct)}</div>
        <div className="cov-bar" aria-hidden="true">
          {s.totalRequirements === 0 ? <span className="cov-bar-empty" /> : (
            <>
              <span style={{ flex: s.covered, background: "var(--success)" }} />
              <span style={{ flex: s.totalRequirements - s.covered, background: "var(--outline)" }} />
            </>
          )}
        </div>
        <div className="qadoc-small">{s.covered} dari {s.totalRequirements} requirement punya scenario</div>
        <ul className="cov-legend">
          {s.bySection.filter((b) => b.total > 0).map((b) => (
            <li key={b.section}>
              <span>{SECTION_LABEL[b.section]}</span>
              <strong>{b.covered} dari {b.total}</strong>
            </li>
          ))}
        </ul>
        {s.withSuggestions !== s.covered ? <div className="qadoc-small">Dengan usulan: {s.withSuggestions} dari {s.totalRequirements} ({formatPct(s.withSuggestionsPct)})</div> : null}
      </div>
      <Segments
        label="Risk & Path Coverage"
        parts={[
          { name: PATH_LABEL.positive, share: s.positive, color: "var(--success)" },
          { name: PATH_LABEL.negative, share: s.negative, color: "var(--error)" },
          { name: PATH_LABEL.edge, share: s.edge, color: "var(--warning)" },
        ]}
      />
      <Segments
        label="Test Level Breakdown"
        parts={[
          { name: LEVEL_LABEL.unit, share: s.unit, color: "var(--primary)" },
          { name: LEVEL_LABEL.api, share: s.api, color: "var(--warning)" },
          { name: LEVEL_LABEL.ui, share: s.ui, color: "var(--success)" },
        ]}
      />
      {s.guessedPath > 0 || s.guessedLevel > 0 ? (
        <p className="qadoc-small cov-wide">Ditebak karena tidak ada kata kunci: {s.guessedPath} tipe jalur dan {s.guessedLevel} level. Ubah per scenario di tabel Scenario.</p>
      ) : null}
    </div>
  );
}

const FILTERS: { key: MatrixFilter; label: string }[] = [
  { key: "all", label: "Semua" },
  { key: "confirmed", label: "Confirmed" },
  { key: "suggested", label: "Suggested" },
  { key: "gap", label: "Gap" },
];

export function MatrixTable({ rows, filter, onFilter }: { rows: MatrixRow[]; filter: MatrixFilter; onFilter: (f: MatrixFilter) => void }) {
  const shown = filterRows(rows, filter);
  return (
    <section className="cov-section" aria-label="Traceability Matrix">
      <div className="cov-head">
        <h3 className="qadoc-group-title">Traceability Matrix</h3>
        <div className="cov-filters" role="group" aria-label="Saring status">
          {FILTERS.map((f) => (
            <button key={f.key} type="button" aria-pressed={filter === f.key} className={filter === f.key ? "cov-filter active" : "cov-filter"} onClick={() => onFilter(f.key)}>
              {f.label}
            </button>
          ))}
        </div>
      </div>
      {shown.length === 0 ? (
        <p className="qadoc-small">Tidak ada requirement dengan status ini.</p>
      ) : (
        <div className="qadoc-table-wrap">
          <table className="data-table" style={{ width: "100%", fontSize: 13 }}>
            <thead>
              <tr><th align="left">ID</th><th align="left">Requirement</th><th align="left">Bagian</th><th align="left">Scenario</th><th align="left">Status</th></tr>
            </thead>
            <tbody>
              {shown.map((r) => (
                <tr key={r.requirement.id}>
                  <td>
                    {r.requirement.id}
                    {r.requirement.autoId ? <div className="qadoc-small">ID otomatis</div> : null}
                  </td>
                  <td>
                    <details>
                      <summary>{r.requirement.title}</summary>
                      <p className="qadoc-small cov-text">{r.requirement.text}</p>
                    </details>
                    {r.requirement.narrative ? <span className="qadoc-small">narasi</span> : null}
                  </td>
                  <td>
                    {SECTION_LABEL[r.requirement.section]}
                    {r.requirement.alsoIn.length > 0 ? <div className="qadoc-small">juga di {r.requirement.alsoIn.map((s) => SECTION_LABEL[s]).join(", ")}</div> : null}
                  </td>
                  <td>
                    {r.scenarios.length === 0 ? <em>tidak ada scenario</em> : r.scenarios.map((s) => (
                      <div key={s.testCaseNo}>{s.testCaseNo} <span className="qadoc-small">{s.source === "Id" ? "ID" : `kemiripan ${s.score.toFixed(2)}`}</span></div>
                    ))}
                  </td>
                  <td><CovBadge text={r.status} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

const PATHS: QaCovPath[] = ["positive", "negative", "edge"];
const LEVELS: QaCovLevel[] = ["unit", "api", "ui"];

export function ScenarioTable({ scenarios, orphans, onOverride }: { scenarios: QaCovScenario[]; orphans: string[]; onOverride: (s: QaCovScenario, path: QaCovPath, level: QaCovLevel) => void }) {
  return (
    <section className="cov-section" aria-label="Scenario">
      <h3 className="qadoc-group-title">Scenario ({scenarios.length})</h3>
      <div className="qadoc-table-wrap">
        <table className="data-table" style={{ width: "100%", fontSize: 13 }}>
          <thead>
            <tr><th align="left">No</th><th align="left">Fungsi</th><th align="left">Scenario</th><th align="left">Tipe jalur</th><th align="left">Level</th></tr>
          </thead>
          <tbody>
            {scenarios.map((s) => (
              <tr key={s.testCaseNo}>
                <td>
                  {s.testCaseNo}
                  {orphans.includes(s.testCaseNo) ? <div className="qadoc-small">tanpa requirement</div> : null}
                </td>
                <td>{s.functionName || "-"}</td>
                <td>
                  {s.scenario || s.steps}
                  {s.scenarioFromJira ? <div className="qadoc-small">judul dari Jira {s.jiraKeys.join(", ")}</div> : null}
                  {!s.scenarioFromJira && s.jiraKeys.length > 0 && s.scenario === s.jiraKeys.join(", ") ? <div className="qadoc-small">judul Jira tidak terbaca, memakai kunci</div> : null}
                </td>
                <td>
                  <select aria-label={`Tipe jalur ${s.testCaseNo}`} value={s.path} onChange={(e) => onOverride(s, e.target.value as QaCovPath, s.level)}>
                    {PATHS.map((p) => <option key={p} value={p}>{PATH_LABEL[p]}</option>)}
                  </select>
                  {s.pathGuessed ? <div className="qadoc-small">ditebak</div> : null}
                </td>
                <td>
                  <select aria-label={`Level ${s.testCaseNo}`} value={s.level} onChange={(e) => onOverride(s, s.path, e.target.value as QaCovLevel)}>
                    {LEVELS.map((l) => <option key={l} value={l}>{LEVEL_LABEL[l]}</option>)}
                  </select>
                  {s.levelGuessed ? <div className="qadoc-small">ditebak</div> : null}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {orphans.length > 0 ? <p className="qadoc-small">Scenario tanpa requirement: {orphans.join(", ")}</p> : null}
    </section>
  );
}

export function SuggestionRow({ s, action }: { s: QaCovSuggestion; action: React.ReactNode }) {
  return (
    <li className="cov-sugg">
      <div className="cov-sugg-head">
        <CovBadge text={s.status === "usulan" ? "Usulan" : "Draf"} />
        <strong>{s.title}</strong>
        <span className="qadoc-small">{s.requirementId} · {PATH_LABEL[s.path]} · {LEVEL_LABEL[s.level]}</span>
      </div>
      <ol className="cov-steps">{s.steps.map((st, i) => <li key={i}>{st}</li>)}</ol>
      <div className="qadoc-small">Expected: {s.expected}</div>
      <div>{action}</div>
    </li>
  );
}

export function GapPanel({
  report,
  onAdd,
  onRemove,
  busy,
}: {
  report: QaCovReport;
  onAdd: (s: QaCovSuggestion) => void;
  onRemove: (key: string) => void;
  busy: boolean;
}) {
  const g = report.gapReport;
  const saved = new Set(report.savedSuggestions.map((s) => s.key));
  return (
    <section className="cov-section" aria-label="Celah dan rekomendasi">
      <h3 className="qadoc-group-title">Celah dan Rekomendasi</h3>

      <h4 className="cov-sub">Requirement tanpa scenario ({g.uncovered.length})</h4>
      {g.uncovered.length === 0 ? (
        <div className="qadoc-ok">Semua requirement punya scenario.</div>
      ) : (
        <ul className="cov-list">
          {g.uncovered.map((r) => (
            <li key={r.id}><strong>{r.id}</strong> {r.title} <span className="qadoc-small">({SECTION_LABEL[r.section]})</span></li>
          ))}
        </ul>
      )}

      <h4 className="cov-sub">Dimensi pengujian</h4>
      {g.positiveHeavyPct !== null ? <div role="alert" className="cov-warn">Scenario Positive {formatPct(g.positiveHeavyPct)} dari total. Terlalu berat di happy path.</div> : null}
      <ul className="cov-list">
        {g.dimensions.map((d) => (
          <li key={d.dimension}>
            <strong>{DIMENSION_LABEL[d.dimension]}</strong>: {d.scenarioCount} scenario
            {d.warning ? <div role="alert" className="cov-warn">{d.warning} Ini berarti kata kuncinya tidak terlihat di teks scenario, belum tentu tidak diuji.</div> : null}
          </li>
        ))}
      </ul>
      {g.positiveOnlyRequirements.length > 0 ? <p className="qadoc-small">Hanya ada scenario Positive untuk: {g.positiveOnlyRequirements.join(", ")}</p> : null}

      <h4 className="cov-sub">Draf scenario yang disarankan ({report.suggestions.length})</h4>
      {report.suggestions.length === 0 ? <p className="qadoc-small">Tidak ada saran baru.</p> : (
        <ul className="cov-sugg-list">
          {report.suggestions.map((s) => (
            <SuggestionRow
              key={s.key}
              s={s}
              action={<button type="button" className="secondary-button" disabled={busy || saved.has(s.key)} onClick={() => onAdd(s)}>{saved.has(s.key) ? "Sudah ditambahkan" : "Tambahkan ke usulan"}</button>}
            />
          ))}
        </ul>
      )}

      <h4 className="cov-sub">Daftar usulan ({report.savedSuggestions.length})</h4>
      {report.savedSuggestions.length === 0 ? <p className="qadoc-small">Belum ada usulan. Usulan hanya disimpan di aplikasi ini dan tidak ditulis ke Confluence.</p> : (
        <ul className="cov-sugg-list">
          {report.savedSuggestions.map((s) => (
            <SuggestionRow key={s.key} s={s} action={<button type="button" className="secondary-button" disabled={busy} onClick={() => onRemove(s.key)}>Hapus usulan</button>} />
          ))}
        </ul>
      )}
    </section>
  );
}
