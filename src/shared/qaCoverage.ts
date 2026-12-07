import type { QaCovDimension, QaCovInput, QaCovLevel, QaCovPath, QaCovReport, QaCovRequirement, QaCovSection, QaCovSuggestion } from "./types";

export const SECTION_LABEL: Record<QaCovSection, string> = {
  kebutuhanFungsional: "Kebutuhan Fungsional",
  alurProsesBisnis: "Alur Proses Bisnis",
  fungsiDiharapkan: "Fungsi Fungsi yang diharapkan",
};
export const PATH_LABEL: Record<QaCovPath, string> = { positive: "Positive (Happy Path)", negative: "Negative", edge: "Edge / Boundary" };
export const LEVEL_LABEL: Record<QaCovLevel, string> = { unit: "Unit", api: "Integration / API", ui: "End-to-End / UI" };
export const DIMENSION_LABEL: Record<QaCovDimension, string> = {
  inputBoundary: "Validasi input / boundary value",
  network: "Error jaringan / timeout",
  security: "Keamanan (authorization, IDOR, injeksi)",
  concurrency: "Konkurensi / race condition",
  negativePath: "Negative path",
};

/** Percent with one decimal, or "-" when there is nothing to divide by. */
export function formatPct(p: number | null | undefined): string {
  return p === null || p === undefined ? "-" : `${p.toFixed(1)}%`;
}

export type MatrixFilter = "all" | "confirmed" | "suggested" | "gap";
export type RowStatus = "Confirmed" | "Suggested" | "Gap";

export interface MatrixRow {
  requirement: QaCovRequirement;
  status: RowStatus;
  scenarios: { testCaseNo: string; source: "Id" | "Similarity"; score: number; status: "Confirmed" | "Suggested" }[];
}

/** One row per requirement. Status: Confirmed if any ID link, else Suggested if any link, else Gap. */
export function buildMatrixRows(report: QaCovReport): MatrixRow[] {
  return report.requirements.map((requirement) => {
    const scenarios = report.links
      .filter((l) => l.requirementId === requirement.id)
      .map((l) => ({ testCaseNo: l.testCaseId, source: l.source, score: l.score, status: l.status }));
    const status: RowStatus = scenarios.some((s) => s.status === "Confirmed") ? "Confirmed" : scenarios.length > 0 ? "Suggested" : "Gap";
    return { requirement, status, scenarios };
  });
}

export function filterRows(rows: MatrixRow[], filter: MatrixFilter): MatrixRow[] {
  if (filter === "all") return rows;
  const want: RowStatus = filter === "confirmed" ? "Confirmed" : filter === "suggested" ? "Suggested" : "Gap";
  return rows.filter((r) => r.status === want);
}

/** Analyze needs the BRD page and the SIT scenario page. Pengembangan is optional. */
export function analyzeBlocker(input: Pick<QaCovInput, "brdPage" | "sitPage">): string | null {
  const missing: string[] = [];
  if (!input.brdPage.trim()) missing.push("Page BRD");
  if (!input.sitPage.trim()) missing.push("Page SIT Scenario");
  return missing.length === 0 ? null : `${missing.join(" dan ")} belum diisi.`;
}

/** CSV cell: quoted, inner quotes doubled, and a leading formula character neutralised. */
export function csvCell(v: string | number | null | undefined): string {
  const s = v === null || v === undefined ? "" : String(v);
  return `"${(/^[=+\-@]/.test(s) ? `'${s}` : s).replace(/"/g, '""')}"`;
}

/** BOM first so Excel reads UTF-8; CRLF between rows. */
export function toCsv(rows: (string | number | null | undefined)[][]): string {
  return `\uFEFF${rows.map((r) => r.map(csvCell).join(",")).join("\r\n")}`;
}

export type CsvKind = "matrix" | "summary" | "gaps" | "suggestions";

