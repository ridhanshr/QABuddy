//! FR-004: resolve an official template through the Admin-managed registry
//! (`template_id` -> baseline Confluence page ID, never by page title) and keep the baseline used.

use crate::models::template::{ContentClass, Element, ElementKind, TemplateBaseline, TemplateKey, TemplateMetadata};
use crate::services::template_parser::parse_storage;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};

/// `template_id` -> baseline Confluence page ID.
#[derive(Debug, Clone, Default)]
pub struct TemplateRegistry(pub HashMap<String, String>);

fn require(name: &str, v: &str) -> Result<(), String> {
    if v.trim().is_empty() {
        Err(format!("{name} is required"))
    } else {
        Ok(())
    }
}

/// Load the baseline for `key`. `fetch_storage(page_id, template_version)` returns the page's
/// Storage Format (wire it to the Confluence service). All four key fields are required.
pub async fn load_template<F, Fut>(
    key: &TemplateKey,
    registry: &TemplateRegistry,
    fetch_storage: F,
) -> Result<TemplateBaseline, String>
where
    F: FnOnce(String, String) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    require("project_id", &key.project_id)?;
    require("document_type", &key.document_type)?;
    require("template_id", &key.template_id)?;
    require("template_version", &key.template_version)?;
    // Lookup ignores case ("TMP" == "tmp"); the stored key uses the registry's spelling because
    // `official_metadata` matches on it.
    let (canonical_id, page_id) = registry
        .0
        .iter()
        .find(|(id, _)| id.trim().eq_ignore_ascii_case(key.template_id.trim()))
        .map(|(id, page)| (id.clone(), page.clone()))
        .ok_or_else(|| {
            let mut ids: Vec<&str> = registry.0.keys().map(String::as_str).collect();
            ids.sort_unstable();
            let valid = if ids.is_empty() { "(registry is empty)".to_string() } else { ids.join(", ") };
            format!("template_id '{}' is not in the template registry. Valid ids: {valid}", key.template_id)
        })?;
    // shortcut: `template_version` is recorded but Confluence returns the page's current version; pin it when the Confluence service can fetch a given version.
    let storage = fetch_storage(page_id.clone(), key.template_version.clone()).await?;
    if storage.trim().is_empty() {
        return Err(format!("baseline page {page_id} is empty"));
    }
    let elements = parse_storage(&storage);
    let mut key = key.clone();
    key.template_id = canonical_id;
    Ok(TemplateBaseline {
        key,
        baseline_page_id: page_id,
        storage,
        elements,
        loaded_at: chrono::Utc::now().to_rfc3339(),
    })
}

/// Column names of the "Test Incident Report" table in SIT/UAT/DT (kept as in the template).
const INCIDENT_COLUMNS: [&str; 9] = [
    "Reporter Bug", "Deskripsi Bug", "Priority", "Severity", "Evidence Bug", "Tanggal Bug", "Evidence After Fixing", "Tanggal Retest", "Status",
];

/// Row names of the Test Strategy criteria rows (SIT, UAT, DT).
const CRITERIA_ROWS: [&str; 4] = ["entry criteria", "exit criteria", "suspension criteria", "resumption criteria"];

