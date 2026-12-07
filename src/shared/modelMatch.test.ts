import { describe, expect, it } from "vitest";
import { isMissingModel, isModelInstalled, modelChoices, sameOllamaModel } from "./types";

describe("ollama model name matching", () => {
  it("treats x and x:latest as the same model", () => {
    expect(sameOllamaModel("embeddinggemma", "embeddinggemma:latest")).toBe(true);
    expect(sameOllamaModel("embeddinggemma:latest", "embeddinggemma")).toBe(true);
    expect(sameOllamaModel("embeddinggemma", "embeddinggemma:300m")).toBe(false);
  });

  const tags = ["nomic-embed-text:latest", "bge-m3:latest", "embeddinggemma:latest", "gemma3:4b-it-qat"];

  it("lists all 4 installed names exactly, sorted, none hidden", () => {
    const names = modelChoices(tags, "").map((c) => c.label);
    expect(names).toEqual(["bge-m3:latest", "embeddinggemma:latest", "gemma3:4b-it-qat", "nomic-embed-text:latest"]);
  });

  it("puts embedding models first in embedding selects without hiding the rest", () => {
    const names = modelChoices(tags, "", true).map((c) => c.label);
    expect(names).toHaveLength(4);
    expect(names[3]).toBe("gemma3:4b-it-qat");
  });

  it("keeps saved value as saved and flags only a truly missing name", () => {
    expect(modelChoices(tags, "embeddinggemma").find((c) => c.value === "embeddinggemma")?.label).toBe("embeddinggemma");
    expect(modelChoices(tags, "gemma3:4b-it-qat").some((c) => c.label.includes("not installed"))).toBe(false);
    expect(modelChoices(tags, "gemma")[0].label).toBe("gemma (not installed)");
    expect(isMissingModel(tags, "gemma3:4b-it-qat")).toBe(false);
    expect(isMissingModel(tags, "gemma")).toBe(true);
  });

  it("never says not installed when the list could not be read (Ollama down)", () => {
    expect(modelChoices([], "gemma")).toEqual([{ value: "gemma", label: "gemma" }]);
    expect(isMissingModel([], "gemma")).toBe(false);
  });

  it("finds an untagged saved name in the installed list", () => {
    expect(isModelInstalled(["embeddinggemma:latest"], "embeddinggemma")).toBe(true);
    expect(isModelInstalled(["bge-m3:latest"], "embeddinggemma")).toBe(false);
  });

  it("keeps the saved value exactly and marks only a truly missing model", () => {
    expect(modelChoices(["embeddinggemma:latest", "a:1"], "embeddinggemma")).toEqual([
      { value: "a:1", label: "a:1" },
      { value: "embeddinggemma", label: "embeddinggemma" },
    ]);
    expect(modelChoices(["a:1"], "gone")[0]).toEqual({ value: "gone", label: "gone (not installed)" });
    expect(modelChoices(["a:1"], "")).toEqual([{ value: "a:1", label: "a:1" }]);
  });
});