export function buildCsv(kind: CsvKind, report: QaCovReport): string {
  if (kind === "matrix") {
    const rows: (string | number)[][] = [["requirement_id", "judul", "bagian", "juga_di_bagian", "id_otomatis", "narasi", "status", "test_case", "sumber_link", "skor"]];
    for (const r of buildMatrixRows(report)) {
      const base = [r.requirement.id, r.requirement.title, SECTION_LABEL[r.requirement.section], r.requirement.alsoIn.map((s) => SECTION_LABEL[s]).join("; "), r.requirement.autoId ? "ya" : "tidak", r.requirement.narrative ? "ya" : "tidak", r.status];
      if (r.scenarios.length === 0) rows.push([...base, "", "", ""]);
      for (const s of r.scenarios) rows.push([...base, s.testCaseNo, s.source === "Id" ? "ID" : "Kemiripan", s.score.toFixed(3)]);
    }
    for (const no of report.orphanScenarios) rows.push(["", "", "", "", "", "", "Scenario tanpa requirement", no, "", ""]);
    return toCsv(rows);
  }
  if (kind === "summary") {
    const s = report.summary;
    const rows: (string | number)[][] = [
      ["metrik", "kelompok", "jumlah", "persen"],
      ["Requirement Coverage", "tercakup dari total", `${s.covered} dari ${s.totalRequirements}`, formatPct(s.coveragePct)],
      ...s.bySection.map((b): (string | number)[] => ["Requirement Coverage", SECTION_LABEL[b.section], `${b.covered} dari ${b.total}`, formatPct(b.total === 0 ? null : Math.round((b.covered / b.total) * 1000) / 10)]),
      ["Risk & Path Coverage", PATH_LABEL.positive, s.positive.count, formatPct(s.positive.pct)],
      ["Risk & Path Coverage", PATH_LABEL.negative, s.negative.count, formatPct(s.negative.pct)],
      ["Risk & Path Coverage", PATH_LABEL.edge, s.edge.count, formatPct(s.edge.pct)],
      ["Test Level", LEVEL_LABEL.unit, s.unit.count, formatPct(s.unit.pct)],
      ["Test Level", LEVEL_LABEL.api, s.api.count, formatPct(s.api.pct)],
      ["Test Level", LEVEL_LABEL.ui, s.ui.count, formatPct(s.ui.pct)],
      ["Dengan usulan", "requirement dengan scenario atau usulan", s.withSuggestions, formatPct(s.withSuggestionsPct)],
    ];
    return toCsv(rows);
  }
  if (kind === "gaps") {
    const rows: (string | number)[][] = [["jenis", "id_atau_dimensi", "keterangan"]];
    for (const r of report.gapReport.uncovered) rows.push(["Requirement tanpa scenario", r.id, r.title]);
    for (const d of report.gapReport.dimensions) rows.push(["Dimensi", DIMENSION_LABEL[d.dimension], d.warning ?? `${d.scenarioCount} scenario`]);
    if (report.gapReport.positiveHeavyPct !== null) rows.push(["Peringatan", "Positive berat", formatPct(report.gapReport.positiveHeavyPct)]);
    for (const id of report.gapReport.positiveOnlyRequirements) rows.push(["Hanya Positive", id, "Belum ada scenario Negative atau Edge"]);
    return toCsv(rows);
  }
  const rows: (string | number)[][] = [["status", "kunci", "requirement_id", "judul", "tipe_jalur", "level", "langkah", "expected"]];
  const all: QaCovSuggestion[] = [...report.savedSuggestions, ...report.suggestions];
  for (const s of all) rows.push([s.status === "usulan" ? "Usulan" : "Draf", s.key, s.requirementId, s.title, PATH_LABEL[s.path], LEVEL_LABEL[s.level], s.steps.join(" | "), s.expected]);
  return toCsv(rows);
}

export const CSV_FILE: Record<CsvKind, string> = { matrix: "traceability_matrix", summary: "ringkasan_coverage", gaps: "celah_coverage", suggestions: "usulan_scenario" };

/** Percent with one decimal per group, summing to 100.0 (largest remainder on tenths). Mirrors the Rust `distribute`. */
export function distribute(counts: number[]): (number | null)[] {
  const total = counts.reduce((a, b) => a + b, 0);
  if (total === 0) return counts.map(() => null);
  const tenths = counts.map((c) => Math.floor((c * 1000) / total));
  let left = 1000 - tenths.reduce((a, b) => a + b, 0);
  const order = counts.map((_, i) => i).sort((a, b) => ((counts[b] * 1000) % total) - ((counts[a] * 1000) % total));
  for (const i of order) {
    if (left === 0) break;
    if (counts[i] > 0) {
      tenths[i] += 1;
      left -= 1;
    }
  }
  return tenths.map((t) => t / 10);
}

/** After a manual path/level change: update the scenario and the two distributions. Gaps and drafts need a new analysis. */
export function applyOverride(report: QaCovReport, testCaseNo: string, path: QaCovPath, level: QaCovLevel): QaCovReport {
  const scenarios = report.scenarios.map((s) => (s.testCaseNo === testCaseNo ? { ...s, path, level, pathGuessed: false, levelGuessed: false } : s));
  const count = <K extends string>(pick: (s: (typeof scenarios)[number]) => K, keys: K[]) => keys.map((k) => scenarios.filter((s) => pick(s) === k).length);
  const [pos, neg, edge] = count((s) => s.path, ["positive", "negative", "edge"] as QaCovPath[]);
  const [unit, api, ui] = count((s) => s.level, ["unit", "api", "ui"] as QaCovLevel[]);
  const pp = distribute([pos, neg, edge]);
  const lp = distribute([unit, api, ui]);
  return {
    ...report,
    scenarios,
    summary: {
      ...report.summary,
      positive: { count: pos, pct: pp[0] },
      negative: { count: neg, pct: pp[1] },
      edge: { count: edge, pct: pp[2] },
      unit: { count: unit, pct: lp[0] },
      api: { count: api, pct: lp[1] },
      ui: { count: ui, pct: lp[2] },
      guessedPath: scenarios.filter((s) => s.pathGuessed).length,
      guessedLevel: scenarios.filter((s) => s.levelGuessed).length,
    },
  };
}

/** After adding or removing a saved suggestion: refresh the lists and the "with suggestions" figures. */
export function applySaved(report: QaCovReport, saved: QaCovSuggestion[]): QaCovReport {
  const savedKeys = new Set(saved.map((s) => s.key));
  const known = new Map<string, QaCovSuggestion>();
  for (const s of [...report.suggestions, ...report.savedSuggestions]) known.set(s.key, s);
  const suggestions = [...known.values()].filter((s) => !savedKeys.has(s.key)).map((s) => ({ ...s, status: "draft" as const }));
  const linked = new Set(report.links.map((l) => l.requirementId));
  const withSuggestions = report.requirements.filter((r) => linked.has(r.id) || saved.some((s) => s.requirementId === r.id)).length;
  const total = report.summary.totalRequirements;
  return {
    ...report,
    suggestions,
    savedSuggestions: saved,
    summary: { ...report.summary, withSuggestions, withSuggestionsPct: total === 0 ? null : Math.round((withSuggestions / total) * 1000) / 10 },
  };
}