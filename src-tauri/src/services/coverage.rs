//! Requirement coverage and traceability matrix (FRD FR-030).
//!
//! A test case that cites a known requirement ID is linked by that ID
//! (`source=Id`, score 1.0, `Confirmed`). A test case that cites none is linked
//! by embedding similarity at or above `coverage_threshold`
//! (`source=Similarity`, `Suggested` until the user confirms). A requirement with
//! no link is a gap.
//!
//! Served by `qa_wf_coverage`; the QA Document Assistant screen shows it and exports CSV.

use serde::Serialize;

#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    /// Text searched for explicit requirement IDs (title + steps for a test case).
    pub text: String,
    /// Same embedding model for requirements and test cases; may be empty.
    pub embedding: Vec<f64>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub enum LinkSource {
    Id,
    Similarity,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub requirement_id: String,
    pub test_case_id: String,
    pub source: LinkSource,
    pub score: f64,
    /// `Confirmed` for ID links, `Suggested` for similarity links.
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Matrix {
    pub links: Vec<Link>,
    /// Requirement IDs without any link.
    pub gaps: Vec<String>,
}

fn cosine(a: &[f64], b: &[f64]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// `id` appears in `text` as a whole token (`FR-1` is not inside `FR-10` or `XFR-1`).
fn mentions(text: &str, id: &str) -> bool {
    if id.trim().is_empty() {
        return false;
    }
    let (t, id) = (text.to_lowercase(), id.to_lowercase());
    let mut from = 0;
    while let Some(p) = t[from..].find(&id) {
        let s = from + p;
        let e = s + id.len();
        let glued = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
        let before = t[..s].chars().next_back().is_some_and(glued);
        let after = t[e..].chars().next().is_some_and(glued);
        if !before && !after {
            return true;
        }
        from = s + t[s..].chars().next().map_or(1, |c| c.len_utf8());
    }
    false
}

pub fn build_matrix(reqs: &[Item], cases: &[Item], coverage_threshold: f64) -> Matrix {
    let mut links = Vec::new();
    for tc in cases {
        let by_id: Vec<&Item> = reqs.iter().filter(|r| mentions(&tc.text, &r.id)).collect();
        if !by_id.is_empty() {
            links.extend(by_id.into_iter().map(|r| Link {
                requirement_id: r.id.clone(),
                test_case_id: tc.id.clone(),
                source: LinkSource::Id,
                score: 1.0,
                status: "Confirmed",
            }));
            continue;
        }
        for r in reqs {
            let score = cosine(&r.embedding, &tc.embedding);
            if score > 0.0 && score >= coverage_threshold {
                links.push(Link {
                    requirement_id: r.id.clone(),
                    test_case_id: tc.id.clone(),
                    source: LinkSource::Similarity,
                    score,
                    status: "Suggested",
                });
            }
        }
    }
    let gaps = reqs
        .iter()
        .filter(|r| !links.iter().any(|l| l.requirement_id == r.id))
        .map(|r| r.id.clone())
        .collect();
    Matrix { links, gaps }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(id: &str, text: &str, e: &[f64]) -> Item {
        Item { id: id.into(), text: text.into(), embedding: e.to_vec() }
    }

    #[test]
    fn explicit_id_beats_similarity_and_does_not_match_longer_id() {
        let reqs = [it("FR-1", "", &[1.0, 0.0]), it("FR-10", "", &[0.0, 1.0])];
        let cases = [it("TC1", "Verifikasi FR-10", &[1.0, 0.0])];
        let m = build_matrix(&reqs, &cases, 0.5);
        assert_eq!(m.links.len(), 1);
        assert_eq!(m.links[0].requirement_id, "FR-10");
        assert_eq!(m.links[0].source, LinkSource::Id);
        assert_eq!(m.gaps, vec!["FR-1"]);
    }

    #[test]
    fn similarity_is_suggested_and_threshold_is_inclusive() {
        let reqs = [it("R1", "", &[1.0, 0.0]), it("R2", "", &[0.0, 1.0])];
        let cases = [it("TC1", "tanpa id", &[1.0, 0.0])];
        let m = build_matrix(&reqs, &cases, 1.0);
        assert_eq!(m.links.len(), 1);
        assert_eq!((m.links[0].status, m.links[0].source), ("Suggested", LinkSource::Similarity));
        assert_eq!(m.gaps, vec!["R2"]);
    }

    #[test]
    fn empty_and_mismatched_inputs_are_all_gaps() {
        assert_eq!(build_matrix(&[], &[], 0.5), Matrix { links: vec![], gaps: vec![] });
        let reqs = [it("R1", "", &[1.0, 0.0])];
        let cases = [it("TC1", "x", &[1.0]), it("TC2", "x", &[]), it("TC3", "x", &[0.0, 0.0])];
        assert_eq!(build_matrix(&reqs, &cases, 0.0).links.len(), 0, "mismatch/zero vectors score 0 but 0>=0 must not link empties");
    }
}
