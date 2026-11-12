//! Auto-replacement of Template Example Jira macros and links, end to end on the real SIT/DT
//! fixtures: drafts -> JSON like the UI sends it -> review decisions -> published body.

use crate::commands::qa_workflow::{to_suggestion, DraftFieldIn};
use crate::models::qa_workflow::*;
use crate::models::template::{Element, Thresholds};
use crate::services::draft_generator::*;
use crate::services::qa_approval::Role;
use crate::services::qa_audit::MemAudit;
use crate::services::qa_store::{blockers, fixtures::actor, Decision, NewDraft, Wf, WfError};
use crate::services::rag::{RagService, VectorChunk};
use crate::services::template_classifier::{Classifier, NoProjectReference, SimilarityProvider};
use crate::services::template_loader::official_metadata;
use crate::services::template_parser::parse_storage;
use crate::services::template_values::{read, FieldTarget};
use std::collections::HashSet;

const M: &str = "embeddinggemma";
const BASE: &str = "https://conf.test";

struct NoEmbedding;
impl SimilarityProvider for NoEmbedding {
    fn similarity(&self, _: &str, _: &str) -> Result<f32, String> {
        Err("not used".into())
    }
}

fn raw(id: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/templates/{id}.xml", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn chunk(project: &str, source_id: &str, title: &str, emb: Vec<f64>) -> VectorChunk {
    VectorChunk {
        id: format!("c-{project}-{source_id}"),
        source: "confluence".into(),
        source_id: source_id.into(),
        source_title: title.into(),
        content: "isi".into(),
        embedding: emb,
        indexed_at: "2026-01-01T00:00:00Z".into(),
        project_id: Some(project.into()),
        embedding_model: Some(M.into()),
        document_type: Some("requirement".into()),
        ..Default::default()
    }
}

fn rag_with(chunks: Vec<VectorChunk>) -> (RagService, std::path::PathBuf) {
    let p = std::env::temp_dir().join(format!("qab_vr_{}", uuid::Uuid::new_v4()));
    let rag = RagService::open(p.clone());
    for c in chunks {
        rag.upsert_chunk(c).unwrap();
    }
    (rag, p)
}

fn project_chunk() -> VectorChunk {
    chunk("NEWPROJ", "5550001", "01-01. NEWPROJ - Scenario Detail", vec![1.0, 0.0])
}

/// Same steps as `qa_assistant::run_draft` for these values, with a fixed query vector.
fn drafts(rag: &RagService, project: &str, id: &str) -> Vec<FieldDraft> {
    let storage = raw(id);
    let els: Vec<Element> = parse_storage(&storage);
    let meta = official_metadata(id, &els);
    let th = Thresholds::new(0.9, 0.5);
    let cl = Classifier::new(&els, &meta, th, &NoEmbedding, &NoProjectReference).classify_all(&els);
    let ex = HashSet::new();
    let ctx = DraftContext { rag, project_id: project, embedding_model: M, top_k: 5, min_similarity: 0.5, allow_draft: false, document_type: None, excluded_sources: &ex };
    let inputs = value_inputs(&els, &cl, &storage);
    let mut out = Vec::new();
    let mut i = 0;
    while i < inputs.len() {
        let v = &inputs[i];
        match &v.target {
            Some(FieldTarget::JiraParam { .. }) => out.push(draft_jira_value(&ctx, v)),
            Some(FieldTarget::LinkText { .. }) => {}
            _ => {
                let text = inputs.get(i + 1).filter(|n| matches!(n.target, Some(FieldTarget::LinkText { .. })));
                out.extend(draft_link_values(&ctx, v, text, Ok(vec![1.0, 0.0]), BASE));
            }
        }
        i += 1;
    }
    out
}

fn ctx_for<'a>(rag: &'a RagService, ex: &'a HashSet<String>) -> DraftContext<'a> {
    DraftContext { rag, project_id: "NEWPROJ", embedding_model: M, top_k: 5, min_similarity: 0.5, allow_draft: false, document_type: None, excluded_sources: ex }
}

fn is_jql(d: &FieldDraft) -> bool {
    matches!(&d.target, Some(FieldTarget::JiraParam { param, .. }) if param == "jqlQuery")
}

/// The drafts as the UI hands them back at registration (JSON round trip), as a new document.
fn new_draft(project: &str, id: &str, drafts: &[FieldDraft]) -> NewDraft {
    let storage = raw(id);
    let fields = drafts
        .iter()
        .filter_map(|d| to_suggestion(serde_json::from_value::<DraftFieldIn>(serde_json::to_value(d).unwrap()).unwrap()))
        .collect();
    NewDraft {
        document_id: "D1".into(),
        project_id: project.into(),
        document_type: id.into(),
        title: "t".into(),
        confluence_page_id: Some("1".into()),
        space_key: None,
        template_id: id.into(),
        template_version: "1".into(),
        baseline_storage: storage.clone(),
        page_storage: storage,
        base_remote_version: Some(1),
        fields,
        models: ModelInfo::default(),
    }
}

