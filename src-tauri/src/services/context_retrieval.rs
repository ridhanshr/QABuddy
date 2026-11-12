//! FR-007 / FR-012: per-field project context retrieval.
//!
//! Order: metadata filter (project, model, eligibility) -> similarity -> top-k -> drop below
//! `min_similarity` -> source-priority order. A chunk of another project can never come out:
//! `RagService::search_scoped` filters on `project_id` and this module re-checks it.

use crate::services::rag::{RagService, ScopedQuery, VectorChunk};
use crate::services::template_classifier::{ProjectReference, SimilarityProvider};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// FRD FR-007 source priority (1 = strongest). Step 7 (model knowledge) is never a chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum SourcePriority {
    Requirement = 1,
    AcceptanceCriteria = 2,
    QaApproved = 3,
    QaDraft = 4,
    Guideline = 5,
    /// shortcut: chunks indexed today only carry `document_type = "confluence_page"`, so they
    /// rank after every classified source until the indexer records a real document type.
    Unclassified = 6,
    /// Template structure only, never a fact (priority 6 in the FRD): excluded from retrieval.
    Template = 7,
}

pub fn source_priority(c: &VectorChunk) -> SourcePriority {
    let t = c.document_type.as_deref().unwrap_or("").to_lowercase();
    match t.as_str() {
        "requirement" | "brd" | "frd" => SourcePriority::Requirement,
        "acceptance_criteria" => SourcePriority::AcceptanceCriteria,
        "guideline" | "qa_guideline" => SourcePriority::Guideline,
        "template" => SourcePriority::Template,
        // Generate sources: the developer pages (DSN / technical docs) rank right after the BRD.
        "pengembang" => SourcePriority::AcceptanceCriteria,
        "tmp" | "sit" | "uat" | "dt" | "test_summary" | "qa_document" => {
            if c.status.as_deref().map(|s| s.eq_ignore_ascii_case("approved")).unwrap_or(false) {
                SourcePriority::QaApproved
            } else {
                SourcePriority::QaDraft
            }
        }
        _ => SourcePriority::Unclassified,
    }
}

/// FR-012 minimum source reference. `project_id` is included so FR-014 can check it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRef {
    pub project_id: String,
    pub source_document_id: String,
    pub source_title: String,
    pub source_page_id: Option<String>,
    pub source_document_type: Option<String>,
    pub source_version: Option<String>,
    pub source_section: Option<String>,
    pub source_field: Option<String>,
    pub source_url: Option<String>,
    pub retrieved_at: String,
    pub chunk_id: Option<String>,
    pub similarity_score: Option<f64>,
    pub embedding_model: Option<String>,
    pub priority: Option<SourcePriority>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub reference: SourceRef,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Retrieval {
    /// Passed `min_similarity`, in priority order.
    pub hits: Vec<Hit>,
    /// Best score among eligible chunks, even when below `min_similarity` (FR-013 reason).
    pub top_score: Option<f64>,
}

pub struct RetrievalParams<'a> {
    pub project_id: &'a str,
    pub embedding_model: &'a str,
    pub top_k: usize,
    pub min_similarity: f64,
    /// FR-007 priority 4: QA drafts only when allowed.
    pub allow_draft: bool,
    pub document_type: Option<&'a str>,
    /// Sources the user removed in the context preview (FR-008), by `source_id`.
    pub excluded_sources: &'a HashSet<String>,
}

fn eligible(c: &VectorChunk, p: &RetrievalParams<'_>) -> bool {
    c.project_id.as_deref() == Some(p.project_id)
        && !p.excluded_sources.contains(&c.source_id)
        && match source_priority(c) {
            SourcePriority::Template => false,
            SourcePriority::QaDraft => p.allow_draft,
            _ => true,
        }
}

pub fn retrieve(rag: &RagService, p: &RetrievalParams<'_>, query: &[f64]) -> Result<Retrieval, String> {
    if p.project_id.trim().is_empty() {
        return Err("project_id is required".into());
    }
    if p.top_k == 0 || !p.min_similarity.is_finite() {
        return Err("invalid retrieval settings (top_k / min_similarity)".into());
    }
    let scope = ScopedQuery {
        project_id: p.project_id,
        embedding_model: p.embedding_model,
        source: None,
        document_type: p.document_type,
        min_similarity: None,
    };
    // Eligibility is metadata, so it is applied before top-k.
    let mut scored: Vec<_> = rag
        .search_scoped(query, usize::MAX, &scope)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|h| h.score.is_finite() && eligible(&h.chunk, p))
        .collect();
    scored.truncate(p.top_k);
    let top_score = scored.first().map(|h| h.score);
    let now = chrono::Utc::now().to_rfc3339();
    let mut hits: Vec<Hit> = scored
        .into_iter()
        .filter(|h| h.score >= p.min_similarity)
        .map(|h| {
            let c = h.chunk;
            let priority = source_priority(&c);
            Hit {
                reference: SourceRef {
                    project_id: p.project_id.to_string(),
                    source_page_id: (c.source == "confluence").then(|| c.source_id.clone()),
                    source_document_id: c.source_id,
                    source_title: c.source_title,
                    source_document_type: c.document_type,
                    source_version: c.version,
                    source_section: c.section,
                    source_field: None,
                    source_url: Some(c.source_url).filter(|u| !u.is_empty()),
                    retrieved_at: now.clone(),
                    chunk_id: Some(c.id),
                    similarity_score: Some(h.score),
                    embedding_model: c.embedding_model,
                    priority: Some(priority),
                },
                content: c.content,
            }
        })
        .collect();
    // Stable sort keeps similarity order inside one priority.
    hits.sort_by_key(|h| h.reference.priority);
    Ok(Retrieval { hits, top_score })
}

