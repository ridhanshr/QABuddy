import React, { useMemo, useState, useEffect, useRef } from "react";
import { useApp } from "../context/AppContext";
import type { ConfAttachment } from "../hooks/useAppState";
import type { MonitoringTestCase } from "@shared/types";

export default function DocumentationSync() {
  const {
    activeView,
    loading,
    confParseStatus,
    confParseProgress,
    syncConfluence,
    confLoading,
    confEntries,
    confSections,
    removeConfEntry,
    updateConfEntry,
    handleImagePaste,
    draggedAttachment,
    setDraggedAttachment,
    moveConfAttachment,
    moveConfAttachmentByOffset,
    updateConfAttachmentNote,
    updateConfAttachmentExpandGroup,
    removeImage,
    handleConfFileAttachment,
    handleConfFileDrop,
    addConfEntry,
    clearConfEntries,
    setConfEntries,
    config,
    setConfig,
    parseConfPageEntries,
    loadConfPageAttachments,
    confPageLoading,
    confAttachmentHydrating,
    confSyncProgress,
    confSyncSteps,
    confProgressMinimized,
    setConfProgressMinimized,
    fetchConfSteps,
    confFetchingSteps,
    saveSettings,
  } = useApp();

  const hasDeferredAttachments = useMemo(
    () => confEntries.some((entry) => (entry.screenCaptureFilenames?.length || 0) > 0 && (entry.images?.length || 0) === 0),
    [confEntries]
  );

  // ── Import Test Execution modal state ────────────────────────────────
  const [importModalOpen, setImportModalOpen] = useState(false);
  const [syncConfigOpen, setSyncConfigOpen] = useState(false);
  const [importTeKey, setImportTeKey] = useState("");
  const [importSearching, setImportSearching] = useState(false);
  const [importTcList, setImportTcList] = useState<MonitoringTestCase[]>([]);
  const [importSelected, setImportSelected] = useState<Set<string>>(new Set());
  const [importingToForm, setImportingToForm] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);

  const hasExistingEvidenceData = (entry: typeof confEntries[number]) => [
    entry.issueKey,
    entry.teJiraKey,
    entry.section,
    entry.functionName,
    entry.scenario,
    entry.inputData,
    entry.steps,
    entry.expectedResult,
    entry.images?.length ? "has-images" : "",
  ].some((value) => typeof value === "string" ? value.trim() : Boolean(value));

  const handleImportSearch = async () => {
    if (!importTeKey.trim()) return;
    setImportSearching(true);
    setImportError(null);
    setImportTcList([]);
    setImportSelected(new Set());
    try {
      const teKey = importTeKey.trim().toUpperCase();
      const tcs = await window.qaBuddy.getTestCasesByTeKey(teKey);
      tcs.sort((a, b) => {
        const rankDiff = (a.xray_rank ?? Number.MAX_SAFE_INTEGER) -
          (b.xray_rank ?? Number.MAX_SAFE_INTEGER);
        return rankDiff || a.tc_key.localeCompare(b.tc_key, undefined, { numeric: true });
      });
      if (tcs.length === 0) {
        setImportError(`Tidak ada test case ditemukan untuk TE Key: ${importTeKey.trim().toUpperCase()}`);
      } else {
        setImportTcList(tcs);
      }
    } catch (e) {
      setImportError(String(e));
    } finally {
      setImportSearching(false);
    }
  };

  const handleImportConfirm = async () => {
    if (importSelected.size === 0) return;
    setImportingToForm(true);
    setImportError(null);
    const selectedKeys = importTcList
      .filter((tc) => importSelected.has(tc.tc_key))
      .sort((a, b) => (a.xray_rank ?? Number.MAX_SAFE_INTEGER) - (b.xray_rank ?? Number.MAX_SAFE_INTEGER))
      .map((tc) => tc.tc_key);
    try {
      const normalizedImportTeKey = importTeKey.trim().toUpperCase();
      const existingTeKey = confEntries.some((entry) =>
        entry.teJiraKey?.trim().toUpperCase() === normalizedImportTeKey
      );
      const hasExistingData = confEntries.some(hasExistingEvidenceData);
      if ((hasExistingData || existingTeKey) && !window.confirm(
        existingTeKey
          ? `TE Key ${normalizedImportTeKey} sudah ada di tabel. Import ulang akan menambahkan data duplikat. Lanjutkan?`
          : `Tabel sudah berisi ${confEntries.filter(hasExistingEvidenceData).length} data. Import akan menambahkan data baru tanpa menghapus data lama. Lanjutkan?`
      )) {
        return;
      }
      const details = await window.qaBuddy.fetchTcDetailsBatch(selectedKeys);
      const detailByKey = new Map(details.map((detail) => [detail.issueKey, detail]));
      const orderedDetails = selectedKeys
        .map((key) => detailByKey.get(key))
        .filter((detail): detail is NonNullable<typeof detail> => Boolean(detail));
      const jiraBaseUrl = config?.jira?.baseUrl?.replace(/\/$/, "") ?? "";
      const hasOnlyBlankEntry = confEntries.length === 1 && !hasExistingData;
      const startNo = hasOnlyBlankEntry ? 0 : confEntries.filter(hasExistingEvidenceData).length;
      const newEntries = orderedDetails.map((d, idx) => {
        const category = (d.labels ?? []).find((l) =>
          ["TC_HAPPY", "TC_UNHAPPY", "TC_REGRESSION"].includes(l)
        ) ?? "TC_HAPPY";
        const browseUrl = jiraBaseUrl ? `${jiraBaseUrl}/browse/${d.issueKey}` : d.issueKey;
        const scenarioLines = [d.summary, browseUrl].filter((s) => s && s.trim());
        return {
          id: crypto.randomUUID(),
          section: "",
          testCaseNo: `TC${String(startNo + idx + 1).padStart(3, "0")}`,
          functionName: d.functionName ?? d.summary ?? "",
          scenario: scenarioLines.join("\n"),
          category,
          inputData: d.inputData ?? "",
          steps: d.steps ?? "",
          expectedResult: d.expectedResult ?? "",
          result: "PASS",
          images: [] as ConfAttachment[],
          issueKey: d.issueKey,
          teJiraKey: importTeKey.trim().toUpperCase(),
          isDirty: true,
        };
      });
      setConfEntries((current) => {
        const hasOnlyBlank = current.length === 1 && !hasExistingEvidenceData(current[0]);
        return hasOnlyBlank ? newEntries : [...current, ...newEntries];
      });
      setImportModalOpen(false);
      setImportTeKey("");
      setImportTcList([]);
      setImportSelected(new Set());
    } catch (e) {
      setImportError(String(e));
    } finally {
      setImportingToForm(false);
    }
  };

  // Result hanya disimpan di evidence lokal. Tidak mengubah Xray Test Execution.
  const handleSetResult = (item: { id: string }, result: string) => {
    updateConfEntry(item.id, "result", result);
  };

  const [draftSections, setDraftSections] = useState<Record<string, string>>({});
  const [collapsedSections, setCollapsedSections] = useState<Set<string>>(new Set());
  const [newSectionName, setNewSectionName] = useState("");

  const numberingNeedsFix = useMemo(
    () => confEntries.some((entry, index) => entry.testCaseNo !== `TC${String(index + 1).padStart(3, "0")}`),
    [confEntries]
  );

  const renumberTestCases = () => {
    setConfEntries((current) => current.map((entry, index) => ({
      ...entry,
      testCaseNo: `TC${String(index + 1).padStart(3, "0")}`,
      isDirty: true,
    })));
  };

  // Track which entry card the mouse is currently hovering over so the global
  // paste listener knows which entry to attach the image to. A plain div cannot
  // receive paste events unless it is focused; tracking hover is the most
  // user-friendly alternative — paste goes to whichever card the cursor is in.
  const hoveredEntryId = useRef<string | null>(null);
  const handleImagePasteRef = useRef(handleImagePaste);
  useEffect(() => { handleImagePasteRef.current = handleImagePaste; }, [handleImagePaste]);

  const syncStageMeta: Record<string, { icon: string; color: string }> = {
    fetch_page: { icon: "cloud_download", color: "var(--on-surface-variant)" },
    collect: { icon: "inventory_2", color: "var(--info)" },
    upload_images: { icon: "upload_file", color: "var(--primary)" },
    update_page: { icon: "save", color: "var(--tertiary)" },
    done: { icon: "check_circle", color: "var(--success)" },
    error: { icon: "error", color: "var(--error)" },
  };
  const syncStage = confSyncProgress?.stage ?? "";
  const syncPercent = confSyncProgress && confSyncProgress.total > 0
    ? Math.round((confSyncProgress.current / confSyncProgress.total) * 100)
    : 0;

  useEffect(() => {
    const handler = (e: ClipboardEvent) => {
      // Let text inputs/textareas handle their own paste normally.
      const target = e.target as HTMLElement;
      if (target.tagName === "INPUT" || target.tagName === "TEXTAREA") return;

      const entryId = hoveredEntryId.current;
      if (!entryId) return;

      const items = e.clipboardData?.items;
      if (!items) return;

      let hasImage = false;
      for (let i = 0; i < items.length; i++) {
        if (items[i].type.indexOf("image") !== -1) { hasImage = true; break; }
      }
      if (!hasImage) return;

      e.preventDefault();
      handleImagePasteRef.current(entryId, e as unknown as React.ClipboardEvent);
    };

    document.addEventListener("paste", handler);
    return () => document.removeEventListener("paste", handler);
  }, []);

  if (loading || activeView !== "documentation-sync") {
    return null;
  }

  function normalizeConfAttachments(attachments: ConfAttachment[], sortByOrder = false): ConfAttachment[] {
    const arr = [...attachments];
    if (sortByOrder) {
      arr.sort((a, b) => a.order - b.order);
    }
    return arr.map((attachment, index) => ({
      ...attachment,
      order: index + 1,
    }));
  }

  const groupedEntries = useMemo(() => {
    const groups: { section: string; entries: any[] }[] = [];
    const sectionMap = new Map<string, any[]>();
    for (const entry of confEntries) {
      const section = entry.section || "";
      if (!sectionMap.has(section)) sectionMap.set(section, []);
      sectionMap.get(section)!.push(entry);
    }
    for (const [section, entries] of sectionMap) {
      groups.push({ section, entries });
    }
    return groups;
  }, [confEntries]);

  const toggleSection = (section: string) => {
    setCollapsedSections((prev) => {
      const next = new Set(prev);
      if (next.has(section)) next.delete(section);
      else next.add(section);
      return next;
    });
  };

  const handleAddSection = () => {
    const name = newSectionName.trim();
    if (name) {
      addConfEntry(name);
    } else {
      addConfEntry();
    }
    setNewSectionName("");
  };

  const evidenceSummary = useMemo(() => {
    const passed = confEntries.filter((entry) => entry.result === "PASS").length;
    const failed = confEntries.filter((entry) => entry.result === "FAILED").length;
    const withEvidence = confEntries.filter((entry) => (entry.images?.length || 0) > 0 || (entry.screenCaptureFilenames?.length || 0) > 0).length;
    return { total: confEntries.length, passed, failed, withEvidence, pending: Math.max(confEntries.length - passed - failed, 0) };
  }, [confEntries]);

  const renderEntryCard = (item: any, globalIndex: number) => {
    const hasDeferredEntryImages = (item.screenCaptureFilenames?.length || 0) > 0 && (item.images?.length || 0) === 0;
    return (
      <div
        key={item.id}
        onMouseEnter={() => { hoveredEntryId.current = item.id; }}
        onMouseLeave={() => { if (hoveredEntryId.current === item.id) hoveredEntryId.current = null; }}
        style={{ padding: 24, border: '1px solid var(--outline-variant)', borderRadius: 12, background: 'var(--surface-container-lowest)' }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 20, paddingBottom: 12, borderBottom: '1px solid var(--outline-variant)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span className="material-symbols" style={{ color: 'var(--tertiary)', fontSize: 20 }}>bookmark_flag</span>
            <span style={{ fontSize: 13, fontWeight: 700, color: 'var(--tertiary)', textTransform: 'uppercase', letterSpacing: 1 }}>Entry #{globalIndex + 1}</span>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <div style={{ display: 'flex', gap: 4, alignItems: 'center' }}>
              <input type="text" placeholder="ISSUE-123" value={item.issueKey || ''} onChange={(e) => updateConfEntry(item.id, "issueKey", e.target.value)} style={{ fontFamily: 'monospace', width: 130, boxSizing: 'border-box', padding: '6px 10px', fontSize: 13, borderRadius: 8, border: '1px solid var(--outline-variant)', background: 'var(--surface-container-low)', color: 'var(--on-surface)', outline: 'none', height: 36 }} />
              <button className="icon-button" onClick={() => fetchConfSteps(item.id, item.issueKey || '')} disabled={confFetchingSteps.has(item.id)} title="Fetch dari Jira/Xray" style={{ padding: 4, fontSize: 18, lineHeight: 1 }}>
                <span className={`material-symbols ${confFetchingSteps.has(item.id) ? 'spin' : ''}`} style={{ fontSize: 18 }}>{confFetchingSteps.has(item.id) ? 'progress_activity' : 'download'}</span>
              </button>
            </div>
            {confEntries.length > 1 && (
              <button className="icon-button" onClick={() => removeConfEntry(item.id)} style={{ color: 'var(--error)', background: 'color-mix(in srgb, var(--error) 10%, transparent)', borderRadius: 8, padding: 6, display: 'flex', alignItems: 'center', justifyContent: 'center' }} title="Hapus Entry">
                <span className="material-symbols" style={{ fontSize: 18 }}>delete</span>
              </button>
            )}
          </div>
        </div>

        <div style={{ marginBottom: 16 }}>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>Section / Module</label>
            <input placeholder="e.g. Login Module, Transfer" list={`section-options-${item.id}`} value={draftSections[item.id] ?? item.section ?? ''} onChange={(e) => setDraftSections(prev => ({...prev, [item.id]: e.target.value}))} onBlur={(e) => { const v = e.target.value; updateConfEntry(item.id, "section", v); setDraftSections(prev => { const n = {...prev}; delete n[item.id]; return n; }); }} style={{ height: 40, boxSizing: 'border-box', fontSize: 13 }} />
            <datalist id={`section-options-${item.id}`}>{confSections.map((s) => <option key={s} value={s} />)}</datalist>
          </div>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: '140px 2fr 1fr 180px', gap: 20, alignItems: 'end' }}>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>No. Test Case</label>
            <input placeholder={`TC${String(globalIndex + 1).padStart(3, '0')}`} value={item.testCaseNo || `TC${String(globalIndex + 1).padStart(3, '0')}`} onChange={(e) => updateConfEntry(item.id, "testCaseNo", e.target.value)} style={{ height: 45, boxSizing: 'border-box' }} />
          </div>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>Function</label>
            <input placeholder="e.g. Limit Maintenance" value={item.functionName} onChange={(e) => updateConfEntry(item.id, "functionName", e.target.value)} style={{ height: 45, boxSizing: 'border-box' }} />
          </div>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)', display: 'inline-flex', flexDirection: 'row', alignItems: 'center', gap: 5, whiteSpace: 'nowrap', width: 'max-content' }}>Kategori {item.jiraChangedFields?.includes("category") && <span className="material-symbols" title="Akan di-update ke Jira/Xray saat sync" style={{ fontSize: 16, color: 'var(--primary)' }}>edit</span>}</label>
            <select value={item.category} onChange={(e) => updateConfEntry(item.id, "category", e.target.value)} style={{ height: 45, width: '100%', borderRadius: 8, border: '1px solid var(--outline-variant)', background: 'var(--surface-container-low)', color: 'var(--on-surface)', padding: '0 12px', fontSize: 14, boxSizing: 'border-box', outline: 'none' }}>
              <option value="TC_HAPPY">TC_HAPPY</option>
              <option value="TC_UNHAPPY">TC_UNHAPPY</option>
              <option value="TC_REGRESSION">TC_REGRESSION</option>
            </select>
          </div>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>Result</label>
            <div style={{ display: 'flex', gap: 8, height: 45, boxSizing: 'border-box' }}>
              <button onClick={() => handleSetResult(item, "PASS")} className={`result-toggle ${item.result === "PASS" ? "pass-active" : ""}`} type="button">PASS</button>
              <button onClick={() => handleSetResult(item, "FAILED")} className={`result-toggle ${item.result === "FAILED" ? "fail-active" : ""}`} type="button">FAILED</button>
            </div>
          </div>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 20, marginTop: 24 }}>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>Scenario</label>
            <textarea rows={3} placeholder="e.g. WAY4-240" value={item.scenario} onChange={(e) => updateConfEntry(item.id, "scenario", e.target.value)} style={{ boxSizing: 'border-box', minHeight: 80, resize: 'vertical' }} />
          </div>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)', display: 'inline-flex', flexDirection: 'row', alignItems: 'center', gap: 5, whiteSpace: 'nowrap', width: 'max-content' }}>Input Data {item.jiraChangedFields?.includes("inputData") && <span className="material-symbols" title="Akan di-update ke Jira/Xray saat sync" style={{ fontSize: 16, color: 'var(--primary)' }}>edit</span>}</label>
            <textarea rows={3} placeholder="e.g. Kartu block code N..." value={item.inputData} onChange={(e) => updateConfEntry(item.id, "inputData", e.target.value)} style={{ boxSizing: 'border-box', minHeight: 80, resize: 'vertical' }} />
          </div>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 20, marginTop: 24 }}>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)', display: 'inline-flex', flexDirection: 'row', alignItems: 'center', gap: 5, whiteSpace: 'nowrap', width: 'max-content' }}>Steps {item.jiraChangedFields?.includes("steps") && <span className="material-symbols" title="Akan di-update ke Jira/Xray saat sync" style={{ fontSize: 16, color: 'var(--primary)' }}>edit</span>}</label>
            <textarea rows={4} placeholder="Melakukan update credit limit contract..." value={item.steps} onChange={(e) => updateConfEntry(item.id, "steps", e.target.value)} style={{ boxSizing: 'border-box', minHeight: 100, resize: 'vertical' }} />
          </div>
          <div className="field-group">
            <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)', display: 'inline-flex', flexDirection: 'row', alignItems: 'center', gap: 5, whiteSpace: 'nowrap', width: 'max-content' }}>Expected Result {item.jiraChangedFields?.includes("expectedResult") && <span className="material-symbols" title="Akan di-update ke Jira/Xray saat sync" style={{ fontSize: 16, color: 'var(--primary)' }}>edit</span>}</label>
            <textarea rows={4} placeholder="Value Cr Limit date pada Workbench/Desktop Client sesuai..." value={item.expectedResult} onChange={(e) => updateConfEntry(item.id, "expectedResult", e.target.value)} style={{ boxSizing: 'border-box', minHeight: 100, resize: 'vertical' }} />
          </div>
        </div>

        <div className="field-group" style={{ marginTop: 24 }}>
          <label style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>Screen Capture (Paste images, drag files, or click to attach)</label>
          <p style={{ fontSize: 12, color: 'var(--on-surface-variant)', marginTop: 6, marginBottom: 10 }}>Urutan attachment disimpan eksplisit. Drag-and-drop kartu untuk mengubah urutan sebelum sync.</p>
          <div onPaste={(e) => handleImagePaste(item.id, e)} onDragOver={(e) => { e.preventDefault(); e.stopPropagation(); }} onDrop={(e) => { e.preventDefault(); e.stopPropagation(); if (e.dataTransfer.files.length > 0) handleConfFileDrop(item.id, e.dataTransfer.files); }} style={{ minHeight: 120, border: '2px dashed var(--outline-variant)', borderRadius: 12, padding: 20, display: 'flex', flexWrap: 'wrap', gap: 12, background: 'var(--surface-container-lowest)', cursor: 'text', alignItems: item.images.length === 0 && !hasDeferredEntryImages ? 'center' : 'flex-start', justifyContent: item.images.length === 0 && !hasDeferredEntryImages ? 'center' : 'flex-start', transition: 'border-color 0.2s, background 0.2s' }}>
            {item.images.length === 0 && !hasDeferredEntryImages && (
              <div style={{ width: '100%', display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', color: 'var(--on-surface-variant)', pointerEvents: 'none' }}>
                <span className="material-symbols" style={{ fontSize: 32, marginBottom: 8, color: 'var(--primary)' }}>add_photo_alternate</span>
                <p style={{ fontSize: 13, fontWeight: 500, margin: 0 }}>Paste images, drag files, or click to attach</p>
                <p style={{ fontSize: 11, color: 'var(--on-surface-variant)', marginTop: 4, opacity: 0.8 }}>Supports PNG, JPG, PDF, and document files</p>
              </div>
            )}
            {hasDeferredEntryImages && (
              <>
                {Array.from({ length: item.screenCaptureFilenames.length }).map((_, index) => (
                  <div key={`loading-${item.id}-${index}`} style={{ width: 188, minHeight: 232, borderRadius: 8, border: '1px solid var(--outline-variant)', overflow: 'hidden', background: 'var(--surface-container)', boxShadow: 'var(--shadow-sm)', display: 'flex', flexDirection: 'column' }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, padding: '6px 8px', background: 'var(--surface-container-high)', borderBottom: '1px solid var(--outline-variant)' }}>
                      <span className={`material-symbols ${confAttachmentHydrating ? 'spin' : ''}`} style={{ fontSize: 14, color: 'var(--primary)' }}>progress_activity</span>
                      <span style={{ fontSize: 11, fontWeight: 700, background: 'var(--primary)', color: 'white', borderRadius: 4, padding: '1px 6px' }}>#{index + 1}</span>
                      <span style={{ fontSize: 11, color: 'var(--on-surface-variant)' }}>Loading image...</span>
                    </div>
                    <div style={{ height: 118, background: 'linear-gradient(90deg, var(--surface-container) 25%, var(--surface-container-high) 50%, var(--surface-container) 75%)', backgroundSize: '200% 100%', animation: 'progressSlide 1.2s ease-in-out infinite' }} />
                    <div style={{ padding: '8px', display: 'flex', flexDirection: 'column', gap: 6 }}>
                      <div style={{ height: 28, borderRadius: 6, background: 'var(--surface-container-high)' }} />
                      <div style={{ height: 44, borderRadius: 6, background: 'var(--surface-container-high)' }} />
                      <div style={{ fontSize: 11, color: 'var(--on-surface-variant)', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {item.screenCaptureFilenames[index] || `Attachment ${index + 1}`}
                      </div>
                    </div>
                  </div>
                ))}
              </>
            )}
            {normalizeConfAttachments(item.images).map((img: ConfAttachment) => {
              const isImage = img.data.startsWith("data:image/");
              return (
                <div
                  key={img.id}
                  draggable
                  onDragStart={(e) => {
                    e.dataTransfer.setData("text/plain", img.id);
                    e.dataTransfer.effectAllowed = "move";
                    setDraggedAttachment({ entryId: item.id, attachmentId: img.id });
                  }}
                  onDragOver={(e) => { e.preventDefault(); if (e.dataTransfer) e.dataTransfer.dropEffect = "move"; }}
                  onDrop={(e) => { e.preventDefault(); const draggedId = draggedAttachment?.attachmentId || e.dataTransfer.getData("text/plain"); if (draggedId) moveConfAttachment(item.id, draggedId, img.id); setDraggedAttachment(null); }}
                  onDragEnd={() => setDraggedAttachment(null)}
                  style={{ position: 'relative', width: isImage ? 188 : 228, minHeight: isImage ? 232 : 168, borderRadius: 8, border: draggedAttachment?.attachmentId === img.id ? '1px solid var(--primary)' : '1px solid var(--outline-variant)', display: 'flex', alignItems: 'stretch', padding: 0, overflow: 'hidden', background: 'var(--surface-container)', boxShadow: 'var(--shadow-sm)', flexDirection: 'column', cursor: 'grab' }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 4, padding: '6px 8px', background: 'var(--surface-container-high)', cursor: 'grab', borderBottom: '1px solid var(--outline-variant)' }}>
                    <span className="material-symbols" style={{ fontSize: 14, color: 'var(--on-surface-variant)', cursor: 'grab' }}>drag_indicator</span>
                    <span style={{ fontSize: 11, fontWeight: 700, background: 'var(--primary)', color: 'white', borderRadius: 4, padding: '1px 6px' }}>#{img.order}</span>
                    <div style={{ flex: 1 }} />
                    <button onMouseDown={(e) => e.stopPropagation()} onDragStart={(e) => e.preventDefault()} onClick={(e) => { e.preventDefault(); e.stopPropagation(); moveConfAttachmentByOffset(item.id, img.id, -1); }} disabled={img.order === 1} style={{ background: 'rgba(0,0,0,0.6)', color: 'white', border: 'none', borderRadius: 999, width: 24, height: 24, cursor: img.order === 1 ? 'not-allowed' : 'pointer', display: 'flex', alignItems: 'center', justifyContent: 'center', opacity: img.order === 1 ? 0.45 : 1 }} type="button" title="Geser ke atas">
                      <span className="material-symbols" style={{ fontSize: 14 }}>keyboard_arrow_up</span>
                    </button>
                    <button onMouseDown={(e) => e.stopPropagation()} onDragStart={(e) => e.preventDefault()} onClick={(e) => { e.preventDefault(); e.stopPropagation(); moveConfAttachmentByOffset(item.id, img.id, 1); }} disabled={img.order === item.images.length} style={{ background: 'rgba(0,0,0,0.6)', color: 'white', border: 'none', borderRadius: 999, width: 24, height: 24, cursor: img.order === item.images.length ? 'not-allowed' : 'pointer', display: 'flex', alignItems: 'center', justifyContent: 'center', opacity: img.order === item.images.length ? 0.45 : 1 }} type="button" title="Geser ke bawah">
                      <span className="material-symbols" style={{ fontSize: 14 }}>keyboard_arrow_down</span>
                    </button>
                  </div>
                  <div style={{ padding: '6px 8px 4px', display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <input
                      type="text"
                      value={img.expandGroup || ""}
                      onChange={(e) => updateConfAttachmentExpandGroup(item.id, img.id, e.target.value)}
                      onMouseDown={(e) => e.stopPropagation()}
                      placeholder="Nama expand (kosong = 1 expand)"
                      style={{ width: '100%', boxSizing: 'border-box', fontSize: 11, borderRadius: 6, border: '1px solid var(--outline-variant)', background: 'var(--surface-container-high)', color: 'var(--on-surface)', padding: '4px 8px', height: 28 }}
                    />
                    <textarea value={img.note || ""} onChange={(e) => updateConfAttachmentNote(item.id, img.id, e.target.value)} onMouseDown={(e) => e.stopPropagation()} placeholder="Label / catatan di atas gambar" rows={2} style={{ width: '100%', resize: 'vertical', minHeight: 44, boxSizing: 'border-box', fontSize: 12, borderRadius: 6, border: '1px solid var(--outline-variant)', background: 'var(--surface)', color: 'var(--on-surface)', padding: '6px 8px' }} />
                  </div>
                  {isImage ? (
                    <>
                      <img src={img.data} draggable={false} style={{ width: '100%', height: 118, objectFit: 'cover', flexShrink: 0 }} />
                      <div style={{ width: '100%', padding: '6px 8px', background: 'rgba(0,0,0,0.72)', color: 'white', fontSize: 11, lineHeight: 1.3, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{img.name}</div>
                    </>
                  ) : (
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, width: '100%', padding: '12px 12px 10px' }}>
                      <span className="material-symbols" style={{ fontSize: 24, color: 'var(--primary)' }}>description</span>
                      <span style={{ fontSize: 12, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>{img.name}</span>
                    </div>
                  )}
                  <button onMouseDown={(e) => e.stopPropagation()} onDragStart={(e) => e.preventDefault()} onClick={(e) => { e.preventDefault(); e.stopPropagation(); removeImage(item.id, img.id); }} style={{ position: 'absolute', top: 4, right: 4, background: 'rgba(0,0,0,0.6)', color: 'white', border: 'none', borderRadius: '50%', width: 24, height: 24, cursor: 'pointer', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1 }} type="button">
                    <span className="material-symbols" style={{ fontSize: 14 }}>close</span>
                  </button>
                </div>
              );
            })}
            <button onClick={() => handleConfFileAttachment(item.id)} style={{ height: 36, padding: '0 14px', borderRadius: 8, border: '1px solid var(--outline-variant)', background: 'var(--surface)', cursor: 'pointer', display: 'flex', alignItems: 'center', gap: 6, fontSize: 13, fontWeight: 500, color: 'var(--on-surface)', boxShadow: 'var(--shadow-xs)', alignSelf: 'center' }} type="button">
              <span className="material-symbols" style={{ fontSize: 16, color: 'var(--primary)' }}>attachment</span>
              Tambah File
            </button>
          </div>
        </div>
      </div>
    );
  };

  return (
    <>
    <section style={{ maxWidth: 1000, margin: "0 auto", paddingBottom: 100 }}>
       <div style={{ marginBottom: 24 }}>
         {confParseProgress && (
          <div style={{ marginTop: 16, padding: "12px 16px", borderRadius: 12, border: `1px solid ${confParseProgress.stage === "error" ? "var(--error)" : "var(--outline-variant)"}`, background: confParseProgress.stage === "error" ? "color-mix(in srgb, var(--error) 8%, var(--surface))" : "var(--surface-container-low)", color: "var(--on-surface)", display: "flex", flexDirection: "column", gap: 6 }}>
            <div style={{ display: "flex", justifyContent: "space-between", gap: 12, alignItems: "center" }}>
              <div style={{ fontSize: 13, fontWeight: 700 }}>{confParseProgress.message}</div>
              <div style={{ fontSize: 12, color: "var(--on-surface-variant)" }}>
                {confParseProgress.total > 0 ? `${confParseProgress.current} / ${confParseProgress.total}` : "—"}
              </div>
            </div>
            {confParseProgress.detail && (
              <div style={{ fontSize: 12, color: "var(--on-surface-variant)", lineHeight: 1.5 }}>
                {confParseProgress.detail}
              </div>
            )}
          </div>
        )}

        {confParseStatus && (
          <div style={{ marginTop: 16, padding: "12px 16px", borderRadius: 12, border: `1px solid ${confParseStatus.contentLoaded ? "var(--outline-variant)" : "var(--error)"}`, background: confParseStatus.contentLoaded ? "var(--surface-container-low)" : "color-mix(in srgb, var(--error) 8%, var(--surface))", color: "var(--on-surface)", display: "flex", flexDirection: "column", gap: 4 }}>
            <div style={{ fontSize: 13, fontWeight: 700 }}>{confParseStatus.contentLoaded ? `Page ${confParseStatus.pageId} berhasil dibaca${confParseStatus.pageTitle ? `: ${confParseStatus.pageTitle}` : ""}` : `Page ${confParseStatus.pageId} tidak terambil`}</div>
            <div style={{ fontSize: 12, color: "var(--on-surface-variant)", lineHeight: 1.5 }}>{confParseStatus.contentLoaded ? `${confParseStatus.entries.length} entry terdeteksi dari page ini${confParseStatus.jiraServerId ? `, Jira Server ID: ${confParseStatus.jiraServerId}` : ""}.` : `Content tidak bisa diambil${confParseStatus.error ? `, error: ${confParseStatus.error}` : ""}.`}</div>
            {confParseStatus.contentLoaded && hasDeferredAttachments && !confAttachmentHydrating && (
              <div style={{ marginTop: 8 }}>
                <button className="secondary-button" onClick={() => void loadConfPageAttachments()} disabled={confPageLoading} type="button" style={{ padding: "6px 12px", borderRadius: 8, fontSize: 12 }}>
                  <span className="material-symbols" style={{ fontSize: 16, marginRight: 6 }}>imagesmode</span>
                  {confPageLoading ? "Loading..." : "Load Existing Attachments"}
                </button>
              </div>
            )}
          </div>
        )}
      </div>

       <div
         className="card"
        style={{
          padding: "14px 20px",
           marginBottom: 24,
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 16,
        }}
      >
           <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
          <span className="material-symbols" style={{ fontSize: 20, color: config.confluence.targetPageId ? "var(--success)" : "var(--on-surface-variant)" }}>
            {config.confluence.targetPageId ? "check_circle" : "tune"}
          </span>
          <div style={{ minWidth: 0 }}>
             <div style={{ fontSize: 11, fontWeight: 700, letterSpacing: 1, color: "var(--on-surface-variant)" }}>DESTINATION</div>
             <div style={{ fontSize: 13.5, fontWeight: 650 }}>Confluence Sync Configuration</div>
            <div style={{ fontSize: 12, color: "var(--on-surface-variant)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
              {config.confluence.targetPageId
                ? `Target Page ID: ${config.confluence.targetPageId}${config.confluence.jiraServerId ? ` · Server ID: ${config.confluence.jiraServerId}` : ""}`
                : "Belum ada Target Page ID — atur lewat Configure."}
            </div>
          </div>
        </div>
        <button
          className="secondary-button"
          onClick={() => setSyncConfigOpen(true)}
          type="button"
          style={{ flexShrink: 0, padding: "7px 14px", fontSize: 13 }}
          title="Buka Confluence Sync Configuration"
        >
          <span className="material-symbols" style={{ fontSize: 18 }}>settings</span>
          Configure
        </button>
      </div>

       <>
         {/* <div className="evidence-summary" aria-label="Evidence summary"> */}
           {/* <div><strong>{evidenceSummary.total}</strong><span>Total entries</span></div> */}
           {/* <div><strong className="summary-success">{evidenceSummary.passed}</strong><span>Passed</span></div> */}
           {/* <div><strong className="summary-danger">{evidenceSummary.failed}</strong><span>Failed</span></div> */}
           {/* <div><strong className="summary-accent">{evidenceSummary.withEvidence}</strong><span>With capture</span></div> */}
            {/* <div className="summary-note" title="Entry dengan hasil selain PASS atau FAILED, termasuk entry baru yang belum diperiksa."><span className="material-symbols">info</span><span>{evidenceSummary.pending} perlu hasil</span></div> */}
         {/* </div> */}
         <div className="page-header evidence-toolbar" style={{ marginBottom: 24, display: 'flex', justifyContent: 'space-between', alignItems: 'flex-end' }}>
            <div>
              <h4 style={{ margin: 0 }}>Evidence entries {numberingNeedsFix && <button className="icon-button" onClick={renumberTestCases} type="button" title="Nomor Test Case tidak urut. Klik untuk merapikan nomor." aria-label="Rapikan nomor Test Case" style={{ color: 'var(--warning)', background: 'color-mix(in srgb, var(--warning) 12%, transparent)', borderRadius: 8, padding: 4 }}><span className="material-symbols" style={{ fontSize: 18 }}>warning</span></button>}</h4>
              <p style={{ margin: '5px 0 0', fontSize: 12, color: 'var(--on-surface-variant)' }}>Susun evidence berdasarkan module dan status eksekusi.</p>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button
                className="secondary-button"
                onClick={() => {
                  setImportModalOpen(true);
                  setImportTeKey("");
                  setImportTcList([]);
                  setImportSelected(new Set());
                  setImportError(null);
                }}
                disabled={confLoading}
                style={{ padding: '4px 12px', height: '32px', borderRadius: 6, fontSize: 13 }}
                title="Import test cases dari Test Execution"
              >
                <span className="material-symbols" style={{ fontSize: 18 }}>download</span>
                Import Test Execution
              </button>
              <button
                className="secondary-button"
                onClick={() => {
                  if (window.confirm(`Hapus semua ${confEntries.length} entry dari tabel? Config (Target Page ID & Jira Server ID) tetap tersimpan.`)) {
                    void clearConfEntries();
                  }
                }}
                disabled={confLoading || confEntries.length === 0}
                style={{ padding: '4px 12px', height: '32px', borderRadius: 6, fontSize: 13, color: 'var(--error)', borderColor: 'var(--error)' }}
                title="Hapus semua entry"
              >
                <span className="material-symbols" style={{ fontSize: 18 }}>delete_sweep</span>
                Clear All
              </button>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 32 }}>
            {groupedEntries.map(({ section, entries }) => {
              const isCollapsed = collapsedSections.has(section);
              return (
                <div key={section || '__uncategorized__'} className="card" style={{ border: '1px solid var(--outline-variant)', borderRadius: 16, background: 'var(--surface)', overflow: 'hidden' }}>
                   <div onClick={() => toggleSection(section)} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: '16px 24px', cursor: 'pointer', background: 'var(--surface-container-low)', borderBottom: isCollapsed ? 'none' : '1px solid var(--outline-variant)', transition: 'background 0.2s' }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                      <span className="material-symbols" style={{ fontSize: 20, color: 'var(--primary)', transform: isCollapsed ? 'rotate(-90deg)' : 'rotate(0deg)', transition: 'transform 0.2s' }}>expand_more</span>
                       <span style={{ fontSize: 15, fontWeight: 700, color: 'var(--on-surface)' }}>{section || 'Uncategorized'}</span>
                      <span style={{ fontSize: 12, color: 'var(--on-surface-variant)', background: 'var(--surface-container-highest)', padding: '2px 8px', borderRadius: 10 }}>{entries.length} {entries.length === 1 ? 'entry' : 'entries'}</span>
                    </div>
                  </div>
                  {!isCollapsed && (
                    <div style={{ padding: 24, display: 'flex', flexDirection: 'column', gap: 24 }}>
                      {entries.map((item) => {
                        const globalIndex = confEntries.findIndex((e) => e.id === item.id);
                        return renderEntryCard(item, globalIndex);
                      })}
                      <button onClick={() => addConfEntry(section)} style={{ border: '1px dashed var(--outline-variant)', background: 'var(--surface-container-lowest)', height: 44, borderRadius: 8, fontSize: 13 }} className="secondary-button">
                        <span className="material-symbols" style={{ fontSize: 18 }}>add_circle</span>
                        Add Entry to {section || 'Uncategorized'}
                      </button>
                    </div>
                  )}
                </div>
              );
            })}

            <div className="card" style={{ padding: 20, border: '1px dashed var(--outline-variant)', background: 'var(--surface-container-low)', borderRadius: 12 }}>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <span className="material-symbols" style={{ fontSize: 20, color: 'var(--primary)' }}>create_new_folder</span>
                <input placeholder="New section name (optional)" value={newSectionName} onChange={(e) => setNewSectionName(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') handleAddSection(); }} style={{ flex: 1, height: 40, boxSizing: 'border-box', fontSize: 13 }} />
                <button className="primary-button" onClick={handleAddSection} style={{ padding: '8px 16px', borderRadius: 8, fontSize: 13, height: 40 }}>
                  <span className="material-symbols" style={{ fontSize: 18 }}>add</span>
                  Add Section
                </button>
              </div>
              <p style={{ fontSize: 12, color: 'var(--on-surface-variant)', marginTop: 8, marginBottom: 0 }}>Kosongkan nama section untuk menambah entry tanpa grouping.</p>
            </div>

              <div className="evidence-sync-sticky">
                <button className="primary-button evidence-sync-cta" onClick={() => void syncConfluence()} disabled={confLoading} style={{ padding: '10px 20px', borderRadius: 8, fontSize: 14 }}>
               <span className="material-symbols" style={{ fontSize: 20 }}>{confLoading ? 'progress_activity' : 'cloud_upload'}</span>
               {confLoading ? 'Syncing...' : 'Sync to Confluence'}
                </button>
              </div>
          </div>
        </>
    </section>

      {/* ── Live sync progress sidebar ──────────────────────────────── */}
      {confSyncProgress && (
        <div style={{ position: "fixed", right: 24, bottom: 24, width: confProgressMinimized ? 210 : 340, maxHeight: "calc(100vh - 120px)", display: "flex", flexDirection: "column", zIndex: 900, background: "var(--surface-container-lowest)", border: `1px solid ${confSyncProgress.stage === "error" ? "var(--error)" : "var(--outline-variant)"}`, borderRadius: 14, boxShadow: "0 12px 40px rgba(0,0,0,0.22)", overflow: "hidden" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 10, padding: "14px 16px 10px" }}>
             <button type="button" className="icon-button" onClick={() => setConfProgressMinimized((value) => !value)} title={confProgressMinimized ? "Expand progress" : "Minimize progress"} aria-label={confProgressMinimized ? "Expand progress" : "Minimize progress"}><span className="material-symbols" style={{ fontSize: 17 }}>{confProgressMinimized ? "open_in_full" : "remove"}</span></button>
            <span className="material-symbols" style={{ fontSize: 20, color: (syncStageMeta[syncStage]?.color) ?? "var(--primary)", ...(syncStage === "upload_images" || syncStage === "fetch_page" || syncStage === "update_page" ? { animation: "spin 1.2s linear infinite" } : {}) }}>
              {syncStageMeta[syncStage]?.icon ?? "cloud_upload"}
            </span>
            <div style={{ flex: 1, minWidth: 0 }}>
              <div style={{ fontSize: 13.5, fontWeight: 700 }}>Sync ke Confluence</div>
              <div style={{ fontSize: 11, color: "var(--on-surface-variant)" }}>
                {confSyncProgress.total > 0 ? `${confSyncProgress.current} / ${confSyncProgress.total}` : "Menyiapkan..."}{syncStage === "done" ? " — selesai" : ""}
              </div>
            </div>
            <span style={{ fontSize: 12, fontWeight: 700, color: "var(--primary)", fontFamily: "var(--font-mono)" }}>{syncPercent}%</span>
          </div>
          <div style={{ height: 6, margin: "0 16px", borderRadius: 999, background: "var(--surface-container-high)", overflow: "hidden" }}>
            <div style={{ width: `${syncPercent}%`, height: "100%", borderRadius: 999, background: confSyncProgress.stage === "error" ? "var(--error)" : confSyncProgress.stage === "done" ? "var(--success)" : "var(--primary)", transition: "width 0.25s ease" }} />
          </div>
          <div style={{ padding: "10px 16px 14px", display: "flex", flexDirection: "column", gap: 6, minHeight: 0 }}>
            <div style={{ fontSize: 12.5, fontWeight: 600, color: confSyncProgress.stage === "error" ? "var(--error)" : "var(--on-surface)", display: "flex", alignItems: "center", gap: 6 }}>
              {confSyncProgress.detail && confSyncProgress.stage === "upload_images" && <span className="material-symbols" style={{ fontSize: 14, color: "var(--error)" }}>error</span>}
              {confSyncProgress.message}
            </div>
            {confSyncSteps.length > 0 && (
              <div style={{ maxHeight: 200, overflowY: "auto", display: "flex", flexDirection: "column", gap: 2 }}>
                {confSyncSteps.map((step, i) => {
                  const failed = step.includes("(GAGAL)");
                  return (
                    <div key={`${i}-${step}`} style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: failed ? "var(--error)" : "var(--on-surface-variant)", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", display: "flex", alignItems: "center", gap: 4 }}>
                      <span className="material-symbols" style={{ fontSize: 12, color: failed ? "var(--error)" : "var(--success)" }}>{failed ? "cancel" : "check"}</span>
                      {step}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}

      {/* ── Confluence Sync Configuration Modal ─────────────────────── */}
      {syncConfigOpen && (
        <div
          className="dialog-overlay"
          onClick={(e) => { if (e.target === e.currentTarget) setSyncConfigOpen(false); }}
        >
          <div className="dialog" style={{ maxWidth: 560, width: "100%" }} role="dialog" aria-modal="true">
            <div className="dialog-header">
              <div className="dialog-header-info">
                <h3 className="dialog-title">Confluence Sync Configuration</h3>
                <p className="dialog-subtitle">Tentukan halaman Confluence target untuk sync test evidence.</p>
              </div>
              <div className="dialog-header-actions">
                <button type="button" className="icon-button" onClick={() => setSyncConfigOpen(false)} title="Tutup">
                  <span className="material-symbols" style={{ fontSize: 18 }}>close</span>
                </button>
              </div>
            </div>
            <div className="dialog-body">
              <div className="field-group">
                <label>Target Page ID</label>
                <div style={{ display: "flex", gap: 8 }}>
                  <input
                    placeholder="e.g. 123456789"
                    value={config.confluence.targetPageId}
                    onChange={(e) => setConfig({ ...config, confluence: { ...config.confluence, targetPageId: e.target.value.replace(/\D/g, "") } })}
                    onKeyDown={(e) => { if (e.key === "Enter") void parseConfPageEntries(); }}
                    inputMode="numeric"
                    style={{ flex: 1, fontFamily: "var(--font-mono)" }}
                  />
                  <button
                    className="secondary-button"
                    onClick={() => void parseConfPageEntries()}
                    disabled={confPageLoading || !config.confluence.targetPageId.trim()}
                    type="button"
                    style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                  >
                    <span className="material-symbols" style={{ fontSize: 18 }}>{confPageLoading ? "progress_activity spin" : "table_rows"}</span>
                    {confPageLoading ? "Loading..." : "Parse Entries from Page"}
                  </button>
                </div>
                <p style={{ fontSize: 12, color: "var(--on-surface-variant)" }}>
                  Masukkan ID halaman Confluence tempat template tabel berada. Klik "Parse Entries from Page" untuk mengambil dan menyunting tabel yang ada secara instan.
                </p>
              </div>

              <div className="field-group">
                <label>Jira Server ID</label>
                <div style={{ display: "flex", gap: 8 }}>
                  <input
                    placeholder="Terisi otomatis setelah parse — atau isi manual"
                    value={config.confluence.jiraServerId ?? ""}
                    onChange={(e) => setConfig({ ...config, confluence: { ...config.confluence, jiraServerId: e.target.value.trim() } })}
                    style={{ flex: 1, fontFamily: "var(--font-mono)" }}
                  />
                  {(config.confluence.jiraServerId ?? "").trim() ? (
                    <button
                      type="button"
                      className="icon-button"
                      title="Hapus Jira Server ID"
                      onClick={() => setConfig({ ...config, confluence: { ...config.confluence, jiraServerId: "" } })}
                    >
                      <span className="material-symbols" style={{ fontSize: 18 }}>backspace</span>
                    </button>
                  ) : null}
                </div>
                <p style={{ fontSize: 12, color: "var(--on-surface-variant)" }}>
                  Diperlukan untuk membuat link halaman evidence yang berisi table ticker. Otomatis terdeteksi saat parse page; isi manual jika link salah generate.
                </p>
              </div>

              {confParseStatus?.contentLoaded && confParseStatus.jiraServerId && (
                <div
                  style={{
                    padding: "10px 12px",
                    borderRadius: 10,
                    border: "1px solid color-mix(in srgb, var(--info) 30%, transparent)",
                    background: "var(--info-container)",
                    color: "var(--on-info-container)",
                    fontSize: 12.5,
                    display: "flex", alignItems: "center", gap: 8,
                  }}
                >
                  <span className="material-symbols" style={{ fontSize: 16 }}>fingerprint</span>
                  Jira Server ID terdeteksi: <strong style={{ fontFamily: "var(--font-mono)" }}>{confParseStatus.jiraServerId}</strong>
                  {confParseStatus.jiraServerId !== (config.confluence.jiraServerId ?? "") ? " — tersimpan saat Save" : ""}
                </div>
              )}

              {confParseStatus && (
                <div
                  style={{
                    padding: "10px 12px",
                    borderRadius: 10,
                    border: `1px solid ${confParseStatus.contentLoaded ? "color-mix(in srgb, var(--success) 30%, transparent)" : "color-mix(in srgb, var(--error) 30%, transparent)"}`,
                    background: confParseStatus.contentLoaded ? "var(--success-container)" : "var(--error-container)",
                    color: confParseStatus.contentLoaded ? "var(--success)" : "var(--error)",
                    fontSize: 12.5,
                  }}
                >
                  {confParseStatus.contentLoaded
                    ? `Page ${confParseStatus.pageId} berhasil dibaca${confParseStatus.pageTitle ? `: ${confParseStatus.pageTitle}` : ""} — ${confParseStatus.entries.length} entry terdeteksi.`
                    : `Page ${confParseStatus.pageId} tidak terambil${confParseStatus.error ? `, error: ${confParseStatus.error}` : ""}.`}
                </div>
              )}
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, padding: "0 24px 20px", flexShrink: 0 }}>
              <button
                type="button"
                className="secondary-button"
                onClick={() => setSyncConfigOpen(false)}
              >
                Batal
              </button>
              <button
                type="button"
                className="primary-button"
                onClick={async () => {
                  await saveSettings();
                  setSyncConfigOpen(false);
                }}
              >
                <span className="material-symbols" style={{ fontSize: 18 }}>save</span>
                Save
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ── Import Test Execution Modal ─────────────────────────────── */}
      {importModalOpen && (
        <div
          style={{
            position: 'fixed', inset: 0, zIndex: 1000,
            background: 'rgba(0,0,0,0.5)',
            display: 'flex', alignItems: 'center', justifyContent: 'center',
          }}
          onClick={(e) => { if (e.target === e.currentTarget) setImportModalOpen(false); }}
        >
          <div style={{
            background: 'var(--surface)',
            borderRadius: 16,
            padding: 28,
            width: '90%',
            maxWidth: 620,
            maxHeight: '80vh',
            overflow: 'hidden',
            display: 'flex',
            flexDirection: 'column',
            gap: 16,
            boxShadow: '0 8px 32px rgba(0,0,0,0.3)',
          }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <h3 style={{ margin: 0, fontSize: 17, color: 'var(--on-surface)' }}>Import Test Execution</h3>
              <button onClick={() => setImportModalOpen(false)} style={{ background: 'none', border: 'none', cursor: 'pointer', color: 'var(--on-surface-variant)' }}>
                <span className="material-symbols" style={{ fontSize: 22 }}>close</span>
              </button>
            </div>

            {/* TE Key search */}
            <div style={{ display: 'flex', gap: 8 }}>
              <input
                type="text"
                value={importTeKey}
                onChange={(e) => setImportTeKey(e.target.value)}
                onKeyDown={(e) => { if (e.key === 'Enter') void handleImportSearch(); }}
                placeholder="Masukkan TE Key"
                style={{
                  flex: 1, padding: '8px 12px', borderRadius: 8,
                  border: '1px solid var(--outline)', background: 'var(--surface-container)',
                  color: 'var(--on-surface)', fontSize: 14,
                }}
              />
              <button
                className="primary-button"
                onClick={() => void handleImportSearch()}
                disabled={importSearching || !importTeKey.trim()}
                style={{ padding: '8px 16px', borderRadius: 8, fontSize: 14, display: 'flex', alignItems: 'center', gap: 6 }}
              >
                <span className="material-symbols" style={{ fontSize: 18 }}>
                  {importSearching ? 'progress_activity' : 'search'}
                </span>
                {importSearching ? 'Mencari...' : 'Search'}
              </button>
            </div>

            {importError && (
              <div style={{ color: 'var(--error)', fontSize: 13, padding: '8px 12px', background: 'var(--error-container)', borderRadius: 8 }}>
                {importError}
              </div>
            )}

            {/* TC list */}
            {importTcList.length > 0 && (
              <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', border: '1px solid var(--outline-variant)', borderRadius: 10 }}>
                {/* Select all header */}
                <div style={{ display: 'flex', alignItems: 'center', padding: '10px 14px', borderBottom: '1px solid var(--outline-variant)', background: 'var(--surface-container-low)' }}>
                  <span style={{ flex: 1, fontSize: 13, fontWeight: 600, color: 'var(--on-surface-variant)' }}>
                    Pilih Semua ({importTcList.length} test case)
                  </span>
                  <input
                    type="checkbox"
                    checked={importSelected.size === importTcList.length}
                    onChange={(e) => {
                      if (e.target.checked) {
                        setImportSelected(new Set(importTcList.map(t => t.tc_key)));
                      } else {
                        setImportSelected(new Set());
                      }
                    }}
                    style={{ accentColor: 'var(--primary)', flexShrink: 0 }}
                  />
                </div>
                {importTcList.map((tc) => (
                  <label
                    key={tc.tc_key}
                    style={{
                      display: 'flex', alignItems: 'flex-start', gap: 10,
                      padding: '10px 14px', cursor: 'pointer',
                      borderBottom: '1px solid var(--outline-variant)',
                      background: importSelected.has(tc.tc_key) ? 'var(--primary-container)' : 'transparent',
                      transition: 'background 0.15s',
                    }}
                  >
                    <div style={{ flex: 1 }}>
                      <div style={{ fontSize: 13, fontWeight: 600, color: 'var(--on-surface)' }}>{tc.xray_rank != null ? `${tc.xray_rank}. ` : ""}{tc.tc_key}</div>
                      {tc.title && <div style={{ fontSize: 12, color: 'var(--on-surface-variant)', marginTop: 2 }}>{tc.title}</div>}
                    </div>
                    <input
                      type="checkbox"
                      checked={importSelected.has(tc.tc_key)}
                      onChange={(e) => {
                        setImportSelected((prev) => {
                          const next = new Set(prev);
                          if (e.target.checked) next.add(tc.tc_key);
                          else next.delete(tc.tc_key);
                          return next;
                        });
                      }}
                      style={{ accentColor: 'var(--primary)', marginTop: 2, flexShrink: 0 }}
                    />
                  </label>
                ))}
              </div>
            )}

            {/* Footer */}
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
              <button
                className="secondary-button"
                onClick={() => setImportModalOpen(false)}
                style={{ padding: '8px 16px', borderRadius: 8, fontSize: 14 }}
              >
                Batal
              </button>
              <button
                className="primary-button"
                onClick={() => void handleImportConfirm()}
                disabled={importSelected.size === 0 || importingToForm}
                style={{ padding: '8px 16px', borderRadius: 8, fontSize: 14, display: 'flex', alignItems: 'center', gap: 6 }}
              >
                <span className="material-symbols" style={{ fontSize: 18 }}>
                  {importingToForm ? 'progress_activity' : 'download'}
                </span>
                {importingToForm ? 'Mengambil data dari Jira...' : `Import (${importSelected.size} TC)`}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
