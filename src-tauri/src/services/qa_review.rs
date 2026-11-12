//! FR-018 document review without an LLM: deterministic rules plus embedding similarity.
//! Finding text comes from fixed templates; nothing here calls a model.
//!
//! shortcut: not covered yet - cross-document number consistency, summary-vs-detail totals and
//! rollback coverage. Add them when the review input carries the second document / summary.
//! Case-type coverage (negative / boundary) is a keyword check, not a semantic match.

use crate::models::qa_workflow::{ContextStatus, FieldSuggestion, ReviewFinding, ReviewStatus};
use crate::services::coverage::{build_matrix, Item, Matrix};
use crate::services::rag::RagService;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRequirement {
    pub id: String,
    pub text: String,
    /// Empty when no embedding model is available; then only ID-based coverage runs.
    #[serde(default)]
    pub embedding: Vec<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCase {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub expected: String,
    #[serde(default)]
    pub has_evidence: bool,
    #[serde(default)]
    pub embedding: Vec<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct ReviewConfig {
    pub coverage_threshold: f64,
    pub duplicate_threshold: f64,
    pub require_evidence: bool,
}

const MIN_STEP_CHARS: usize = 8;
const MIN_EXPECTED_CHARS: usize = 8;
const NEGATIVE_WORDS: &[&str] = &["negatif", "negative", "invalid", "tidak valid", "gagal", "error", "ditolak", "salah"];
const EDGE_WORDS: &[&str] = &["boundary", "batas", "maksimum", "minimum", "maximum", "kosong", "empty", "edge"];

fn finding(area: &str, sev: &str, loc: &str, text: String, risk: &str, rec: &str) -> ReviewFinding {
    ReviewFinding {
        area: area.into(),
        severity: sev.into(),
        location: loc.into(),
        finding: text,
        risk: risk.into(),
        recommendation: rec.into(),
        source_reference: None,
        follow_up_status: "Open".into(),
    }
}

fn mentions_any(text: &str, words: &[&str]) -> bool {
    let t = text.to_lowercase();
    words.iter().any(|w| t.contains(w))
}

fn case_text(c: &ReviewCase) -> String {
    format!("{} {} {}", c.title, c.steps.join(" "), c.expected)
}

/// FR-030 traceability matrix for the review inputs (also shown on its own in the UI).
pub fn coverage_matrix(reqs: &[ReviewRequirement], cases: &[ReviewCase], coverage_threshold: f64) -> Matrix {
    let req_items: Vec<Item> = reqs.iter().map(|r| Item { id: r.id.clone(), text: r.text.clone(), embedding: r.embedding.clone() }).collect();
    let case_items: Vec<Item> = cases.iter().map(|c| Item { id: c.id.clone(), text: case_text(c), embedding: c.embedding.clone() }).collect();
    build_matrix(&req_items, &case_items, coverage_threshold)
}

fn leading_number(step: &str) -> Option<u32> {
    let digits: String = step.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

pub fn review(
    fields: &[FieldSuggestion],
    reqs: &[ReviewRequirement],
    cases: &[ReviewCase],
    cfg: &ReviewConfig,
) -> Vec<ReviewFinding> {
    let mut out = Vec::new();

    // Field completeness: required-empty or Missing, and nothing was filled in by the reviewer.
    for f in fields {
        let required = f.classification.to_lowercase().contains("required");
        let empty = f.final_value.trim().is_empty() && f.current_value.trim().is_empty();
        let unresolved = matches!(f.review_status, ReviewStatus::Pending | ReviewStatus::Rejected);
        if empty && (required || f.context_status == ContextStatus::Missing) && (unresolved || f.suggested_value.trim().is_empty()) {
            out.push(finding(
                "Kelengkapan field",
                if required { "High" } else { "Medium" },
                &f.field_id,
                format!("Field {} belum terisi (status {:?}).", f.label_or_id(), f.context_status),
                "Dokumen tidak lengkap.",
                "Isi field dari sumber project yang valid atau konfirmasi ke pemilik dokumen.",
            ));
        }
    }

    // Requirement coverage (ID link first, then similarity).
    let matrix = coverage_matrix(reqs, cases, cfg.coverage_threshold);
    for gap in &matrix.gaps {
        let r = reqs.iter().find(|r| &r.id == gap);
        let nearest = r.and_then(|r| {
            cases
                .iter()
                .filter(|c| !c.embedding.is_empty() && c.embedding.len() == r.embedding.len())
                .map(|c| (c, RagService::cosine_similarity(&r.embedding, &c.embedding)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
        });
        let text = match nearest {
            Some((c, s)) => format!("Requirement {gap} belum memiliki test case. Kandidat terdekat: {} (skor {s:.2}).", c.id),
            None => format!("Requirement {gap} belum memiliki test case."),
        };
        out.push(finding(
            "Requirement coverage",
            "High",
            gap,
            text,
            "Requirement dapat lolos tanpa diuji.",
            "Tambahkan test case untuk requirement ini atau tautkan test case yang sudah ada.",
        ));
    }

    // Positive / negative / edge: every covered requirement should have a negative and an edge case.
    for req in reqs.iter().filter(|r| !matrix.gaps.contains(&r.id)) {
        let linked: Vec<&ReviewCase> = cases
            .iter()
            .filter(|c| matrix.links.iter().any(|l| l.requirement_id == req.id && l.test_case_id == c.id))
            .collect();
        for (words, kind) in [(NEGATIVE_WORDS, "negatif"), (EDGE_WORDS, "boundary/edge")] {
            if !linked.iter().any(|c| mentions_any(&case_text(c), words)) {
                out.push(finding(
                    "Jenis case",
                    "Medium",
                    &req.id,
                    format!("Requirement {} belum memiliki case {kind}.", req.id),
                    "Perilaku di luar jalur normal tidak teruji.",
                    "Tambahkan case dengan input tidak valid atau di batas nilai.",
                ));
            }
        }
    }

    // Step clarity, expected result, evidence.
    for c in cases {
        if c.steps.is_empty() || c.steps.iter().all(|s| s.trim().is_empty()) {
            out.push(finding("Kejelasan test step", "High", &c.id, format!("Test case {} tidak memiliki step.", c.id), "Tidak dapat dieksekusi.", "Tuliskan step berurutan."));
        } else {
            if let Some(i) = c.steps.iter().position(|s| s.trim().chars().count() < MIN_STEP_CHARS) {
                out.push(finding("Kejelasan test step", "Medium", &c.id, format!("Test case {} step {} kosong atau terlalu pendek.", c.id, i + 1), "Step ambigu.", "Perjelas step dengan aksi dan objek."));
            }
            let nums: Vec<u32> = c.steps.iter().filter_map(|s| leading_number(s)).collect();
            if nums.len() == c.steps.len() && nums.iter().enumerate().any(|(i, n)| *n != i as u32 + 1) {
                out.push(finding("Kejelasan test step", "Low", &c.id, format!("Test case {} nomor step tidak berurutan.", c.id), "Urutan eksekusi membingungkan.", "Perbaiki penomoran step."));
            }
        }
        let exp = c.expected.trim();
        if exp.chars().count() < MIN_EXPECTED_CHARS {
            out.push(finding("Expected result", "High", &c.id, format!("Test case {} expected result kosong atau terlalu pendek.", c.id), "Hasil tidak dapat diverifikasi.", "Tuliskan hasil yang dapat diamati."));
        } else if c.steps.iter().any(|s| s.trim().eq_ignore_ascii_case(exp)) {
            out.push(finding("Expected result", "Medium", &c.id, format!("Test case {} expected result identik dengan step.", c.id), "Tidak ada hasil terukur.", "Bedakan expected result dari step."));
        }
        if cfg.require_evidence && !c.has_evidence {
            out.push(finding("Evidence", "Medium", &c.id, format!("Test case {} tidak memiliki evidence atau lampiran.", c.id), "Hasil uji tidak dapat dibuktikan.", "Lampirkan evidence."));
        }
    }

    // Duplicate scenarios (needs embeddings).
    for (i, a) in cases.iter().enumerate() {
        for b in &cases[i + 1..] {
            if a.embedding.is_empty() || a.embedding.len() != b.embedding.len() {
                continue;
            }
            let s = RagService::cosine_similarity(&a.embedding, &b.embedding);
            if s >= cfg.duplicate_threshold {
                out.push(finding(
                    "Duplikasi scenario",
                    "Low",
                    &format!("{} / {}", a.id, b.id),
                    format!("Test case {} dan {} mirip (skor {s:.2}).", a.id, b.id),
                    "Usaha uji ganda.",
                    "Gabungkan atau bedakan kedua scenario.",
                ));
            }
        }
    }

    if !reqs.is_empty() && reqs.iter().all(|r| r.embedding.is_empty()) {
        out.push(finding(
            "Requirement coverage",
            "Low",
            "-",
            "Embedding tidak tersedia: coverage hanya dicocokkan lewat ID requirement, duplikasi tidak diperiksa.".into(),
            "Gap coverage dapat terlewat.",
            "Pasang model embedding lokal lalu jalankan review ulang.",
        ));
    }
    out
}

impl FieldSuggestion {
    fn label_or_id(&self) -> &str {
        if self.label.is_empty() { &self.field_id } else { &self.label }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: ReviewConfig = ReviewConfig { coverage_threshold: 0.8, duplicate_threshold: 0.9, require_evidence: true };

    fn case(id: &str, steps: &[&str], expected: &str) -> ReviewCase {
        ReviewCase { id: id.into(), title: id.into(), steps: steps.iter().map(|s| s.to_string()).collect(), expected: expected.into(), has_evidence: true, embedding: vec![] }
    }
    fn req(id: &str, e: Vec<f64>) -> ReviewRequirement {
        ReviewRequirement { id: id.into(), text: id.into(), embedding: e }
    }
    fn areas(f: &[ReviewFinding]) -> Vec<&str> {
        f.iter().map(|f| f.area.as_str()).collect()
    }

    #[test]
    fn requirement_without_case_is_a_gap_with_nearest_candidate() {
        let mut tc = case("TC-1", &["Buka halaman login"], "Halaman login tampil");
        tc.embedding = vec![1.0, 0.0];
        let f = review(&[], &[req("FR-9", vec![0.6, 0.8])], &[tc], &CFG);
        let gap = f.iter().find(|f| f.area == "Requirement coverage" && f.severity == "High").unwrap();
        assert!(gap.finding.contains("FR-9") && gap.finding.contains("TC-1") && gap.finding.contains("0.60"), "{}", gap.finding);
    }

    #[test]
    fn id_in_case_covers_requirement_and_asks_for_negative_and_edge() {
        let tc = case("TC-1", &["Buka FR-1 dengan data benar"], "Data tersimpan di sistem");
        let f = review(&[], &[req("FR-1", vec![])], &[tc], &CFG);
        assert_eq!(areas(&f).iter().filter(|a| **a == "Jenis case").count(), 2);
        assert!(!f.iter().any(|f| f.severity == "High"));
    }

    #[test]
    fn coverage_matrix_links_by_id_then_similarity_and_lists_gaps() {
        let by_id = case("TC-1", &["Uji FR-1 tambah URL"], "URL tampil");
        let mut by_sim = case("TC-2", &["Nonaktifkan URL"], "URL nonaktif");
        by_sim.embedding = vec![0.0, 1.0];
        let m = coverage_matrix(&[req("FR-1", vec![1.0, 0.0]), req("FR-2", vec![0.0, 1.0]), req("FR-3", vec![])], &[by_id, by_sim], 0.8);
        let got: Vec<_> = m.links.iter().map(|l| (l.requirement_id.as_str(), l.test_case_id.as_str(), l.status)).collect();
        assert_eq!(got, [("FR-1", "TC-1", "Confirmed"), ("FR-2", "TC-2", "Suggested")]);
        assert_eq!(m.gaps, ["FR-3"]);
    }

    #[test]
    fn weak_steps_and_expected_results_are_flagged() {
        let f = review(&[], &[], &[case("TC-2", &["klik", "2. kedua"], "klik")], &CFG);
        assert!(f.iter().any(|f| f.area == "Kejelasan test step" && f.finding.contains("step 1")));
        assert!(f.iter().any(|f| f.area == "Expected result" && f.finding.contains("terlalu pendek")));
        let same = review(&[], &[], &[case("TC-3", &["Isi form dengan benar"], "Isi form dengan benar")], &CFG);
        assert!(same.iter().any(|f| f.finding.contains("identik")));
        let none = review(&[], &[], &[case("TC-4", &[], "Hasil sukses tampil")], &CFG);
        assert!(none.iter().any(|f| f.finding.contains("tidak memiliki step")));
    }

    #[test]
    fn duplicates_and_missing_evidence_are_flagged_and_embedding_absence_is_reported() {
        let mut a = case("A", &["Isi form dengan benar"], "Data tampil di daftar");
        let mut b = a.clone();
        b.id = "B".into();
        a.embedding = vec![1.0, 0.0];
        b.embedding = vec![1.0, 0.01];
        b.has_evidence = false;
        let f = review(&[], &[], &[a, b], &CFG);
        assert!(f.iter().any(|f| f.area == "Duplikasi scenario"));
        assert!(f.iter().any(|f| f.area == "Evidence" && f.location == "B"));
        let g = review(&[], &[req("FR-1", vec![])], &[], &CFG);
        assert!(g.iter().any(|f| f.finding.contains("Embedding tidak tersedia")));
    }
}