fn body(wf: &Wf, doc: &str) -> String {
    let v = wf.get(doc).unwrap().version;
    wf.version_body(doc, v).unwrap().to_string()
}

#[test]
fn jira_jql_becomes_the_active_project_key_and_the_rest_is_kept() {
    let (rag, p) = rag_with(vec![project_chunk()]);
    let ds = drafts(&rag, "NEWPROJ", "sit");
    let jql: Vec<_> = ds.iter().filter(|d| is_jql(d)).collect();
    assert!(jql.len() >= 3, "{} jql fields", jql.len());
    for d in &jql {
        assert_eq!((d.status, d.origin), (FieldStatus::Suggested, Some(Origin::Composed)));
        assert_eq!(d.proposed.as_deref(), Some("project = NEWPROJ"));
        assert!(d.existing.contains("OPCERMSMC"), "{}", d.existing);
        assert_eq!(d.sources[0].project_id, "NEWPROJ");
    }
    // single issue keys need an issue number nobody has: left to the reviewer, never invented
    assert!(ds.iter().any(|d| matches!(&d.target, Some(FieldTarget::JiraParam { param, .. }) if param == "key") && d.status == FieldStatus::RequiresConfirmation && d.proposed.is_none()));
    assert!(ds.iter().all(|d| !d.proposed.as_deref().unwrap_or("").contains("OPCERMSMC")));
    assert!(validate_drafts("NEWPROJ", &ds).is_empty());

    let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
    let mut wf = Wf::new(&mut data, &mut audit);
    let eng = actor("eng", Role::QaEngineer);
    wf.register_draft(&eng, new_draft("NEWPROJ", "sit", &ds)).unwrap();
    let before = body(&wf, "D1");
    let ids: Vec<String> = wf.get("D1").unwrap().fields.iter().filter(|f| matches!(&f.target, Some(FieldTarget::JiraParam { param, .. }) if param == "jqlQuery")).map(|f| f.field_id.clone()).collect();
    // nothing is written before the reviewer decides
    assert!(!before.contains("project = NEWPROJ"));
    for id in &ids {
        wf.decide_field(&eng, "D1", id, Decision::Accept).unwrap();
        wf.decide_field(&eng, "D1", id, Decision::Confirm).unwrap();
    }
    let after = body(&wf, "D1");
    assert_eq!(after.matches("project = NEWPROJ").count(), ids.len());
    let orig = raw("sit");
    assert_eq!(after.matches("ac:name=\"jira\"").count(), orig.matches("ac:name=\"jira\"").count());
    assert!(after.contains("<ac:parameter ac:name=\"columns\">key,summary,assignee,status,resolution,Test Execution Status</ac:parameter>"));
    assert!(after.contains("<ac:parameter ac:name=\"maximumIssues\">20</ac:parameter>"));
    let doc = wf.get("D1").unwrap();
    assert!(!blockers(doc, &after, &doc_settings()).iter().any(|b| b.contains("Struktur template")));
    // read-only closing sections and the incident Jira list are byte for byte the template's
    let tail = |s: &str| s[s.find("TEST COMPLETION REPORT").unwrap()..].to_string();
    assert_eq!(tail(&after), tail(&orig));
    assert!(after.contains("ENGOADI-142"));
    drop(rag);
    let _ = std::fs::remove_dir_all(p);
}

fn doc_settings() -> WorkflowSettings {
    WorkflowSettings::default()
}

