import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import CoverageAnalysis from "../screens/CoverageAnalysis";
import { GapPanel, MatrixTable, ScenarioTable, SummaryCards } from "./CoverageReportView";
import { buildMatrixRows } from "../../../shared/qaCoverage";
import type { QaCovReport, QaCovRequirement, QaCovScenario } from "../../../shared/types";

const req = (id: string, o: Partial<QaCovRequirement> = {}): QaCovRequirement => ({ id, title: `Judul ${id}`, text: `Teks ${id}`, section: "fungsiDiharapkan", autoId: false, alsoIn: [], narrative: false, ...o });
const share = (count: number, pct: number | null) => ({ count, pct });
const sc = (no: string, o: Partial<QaCovScenario> = {}): QaCovScenario => ({ testCaseNo: no, functionName: "Fungsi", scenario: `Scenario ${no}`, inputData: "", steps: "", expected: "", jiraKeys: [], scenarioFromJira: false, path: "positive", level: "ui", pathGuessed: false, levelGuessed: false, dimensions: [], ...o });

const report = (): QaCovReport => ({
  requirements: [req("R1", { alsoIn: ["kebutuhanFungsional"] }), req("R2"), req("R3", { autoId: true, narrative: true, section: "alurProsesBisnis" })],
  scenarios: [sc("TC-1", { pathGuessed: true }), sc("TC-2", { path: "negative", level: "api" })],
  links: [
    { requirementId: "R1", testCaseId: "TC-1", source: "Id", score: 1, status: "Confirmed" },
    { requirementId: "R2", testCaseId: "TC-2", source: "Similarity", score: 0.81, status: "Suggested" },
  ],
  gaps: ["R3"],
  orphanScenarios: [],
  summary: {
    totalRequirements: 3, covered: 2, coveragePct: 66.7,
    bySection: [{ section: "fungsiDiharapkan", total: 2, covered: 2 }, { section: "alurProsesBisnis", total: 1, covered: 0 }, { section: "kebutuhanFungsional", total: 0, covered: 0 }],
    totalScenarios: 2, positive: share(1, 50), negative: share(1, 50), edge: share(0, 0), unit: share(0, 0), api: share(1, 50), ui: share(1, 50),
    guessedPath: 1, guessedLevel: 0, withSuggestions: 2, withSuggestionsPct: 66.7,
  },
  gapReport: {
    uncovered: [req("R3", { autoId: true, section: "alurProsesBisnis" })],
    dimensions: [{ dimension: "network", label: "x", scenarioCount: 0, warning: "Tidak ada scenario untuk dimensi network." }, { dimension: "security", label: "y", scenarioCount: 1, warning: null }],
    positiveHeavyPct: 80,
    positiveOnlyRequirements: ["R1"],
  },
  suggestions: [{ key: "R3|positive", requirementId: "R3", title: "Verifikasi R3", path: "positive", level: "ui", steps: ["Langkah satu"], expected: "Hasil", status: "draft" }],
  savedSuggestions: [],
  notices: [],
  pages: [],
  sitPageId: "2",
});

describe("SummaryCards", () => {
  it("shows coverage, path and level breakdowns with counts and percents", () => {
    const out = renderToStaticMarkup(<SummaryCards report={report()} />);
    expect(out).toContain("66.7%");
    expect(out).toContain("2 dari 3 requirement punya scenario");
    expect(out).toContain("Positive (Happy Path)");
    expect(out).toContain("Integration / API");
    expect(out).toContain("50.0%");
    expect(out).toContain("1 tipe jalur");
  });
  it("shows a dash when there are no scenarios or requirements", () => {
    const r = report();
    r.summary = { ...r.summary, totalRequirements: 0, covered: 0, coveragePct: null, bySection: [], totalScenarios: 0, positive: share(0, null), negative: share(0, null), edge: share(0, null), unit: share(0, null), api: share(0, null), ui: share(0, null), guessedPath: 0, guessedLevel: 0, withSuggestions: 0, withSuggestionsPct: null };
    const out = renderToStaticMarkup(<SummaryCards report={r} />);
    expect(out).toContain(">-<");
    expect(out).not.toContain("NaN");
    expect(out).not.toContain("0.0%");
  });
});

