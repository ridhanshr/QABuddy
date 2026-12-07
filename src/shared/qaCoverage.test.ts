import { describe, expect, it } from "vitest";
import { analyzeBlocker, applyOverride, applySaved, buildCsv, buildMatrixRows, csvCell, distribute, filterRows, formatPct, toCsv } from "./qaCoverage";
import type { QaCovReport, QaCovRequirement } from "./types";

const req = (id: string, o: Partial<QaCovRequirement> = {}): QaCovRequirement => ({ id, title: `Judul ${id}`, text: `Teks ${id}`, section: "fungsiDiharapkan", autoId: false, alsoIn: [], narrative: false, ...o });
const share = (count: number, pct: number | null) => ({ count, pct });

const report = (): QaCovReport => ({
  requirements: [req("R1", { alsoIn: ["kebutuhanFungsional"] }), req("R2"), req("R3", { autoId: true, narrative: true, section: "alurProsesBisnis" })],
  scenarios: [],
  links: [
    { requirementId: "R1", testCaseId: "TC-1", source: "Id", score: 1, status: "Confirmed" },
    { requirementId: "R2", testCaseId: "TC-2", source: "Similarity", score: 0.8123, status: "Suggested" },
  ],
  gaps: ["R3"],
  orphanScenarios: ["TC-9"],
  summary: {
    totalRequirements: 3, covered: 2, coveragePct: 66.7,
    bySection: [{ section: "fungsiDiharapkan", total: 2, covered: 2 }, { section: "alurProsesBisnis", total: 1, covered: 0 }, { section: "kebutuhanFungsional", total: 0, covered: 0 }],
    totalScenarios: 3, positive: share(2, 66.7), negative: share(1, 33.3), edge: share(0, 0), unit: share(0, 0), api: share(1, 33.3), ui: share(2, 66.7),
    guessedPath: 1, guessedLevel: 1, withSuggestions: 2, withSuggestionsPct: 66.7,
  },
  gapReport: {
    uncovered: [req("R3", { autoId: true })],
    dimensions: [{ dimension: "network", label: "Error jaringan / timeout", scenarioCount: 0, warning: "Tidak ada scenario untuk dimensi \"Error jaringan / timeout\"." }],
    positiveHeavyPct: 71,
    positiveOnlyRequirements: ["R1"],
  },
  suggestions: [{ key: "R3|positive", requirementId: "R3", title: "Verifikasi: =cmd", path: "positive", level: "ui", steps: ["a", "b"], expected: "ok, \"baik\"", status: "draft" }],
  savedSuggestions: [],
  notices: [],
  pages: [],
  sitPageId: "2",
});

describe("formatPct", () => {
  it("shows one decimal and a dash for no data", () => {
    expect(formatPct(66.666)).toBe("66.7%");
    expect(formatPct(0)).toBe("0.0%");
    expect(formatPct(null)).toBe("-");
  });
});

describe("matrix rows", () => {
  it("derives Confirmed, Suggested and Gap from the links", () => {
    const rows = buildMatrixRows(report());
    expect(rows.map((r) => r.status)).toEqual(["Confirmed", "Suggested", "Gap"]);
    expect(filterRows(rows, "gap").map((r) => r.requirement.id)).toEqual(["R3"]);
    expect(filterRows(rows, "confirmed")).toHaveLength(1);
    expect(filterRows(rows, "suggested")).toHaveLength(1);
    expect(filterRows(rows, "all")).toHaveLength(3);
  });
  it("is Confirmed when any link is by ID even if another is only suggested", () => {
    const r = report();
    r.links.push({ requirementId: "R2", testCaseId: "TC-3", source: "Id", score: 1, status: "Confirmed" });
    expect(buildMatrixRows(r)[1].status).toBe("Confirmed");
  });
});

describe("analyzeBlocker", () => {
  it("names the missing page and ignores Pengembangan", () => {
    expect(analyzeBlocker({ brdPage: "", sitPage: "2" })).toBe("Page BRD belum diisi.");
    expect(analyzeBlocker({ brdPage: "1", sitPage: " " })).toBe("Page SIT Scenario belum diisi.");
    expect(analyzeBlocker({ brdPage: "", sitPage: "" })).toBe("Page BRD dan Page SIT Scenario belum diisi.");
    expect(analyzeBlocker({ brdPage: "1", sitPage: "2" })).toBeNull();
  });
});