/// Built-in FR-006 metadata for the official templates, derived from the baseline only.
/// - Checklist items are choice options ("Sangat Rendah", "Environment QA"): the text is fixed,
///   only the checked state is project data, so the text is `ReadOnly`.
pub fn official_metadata(template_id: &str, baseline: &[Element]) -> TemplateMetadata {
    let mut m = TemplateMetadata::default();
    let is_sdd = matches!(template_id, "sit" | "uat" | "dt");
    for e in baseline {
        let under = |h: &str| e.section_path.iter().any(|p| p.to_uppercase().starts_with(h));
        let label = e.label.as_deref().unwrap_or("").trim_end_matches('*').trim();
        let is_jira = e.kind == ElementKind::Macro && e.attrs.get("name").is_some_and(|n| n == "jira");
        let per_project = is_jira || e.kind == ElementKind::Link;
        // Completion report, residual risk, lesson learned and the incident table (cells and its
        // Jira list) stay as in the template.
        let read_only = is_sdd
            && ((under("TEST COMPLETION REPORT") && (!e.kind.is_structure() || per_project))
                || (!e.kind.is_structure() && INCIDENT_COLUMNS.contains(&label))
                || (is_jira && e.attrs.get("param.columns").is_some_and(|c| c.contains("reporter"))));
        // The Staffing intro (guideline text) is fixed; only the role table is project data.
        // The role descriptions in the Staffing table are the same for every project ("Dapat dibuat general").
        let staffing_text = template_id == "tmp"
            && under("5. STAFFING")
            && (matches!(e.kind, ElementKind::Paragraph | ElementKind::ListItem) || (e.kind == ElementKind::TableCell && label.eq_ignore_ascii_case("responsibilities")));
        // Test Basis: the "Document Name" column ("Requirement *", "System Design *") is fixed; the Information column is filled.
        let doc_name = template_id == "tmp" && e.kind == ElementKind::TableCell && label.eq_ignore_ascii_case("document name");
        // Entry / Exit / Suspension / Resumption criteria: standard text that real SIT/UAT/DT documents
        // keep as in the template. Never retrieved, never sent to the LLM.
        let criteria = is_sdd
            && e.kind == ElementKind::TableCell
            && e.attrs.get("row").is_some_and(|r| {
                let r = r.trim().to_lowercase();
                CRITERIA_ROWS.iter().any(|c| r.starts_with(c))
            });
        if read_only || staffing_text || doc_name || criteria {
            m.classes.insert(e.key.clone(), ContentClass::ReadOnly);
        } else if is_jira {
            // issue key / JQL of the template's old project
            m.classes.insert(e.key.clone(), ContentClass::TemplateExample);
        } else if e.kind == ElementKind::Link && (e.attrs.contains_key("href") || e.attrs.get("target").is_some_and(|t| t != "@user")) {
            m.classes.insert(e.key.clone(), ContentClass::TemplateExample);
        } else if e.kind == ElementKind::ChecklistItem
            // The "Checklist" table of the template: its first column holds fixed choices
            // ("Jira", "Perencanaan", "CM"), only the Link column next to it is project data.
            || (e.kind == ElementKind::TableCell && label.eq_ignore_ascii_case("checklist"))
        {
            m.classes.insert(e.key.clone(), ContentClass::ReadOnly);
        }
    }
    m
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// Persist the baseline used by a generate run as JSON under `dir`. Key parts are sanitised so
/// they cannot escape `dir`. Returns the file path.
pub fn save_baseline(dir: &Path, b: &TemplateBaseline) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let k = &b.key;
    let name = format!(
        "{}__{}__{}__{}.json",
        safe(&k.project_id),
        safe(&k.document_type),
        safe(&k.template_id),
        safe(&k.template_version)
    );
    let path = dir.join(name);
    let json = serde_json::to_string_pretty(b).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> TemplateKey {
        TemplateKey { project_id: "P1".into(), document_type: "test_plan".into(), template_id: "T1".into(), template_version: "3".into() }
    }
    fn reg() -> TemplateRegistry {
        TemplateRegistry(HashMap::from([("T1".to_string(), "999".to_string())]))
    }

    #[tokio::test]
    async fn loads_by_registry_and_rejects_bad_input() {
        let b = load_template(&key(), &reg(), |id, ver| async move {
            assert_eq!((id.as_str(), ver.as_str()), ("999", "3"));
            Ok("<h1>A</h1>".to_string())
        })
        .await
        .unwrap();
        assert_eq!(b.baseline_page_id, "999");
        assert_eq!(b.elements.len(), 1);

        let mut k = key();
        k.template_id = "nope".into();
        let err = load_template(&k, &reg(), |_, _| async { Ok("x".into()) }).await.unwrap_err();
        assert!(err.contains("registry") && err.contains("Valid ids: T1"), "{err}");

        // case-insensitive, stored under the registry spelling
        k.template_id = "t1".into();
        let b = load_template(&k, &reg(), |_, _| async { Ok("<h1>A</h1>".into()) }).await.unwrap();
        assert_eq!(b.key.template_id, "T1");

        // default registry: TMP and tmp both resolve; the old demo literal does not
        let d = TemplateRegistry(RagConfig::default().template_registry.into_iter().collect());
        for id in ["TMP", "tmp"] {
            let mut k = key();
            k.template_id = id.into();
            let b = load_template(&k, &d, |p, _| async move { assert_eq!(p, "1644049317"); Ok("<h1>A</h1>".into()) }).await.unwrap();
            assert_eq!(b.key.template_id, "tmp");
        }
        let mut k = key();
        k.template_id = "TMP-CONFLUENCE".into();
        let err = load_template(&k, &d, |_, _| async { Ok("x".into()) }).await.unwrap_err();
        assert!(err.contains("dt, sit, tmp, uat"), "{err}");
        for f in 0..4 {
            let mut k = key();
            match f {
                0 => k.project_id = " ".into(),
                1 => k.document_type = "".into(),
                2 => k.template_id = "".into(),
                _ => k.template_version = "".into(),
            }
            assert!(load_template(&k, &reg(), |_, _| async { Ok("x".into()) }).await.is_err());
        }
        assert!(load_template(&key(), &reg(), |_, _| async { Err("net".to_string()) }).await.is_err());
        assert!(load_template(&key(), &reg(), |_, _| async { Ok("  ".to_string()) }).await.is_err());
    }

    // ---- real Confluence templates (fixtures read from space CDA, children of page 1644049317) ----
    use crate::models::app_config::RagConfig;
    use crate::services::draft_generator::{tmp_section, TMP_SECTIONS};
    use crate::services::template_classifier::{Classifier, NoProjectReference, SimilarityProvider};

    struct NoEmbedding;
    impl SimilarityProvider for NoEmbedding {
        fn similarity(&self, _: &str, _: &str) -> Result<f32, String> {
            panic!("structure and identical content must not need embeddings")
        }
    }

    fn fixture(id: &str) -> Vec<Element> {
        let p = format!("{}/tests/fixtures/templates/{id}.xml", env!("CARGO_MANIFEST_DIR"));
        parse_storage(&std::fs::read_to_string(p).unwrap())
    }
    fn count(els: &[Element], k: ElementKind) -> usize {
        els.iter().filter(|e| e.kind == k).count()
    }
    fn macros(els: &[Element], name: &str) -> usize {
        els.iter().filter(|e| e.kind == ElementKind::Macro && e.attrs.get("name").map(String::as_str) == Some(name)).count()
    }
    fn classes(id: &str, els: &[Element]) -> Vec<crate::models::template::Classification> {
        let meta = official_metadata(id, els);
        let th = crate::models::template::Thresholds::new(0.9, 0.5);
        Classifier::new(els, &meta, th, &NoEmbedding, &NoProjectReference).classify_all(els)
    }

    #[test]
    fn default_registry_has_the_four_official_templates() {
        let reg = RagConfig::default().template_registry;
        for t in crate::models::template::OFFICIAL_TEMPLATES.iter() {
            assert_eq!(reg.get(t.template_id).map(String::as_str), Some(t.page_id));
        }
        assert_eq!(reg.len(), 5);
        // an old config with an explicit empty registry stays empty (admin choice)
        let c: RagConfig = serde_json::from_str(r#"{"templateRegistry":{}}"#).unwrap();
        assert!(c.template_registry.is_empty());
    }

    #[test]
    fn real_templates_keep_structure_and_classify_without_embeddings() {
        for id in ["tmp", "sit", "uat", "dt"] {
            let els = fixture(id);
            assert!(count(&els, ElementKind::Heading) >= 7, "{id} headings");
            assert!(count(&els, ElementKind::TableHeader) > 5, "{id} table headers");
            assert!(count(&els, ElementKind::ChecklistItem) >= 4, "{id} checklists");
            assert_eq!(macros(&els, "toc"), 1, "{id} toc");
            // no person data left in the fixture
            let raw = std::fs::read_to_string(format!("{}/tests/fixtures/templates/{id}.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert!(!raw.contains("Lintar") && !raw.contains("@bri.co.id"), "{id} PII");
            // classifying the template against itself: nothing ambiguous, nothing project data
            let cl = classes(id, &els);
            for (e, c) in els.iter().zip(&cl) {
                assert!(
                    !matches!(c.class, ContentClass::RequiresConfirmation | ContentClass::ProjectData),
                    "{id}: {:?} {:?} -> {:?}",
                    e.kind, e.text, c.class
                );
                if e.kind == ElementKind::ChecklistItem {
                    assert_eq!(c.class, ContentClass::ReadOnly);
                }
                if e.kind.is_structure() {
                    // only per-project Jira macros / links are Template Example (metadata)
                    let per_project = matches!(e.kind, ElementKind::Link) || e.attrs.get("name").is_some_and(|n| n == "jira");
                    let overridden = per_project && matches!(c.class, ContentClass::TemplateExample | ContentClass::ReadOnly);
                    assert!(overridden || c.class == ContentClass::TemplateStructure, "{id}: {:?} {:?}", e.kind, c.class);
                }
            }
            // FR-017: identical output keeps structure; dropping a jira macro / heading does not
            assert!(crate::services::template_parser::verify_structure(&els, &els).is_empty());
        }
        let sit = fixture("sit");
        let mut cut = sit.clone();
        let i = cut.iter().position(|e| e.kind == ElementKind::Macro && e.attrs.get("name").map(String::as_str) == Some("jira")).unwrap();
        cut.remove(i);
        assert_eq!(crate::services::template_parser::verify_structure(&sit, &cut).len(), 1);
    }

    #[test]
    fn tmp_maps_to_the_eight_fr010_sections() {
        let els = fixture("tmp");
        for spec in TMP_SECTIONS.iter() {
            let hit = els.iter().any(|e| tmp_section(&e.section_path).map(|s| s.section) == Some(spec.section));
            assert!(hit, "no element maps to {}", spec.name);
        }
        // the risk blocks are table banners, not headings: cells must land in their own block
        for name in ["Product Risk", "Project Risk"] {
            let in_block = |e: &&Element| e.section_path.last().is_some_and(|h| h == name) && tmp_section(&e.section_path).map(|s| s.name) == Some(name);
            // the five column names are `<td>` headers: structure; the risk text below is a cell named by them
            let heads: Vec<_> = els.iter().filter(in_block).filter(|e| e.kind == ElementKind::TableHeader && e.text != "Product Risk" && e.text != "Project Risk").map(|e| e.text.as_str()).collect();
            assert_eq!(heads.len(), 5, "{name}: {heads:?}");
            assert!(heads.iter().any(|h| h.starts_with("Possibility")) && heads.iter().any(|h| h.starts_with("Mitigation")), "{name}");
            assert!(els.iter().filter(in_block).any(|e| e.kind == ElementKind::TableCell && e.label.as_deref().is_some_and(|l| l.starts_with("Risk"))), "{name}");
            assert!(els.iter().filter(in_block).all(|e| e.kind != ElementKind::TableCell || e.label.is_some()), "{name}");
        }
        // banner is structure, and its pseudo-heading ends with the table
        assert!(els.iter().any(|e| e.kind == ElementKind::TableHeader && e.text == "Project Risk"));
        let items = els.iter().find(|e| e.text == "Feature / Requirement").unwrap();
        assert_eq!(tmp_section(&items.section_path).map(|s| s.name), Some("Items & Test Scope"));
        assert!(!els.iter().any(|e| e.section_path.iter().any(|h| h == "Product Risk") && e.section_path[0].starts_with("3.")));
        // risk column names are protected, risk text itself stays fillable
        let cl = classes("tmp", &els);
        let class_of = |t: &str| els.iter().zip(&cl).find(|(e, _)| e.kind == ElementKind::TableCell && e.text.starts_with(t)).map(|(_, c)| c.class).unwrap();
        let head_class = |t: &str| els.iter().zip(&cl).find(|(e, _)| e.kind == ElementKind::TableHeader && e.text.starts_with(t)).map(|(_, c)| c.class).unwrap();
        assert_eq!(head_class("Possibility"), ContentClass::TemplateStructure);
        assert_eq!(head_class("Mitigation"), ContentClass::TemplateStructure);
        assert_eq!(class_of("Koordinasi dengan pengembang"), ContentClass::TemplateExample);
        // approval roles in one cell no longer run together
        assert!(els.iter().any(|e| e.text == "QA Manager / QA Test Leader SAD Dev User / Product Owner / System Owner"));
        // the mention is a link with a neutral target, no user key
        assert!(els.iter().any(|e| e.kind == ElementKind::Link && e.attrs.get("target").map(String::as_str) == Some("@user")));
        // Jira status in TMP is plain text in the real template (no jira macro): record, do not invent
        assert_eq!(macros(&els, "jira"), 0);
        assert_eq!(count(&els, ElementKind::Attachment), 2);
    }

    #[test]
    fn old_project_data_is_template_example_and_closing_sections_are_read_only() {
        for id in ["sit", "uat", "dt"] {
            let els = fixture(id);
            let cl = classes(id, &els);
            let old = |s: &str| ["OPCERMSMC", "NSEASKNBF", "BRILook", "ENGOADI"].iter().any(|k| s.contains(k));
            let mut seen = 0;
            for (e, c) in els.iter().zip(&cl) {
                let holds_old = old(&e.text) || e.attrs.values().any(|v| old(v));
                if holds_old && c.class != ContentClass::ReadOnly {
                    seen += 1;
                    assert_eq!(c.class, ContentClass::TemplateExample, "{id}: {:?} {:?}", e.kind, e.text);
                }
                // the incident Jira list (ENGOADI) belongs to a read-only block
                if e.attrs.values().any(|v| v.contains("ENGOADI")) {
                    assert_eq!(c.class, ContentClass::ReadOnly, "{id} incident macro");
                }
                assert_ne!(c.class, ContentClass::ProjectData);
            }
            assert!(seen >= 4, "{id}: expected old project data, saw {seen}");
            // closing sections: nothing in them can be filled
            let closing: Vec<_> = els
                .iter()
                .zip(&cl)
                .filter(|(e, _)| !e.kind.is_structure() && e.section_path.iter().any(|p| p.starts_with("TEST COMPLETION REPORT")))
                .collect();
            assert!(!closing.is_empty(), "{id} completion report");
            assert!(closing.iter().all(|(_, c)| c.class == ContentClass::ReadOnly), "{id} completion report not read only");
            let incident: Vec<_> = els.iter().zip(&cl).filter(|(e, _)| e.kind == ElementKind::TableCell && e.label.as_deref() == Some("Severity")).collect();
            assert!(incident.iter().all(|(_, c)| c.class == ContentClass::ReadOnly), "{id} incident table");
            assert!(!crate::services::draft_generator::is_fillable(ContentClass::ReadOnly));
        }
        // replacing the old project's Jira key, JQL and link target keeps the structure valid
        let sit = fixture("sit");
        let raw = std::fs::read_to_string(format!("{}/tests/fixtures/templates/sit.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let swapped = parse_storage(&raw.replace("OPCERMSMC", "NEWPROJ").replace("1175886155", "999"));
        assert!(crate::services::template_parser::verify_structure(&sit, &swapped).is_empty());
    }

    #[test]
    fn pilot_test_is_not_registered_or_required() {
        assert!(crate::models::template::OFFICIAL_TEMPLATES.iter().all(|t| !t.template_id.contains("pilot") && t.page_id != "1644049351"));
        assert!(crate::services::draft_generator::DOCUMENT_TYPES.iter().all(|d| !d.id.contains("pilot")));
        assert!(!RagConfig::default().template_registry.values().any(|v| v == "1644049351"));
    }

    #[test]
    fn sit_uat_dt_fields_are_found_by_row_name() {
        let want = [
            "Test Level / Test Types", "Entry Criteria", "Exit Criteria / Test Completion Criteria", "Degree Of Independence",
            "Test Design Techniques", "Test Data", "Test Environment", "Metrics to be collected", "Retesting", "Regression",
            "Suspension criteria", "Resumption Criteria", "Testing Schedule",
        ];
        for (id, jira) in [("sit", 6), ("uat", 5), ("dt", 5)] {
            let els = fixture(id);
            let rows: Vec<String> = els
                .iter()
                .filter(|e| e.kind == ElementKind::TableCell && e.label.as_deref() == Some("Information"))
                .filter_map(|e| e.attrs.get("row").map(|r| r.trim_end_matches('*').trim().to_string()))
                .collect();
            for w in want {
                assert!(rows.iter().any(|r| r == w), "{id}: row '{w}' not found in {rows:?}");
            }
            assert_eq!(macros(&els, "jira"), jira, "{id} jira macros");
            for h in ["Test Strategy", "Test Model & Traceability", "Test Data Requirement & Readiness", "Test Environment Requirement and Readiness", "Test Execution Log, Result & Incident Report"] {
                assert!(els.iter().any(|e| e.kind == ElementKind::Heading && e.text.contains(h)), "{id}: heading '{h}'");
            }
        }
        // required marker on a column header makes an empty cell a required field
        let els = fixture("sit");
        let cl = classes("sit", &els);
        assert!(els.iter().zip(&cl).any(|(e, c)| e.label.as_deref().is_some_and(|l| l.ends_with('*')) && c.class == ContentClass::RequiredEmptyField));
    }
    #[tokio::test]
    async fn saves_baseline_inside_dir() {
        let mut k = key();
        k.project_id = "../evil".into();
        let b = load_template(&k, &reg(), |_, _| async { Ok("<h1>A</h1>".to_string()) }).await.unwrap();
        let dir = std::env::temp_dir().join(format!("qab_tpl_{}", uuid::Uuid::new_v4()));
        let p = save_baseline(&dir, &b).unwrap();
        assert_eq!(p.parent().unwrap(), dir);
        assert!(std::fs::read_to_string(&p).unwrap().contains("999"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checklist_choices_stay_read_only_on_the_generate_path() {
        use crate::models::template::ContentClass;
        use crate::services::draft_generator::{draft_field, DraftContext, FieldInput, FieldStatus};
        use std::collections::HashSet;
        let base = fixture("tmp");
        let meta = official_metadata("tmp", &base);
        // a target page whose choice texts differ from the template still keeps them read only
        let raw = std::fs::read_to_string(format!("{}/tests/fixtures/templates/tmp.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let target = parse_storage(&raw.replace("<p>Perencanaan</p>", "<p>Perencanaan proyek</p>"));
        let cl = Classifier::new(&base, &meta, crate::models::template::Thresholds::new(0.9, 0.5), &NoEmbedding, &NoProjectReference).classify_all(&target);
        let choices: Vec<_> = target
            .iter()
            .zip(&cl)
            .filter(|(e, _)| e.kind == ElementKind::TableCell && e.label.as_deref() == Some("Checklist"))
            .collect();
        assert!(choices.len() >= 8, "Jira, Perencanaan, Pengembangan, ... are all cells of the Checklist column");
        for (e, c) in &choices {
            assert_eq!(c.class, ContentClass::ReadOnly, "{}", e.text);
        }
        // and the draft step leaves them alone even with a perfect source
        let p = std::env::temp_dir().join(format!("qab_chk_{}", uuid::Uuid::new_v4()));
        let rag = crate::services::rag::RagService::open(p.clone());
        let ex = HashSet::new();
        let ctx = DraftContext { rag: &rag, project_id: "P", embedding_model: "m", top_k: 5, min_similarity: 0.1, allow_draft: false, document_type: None, excluded_sources: &ex };
        for (e, c) in choices {
            let f = FieldInput { key: e.key.clone(), section_path: e.section_path.clone(), label: e.label.clone(), class: c.class, existing: e.text.clone() };
            let d = draft_field(&ctx, &f, Ok(vec![1.0, 0.0]), None);
            assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::Skipped, true), "{}", e.text);
        }
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }
    /// Both real SIT/UAT/DT documents keep the criteria text of the template: read only, never
    /// filled (the DT Exit Criteria cell used to get an NFR row), and published byte-identical.
    #[test]
    fn criteria_rows_are_read_only_on_sit_uat_dt_and_never_filled() {
        use crate::models::template::ContentClass;
        use crate::services::draft_generator::{draft_field, DraftContext, FieldInput, FieldStatus};
        let p = std::env::temp_dir().join(format!("qab_crit_{}", uuid::Uuid::new_v4()));
        let rag = crate::services::rag::RagService::open(p.clone());
        let mut c = crate::services::rag::VectorChunk {
            id: "nfr".into(),
            source: "confluence".into(),
            source_id: "n1".into(),
            source_title: "Non-Functional Requirement Design".into(),
            content: "Exit criteria test completion: Business continuity plan tersedia".into(),
            embedding: vec![1.0, 0.0],
            project_id: Some("P1".into()),
            embedding_model: Some("embeddinggemma".into()),
            document_type: Some("pengembang".into()),
            ..Default::default()
        };
        c.section = Some("1. Design Non Functional Requirement".into());
        rag.upsert_chunk(c).unwrap();
        let ex = std::collections::HashSet::new();
        let ctx = DraftContext { rag: &rag, project_id: "P1", embedding_model: "embeddinggemma", top_k: 5, min_similarity: 0.0, allow_draft: false, document_type: None, excluded_sources: &ex };
        for id in ["sit", "uat", "dt"] {
            let els = fixture(id);
            let cl = classes(id, &els);
            let rows: Vec<_> = els.iter().zip(&cl).filter(|(e, _)| e.kind == ElementKind::TableCell && e.attrs.get("row").is_some_and(|r| CRITERIA_ROWS.iter().any(|c| r.to_lowercase().starts_with(c)))).collect();
            assert_eq!(rows.len(), 4, "{id}: four criteria rows");
            for (e, c) in rows {
                assert_eq!(c.class, ContentClass::ReadOnly, "{id} {:?}", e.attrs.get("row"));
                let f = FieldInput { key: e.key.clone(), section_path: e.section_path.clone(), label: Some(format!("{}: {}", e.attrs["row"], e.label.clone().unwrap_or_default())), class: c.class, existing: e.text.clone() };
                let d = draft_field(&ctx, &f, Ok(vec![1.0, 0.0]), None);
                assert_eq!((d.status, d.proposed.is_none(), d.sources.is_empty()), (FieldStatus::Skipped, true, true), "{id}");
            }
            // publish: a page whose only decided fields are kept stays byte for byte the template
            let raw = std::fs::read_to_string(format!("{}/tests/fixtures/templates/{id}.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let (body, unplaced) = crate::services::qa_store::render_body(&raw, &[]);
            assert!(unplaced.is_empty() && body == raw, "{id}");
        }
        // TMP has no such rows and is not affected
        assert!(!official_metadata("tmp", &fixture("tmp")).classes.is_empty());
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn td_column_headers_are_structure_and_name_the_cells_below() {
        use crate::models::template::ContentClass;
        let els = fixture("tmp");
        let cl = classes("tmp", &els);
        // "In Scope *" / "Out Scope *" are `<td>` headers: structure, never fields
        for name in ["In Scope", "Out Scope"] {
            let h: Vec<_> = els.iter().zip(&cl).filter(|(e, _)| e.text.starts_with(name) && e.label.is_none()).collect();
            assert_eq!(h.len(), 1, "{name}");
            assert_eq!((h[0].0.kind, h[0].1.class), (ElementKind::TableHeader, ContentClass::TemplateStructure), "{name}");
            assert!(els.iter().all(|e| !(e.kind == ElementKind::TableCell && e.text.starts_with(name))), "{name} must not be a cell");
        }
        // the content below is a field named by the header (banner > header)
        let cell = els.iter().find(|e| e.kind == ElementKind::TableCell && e.label.as_deref().is_some_and(|l| l.starts_with("In Scope"))).expect("In Scope content");
        assert!(cell.text.starts_with("Filtering data pengiriman"));
        assert_eq!(crate::services::field_label::field_meta(cell).title, "3. Items & Test Scope > Feature / Requirement > In Scope");
        // Test Basis: its `<th>` row names the columns, so the bold first column stays data
        let req = els.iter().find(|e| e.text.starts_with("Requirement")).unwrap();
        assert_eq!(req.kind, ElementKind::TableCell);

        // '*' makes the empty cell below Required; '-' counts as filled
        let raw = std::fs::read_to_string(format!("{}/tests/fixtures/templates/tmp.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let emptied = parse_storage(&raw.replace("<p>Filtering data pengiriman notifikasi kepada nasabah</p>", "<p></p>"));
        let meta = official_metadata("tmp", &els);
        let c2 = Classifier::new(&els, &meta, crate::models::template::Thresholds::new(0.9, 0.5), &NoEmbedding, &NoProjectReference).classify_all(&emptied);
        let class_of = |label: &str, kind: ElementKind| emptied.iter().zip(&c2).find(|(e, _)| e.kind == kind && e.label.as_deref().is_some_and(|l| l.starts_with(label))).map(|(_, c)| *c).unwrap();
        assert_eq!(class_of("In Scope", ElementKind::TableCell).class, ContentClass::RequiredEmptyField);
        // "-" below a starred header is a value: the draft step leaves it, it is not Missing
        use crate::services::draft_generator::{draft_field, DraftContext, FieldInput, FieldStatus};
        let (dash_el, dash) = emptied.iter().zip(&c2).find(|(e, _)| e.kind == ElementKind::TableCell && e.text == "-" && e.label.as_deref().is_some_and(|l| l.starts_with("Out Scope"))).unwrap();
        let path = std::env::temp_dir().join(format!("qab_dash_{}", uuid::Uuid::new_v4()));
        let rag = crate::services::rag::RagService::open(path.clone());
        let ex = std::collections::HashSet::new();
        let ctx = DraftContext { rag: &rag, project_id: "P", embedding_model: "m", top_k: 5, min_similarity: 0.1, allow_draft: false, document_type: None, excluded_sources: &ex };
        let f = FieldInput { key: dash_el.key.clone(), section_path: dash_el.section_path.clone(), label: dash_el.label.clone(), class: dash.class, existing: dash_el.text.clone() };
        let d = draft_field(&ctx, &f, Ok(vec![1.0, 0.0]), None);
        assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::Skipped, true));
        assert!(d.reason.contains("tidak ada"), "{}", d.reason);
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_bullet_list_in_a_cell_is_one_field() {
        let els = parse_storage(
            "<h1>Scope</h1><table><tbody><tr><th colspan=\"2\"><strong>Feature</strong></th></tr>\
             <tr><td><p><strong>In Scope *</strong></p></td><td><p><strong>Out Scope *</strong></p></td></tr>\
             <tr><td><ul><li><p>Pre-Screening SLIK</p></li><li><p>Bypass pengecekan SLIK di LOS</p></li><li><p>Notifikasi</p></li></ul></td><td><p>-</p></td></tr></tbody></table>",
        );
        let fields: Vec<_> = els.iter().filter(|e| !e.kind.is_structure()).collect();
        assert_eq!(fields.len(), 2, "{fields:?}");
        assert_eq!(fields[0].kind, ElementKind::TableCell);
        for b in ["Pre-Screening SLIK", "Bypass pengecekan SLIK di LOS", "Notifikasi"] {
            assert!(fields[0].text.contains(b), "{b}");
        }
        assert!(els.iter().all(|e| e.kind != ElementKind::ListItem));
        // a '*'-less, non-bold row of plain content is not mistaken for a header
        let plain = parse_storage("<h1>S</h1><table><tbody><tr><td><p>alpha</p></td><td><p>beta</p></td></tr></tbody></table>");
        assert!(plain.iter().all(|e| e.kind != ElementKind::TableHeader));
    }}