describe("MatrixTable", () => {
  const rows = buildMatrixRows(report());
  it("lists every requirement by default and marks narrative, auto id and merged sections", () => {
    const out = renderToStaticMarkup(<MatrixTable rows={rows} filter="all" onFilter={() => undefined} />);
    for (const id of ["R1", "R2", "R3"]) expect(out).toContain(`>${id}<`);
    expect(out).toContain("ID otomatis");
    expect(out).toContain("narasi");
    expect(out).toContain("juga di Kebutuhan Fungsional");
    expect(out).toContain("kemiripan 0.81");
  });
  it("filters to Gap and to an empty state", () => {
    const gap = renderToStaticMarkup(<MatrixTable rows={rows} filter="gap" onFilter={() => undefined} />);
    expect(gap).toContain(">R3<");
    expect(gap).not.toContain(">R1<");
    const none = renderToStaticMarkup(<MatrixTable rows={rows.filter((r) => r.status !== "Gap")} filter="gap" onFilter={() => undefined} />);
    expect(none).toContain("Tidak ada requirement dengan status ini.");
  });
});

describe("ScenarioTable", () => {
  it("marks guessed values and scenarios without requirement, with selects that carry labels", () => {
    const out = renderToStaticMarkup(<ScenarioTable scenarios={report().scenarios} orphans={["TC-2"]} onOverride={() => undefined} />);
    expect(out).toContain("ditebak");
    expect(out).toContain("tanpa requirement");
    expect(out).toContain('aria-label="Tipe jalur TC-1"');
    expect(out).toContain('aria-label="Level TC-2"');
  });
});

describe("ScenarioTable Jira title", () => {
  it("says where a title came from, and when Jira could not give one", () => {
    const fromJira = sc("TC-J", { scenario: "Nasabah kirim data", jiraKeys: ["ABC-1"], scenarioFromJira: true });
    const keyOnly = sc("TC-K", { scenario: "ABC-2", jiraKeys: ["ABC-2"] });
    const out = renderToStaticMarkup(<ScenarioTable scenarios={[fromJira, keyOnly]} orphans={[]} onOverride={() => undefined} />);
    expect(out).toContain("Nasabah kirim data");
    expect(out).toContain("judul dari Jira ABC-1");
    expect(out).toContain("judul Jira tidak terbaca, memakai kunci");
  });
});

describe("GapPanel", () => {
  it("shows uncovered requirements, dimension warnings, positive-heavy alert and drafts", () => {
    const out = renderToStaticMarkup(<GapPanel report={report()} busy={false} onAdd={() => undefined} onRemove={() => undefined} />);
    expect(out).toContain("Requirement tanpa scenario (1)");
    expect(out).toContain("Tidak ada scenario untuk dimensi network.");
    expect(out).toContain("80.0% dari total");
    expect(out).toContain("Tambahkan ke usulan");
    expect(out).toContain("Hanya ada scenario Positive untuk: R1");
    expect(out).toContain("tidak ditulis ke Confluence");
  });
  it("does not offer a draft twice once it is saved, and lets the saved one be removed", () => {
    const r = report();
    const saved = { ...r.suggestions[0], status: "usulan" as const };
    r.savedSuggestions = [saved];
    const out = renderToStaticMarkup(<GapPanel report={r} busy={false} onAdd={() => undefined} onRemove={() => undefined} />);
    expect(out).toContain("Hapus usulan");
    expect(out).toContain("Sudah ditambahkan");
  });
  it("says so when every requirement has a scenario", () => {
    const r = report();
    r.gapReport = { ...r.gapReport, uncovered: [], positiveHeavyPct: null, dimensions: [], positiveOnlyRequirements: [] };
    r.suggestions = [];
    const out = renderToStaticMarkup(<GapPanel report={r} busy={false} onAdd={() => undefined} onRemove={() => undefined} />);
    expect(out).toContain("Semua requirement punya scenario.");
    expect(out).toContain("Tidak ada saran baru.");
  });
});

describe("CoverageAnalysis form", () => {
  it("disables Analisis and names the missing pages before anything is typed", () => {
    const out = renderToStaticMarkup(<CoverageAnalysis />);
    expect(out).toContain("Page BRD dan Page SIT Scenario belum diisi.");
    expect(out).toMatch(/<button[^>]*class="primary-button"[^>]*disabled=""[^>]*>Analisis<\/button>|<button[^>]*disabled=""[^>]*class="primary-button"[^>]*>Analisis<\/button>/);
    expect(out).toContain("Belum ada hasil");
    expect(out).toContain("Page Pengembangan (opsional)");
  });
});
