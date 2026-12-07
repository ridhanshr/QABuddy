import React, { useState } from "react";
import DocumentationReview from "./DocumentationReview";
import QaDocumentAssistant, { type QaSection } from "./QaDocumentAssistant";
import CoverageAnalysis from "./CoverageAnalysis";

/**
 * Satu menu "QA Documentation": gabungan QA Document Review (review halaman Confluence, read-only)
 * dan QA Document Assistant (generate draft, review, coverage, versi/audit, publish).
 * Hub hanya mengatur langkah. Semua logika dan command backend tetap di dua layar asal.
 * Assistant dipasang satu kali supaya project, dokumen, dan hasil tidak hilang saat pindah langkah.
 */

const STEPS: { key: QaSection; label: string; hint: string }[] = [
  { key: "generate", label: "Generate draft", hint: "Pilih project dan dokumen, buat draft, lalu terima atau edit usulan per field." },
  { key: "review", label: "Review", hint: "Pilih sumber review: halaman Confluence (read-only) atau dokumen terdaftar (review dan approval)." },
  { key: "coverage", label: "Coverage", hint: "Analisis scenario di page SIT Scenario terhadap requirement dari page BRD: ringkasan metrik, traceability matrix, dan celah." },
  { key: "history", label: "Versi / Audit", hint: "Telusuri versi dokumen dan jejak audit semua aksi." },
  { key: "publish", label: "Publish", hint: "Atur tujuan, konfirmasi, dan publikasikan ke Confluence." },
];

type ReviewMode = "confluence" | "registered";
const REVIEW_MODES: { key: ReviewMode; label: string; hint: string }[] = [
  { key: "confluence", label: "Halaman Confluence", hint: "Read-only. Skor, temuan, rekonsiliasi Jira." },
  { key: "registered", label: "Dokumen terdaftar", hint: "Jalankan review, kirim untuk approval." },
];

export default function QaDocumentationHub({ user }: { user: string }) {
  const [step, setStep] = useState<QaSection>("generate");
  const [reviewMode, setReviewMode] = useState<ReviewMode>("confluence");
  const index = STEPS.findIndex((s) => s.key === step);
  const current = STEPS[index];
  const next = STEPS[index + 1];
  const prev = STEPS[index - 1];

  // Panah kiri/kanan pindah tab; Home/End ke ujung. Fokus ikut tab aktif.
  const onTabKey = (e: React.KeyboardEvent) => {
    const to = e.key === "ArrowRight" ? index + 1 : e.key === "ArrowLeft" ? index - 1 : e.key === "Home" ? 0 : e.key === "End" ? STEPS.length - 1 : -1;
    if (to < 0) return;
    e.preventDefault();
    const target = STEPS[(to + STEPS.length) % STEPS.length];
    setStep(target.key);
    document.getElementById(`qadoc-tab-${target.key}`)?.focus();
  };

  return (
    <section className="qadoc" aria-label="QA Documentation">
      <div className="qadoc-steps" role="tablist" aria-label="Langkah QA Documentation" onKeyDown={onTabKey}>
        {STEPS.map((s, i) => (
          <button
            key={s.key}
            id={`qadoc-tab-${s.key}`}
            type="button"
            role="tab"
            aria-selected={step === s.key}
            aria-controls="qadoc-panel"
            tabIndex={step === s.key ? 0 : -1}
            className={step === s.key ? "qadoc-step active" : i < index ? "qadoc-step visited" : "qadoc-step"}
            onClick={() => setStep(s.key)}
          >
            <span className="qadoc-step-no" aria-hidden="true">{i + 1}</span>
            <span className="qadoc-step-label">{s.label}</span>
          </button>
        ))}
      </div>

      <div id="qadoc-panel" role="tabpanel" aria-labelledby={`qadoc-tab-${step}`} style={{ display: "grid", gap: 16, minWidth: 0 }}>
        <div className="qadoc-stephead">
          <h2 className="qadoc-steptitle">Langkah {index + 1} dari {STEPS.length}: {current.label}</h2>
          <p className="qadoc-hint">{current.hint}</p>
        </div>

        {step === "review" ? (
          <div className="rv-modes" role="group" aria-label="Sumber review">
            {REVIEW_MODES.map((m) => (
              <button key={m.key} type="button" aria-pressed={reviewMode === m.key} className={reviewMode === m.key ? "rv-mode active" : "rv-mode"} onClick={() => setReviewMode(m.key)}>
                <span className="rv-mode-title">{m.label}</span>
                <span className="rv-mode-hint">{m.hint}</span>
              </button>
            ))}
          </div>
        ) : null}

        <div hidden={step !== "coverage"} style={{ minWidth: 0 }}>
          <CoverageAnalysis active={step === "coverage"} />
        </div>

        <div hidden={step === "review" && reviewMode !== "registered"} style={{ minWidth: 0 }}>
          {step === "coverage" ? <h3 className="qadoc-group-title">Coverage dokumen terdaftar (matriks lama)</h3> : null}
          <QaDocumentAssistant user={user} section={step} />
        </div>

        <div hidden={step !== "review" || reviewMode !== "confluence"} style={{ minWidth: 0 }}>
          <DocumentationReview />
        </div>
      </div>

      <div className="qadoc-step-nav">
        <button type="button" className="secondary-button" disabled={!prev} onClick={() => prev && setStep(prev.key)}>
          {prev ? `Sebelumnya: ${prev.label}` : "Sebelumnya"}
        </button>
        <button type="button" className="primary-button" disabled={!next} onClick={() => next && setStep(next.key)}>
          {next ? `Berikutnya: ${next.label}` : "Berikutnya"}
        </button>
      </div>
    </section>
  );
}

