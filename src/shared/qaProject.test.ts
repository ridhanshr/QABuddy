import { describe, expect, it } from "vitest";
import { checkProjectCode, suggestTitle } from "./qaProject";

describe("project code", () => {
  it("trims and upper-cases", () => {
    expect(checkProjectCode("  ccpiabkka ")).toEqual({ ok: true, project: "CCPIABKKA" });
    expect(checkProjectCode("my_proj-2")).toEqual({ ok: true, project: "MY_PROJ-2" });
  });
  it("refuses blank, short, long and bad characters", () => {
    for (const bad of ["", "   ", "A", "A".repeat(41), "CC PI", "CC.PI", "CCÉ"]) {
      expect(checkProjectCode(bad).ok).toBe(false);
    }
    expect(checkProjectCode("A".repeat(40)).ok).toBe(true);
  });
  it("builds a title", () => {
    expect(suggestTitle("CDA", "tmp")).toBe("CDA - TMP");
  });
});
