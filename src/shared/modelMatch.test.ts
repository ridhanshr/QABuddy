import { describe, expect, it } from "vitest";
import { isModelInstalled, modelChoices, sameOllamaModel } from "./types";

describe("ollama model name matching", () => {
  it("treats x and x:latest as the same model", () => {
    expect(sameOllamaModel("embeddinggemma", "embeddinggemma:latest")).toBe(true);
    expect(sameOllamaModel("embeddinggemma:latest", "embeddinggemma")).toBe(true);
    expect(sameOllamaModel("embeddinggemma", "embeddinggemma:300m")).toBe(false);
  });

  it("finds an untagged saved name in the installed list", () => {
    expect(isModelInstalled(["embeddinggemma:latest"], "embeddinggemma")).toBe(true);
    expect(isModelInstalled(["bge-m3:latest"], "embeddinggemma")).toBe(false);
  });

  it("keeps the saved value exactly and marks only a truly missing model", () => {
    expect(modelChoices(["embeddinggemma:latest", "a:1"], "embeddinggemma")).toEqual([
      { value: "embeddinggemma", label: "embeddinggemma" },
      { value: "a:1", label: "a:1" },
    ]);
    expect(modelChoices(["a:1"], "gone")[0]).toEqual({ value: "gone", label: "gone (not installed)" });
    expect(modelChoices(["a:1"], "")).toEqual([{ value: "a:1", label: "a:1" }]);
  });
});
