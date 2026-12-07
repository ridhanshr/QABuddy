import { readFileSync } from "node:fs";
import path from "node:path";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import ConfluencePageView, { safeHref, safeStyle } from "./ConfluencePageView";
import { locateFields, parseStorage } from "../../../shared/confluenceStorage";
import type { QaWfField } from "../../../shared/types";

const FIX = path.resolve(__dirname, "../../../../src-tauri/tests/fixtures/templates");
const fixture = (n: string) => readFileSync(path.join(FIX, `${n}.xml`), "utf8");

const field = (o: Partial<QaWfField>): QaWfField => ({
  suggestionId: "s", fieldId: "f", label: "Field", classification: "Replaceable Content", currentValue: "", suggestedValue: "",
  finalValue: "", contextStatus: "Suggested", origin: "Extracted", reason: "", sourceReferences: [], reviewStatus: "Pending", ...o,
});

const html = (body: string, fields: QaWfField[] = [], show = true) =>
  renderToStaticMarkup(<ConfluencePageView title="Judul" body={body} fields={fields} initialShowMarks={show} />);

describe("real fixtures", () => {
  for (const n of ["tmp", "sit", "uat", "dt"]) {
    it(`renders ${n} without throwing`, () => {
      const out = html(fixture(n));
      expect(out).toContain("cpv-table");
      expect(out).not.toMatch(/<script|\son[a-z]+=|javascript:/i);
    });
  }
  it("shows jira chips, task checkboxes and macros of the templates", () => {
    const out = html(fixture("dt"));
    expect(out).toContain("cpv-jira");
    expect(out).toContain('type="checkbox"');
    expect(out).toContain("Daftar isi");
    expect(out).toContain("cpv-box-info");
  });
  it("tmp: expand, attachment image and user link", () => {
    const out = html(fixture("tmp"));
    expect(out).toContain("<details");
    expect(out).toContain("cpv-image");
    expect(out).toContain("@user");
  });
});

describe("IT Control Checklist page", () => {
  // The header row of this table is bold td cells (not th) under a full-width th banner.
  it("shows the proposal on the empty cells of the table", () => {
    const out = html(fixture("itcc"), [
      field({ fieldId: "Risk Assessment|TableCell|Type|1", label: "Type", suggestedValue: "ZZ usulan type" }),
      field({ fieldId: "Risk Assessment|TableCell|Keterangan|0", label: "Keterangan", suggestedValue: "ZZ usulan keterangan" }),
      field({ fieldId: "Risk Assessment|TableCell|Lengkap / dilakukan|2", label: "Lengkap / dilakukan", suggestedValue: "ZZ usulan lengkap" }),
    ]);
    expect(out).toContain("ZZ usulan type");
    expect(out).toContain("ZZ usulan keterangan");
    expect(out).toContain("ZZ usulan lengkap");
    expect((out.match(/class="cpv-proposal"/g) ?? []).length).toBe(3);
  });
});

describe("elements", () => {
  it("renders status, jira, links and panels", () => {
    const out = html(
      `<p><ac:structured-macro ac:name="status"><ac:parameter ac:name="colour">Green</ac:parameter><ac:parameter ac:name="title">DONE</ac:parameter></ac:structured-macro>
       <ac:structured-macro ac:name="jira"><ac:parameter ac:name="jqlQuery">project = AB</ac:parameter></ac:structured-macro>
       <ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">AB-12</ac:parameter></ac:structured-macro>
       <ac:link><ri:page ri:content-title="Halaman BRD" ri:space-key="X"/></ac:link>
       <ac:link><ri:attachment ri:filename="bukti.pdf"/></ac:link>
       <ac:link><ri:user ri:account-id="abc"/></ac:link></p>
       <ac:structured-macro ac:name="warning"><ac:rich-text-body><p>Hati-hati</p></ac:rich-text-body></ac:structured-macro>
       <ac:structured-macro ac:name="weird"/>
       <ac:structured-macro ac:name="code"><ac:plain-text-body><![CDATA[a < b]]></ac:plain-text-body></ac:structured-macro>`,
    );
    expect(out).toContain(">DONE<");
    expect(out).toContain("JQL: project = AB");
    expect(out).toContain("AB-12");
    expect(out).toContain("Halaman BRD");
    expect(out).toContain("bukti.pdf");
    expect(out).toContain("@user");
    expect(out).toContain("cpv-box-warning");
    expect(out).toContain("Makro: weird");
    expect(out).toContain("a &lt; b");
  });

  it("keeps colspan, rowspan, th scope and cell highlight", () => {
    const out = html(
      `<table><tbody><tr><th colspan="2">Head</th></tr><tr><th>Row</th><td rowspan="3" data-highlight-colour="#ffe380">x</td></tr></tbody></table>`,
    );
    expect(out).toMatch(/colspan="2"/i);
    expect(out).toMatch(/rowspan="3"/i);
    expect(out).toContain('scope="col"');
    expect(out).toContain('scope="row"');
    expect(out).toContain("background-color:#ffe380");
  });
});