#[test]
fn link_is_replaced_from_a_project_source_or_marked_missing() {
    let (rag, p) = rag_with(vec![project_chunk()]);
    let ds = drafts(&rag, "NEWPROJ", "sit");
    let href = ds.iter().find(|d| matches!(d.target, Some(FieldTarget::LinkHref { .. }))).unwrap();
    assert!(href.existing.contains("1175886155"));
    assert_eq!((href.status, href.origin), (FieldStatus::Suggested, Some(Origin::Composed)));
    assert_eq!(href.proposed.as_deref(), Some("https://conf.test/pages/viewpage.action?pageId=5550001"));
    assert_eq!(href.sources[0].source_document_id, "5550001");
    let text = ds.iter().find(|d| matches!(d.target, Some(FieldTarget::LinkText { .. }))).unwrap();
    assert_eq!(text.proposed.as_deref(), Some("01-01. NEWPROJ - Scenario Detail"));

    let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
    let mut wf = Wf::new(&mut data, &mut audit);
    let eng = actor("eng", Role::QaEngineer);
    wf.register_draft(&eng, new_draft("NEWPROJ", "sit", &ds)).unwrap();
    wf.decide_field(&eng, "D1", &href.key, Decision::Accept).unwrap();
    wf.decide_field(&eng, "D1", &text.key, Decision::Accept).unwrap();
    let b = body(&wf, "D1");
    assert!(b.contains("<a class=\"external-link\"") || b.contains("href=\"https://conf.test/pages/viewpage.action?pageId=5550001\""));
    assert!(!b.contains("pageId=1175886155") && b.contains(">01-01. NEWPROJ - Scenario Detail</a>"));

    // no source / source below min_similarity / DT link to a Confluence page: nothing invented
    let (empty, p2) = rag_with(vec![]);
    let (low, p3) = rag_with(vec![chunk("NEWPROJ", "5550001", "t", vec![0.3, (1.0f64 - 0.09).sqrt()])]);
    for (r, want) in [(&empty, FieldStatus::Missing), (&low, FieldStatus::RequiresConfirmation)] {
        let ds = drafts(r, "NEWPROJ", "sit");
        let l: Vec<_> = ds.iter().filter(|d| matches!(d.target, Some(FieldTarget::LinkHref { .. }) | Some(FieldTarget::LinkText { .. }))).collect();
        assert!(!l.is_empty() && l.iter().all(|d| d.status == want && d.proposed.is_none()), "{want:?}");
        assert!(l.iter().all(|d| !d.reason.is_empty()));
    }
    // DT: its only link sits in the read-only completion report: no draft at all
    let dt = drafts(&rag, "NEWPROJ", "dt");
    assert!(dt.iter().all(|d| d.target.as_ref().is_some_and(|t| matches!(t, FieldTarget::JiraParam { .. }))));
    // a link to a Confluence page (ac:link) cannot be swapped by href: the reviewer decides
    let page = "<h1>S</h1><p><ac:link><ri:page ri:content-title=\"Old\" /></ac:link></p>";
    let els = parse_storage(page);
    let cl: Vec<_> = els.iter().map(|_| crate::models::template::Classification { class: crate::models::template::ContentClass::TemplateExample, reason: crate::models::template::Reason::Metadata }).collect();
    let inputs = value_inputs(&els, &cl, page);
    let ex0 = HashSet::new();
    let ac = draft_link_values(&ctx_for(&rag, &ex0), &inputs[0], None, Ok(vec![1.0, 0.0]), BASE);
    assert_eq!((ac[0].status, ac[0].proposed.is_none(), ac[0].target.is_none()), (FieldStatus::RequiresConfirmation, true, true));
    assert!(ac[0].reason.contains("ac:link"));
    // DT: the BRILook / NSEASKNBF name is plain text in a cell (a coloured span, not a link):
    // the normal text path replaces it from a project source or marks it Missing
    let storage = raw("dt");
    let els = parse_storage(&storage);
    let meta = official_metadata("dt", &els);
    let cl = Classifier::new(&els, &meta, Thresholds::new(0.9, 0.5), &NoEmbedding, &NoProjectReference).classify_all(&els);
    let (el, c) = els.iter().zip(&cl).find(|(e, _)| e.text.contains("BRILook")).unwrap();
    assert_eq!(c.class, crate::models::template::ContentClass::TemplateExample);
    let ex = HashSet::new();
    let f = FieldInput { key: el.key.clone(), section_path: el.section_path.clone(), label: el.label.clone(), class: c.class, existing: el.text.clone() };
    assert_eq!(draft_field(&ctx_for(&empty, &ex), &f, Ok(vec![1.0, 0.0]), None).status, FieldStatus::Missing);
    let filled = draft_field(&ctx_for(&rag, &ex), &f, Ok(vec![1.0, 0.0]), None);
    assert_eq!(filled.status, FieldStatus::Filled);
    assert!(!filled.proposed.unwrap().contains("BRILook") && filled.sources.iter().all(|s| s.project_id == "NEWPROJ"));
    drop((rag, empty, low));
    let _ = (std::fs::remove_dir_all(p), std::fs::remove_dir_all(p2), std::fs::remove_dir_all(p3));
}