describe("csv", () => {
  it("escapes commas, quotes, new lines and formula characters", () => {
    expect(csvCell('a,"b"\nc')).toBe('"a,""b""\nc"');
    expect(csvCell("=SUM(A1)")).toBe(`"'=SUM(A1)"`);
    expect(csvCell(null)).toBe('""');
    expect(csvCell(3)).toBe('"3"');
  });
  it("starts with a BOM and joins rows with CRLF", () => {
    const out = toCsv([["a", "b"], ["c", "d"]]);
    expect(out.startsWith("\uFEFF")).toBe(true);
    expect(out.split("\r\n")).toHaveLength(2);
  });
  it("builds the matrix with an orphan row and one row per linked scenario", () => {
    const lines = buildCsv("matrix", report()).split("\r\n");
    expect(lines).toHaveLength(1 + 3 + 1);
    expect(lines[1]).toContain('"R1"');
    expect(lines[1]).toContain('"Kebutuhan Fungsional"');
    expect(lines[2]).toContain('"Kemiripan"');
    expect(lines[2]).toContain('"0.812"');
    expect(lines[4]).toContain("Scenario tanpa requirement");
  });
  it("builds summary, gaps and suggestions", () => {
    const r = report();
    const summary = buildCsv("summary", r);
    expect(summary).toContain('"2 dari 3"');
    expect(summary).toContain('"66.7%"');
    expect(buildCsv("gaps", r)).toContain("Requirement tanpa scenario");
    expect(buildCsv("gaps", r)).toContain('"71.0%"');
    const sug = buildCsv("suggestions", r);
    expect(sug).toContain('"ok, ""baik"""');
    expect(sug).toContain('"a | b"');
  });
});

describe("distribute", () => {
  it("sums to 100 and gives null for nothing", () => {
    const p = distribute([1, 1, 1]) as number[];
    expect(Math.round(p.reduce((a, b) => a + b, 0) * 10) / 10).toBe(100);
    expect(distribute([0, 0, 0])).toEqual([null, null, null]);
    expect(distribute([3, 0, 1])).toEqual([75, 0, 25]);
  });
});

describe("local updates", () => {
  const withScenarios = (): QaCovReport => {
    const r = report();
    const sc = (no: string, path: "positive" | "negative" | "edge", level: "unit" | "api" | "ui", guessed = false) => ({
      testCaseNo: no, functionName: "", scenario: "s", inputData: "", steps: "", expected: "", jiraKeys: [], scenarioFromJira: false, path, level, pathGuessed: guessed, levelGuessed: guessed, dimensions: [],
    });
    r.scenarios = [sc("A", "positive", "ui", true), sc("B", "positive", "ui"), sc("C", "negative", "api")];
    return r;
  };
  it("an override moves the scenario, clears the guess and updates both distributions", () => {
    const next = applyOverride(withScenarios(), "A", "edge", "unit");
    expect(next.scenarios[0]).toMatchObject({ path: "edge", level: "unit", pathGuessed: false, levelGuessed: false });
    expect(next.summary.edge).toEqual({ count: 1, pct: 33.3 });
    expect(next.summary.positive.count).toBe(1);
    expect(next.summary.unit.count).toBe(1);
    expect(next.summary.guessedPath).toBe(0);
    expect(next.summary.positive.count + next.summary.negative.count + next.summary.edge.count).toBe(3);
  });
  it("saving a suggestion moves it out of the drafts and counts its requirement", () => {
    const r = report();
    const draft = r.suggestions[0];
    const next = applySaved(r, [{ ...draft, status: "usulan" }]);
    expect(next.suggestions).toHaveLength(0);
    expect(next.savedSuggestions).toHaveLength(1);
    expect(next.summary.withSuggestions).toBe(3);
    expect(next.summary.covered).toBe(2);
    const back = applySaved(next, []);
    expect(back.suggestions.map((s) => s.key)).toEqual(["R3|positive"]);
    expect(back.summary.withSuggestions).toBe(2);
  });
});