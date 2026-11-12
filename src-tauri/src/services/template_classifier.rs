//! FR-006: classify parsed template elements.
//!
//! Guarantees:
//! - Structure elements are classified by the deterministic parser result only; the similarity
//!   provider is never called for them.
//! - Ambiguous content is never auto-labelled: anything not clearly decided is `RequiresConfirmation`.
//!   Embedding score alone never produces `ProjectData` (it also needs an active-project reference).

use crate::models::template::{
    Classification, ContentClass, Element, Reason, TemplateMetadata, Thresholds,
};
use std::collections::HashMap;

/// Plug-in point for embeddings (task A's embedder). Returns cosine-like similarity.
pub trait SimilarityProvider {
    fn similarity(&self, a: &str, b: &str) -> Result<f32, String>;
}

/// Does `text` come from the active project's sources (FRD priority step 4)?
pub trait ProjectReference {
    fn has_reference(&self, text: &str) -> bool;
}

/// Default when no project index is available: nothing is a project reference.
pub struct NoProjectReference;
impl ProjectReference for NoProjectReference {
    fn has_reference(&self, _: &str) -> bool {
        false
    }
}

pub struct Classifier<'a> {
    baseline: HashMap<&'a str, &'a Element>,
    metadata: &'a TemplateMetadata,
    thresholds: Result<Thresholds, String>,
    similarity: &'a dyn SimilarityProvider,
    project_ref: &'a dyn ProjectReference,
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl<'a> Classifier<'a> {
    /// `thresholds` come from `Thresholds::new`; an invalid pair makes every ambiguous element
    /// `RequiresConfirmation` instead of guessing.
    pub fn new(
        baseline: &'a [Element],
        metadata: &'a TemplateMetadata,
        thresholds: Result<Thresholds, String>,
        similarity: &'a dyn SimilarityProvider,
        project_ref: &'a dyn ProjectReference,
    ) -> Self {
        Self {
            baseline: baseline.iter().map(|e| (e.key.as_str(), e)).collect(),
            metadata,
            thresholds,
            similarity,
            project_ref,
        }
    }

    pub fn classify_all(&self, elements: &[Element]) -> Vec<Classification> {
        elements.iter().map(|e| self.classify(e)).collect()
    }

    pub fn classify(&self, el: &Element) -> Classification {
        let c = |class, reason| Classification { class, reason };

        // 1. Explicit Admin/built-in metadata wins, also for structure kinds (e.g. a Jira macro
        //    that holds the template's old project key is marked Template Example).
        if let Some(&class) = self.metadata.classes.get(&el.key) {
            return c(class, Reason::Metadata);
        }
        // Structure: parser only; the similarity provider is never called for it.
        if el.kind.is_structure() {
            return c(ContentClass::TemplateStructure, Reason::Parser);
        }
        let text = norm(&el.text);
        if text.is_empty() {
            // Required: Admin metadata, or the template's own red "*" on the column header.
            // shortcut: only the column header is checked; a "*" on a row name is not.
            let starred = el.label.as_deref().is_some_and(|l| l.trim_end().ends_with('*'));
            let class = if starred || self.metadata.required.contains(&el.key) {
                ContentClass::RequiredEmptyField
            } else {
                ContentClass::EmptyField
            };
            return c(class, Reason::Empty);
        }
        // 2. Baseline compare.
        let Some(base) = self.baseline.get(el.key.as_str()) else {
            return c(ContentClass::RequiresConfirmation, Reason::NoBaselineCounterpart);
        };
        let base_text = norm(&base.text);
        if base_text == text {
            return c(ContentClass::TemplateExample, Reason::BaselineIdentical);
        }
        // 3. Similarity (+ 4. project reference).
        let t = match &self.thresholds {
            Ok(t) => t,
            Err(_) => return c(ContentClass::RequiresConfirmation, Reason::InvalidThresholds),
        };
        let score = match self.similarity.similarity(&base_text, &text) {
            Ok(s) if s.is_finite() => s,
            _ => return c(ContentClass::RequiresConfirmation, Reason::SimilarityUnavailable),
        };
        if score > t.template_example {
            c(ContentClass::TemplateExample, Reason::SimilarityHigh)
        } else if score < t.project_data {
            if self.project_ref.has_reference(&text) {
                c(ContentClass::ProjectData, Reason::SimilarityLowWithProjectRef)
            } else {
                c(ContentClass::RequiresConfirmation, Reason::LowSimilarityNoProjectRef)
            }
        } else {
            c(ContentClass::RequiresConfirmation, Reason::SimilarityBetween)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::template::ElementKind;
    use crate::services::template_parser::parse_storage;

    struct Fixed(Result<f32, String>);
    impl SimilarityProvider for Fixed {
        fn similarity(&self, _: &str, _: &str) -> Result<f32, String> {
            self.0.clone()
        }
    }
    struct Panics;
    impl SimilarityProvider for Panics {
        fn similarity(&self, _: &str, _: &str) -> Result<f32, String> {
            panic!("embedding must not be called")
        }
    }
    struct Refs(bool);
    impl ProjectReference for Refs {
        fn has_reference(&self, _: &str) -> bool {
            self.0
        }
    }

    const BASE: &str = "<h1>Scope</h1><p>Describe the scope here</p>";

    fn run(proj: &str, sim: &dyn SimilarityProvider, refs: &dyn ProjectReference, th: Result<Thresholds, String>, meta: &TemplateMetadata) -> Vec<Classification> {
        let base = parse_storage(BASE);
        let els = parse_storage(proj);
        Classifier::new(&base, meta, th, sim, refs).classify_all(&els)
    }
    fn th() -> Result<Thresholds, String> {
        Thresholds::new(0.9, 0.5)
    }
    fn last(v: Vec<Classification>) -> Classification {
        *v.last().unwrap()
    }

    #[test]
    fn structure_never_uses_embedding() {
        let m = TemplateMetadata::default();
        let r = run("<h1>Scope</h1><a href=\"x\"></a><ac:structured-macro ac:name=\"toc\"/>", &Panics, &Refs(true), th(), &m);
        assert!(r.iter().all(|c| c.class == ContentClass::TemplateStructure && c.reason == Reason::Parser));
        // renamed heading is still structure (not "similar enough to be data")
        let r = run("<h1>Totally different</h1>", &Panics, &Refs(true), th(), &m);
        assert_eq!(r[0].class, ContentClass::TemplateStructure);
    }

    #[test]
    fn identical_empty_and_metadata() {
        let m = TemplateMetadata::default();
        let c = last(run("<h1>Scope</h1><p>Describe   the scope\u{a0}here</p>", &Panics, &Refs(false), th(), &m));
        assert_eq!((c.class, c.reason), (ContentClass::TemplateExample, Reason::BaselineIdentical));

        let base = parse_storage("<h1>S</h1><table><tr><th>A</th></tr><tr><td></td></tr></table>");
        let key = base.iter().find(|e| e.kind == ElementKind::TableCell).unwrap().key.clone();
        let mut m = TemplateMetadata::default();
        let cl = Classifier::new(&base, &m, th(), &Panics, &Refs(false));
        assert_eq!(cl.classify(base.iter().find(|e| e.key == key).unwrap()).class, ContentClass::EmptyField);
        m.required.insert(key.clone());
        let cl = Classifier::new(&base, &m, th(), &Panics, &Refs(false));
        assert_eq!(cl.classify(base.iter().find(|e| e.key == key).unwrap()).class, ContentClass::RequiredEmptyField);
        // metadata beats everything, even on text identical to baseline
        m.classes.insert(key.clone(), ContentClass::ReadOnly);
        let cl = Classifier::new(&base, &m, th(), &Panics, &Refs(false));
        let c = cl.classify(base.iter().find(|e| e.key == key).unwrap());
        assert_eq!((c.class, c.reason), (ContentClass::ReadOnly, Reason::Metadata));
    }

    #[test]
    fn similarity_zones_and_boundaries() {
        let m = TemplateMetadata::default();
        let p = "<h1>Scope</h1><p>Login module for BRI</p>";
        let cases: [(f32, bool, ContentClass, Reason); 8] = [
            (0.95, false, ContentClass::TemplateExample, Reason::SimilarityHigh),
            (0.9, false, ContentClass::RequiresConfirmation, Reason::SimilarityBetween), // equal = not "above"
            (0.7, true, ContentClass::RequiresConfirmation, Reason::SimilarityBetween),
            (0.5, true, ContentClass::RequiresConfirmation, Reason::SimilarityBetween), // equal = not "below"
            (0.49, true, ContentClass::ProjectData, Reason::SimilarityLowWithProjectRef),
            (0.1, false, ContentClass::RequiresConfirmation, Reason::LowSimilarityNoProjectRef),
            (f32::NAN, true, ContentClass::RequiresConfirmation, Reason::SimilarityUnavailable),
            (f32::INFINITY, true, ContentClass::RequiresConfirmation, Reason::SimilarityUnavailable),
        ];
        for (s, refs, class, reason) in cases {
            let c = last(run(p, &Fixed(Ok(s)), &Refs(refs), th(), &m));
            assert_eq!((c.class, c.reason), (class, reason), "score {s}");
        }
        let c = last(run(p, &Fixed(Err("ollama down".into())), &Refs(true), th(), &m));
        assert_eq!(c.reason, Reason::SimilarityUnavailable);
        assert_eq!(c.class, ContentClass::RequiresConfirmation);
    }

    #[test]
    fn invalid_thresholds_and_missing_counterpart_are_ambiguous() {
        let m = TemplateMetadata::default();
        for bad in [Thresholds::new(0.5, 0.9), Thresholds::new(0.5, 0.5), Thresholds::new(f32::NAN, 0.1)] {
            assert!(bad.is_err());
            let c = last(run("<h1>Scope</h1><p>other</p>", &Fixed(Ok(0.99)), &Refs(true), bad, &m));
            assert_eq!((c.class, c.reason), (ContentClass::RequiresConfirmation, Reason::InvalidThresholds));
        }
        // extra paragraph with no baseline counterpart
        let c = last(run("<h1>Scope</h1><p>Describe the scope here</p><p>surprise</p>", &Fixed(Ok(0.99)), &Refs(true), th(), &m));
        assert_eq!((c.class, c.reason), (ContentClass::RequiresConfirmation, Reason::NoBaselineCounterpart));
        // empty baseline
        let els = parse_storage("<h1>Scope</h1><p>x</p>");
        let cl = Classifier::new(&[], &m, th(), &Fixed(Ok(0.99)), &Refs(true));
        assert_eq!(cl.classify(&els[1]).class, ContentClass::RequiresConfirmation);
    }
}