/// `excluded_sources` that restricts retrieval to the `allowed` page IDs: every source of the
/// project that is not allowed, plus the sources the user removed in the preview.
pub fn restrict_to_pages(chunks: &[VectorChunk], allowed: &HashSet<String>, user_excluded: &[String]) -> HashSet<String> {
    let mut out: HashSet<String> = chunks.iter().filter(|c| !allowed.contains(&c.source_id)).map(|c| c.source_id.clone()).collect();
    out.extend(user_excluded.iter().cloned());
    out
}

/// Whitespace-normalised text; the key used by [`PrecomputedSimilarity`] and the classifier.
pub fn norm_text(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Plugs the real embedder into the classifier's [`SimilarityProvider`]. The (async) embedding
/// calls are made up front by the caller; this only looks the vectors up, so the sync trait is
/// satisfied. A text without a vector is an error, which the classifier turns into
/// `RequiresConfirmation`.
#[derive(Default)]
pub struct PrecomputedSimilarity {
    pub vectors: HashMap<String, Vec<f64>>,
}

impl SimilarityProvider for PrecomputedSimilarity {
    fn similarity(&self, a: &str, b: &str) -> Result<f32, String> {
        let va = self.vectors.get(&norm_text(a)).ok_or("no embedding for baseline text")?;
        let vb = self.vectors.get(&norm_text(b)).ok_or("no embedding for project text")?;
        if va.is_empty() || va.len() != vb.len() {
            return Err("embedding length mismatch".into());
        }
        Ok(RagService::cosine_similarity(va, vb) as f32)
    }
}

/// FRD FR-006 step 4: text counts as a project reference when the active project's index has a
/// chunk at least `min_similarity` close to it. Uses the same scoped search, so no other
/// project can be a reference.
pub struct RagProjectReference<'a> {
    pub rag: &'a RagService,
    pub project_id: &'a str,
    pub embedding_model: &'a str,
    pub min_similarity: f64,
    pub vectors: &'a HashMap<String, Vec<f64>>,
}

impl ProjectReference for RagProjectReference<'_> {
    fn has_reference(&self, text: &str) -> bool {
        let Some(v) = self.vectors.get(&norm_text(text)) else { return false };
        let scope = ScopedQuery {
            project_id: self.project_id,
            embedding_model: self.embedding_model,
            min_similarity: Some(self.min_similarity),
            ..Default::default()
        };
        self.rag.search_scoped(v, 1, &scope).map(|r| !r.is_empty()).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similarity_lookup_and_project_reference_are_scoped() {
        let mut v = HashMap::new();
        v.insert("a b".to_string(), vec![1.0, 0.0]);
        v.insert("c".to_string(), vec![1.0, 0.0]);
        v.insert("short".to_string(), vec![1.0]);
        let sim = PrecomputedSimilarity { vectors: v.clone() };
        assert!((sim.similarity("a  b", "c").unwrap() - 1.0).abs() < 1e-6); // whitespace-normalised
        assert!(sim.similarity("a b", "missing").is_err());
        assert!(sim.similarity("a b", "short").is_err()); // length mismatch is an error, not 0.0

        let path = std::env::temp_dir().join(format!("qab_ctx_{}", uuid::Uuid::new_v4()));
        let rag = RagService::open(path.clone());
        rag.upsert_chunk(VectorChunk {
            id: "x".into(),
            embedding: vec![1.0, 0.0],
            project_id: Some("OTHER".into()),
            embedding_model: Some("m".into()),
            ..Default::default()
        })
        .unwrap();
        let r = |p| RagProjectReference { rag: &rag, project_id: p, embedding_model: "m", min_similarity: 0.5, vectors: &v };
        assert!(!r("P1").has_reference("c")); // only another project has it
        assert!(r("OTHER").has_reference("c"));
        assert!(!r("OTHER").has_reference("unknown text"));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }
}