describe("sanitizer", () => {
  const evil = `<p onclick="alert(1)" style="background:url(javascript:alert(1));color:red">hi</p>
    <script>alert(1)</script><iframe src="https://evil.test"></iframe><img src="https://evil.test/x.png" onerror="x()"/>
    <a href="javascript:alert(1)" onmouseover="x()">bad</a><a href=" JaVa&#x09;script:alert(2)">bad2</a><a href="https://ok.test/a?b=1&amp;c=2">good</a>
    <svg onload="x()"><text>s</text></svg><ac:image><ri:url ri:value="https://evil.test/p.png"/></ac:image>`;
  const out = html(evil);
  it("drops script, iframe, img, svg and every event attribute", () => {
    expect(out).not.toMatch(/<script|<iframe|<img|<svg|\son[a-z]+=|evil\.test|alert\(/i);
  });
  it("only http(s)/mailto links survive", () => {
    expect(out).not.toMatch(/javascript:/i);
    expect(out).toContain('href="https://ok.test/a?b=1&amp;c=2"');
    expect(safeHref("javascript:alert(1)")).toBeUndefined();
    expect(safeHref("  java\nscript:x")).toBeUndefined();
    expect(safeHref("data:text/html,x")).toBeUndefined();
    expect(safeHref("https://a.test/x")).toBe("https://a.test/x");
  });
  it("style keeps only safe colour values", () => {
    expect(safeStyle("color: red; background: url(javascript:x); width: 10px; position: fixed")).toEqual({ color: "red", width: "10px" });
    expect(safeStyle("background-color: expression(alert(1))")).toEqual({});
  });
  it("never throws on broken markup", () => {
    expect(() => html("<p><b>x</i></p><ac:structured-macro ac:name='info'><ac:rich-text-body><p>y")).not.toThrow();
    expect(() => html("<<<>>>&#xFFFFFFFF;<![CDATA[")).not.toThrow();
  });
});

describe("field overlay", () => {
  const body = `<table><tbody><tr><th>Item</th><th>Info</th></tr><tr><td>Nama</td><td>Isi lama</td></tr><tr><td>Tujuan</td><td>&nbsp;</td></tr><tr><td>Risiko</td><td>Belum</td></tr></tbody></table>`;
  const fields = [
    field({ fieldId: "A|TableCell|Info|0", label: "Nama", currentValue: "Isi lama", suggestedValue: "Isi usulan", reviewStatus: "Pending" }),
    field({ fieldId: "A|TableCell|Info|1", label: "Tujuan", currentValue: "", suggestedValue: "", contextStatus: "Missing" }),
  ];
  it("marks Suggested and Missing cells, with text", () => {
    const out = html(body, fields);
    expect(out).toContain("cpv-mark-suggested");
    expect(out).toContain("Isi usulan");
    expect(out).toContain("cpv-mark-missing");
    expect(out).toContain(">Missing</button>");
    expect(out).toContain('data-field-id="A|TableCell|Info|1"');
  });
  it("shows the clean page when marks are hidden", () => {
    const out = html(body, fields, false);
    expect(out).not.toMatch(/cpv-mark|cpv-badge|Isi usulan|data-field-id/);
    expect(out).toContain('aria-pressed="false"');
  });
  it("locates cells by label for an empty cell and by text otherwise", () => {
    const m = locateFields(parseStorage(body), fields);
    const cells = [...m.keys()].map((e) => e.name + ":" + m.get(e)!.kind);
    expect(cells).toEqual(["td:suggested", "td:missing"]);
  });
  it("page equals what publish writes: only Accepted/Edited values are applied", () => {
    // Backend body: the accepted value is already in it, the pending proposal is not.
    const published = body.replace("Isi lama", "Isi diterima");
    const accepted = field({ fieldId: "A|TableCell|Info|0", currentValue: "Isi lama", suggestedValue: "Isi diterima", finalValue: "Isi diterima", reviewStatus: "Accepted" });
    const pending = field({ fieldId: "A|TableCell|Info|2", label: "Risiko", currentValue: "Belum", suggestedValue: "Usulan risiko" });
    const out = html(published, [accepted, pending]);
    expect(out).toContain("cpv-mark-accepted");
    expect(out).toContain("Isi diterima");
    expect(out).not.toContain("Isi lama");
    const clean = html(published, [accepted, pending], false);
    expect(clean).not.toContain("Usulan risiko");
    expect(clean).toContain("Belum");
    // proposal is only an overlay, shown next to the current text
    expect(out).toContain("Usulan risiko");
    expect(out).toContain("Belum");
  });
  it("jira target marks the n-th jira macro", () => {
    const b = `<p><ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">AB-1</ac:parameter></ac:structured-macro></p><p><ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">AB-2</ac:parameter></ac:structured-macro></p>`;
    const m = locateFields(parseStorage(b), [field({ fieldId: "j", label: "Jira", suggestedValue: "AB-9", target: { kind: "jiraParam", ordinal: 1, param: "key" } })]);
    const el = [...m.keys()][0];
    expect(textOfKey(el)).toBe("AB-2");
  });
  it("anchored cell target marks the value cell after the row name, not the Link cell of another row", () => {
    const b = `<table><tbody><tr><th>Checklist</th><th>Link</th></tr><tr><td>Jira</td><td>JIRA-VAL</td></tr><tr><td>Perencanaan</td><td><ac:placeholder>&lt;Link&gt;</ac:placeholder></td></tr></tbody></table>`;
    const m = locateFields(parseStorage(b), [field({ fieldId: "p", label: "Perencanaan: Link", suggestedValue: "BRD X", target: { kind: "anchoredCell", anchor: "Perencanaan", spaceKey: "B" } })]);
    expect(m.size).toBe(1);
    expect(JSON.stringify([...m.keys()][0])).toContain("Link");
    expect(JSON.stringify([...m.keys()][0])).not.toContain("JIRA-VAL");
  });
});

function textOfKey(el: { children: unknown[] }): string {
  return JSON.stringify(el).match(/AB-\d/)![0];
}

void React;