#[test]
fn review_edit_wins_reject_keeps_original_and_bad_values_are_refused() {
    let (rag, p) = rag_with(vec![project_chunk()]);
    let ds = drafts(&rag, "NEWPROJ", "sit");
    let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
    let mut wf = Wf::new(&mut data, &mut audit);
    let eng = actor("eng", Role::QaEngineer);
    wf.register_draft(&eng, new_draft("NEWPROJ", "sit", &ds)).unwrap();
    let fields = wf.get("D1").unwrap().fields.clone();
    let jql: Vec<_> = fields.iter().filter(|f| matches!(&f.target, Some(FieldTarget::JiraParam { param, .. }) if param == "jqlQuery")).collect();
    let (edited, rejected, accepted) = (jql[0], jql[1], jql[2]);

    wf.decide_field(&eng, "D1", &accepted.field_id, Decision::Accept).unwrap();
    // an edit wins over the auto value
    wf.decide_field(&eng, "D1", &edited.field_id, Decision::Edit { value: "project = EDITED AND status = Done".into() }).unwrap();
    wf.decide_field(&eng, "D1", &rejected.field_id, Decision::Reject).unwrap();
    let b = body(&wf, "D1");
    let at = |f: &FieldSuggestion| read(&b, f.target.as_ref().unwrap()).unwrap();
    assert_eq!(at(edited), "project = EDITED AND status = Done");
    assert_eq!(wf.get("D1").unwrap().fields.iter().find(|f| f.field_id == edited.field_id).unwrap().origin, "User");
    assert_eq!(at(accepted), "project = NEWPROJ");
    // rejected: the template's own value stays and the suggestion is not in the page for it
    assert_eq!(at(rejected), rejected.current_value);
    // pending / unconfirmed values are not publishable: the reviewer still has to confirm
    let doc = wf.get("D1").unwrap();
    let blocks = blockers(doc, &b, &doc_settings());
    assert!(blocks.iter().any(|m| m.contains("masih Suggested")), "{blocks:?}");
    assert!(blocks.iter().any(|m| m.contains("belum direview")));

    // bad key / href / text: refused, field stays as it was
    let key = fields.iter().find(|f| matches!(&f.target, Some(FieldTarget::JiraParam { param, .. }) if param == "key")).unwrap();
    let href = fields.iter().find(|f| matches!(f.target, Some(FieldTarget::LinkHref { .. }))).unwrap();
    for (f, bad) in [(key, "abc"), (key, "AB-1; DROP"), (key, "ABCDEFGHIJKLM-1"), (href, "javascript:alert(1)"), (href, "ftp://x.test/a"), (href, "https://x.test/\"onload=1"), (href, "https://x test")] {
        let r = wf.decide_field(&eng, "D1", &f.field_id, Decision::Edit { value: bad.into() });
        assert!(matches!(r, Err(WfError::Invalid(_))), "{bad}");
    }
    assert_eq!(wf.get("D1").unwrap().fields.iter().find(|f| f.field_id == key.field_id).unwrap().review_status, ReviewStatus::Pending);
    // good edits are written, with escaping
    wf.decide_field(&eng, "D1", &key.field_id, Decision::Edit { value: "NEWPROJ-5".into() }).unwrap();
    wf.decide_field(&eng, "D1", &href.field_id, Decision::Edit { value: "https://x.test/a?b=1&c=2".into() }).unwrap();
    let b = body(&wf, "D1");
    assert!(b.contains("<ac:parameter ac:name=\"key\">NEWPROJ-5</ac:parameter>"));
    assert!(b.contains("href=\"https://x.test/a?b=1&amp;c=2\""));
    // a suggestion that was never accepted is not in the page
    let sug = ds.iter().find(|d| matches!(d.target, Some(FieldTarget::LinkText { .. }))).unwrap().proposed.clone().unwrap();
    assert!(!b.contains(&sug));
    drop(rag);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn another_projects_key_and_sources_never_appear() {
    let other = chunk("OTHERPROJ", "9990001", "OTHERPROJ secret page", vec![1.0, 0.0]);
    let (rag, p) = rag_with(vec![other]);
    let ds = drafts(&rag, "NEWPROJ", "sit");
    let json = serde_json::to_string(&ds).unwrap();
    assert!(!json.contains("OTHERPROJ") && !json.contains("9990001"));
    // no project source: links are Missing, Jira params still use only the session project
    assert!(ds.iter().filter(|d| matches!(d.target, Some(FieldTarget::LinkHref { .. }))).all(|d| d.status == FieldStatus::Missing));
    assert!(ds.iter().filter(|d| is_jql(d)).all(|d| d.proposed.as_deref() == Some("project = NEWPROJ")));
    // a session project that is not a Jira key is not turned into one
    let bad = drafts(&rag, "newproj", "sit");
    assert!(bad.iter().filter(|d| is_jql(d)).all(|d| d.status == FieldStatus::Missing && d.proposed.is_none()));
    assert!(bad.iter().all(|d| !d.proposed.as_deref().unwrap_or("").contains("newproj")));
    drop(rag);
    let _ = std::fs::remove_dir_all(p);
}
