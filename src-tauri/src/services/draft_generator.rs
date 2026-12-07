//! FR-001..003, 008..011, 013, 014: project session, document list, TMP sections, per-field
//! draft (Extracted / Composed), context preview and output validation.
//!
//! Hard rules (tested):
//! - a field with no source at or above `min_similarity` is never filled (Missing /
//!   RequiresConfirmation, with the top score as reason);
//! - only Empty / Required Empty / Template Example / Replaceable fields are ever filled;
//! - every filled value carries source references of the active project only.

use crate::models::template::{Classification, ContentClass, Element, ElementKind};
use crate::services::context_retrieval::{retrieve, Hit, RetrievalParams, SourceRef};
use crate::services::rag::{RagService, VectorChunk};
use crate::services::template_values::{self as tv, FieldTarget};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

// ---------- FR-001 ----------

/// `project_id` of the process session (`None` = no project chosen). Generate must go through this.
pub fn require_project(session: &Option<String>) -> Result<&str, String> {
    match session.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => Ok(p),
        _ => Err("Pilih project terlebih dahulu sebelum generate (FR-001).".into()),
    }
}

// ---------- FR-002 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum IndexStatus {
    #[serde(rename = "Not Indexed")]
    NotIndexed,
    Indexing,
    Indexed,
    Outdated,
    Failed,
}

/// State of a running/failed index job, when one is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Running,
    Failed,
}

/// shortcut: no job tracker exists yet in `rag_index_confluence`, so callers pass `None` and
/// `Indexing` / `Failed` are never produced in practice; add a tracker there to light them up.
pub fn index_status(
    chunks: &[&VectorChunk],
    current_model: &str,
    page_updated: Option<&str>,
    job: Option<JobState>,
) -> IndexStatus {
    match job {
        Some(JobState::Failed) => return IndexStatus::Failed,
        Some(JobState::Running) => return IndexStatus::Indexing,
        None => {}
    }
    if chunks.is_empty() {
        return IndexStatus::NotIndexed;
    }
    if chunks.iter().any(|c| c.embedding_model.as_deref() != Some(current_model)) {
        return IndexStatus::Outdated;
    }
    let parse = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok();
    let oldest = chunks.iter().filter_map(|c| parse(&c.indexed_at)).min();
    if let (Some(upd), Some(idx)) = (page_updated.and_then(parse), oldest) {
        if upd > idx {
            return IndexStatus::Outdated;
        }
    }
    IndexStatus::Indexed
}

#[derive(Debug, Clone)]
pub struct PageInfo {
    pub id: String,
    pub title: String,
    pub version: Option<String>,
    pub status: String,
    pub updated: Option<String>,
    pub related: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDocument {
    pub document_id: String,
    pub name: String,
    pub document_type: Option<String>,
    pub confluence_page_id: String,
    pub version: Option<String>,
    pub status: String,
    pub last_updated: Option<String>,
    /// shortcut: the page was returned by Confluence with the user's token, so it is readable;
    /// per-document permission checks are not modelled.
    pub permission_status: String,
    pub related_documents: Vec<String>,
    pub index_status: IndexStatus,
}

pub fn list_documents(
    rag: &RagService,
    project_id: &str,
    current_model: &str,
    pages: &[PageInfo],
) -> Result<Vec<ProjectDocument>, String> {
    let project_id = project_id.trim();
    if project_id.is_empty() {
        return Err("project_id is required".into());
    }
    let chunks = rag.project_chunks(project_id);
    Ok(pages
        .iter()
        .map(|p| {
            let mine: Vec<&VectorChunk> = chunks
                .iter()
                .filter(|c| c.source == "confluence" && c.source_id == p.id)
                .collect();
            ProjectDocument {
                document_id: p.id.clone(),
                name: p.title.clone(),
                document_type: mine.iter().find_map(|c| c.document_type.clone()),
                confluence_page_id: p.id.clone(),
                version: p.version.clone(),
                status: p.status.clone(),
                last_updated: p.updated.clone(),
                permission_status: "readable".into(),
                related_documents: p.related.clone(),
                index_status: index_status(&mine, current_model, p.updated.as_deref(), None),
            }
        })
        .collect())
}

// ---------- FR-003 ----------

#[derive(Debug, Clone, Serialize)]
pub struct DocumentTypeOption {
    pub id: &'static str,
    pub label: &'static str,
}

pub const DOCUMENT_TYPES: [DocumentTypeOption; 11] = [
    DocumentTypeOption { id: "tmp", label: "TMP" },
    DocumentTypeOption { id: "sit", label: "SIT" },
    DocumentTypeOption { id: "uat", label: "UAT" },
    DocumentTypeOption { id: "dt", label: "DT" },
    DocumentTypeOption { id: "itcc", label: "IT Control Checklist" },
    DocumentTypeOption { id: "sop_verification", label: "SOP Verification" },
    DocumentTypeOption { id: "rollback_testing", label: "Rollback Testing" },
    DocumentTypeOption { id: "test_summary", label: "Test Summary" },
    DocumentTypeOption { id: "automation_performance_assessment", label: "Automation & Performance Testing Assessment" },
    DocumentTypeOption { id: "screen_capture", label: "Screen Capture" },
    DocumentTypeOption { id: "it_control_checklist", label: "IT Control Checklist" },
];

// ---------- Screen Capture pages (user rule) ----------

/// The single preview line for a Screen Capture page.
pub const SCREEN_CAPTURE_NOTE: &str = "Screen Capture: diisi manual oleh QA";

/// SIT / UAT / DT Screen Capture pages ("Screen Capture SIT", "Scenario Detail & Screen Capture",
/// "Screen Capture Deployment Test") hold evidence QA adds by hand. Generate never fills them and
/// publish never writes them; QA Documentation Review still checks them (separate code path).
pub fn is_screen_capture_page(title: &str, document_type: &str) -> bool {
    document_type.eq_ignore_ascii_case("screen_capture") || title.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ").contains("screen capture")
}

/// Preview of a Screen Capture page: no fields, no sources, no Missing list, one collapsed note.
pub fn manual_page_preview(project_id: &str, document_type: &str, template_id: &str, template_version: &str) -> ContextPreview {
    let mut p = build_preview(project_id, document_type, template_id, template_version, &[], &BTreeMap::new(), &HashSet::new(), None);
    p.manual_note = Some(SCREEN_CAPTURE_NOTE);
    p
}

// ---------- manual-only fields and Isian QA (user rules) ----------

pub const MANUAL_REASON: &str = "Diisi manual oleh user";

/// PIC, DAST and Pentest tickets are typed by the user in review: never generated, never Missing.
/// Detected by label (row or column, case-insensitive) or a "PIC :" placeholder cell.
pub fn is_manual_only(f: &FieldInput) -> bool {
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let l = words(f.label.as_deref().unwrap_or(""));
    let has = |w: &str| l.iter().any(|x| x == w);
    let phrase = |p: &str| l.join(" ").contains(p);
    let ex = words(&f.existing);
    has("pic") || phrase("person in charge") || has("dast") || has("pentest") || phrase("penetration test") || ex.first().is_some_and(|w| w == "pic") && ex.len() <= 3
}

/// A field fed by the Isian QA form: Composed + Suggested from the stored value, or Missing with
/// a pointer to the form. `None` when the field is not mapped (see `qa_inputs::MAPPING`).
/// `template_id` (tmp / sit / uat / dt) picks the phase of per-phase inputs (Data uji SIT / UAT / DT).
pub fn draft_qa_input(project_id: &str, template_id: &str, f: &FieldInput, inputs: &crate::services::qa_inputs::QaInputs) -> Option<FieldDraft> {
    use crate::services::qa_inputs::{field_key, input_label, SOURCE_NAME};
    if !is_fillable(f.class) || is_actual_result(f) || is_manual_only(f) {
        return None;
    }
    let key = field_key(f.label.as_deref(), &f.section_path, template_id)?;
    let sec = tmp_section(&f.section_path).map(|s| s.name);
    let Some(v) = inputs.get(key) else {
        return Some(base(f, sec, FieldStatus::Missing, format!("Isi {} di form Isian QA", input_label(key))));
    };
    // The field already says what QA typed (same words, or one of the listed items): nothing to change.
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<HashSet<_>>();
    let (have, typed) = (words(&f.existing), words(v));
    if !have.is_empty() && (have.is_subset(&typed) || typed.is_subset(&have)) {
        return Some(base(f, sec, FieldStatus::Skipped, format!("sudah sesuai {SOURCE_NAME}; tidak diubah")));
    }
    let mut d = base(f, sec, FieldStatus::Suggested, format!("disusun dari {SOURCE_NAME}; perlu konfirmasi user"));
    d.origin = Some(Origin::Composed);
    d.proposed = Some(v.to_string());
    d.sources = vec![SourceRef {
        project_id: project_id.to_string(),
        source_document_id: format!("isian-qa:{key}"),
        source_title: SOURCE_NAME.into(),
        source_page_id: None,
        source_document_type: Some("qa_input".into()),
        source_version: None,
        source_section: None,
        source_field: f.label.clone(),
        source_url: None,
        retrieved_at: chrono::Utc::now().to_rfc3339(),
        chunk_id: None,
        similarity_score: None,
        embedding_model: None,
        priority: None,
    }];
    Some(d)
}

/// The "Risk" column of Product Risk / Project Risk: the only fields the L3 risk draft may write.
pub fn is_risk_field(f: &FieldInput) -> bool {
    let col = f.label.as_deref().map(|l| l.rsplit_once(": ").map_or(l, |(_, c)| c).trim().trim_end_matches('*').trim().to_lowercase());
    matches!(tmp_section(&f.section_path).map(|s| s.section), Some(TmpSection::ProductRisk | TmpSection::ProjectRisk))
        && is_fillable(f.class)
        && col.is_some_and(|c| c == "risk" || c == "risiko")
}

/// Requirement rows offered to the L3 risk draft: the top `top_k` BRD / Pengembang chunks of the
/// active project and the allowed pages, by similarity to the field query. They are context for a
/// Suggested draft, never a fact by themselves, so no `min_similarity` cut is applied here.
/// Rows are routed by section: Product Risk reads functional requirement rows, Project Risk reads
/// schedule, dependency, assumption and constraint rows (BRD/FRD headings, any project).
pub fn risk_rows(ctx: &DraftContext<'_>, f: &FieldInput, query: &[f64]) -> Vec<crate::services::llm_generation::RiskRow> {
    let wanted: &[&str] = match tmp_section(&f.section_path).map(|s| s.section) {
        Some(TmpSection::ProductRisk) => &["fungsional", "functional requirement", "fungsi-fungsi", "user story", "backlog"],
        Some(TmpSection::ProjectRisk) => &["jadwal", "timeline", "dependen", "asumsi", "assumption", "batasan", "constraint", "kendala", "risiko", "risk"],
        _ => return vec![],
    };
    let routed = |h: &Hit| {
        let w = format!("{} {}", h.reference.source_section.as_deref().unwrap_or(""), h.reference.source_title).to_lowercase();
        wanted.iter().any(|k| w.contains(k)) && !w.contains("non-functional") && !w.contains("non functional")
    };
    let params = RetrievalParams {
        project_id: ctx.project_id,
        embedding_model: ctx.embedding_model,
        top_k: ctx.top_k * 8,
        min_similarity: f64::MIN,
        allow_draft: false,
        document_type: None,
        excluded_sources: ctx.excluded_sources,
    };
    let Ok(r) = retrieve(ctx.rag, &params, query) else { return vec![] };
    r.hits
        .into_iter()
        .filter(|h| matches!(h.reference.source_document_type.as_deref(), Some("brd" | "pengembang" | "requirement" | "frd")) && routed(h))
        .take(ctx.top_k)
        .enumerate()
        .map(|(i, h)| crate::services::llm_generation::RiskRow {
            id: format!("r{}", i + 1),
            text: format!("[{} / {}] {}", h.reference.source_title, h.reference.source_section.as_deref().unwrap_or("-"), quote(&h.content)),
            source: h.reference,
        })
        .collect()
}

/// The items of the In Scope field Generate filled from the RTM ("- item" lines), at most 5.
pub fn scope_items(drafts: &[FieldDraft]) -> Vec<String> {
    drafts
        .iter()
        .find(|d| d.section == Some("Items & Test Scope") && matches!(d.status, FieldStatus::Filled | FieldStatus::Suggested) && d.sources.iter().any(|s| s.source_title.to_lowercase().contains("traceability")))
        .and_then(|d| d.proposed.as_deref())
        .map(|v| v.lines().filter_map(|l| l.trim().strip_prefix("- ")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(5).collect())
        .unwrap_or_default()
}

/// Product Risk rows seeded from the In Scope items: for each feature under test, the best
/// functional requirement row of the BRD / Pengembang pages (not the RTM itself), so the drafted
/// risks are about the features being tested. `items` holds each item with its query vector.
pub fn risk_rows_for_scope(ctx: &DraftContext<'_>, items: &[(String, Vec<f64>)]) -> Vec<crate::services::llm_generation::RiskRow> {
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (item, q) in items {
        let params = RetrievalParams {
            project_id: ctx.project_id,
            embedding_model: ctx.embedding_model,
            top_k: ctx.top_k * 8,
            min_similarity: f64::MIN,
            allow_draft: false,
            document_type: None,
            excluded_sources: ctx.excluded_sources,
        };
        let Ok(r) = retrieve(ctx.rag, &params, q) else { continue };
        let Some(h) = r.hits.into_iter().find(|h| {
            let w = format!("{} {}", h.reference.source_section.as_deref().unwrap_or(""), h.reference.source_title).to_lowercase();
            matches!(h.reference.source_document_type.as_deref(), Some("brd" | "pengembang" | "requirement" | "frd"))
                && !w.contains("traceability")
                && !w.contains("non-functional")
                && !w.contains("non functional")
                && h.reference.chunk_id.as_ref().is_some_and(|c| !used.contains(c))
        }) else {
            continue;
        };
        used.insert(h.reference.chunk_id.clone().unwrap_or_default());
        out.push(crate::services::llm_generation::RiskRow {
            id: format!("r{}", out.len() + 1),
            text: format!("[{} / {}] Fitur yang diuji: {item}. {}", h.reference.source_title, h.reference.source_section.as_deref().unwrap_or("-"), quote(&h.content)),
            source: h.reference,
        });
    }
    out
}

// ---------- FR-010 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Mechanism {
    Extracted,
    Composed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TmpSection {
    TestBasis,
    ProductRisk,
    ProjectRisk,
    ItemsScope,
    AssumptionConstraint,
    Staffing,
    TestStatusReport,
    ApprovalForm,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TmpSectionSpec {
    pub section: TmpSection,
    pub name: &'static str,
    #[serde(skip)]
    pub matchers: &'static [&'static str],
    /// Retrieval query for the section (FR-010 "query retrieval per section").
    pub query: &'static str,
    pub primary_source: &'static str,
    pub mechanism: Mechanism,
    /// Optional LLM summary (L3) is allowed for this section.
    pub llm_optional: bool,
}

pub const TMP_SECTIONS: [TmpSectionSpec; 8] = [
    TmpSectionSpec { section: TmpSection::TestBasis, name: "Test Basis", matchers: &["test basis"], query: "test basis BRD requirement DSN dokumen dan versi", primary_source: "BRD, requirement, DSN", mechanism: Mechanism::Extracted, llm_optional: false },
    TmpSectionSpec { section: TmpSection::ProductRisk, name: "Product Risk", matchers: &["product risk"], query: "product risk risiko fitur atau sistem", primary_source: "Risiko fitur/sistem pada BRD dan requirement", mechanism: Mechanism::Extracted, llm_optional: true },
    TmpSectionSpec { section: TmpSection::ProjectRisk, name: "Project Risk", matchers: &["project risk"], query: "project risk risiko timeline dependency resource delivery", primary_source: "Risiko timeline, dependency, resource, delivery", mechanism: Mechanism::Extracted, llm_optional: true },
    TmpSectionSpec { section: TmpSection::ItemsScope, name: "Items & Test Scope", matchers: &["items & test scope", "items & scope", "items and test scope", "test scope"], query: "items test scope daftar requirement dan fitur", primary_source: "Requirement project", mechanism: Mechanism::Extracted, llm_optional: false },
    TmpSectionSpec { section: TmpSection::AssumptionConstraint, name: "Assumption & Constraint", matchers: &["assumption"], query: "asumsi dan batasan assumption constraint", primary_source: "Asumsi dan batasan pada dokumen project", mechanism: Mechanism::Extracted, llm_optional: false },
    TmpSectionSpec { section: TmpSection::Staffing, name: "Staffing", matchers: &["staffing"], query: "staffing role PIC tim", primary_source: "Role atau PIC yang tersedia", mechanism: Mechanism::Extracted, llm_optional: false },
    TmpSectionSpec { section: TmpSection::TestStatusReport, name: "Test Status Report", matchers: &["test status report", "status report"], query: "", primary_source: "Data Jira", mechanism: Mechanism::Composed, llm_optional: false },
    TmpSectionSpec { section: TmpSection::ApprovalForm, name: "Approval Form", matchers: &["approval"], query: "", primary_source: "Konfigurasi workflow (maker, checker, signer)", mechanism: Mechanism::Composed, llm_optional: false },
];

/// Deepest heading of `section_path` that names a TMP section.
pub fn tmp_section(section_path: &[String]) -> Option<&'static TmpSectionSpec> {
    section_path.iter().rev().find_map(|h| {
        let h = h.to_lowercase();
        TMP_SECTIONS.iter().find(|s| s.matchers.iter().any(|m| h.contains(m)))
    })
}

// ---------- FR-009 / FR-013 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Origin {
    Extracted,
    Composed,
    /// FR-011 L3: set only by `llm_generation::refine_drafts`, always with status Suggested.
    Llm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum FieldStatus {
    Filled,
    Missing,
    RequiresConfirmation,
    /// Needs user confirmation; never counted as a fact (`FieldDraft::is_fact`).
    Suggested,
    /// Protected or never-filled field, left untouched.
    Skipped,
}

pub fn is_fillable(class: ContentClass) -> bool {
    matches!(
        class,
        ContentClass::EmptyField
            | ContentClass::RequiredEmptyField
            | ContentClass::TemplateExample
            | ContentClass::ReplaceableContent
    )
}

#[derive(Debug, Clone)]
pub struct FieldInput {
    pub key: String,
    pub section_path: Vec<String>,
    /// Column header for table cells.
    pub label: Option<String>,
    pub class: ContentClass,
    pub existing: String,
}

/// Fixed data for a Composed section (Jira status, workflow roles). Never an LLM output.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposedInput {
    pub text: String,
    pub source_document_id: String,
    pub source_document_type: String,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDraft {
    pub key: String,
    pub section: Option<&'static str>,
    pub class: ContentClass,
    pub status: FieldStatus,
    pub origin: Option<Origin>,
    pub existing: String,
    /// Set only when `status` is `Filled` or `Suggested`.
    pub proposed: Option<String>,
    pub sources: Vec<SourceRef>,
    pub top_score: Option<f64>,
    pub reason: String,
    /// LLM output only: result of the grounding check (task D). `None` = not checked.
    pub grounded: Option<bool>,
    /// Field is an actual-result field (FR-009: never filled).
    #[serde(skip)]
    pub actual_result: bool,
    /// Jira macro param or link value: where it sits in the storage XML (None = plain text field).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<FieldTarget>,
    /// Human name from the field's place in the page (heading > row > column).
    pub title: String,
    /// Nearest headings: cards are grouped by this.
    pub group: String,
    /// Badge: Tabel, Checklist, Link, Macro Jira, Daftar, Teks.
    pub element_type: String,
    /// The field is a link address: never filled from prose and never rewritten by the LLM.
    #[serde(skip)]
    pub link_field: bool,
}

impl FieldDraft {
    /// Only `Filled` may be published as a fact; `Suggested` needs user confirmation first.
    pub fn is_fact(&self) -> bool {
        self.status == FieldStatus::Filled
    }
}

pub struct DraftContext<'a> {
    pub rag: &'a RagService,
    pub project_id: &'a str,
    pub embedding_model: &'a str,
    pub top_k: usize,
    pub min_similarity: f64,
    pub allow_draft: bool,
    pub document_type: Option<&'a str>,
    pub excluded_sources: &'a HashSet<String>,
}

/// "Belum ada sumber yang cocok ... (skor tertinggi 0,21; batas 0,37)" in plain words.
fn no_match_reason(top: f64, min: f64) -> String {
    let s = |x: f64| format!("{x:.2}").replace('.', ",");
    format!("Belum ada sumber yang cocok di page BRD/Pengembang (skor tertinggi {}; batas {})", s(top), s(min))
}

/// Retrieval query for a field.
pub fn field_query(f: &FieldInput) -> String {
    match tmp_section(&f.section_path) {
        Some(s) if !s.query.is_empty() => format!("{} {}", s.query, f.label.as_deref().unwrap_or("")).trim().to_string(),
        _ => format!("{} {}", f.section_path.join(" "), f.label.as_deref().unwrap_or("")).trim().to_string(),
    }
}

fn is_actual_result(f: &FieldInput) -> bool {
    let l = |s: &str| s.to_lowercase().contains("actual result");
    f.label.as_deref().map(l).unwrap_or(false) || f.section_path.iter().any(|s| l(s))
}

fn quote(s: &str) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(1200).collect()
}

pub(crate) fn base(f: &FieldInput, section: Option<&'static str>, status: FieldStatus, reason: String) -> FieldDraft {
    FieldDraft {
        key: f.key.clone(),
        section,
        class: f.class,
        status,
        origin: None,
        existing: f.existing.clone(),
        proposed: None,
        sources: vec![],
        top_score: None,
        reason,
        grounded: None,
        actual_result: is_actual_result(f),
        target: None,
        title: String::new(),
        group: String::new(),
        element_type: String::new(),
        link_field: crate::services::field_label::is_link_label(f.label.as_deref()),
    }
}

// ---------- field guards (calibration against real filled QA documents) ----------

/// Labels that name no topic: they never prove a source is about the field.
const GENERIC_LABELS: [&str; 17] = ["test", "data", "requirement", "requirements", "item", "information", "informasi", "description", "keterangan", "remarks", "notes", "note", "detail", "details", "status", "value", "nilai"];

/// Indonesian/English pairs: a source in one language supports a field named in the other.
fn synonyms(tok: &str) -> &'static [&'static str] {
    match tok {
        "risk" => &["risiko", "resiko"],
        "assumption" => &["asumsi"],
        "constraint" => &["batasan", "kendala"],
        "requirement" => &["kebutuhan", "persyaratan"],
        "scope" => &["cakupan", "ruang lingkup", "lingkup"],
        "mitigation" => &["mitigasi"],
        "staffing" => &["pic"],
        _ => &[],
    }
}

fn topic_tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4 && !w.chars().any(|c| c.is_ascii_digit()) && !GENERIC_LABELS.contains(w))
        .map(String::from)
        .collect()
}

/// A retrieved chunk may fill a field only when it names the field's topic (label, else the
/// nearest heading), directly or by its other-language synonym. Similarity alone is not enough:
/// a long table row about something else can score high against any short query.
fn names_the_topic(f: &FieldInput, h: &Hit) -> bool {
    let hay = format!("{} {} {}", h.content, h.reference.source_section.as_deref().unwrap_or(""), h.reference.source_title).to_lowercase();
    // A Template Example that points at a page of the old project ("... sesuai dengan 01. Scenario Detail ...")
    // is replaced by a source whose title shares that wording.
    let title = h.reference.source_title.to_lowercase();
    let points_at_title = f.class != ContentClass::EmptyField && f.class != ContentClass::RequiredEmptyField && topic_tokens(&f.existing).iter().any(|w| w.chars().count() >= 6 && title.contains(w.as_str()));
    if points_at_title {
        return true;
    }
    // The column name is the topic ("Tim Pengembang: Training Needs" -> "Training Needs"); a generic column
    // ("Information") falls back to the row name, and only generic words mean no source fits. An empty
    // field with no name takes its nearest heading; template text with no name only matches by page title.
    let mut toks = match f.label.as_deref().filter(|l| !l.trim().is_empty()) {
        Some(label) => {
            let (row, col) = label.rsplit_once(": ").unwrap_or(("", label));
            let t = topic_tokens(col);
            if t.is_empty() {
                topic_tokens(row)
            } else {
                t
            }
        }
        None if matches!(f.class, ContentClass::EmptyField | ContentClass::RequiredEmptyField) => {
            let t = topic_tokens(f.section_path.last().map(String::as_str).unwrap_or(""));
            if t.is_empty() {
                return true;
            }
            t
        }
        None => return false,
    };
    toks.sort();
    toks.dedup();
    if toks.is_empty() {
        return false;
    }
    // Most of the topic words must be there, not one word that happens to occur in a long row.
    let hit = toks.iter().filter(|t| hay.contains(t.as_str()) || synonyms(t).iter().any(|s| hay.contains(s))).count();
    hit * 2 >= toks.len()
}
fn ref_of_chunk(project_id: &str, c: &VectorChunk) -> SourceRef {
    SourceRef {
        project_id: project_id.to_string(),
        source_document_id: c.source_id.clone(),
        source_title: c.source_title.clone(),
        source_page_id: (c.source == "confluence").then(|| c.source_id.clone()),
        source_document_type: c.document_type.clone(),
        source_version: c.version.clone(),
        source_section: c.section.clone(),
        source_field: None,
        source_url: Some(c.source_url.clone()).filter(|u| !u.is_empty()),
        retrieved_at: chrono::Utc::now().to_rfc3339(),
        chunk_id: Some(c.id.clone()),
        similarity_score: None,
        embedding_model: c.embedding_model.clone(),
        priority: Some(crate::services::context_retrieval::source_priority(c)),
    }
}

const IN_SCOPE_HEADS: [&str; 5] = ["ruang lingkup", "scope", "lingkup", "cakupan", "perubahan sistem"];
const OUT_SCOPE_HEADS: [&str; 7] = ["di luar", "out of scope", "out scope", "exclusion", "tidak termasuk", "luar lingkup", "luar cakupan"];
/// shortcut: a scope section is found by heading words and its short text lines (the chunker
/// does not tell a bullet from a paragraph); an all-caps line is a caption, not an item.
const MAX_SCOPE_ITEMS: usize = 15;

fn bullets(items: &[String]) -> String {
    items.iter().map(|i| format!("- {i}")).collect::<Vec<_>>().join("\n")
}

/// Short text lines (bullets, not table rows) under a heading that names `heads` and not
/// `not_heads`, in the pages of `doc_types` of the active project.
fn scope_lines(ctx: &DraftContext<'_>, heads: &[&str], not_heads: &[&str], doc_types: &[&str], only_page: Option<&str>) -> Vec<(String, VectorChunk)> {
    let mut out: Vec<(String, VectorChunk)> = Vec::new();
    for c in ctx.rag.project_chunks(ctx.project_id) {
        let sec = c.section.as_deref().unwrap_or("").to_lowercase();
        let mine = c.project_id.as_deref() == Some(ctx.project_id)
            && c.embedding_model.as_deref() == Some(ctx.embedding_model)
            && c.document_type.as_deref().is_some_and(|t| doc_types.contains(&t))
            && !ctx.excluded_sources.contains(&c.source_id)
            && only_page.map_or(true, |p| c.source_id == p)
            && heads.iter().any(|h| sec.contains(h))
            && !not_heads.iter().any(|h| sec.contains(h));
        let text = c.content.trim().trim_start_matches(['-', '*', '\u{2022}']).trim().to_string();
        let n = text.chars().count();
        let caps = text.chars().any(|c| c.is_alphabetic()) && text.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
        if mine && !text.contains(" | ") && (8..=200).contains(&n) && !caps && !text.ends_with(':') && !out.iter().any(|(t, _)| *t == text) && out.len() < MAX_SCOPE_ITEMS {
            out.push((text, c));
        }
    }
    out
}

/// Out-of-scope statements inside a text line ("... di luar ruang lingkup ...", "out of scope ...").
const OUT_PHRASES: [&str; 8] = ["di luar ruang lingkup", "di luar lingkup", "di luar cakupan", "out of scope", "out-of-scope", "tidak termasuk dalam", "tidak termasuk ruang", "not in scope"];

fn word_set(s: &str) -> HashSet<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Add `item` unless an item already holds it or is held by it (the words of one inside the other).
fn add_item(items: &mut Vec<String>, refs: &mut Vec<SourceRef>, item: String, r: SourceRef) {
    let nw = word_set(&item);
    if items.len() >= MAX_SCOPE_ITEMS || nw.is_empty() || items.iter().any(|i| { let iw = word_set(i); iw.is_subset(&nw) || nw.is_subset(&iw) }) {
        return;
    }
    items.push(item);
    refs.push(r);
}

/// Requirement column of the RTM table(s) of the Pengembang pages: `(item, source)`.
fn rtm_items(ctx: &DraftContext<'_>, f: &FieldInput) -> Vec<(String, SourceRef)> {
    let mut out: Vec<(String, SourceRef)> = Vec::new();
    for c in ctx.rag.project_chunks(ctx.project_id) {
        let mine = c.project_id.as_deref() == Some(ctx.project_id)
            && c.embedding_model.as_deref() == Some(ctx.embedding_model)
            && c.document_type.as_deref() == Some("pengembang")
            && !ctx.excluded_sources.contains(&c.source_id)
            && (c.source_title.to_lowercase().contains("traceability") || c.section.as_deref().is_some_and(|s| s.to_lowercase().contains("traceability")));
        if !mine {
            continue;
        }
        let cells: Vec<&str> = c.content.split(" | ").map(str::trim).collect();
        let Some(fr) = cells.get(1).filter(|_| cells.len() >= 3) else { continue };
        let low = fr.to_lowercase();
        if fr.is_empty() || *fr == "-" || low.starts_with("functional requirement") || low.starts_with("aplikasi surrounding") || out.iter().any(|(i, _)| i == fr) {
            continue;
        }
        let mut r = ref_of_chunk(ctx.project_id, &c);
        r.source_field = f.label.clone();
        out.push(((*fr).to_string(), r));
    }
    out
}

/// BRD functional requirement headings ("A. Pengembangan Automasi ...") under "Kebutuhan Fungsional".
fn brd_feature_headings(ctx: &DraftContext<'_>, f: &FieldInput) -> Vec<(String, SourceRef)> {
    let mut out: Vec<(String, SourceRef)> = Vec::new();
    for c in ctx.rag.project_chunks(ctx.project_id) {
        let mine = c.project_id.as_deref() == Some(ctx.project_id)
            && c.embedding_model.as_deref() == Some(ctx.embedding_model)
            && c.document_type.as_deref() == Some("brd")
            && !ctx.excluded_sources.contains(&c.source_id);
        let sec = c.section.clone().unwrap_or_default();
        let parts: Vec<&str> = sec.split(" > ").collect();
        let Some(at) = parts.iter().position(|p| { let l = p.to_lowercase(); l.contains("fungsional") && !l.contains("non") }) else { continue };
        let Some(h) = parts.iter().skip(at + 1).find_map(|p| {
            let (letter, rest) = p.trim().split_once(". ")?;
            (letter.chars().count() == 1 && letter.chars().all(|c| c.is_ascii_uppercase()) && !rest.trim().is_empty()).then(|| rest.trim().to_string())
        }) else { continue };
        if mine && !out.iter().any(|(i, _)| *i == h) {
            let mut r = ref_of_chunk(ctx.project_id, &c);
            r.source_field = f.label.clone();
            r.source_section = Some(sec.clone());
            out.push((h, r));
        }
    }
    out
}

fn feature_ref(project_id: &str, ft: &crate::services::source_pages::ScopeFeature, f: &FieldInput) -> SourceRef {
    SourceRef {
        project_id: project_id.to_string(),
        source_document_id: ft.page_id.clone(),
        source_title: ft.title.clone(),
        source_page_id: Some(ft.page_id.clone()),
        source_document_type: Some("pengembang".into()),
        source_version: ft.version.clone(),
        source_section: ft.parts.first().cloned(),
        source_field: f.label.clone(),
        source_url: Some(ft.url.clone()),
        retrieved_at: chrono::Utc::now().to_rfc3339(),
        chunk_id: None,
        similarity_score: None,
        embedding_model: None,
        priority: None,
    }
}

/// Out-of-scope lines: the short lines under an out-of-scope heading, and the lines of the BRD and
/// Pengembang pages that say a thing is out of scope. Table rows are not read.
fn out_scope_lines(ctx: &DraftContext<'_>) -> Vec<(String, VectorChunk)> {
    let mut out = scope_lines(ctx, &OUT_SCOPE_HEADS, &[], &["brd", "pengembang"], None);
    for c in ctx.rag.project_chunks(ctx.project_id) {
        let low = c.content.to_lowercase();
        let mine = c.project_id.as_deref() == Some(ctx.project_id)
            && c.embedding_model.as_deref() == Some(ctx.embedding_model)
            && matches!(c.document_type.as_deref(), Some("brd" | "pengembang"))
            && !ctx.excluded_sources.contains(&c.source_id)
            && !c.content.contains(" | ")
            && OUT_PHRASES.iter().any(|p| low.contains(p));
        let text: String = c.content.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(250).collect();
        if mine && out.len() < MAX_SCOPE_ITEMS && !out.iter().any(|(t, _)| *t == text) {
            out.push((text, c));
        }
    }
    out
}

/// TMP In Scope / Out Scope (user rule), worked out from the page BODIES, deterministic, no LLM:
/// In Scope = scope sections of the BRD and the Pengembang pages, the RTM requirements, and the
/// features the System Design child pages design (`source_pages::scope_features`: a page counts only
/// when its body holds design content), joined without repeats; the BRD functional headings only
/// when nothing else is found. Out Scope = explicit out-of-scope statements, else "-".
/// Always Suggested, with a source ref (page, section, link) per item. `None` for any other field
/// or when In Scope finds nothing (the normal pipeline answers).
pub fn draft_scope(ctx: &DraftContext<'_>, f: &FieldInput, features: &[crate::services::source_pages::ScopeFeature]) -> Option<FieldDraft> {
    if tmp_section(&f.section_path).map(|s| s.section) != Some(TmpSection::ItemsScope) || !is_fillable(f.class) {
        return None;
    }
    let sec = Some("Items & Test Scope");
    let l = f.label.as_deref()?.to_lowercase();
    if l.contains("out scope") {
        let lines = out_scope_lines(ctx);
        if lines.is_empty() {
            if f.existing.trim() == "-" {
                return Some(base(f, sec, FieldStatus::Skipped, "tidak ada pernyataan out-of-scope di BRD/Pengembang; sudah \"-\"".into()));
            }
            let mut d = base(f, sec, FieldStatus::Suggested, "tidak ada pernyataan out-of-scope di BRD/Pengembang; diisi \"-\"; perlu konfirmasi user".into());
            d.origin = Some(Origin::Composed);
            d.proposed = Some("-".into());
            return Some(d);
        }
        let items: Vec<String> = lines.iter().map(|(t, _)| t.clone()).collect();
        let mut d = base(f, sec, FieldStatus::Suggested, "Disalin dari pernyataan out-of-scope di BRD/Pengembang; perlu konfirmasi user".into());
        d.origin = Some(Origin::Extracted);
        d.proposed = Some(bullets(&items));
        d.sources = lines.iter().map(|(_, c)| { let mut r = ref_of_chunk(ctx.project_id, c); r.source_field = f.label.clone(); r }).collect();
        return Some(d);
    }
    if !l.contains("in scope") {
        return None;
    }
    let (mut items, mut refs): (Vec<String>, Vec<SourceRef>) = (vec![], vec![]);
    let mut kinds: Vec<&str> = vec![];
    let mark = |kinds: &mut Vec<&str>, k: &'static str, before: usize, now: usize| if now > before && !kinds.contains(&k) { kinds.push(k) };
    let n = items.len();
    for (t, c) in scope_lines(ctx, &IN_SCOPE_HEADS, &OUT_SCOPE_HEADS, &["pengembang", "brd"], None) {
        let mut r = ref_of_chunk(ctx.project_id, &c);
        r.source_field = f.label.clone();
        add_item(&mut items, &mut refs, t, r);
    }
    mark(&mut kinds, "bagian ruang lingkup di BRD/Pengembang", n, items.len());
    let n = items.len();
    for (t, r) in rtm_items(ctx, f) {
        add_item(&mut items, &mut refs, t, r);
    }
    mark(&mut kinds, "tabel Requirement Traceability Matrix", n, items.len());
    let n = items.len();
    for ft in features {
        let name = if ft.parts.is_empty() { ft.name.clone() } else { format!("{} ({})", ft.name, ft.parts.join("; ")) };
        // an item the other sources already name is kept as it is, without the page's headings
        let covered = items.iter().any(|i| { let (iw, fw) = (word_set(i), word_set(&ft.name)); iw.is_subset(&fw) || fw.is_subset(&iw) });
        if !covered {
            add_item(&mut items, &mut refs, name, feature_ref(ctx.project_id, ft, f));
        }
    }
    mark(&mut kinds, "isi page System Design", n, items.len());
    if items.is_empty() {
        let n = items.len();
        for (t, r) in brd_feature_headings(ctx, f) {
            add_item(&mut items, &mut refs, t, r);
        }
        mark(&mut kinds, "bagian kebutuhan fungsional di BRD", n, items.len());
    }
    if items.is_empty() {
        return None;
    }
    let mut d = base(f, sec, FieldStatus::Suggested, format!("Dianalisis dari {}; perlu konfirmasi user", kinds.join(", ")));
    d.origin = Some(Origin::Extracted);
    d.proposed = Some(bullets(&items));
    d.sources = refs;
    Some(d)
}
/// User rule for the TMP Test Basis table (deterministic, no retrieval, no LLM): the Information
/// cell of the "Requirement" row links the BRD page the user entered, the one of the "System
/// Design" row links the Pengembang child page titled "System Design" (else the Pengembang page).
/// The link is written after the cell's text ("BRD :", "DSN :") as a Confluence page link; the
/// value is the page title, editable in review. `None` for any other field.
pub fn draft_test_basis(
    project_id: &str,
    f: &FieldInput,
    brd: Option<&crate::services::source_pages::TestBasisPage>,
    design: Option<&crate::services::source_pages::TestBasisPage>,
) -> Option<FieldDraft> {
    if tmp_section(&f.section_path).map(|s| s.section) != Some(TmpSection::TestBasis) || !is_fillable(f.class) {
        return None;
    }
    let row = f.label.as_deref().and_then(|l| l.rsplit_once(": ")).map(|(r, _)| r.trim().trim_end_matches('*').trim().to_lowercase())?;
    let (page, missing, doc_type) = if row.starts_with("requirement") {
        (brd, "Page BRD tidak terbaca", "brd")
    } else if row.starts_with("system design") {
        (design, "Page Pengembang tidak terbaca", "pengembang")
    } else {
        return None;
    };
    let sec = Some("Test Basis");
    let Some(p) = page else {
        let mut d = base(f, sec, FieldStatus::Missing, missing.into());
        d.link_field = true;
        return Some(d);
    };
    let mut d = base(f, sec, FieldStatus::Suggested, format!("{}; perlu konfirmasi user", p.note));
    d.origin = Some(Origin::Composed);
    d.link_field = true;
    d.proposed = Some(p.title.clone());
    d.target = Some(FieldTarget::PageLink { prefix: f.existing.trim().to_string(), space_key: p.space_key.clone() });
    d.sources = vec![page_source(project_id, p, doc_type, f)];
    Some(d)
}

pub(crate) fn page_source(project_id: &str, p: &crate::services::source_pages::TestBasisPage, doc_type: &str, f: &FieldInput) -> SourceRef {
    SourceRef {
        project_id: project_id.to_string(),
        source_document_id: p.page_id.clone(),
        source_title: p.title.clone(),
        source_page_id: Some(p.page_id.clone()),
        source_document_type: Some(doc_type.into()),
        source_version: p.version.clone(),
        source_section: None,
        source_field: f.label.clone(),
        source_url: Some(p.url.clone()),
        retrieved_at: chrono::Utc::now().to_rfc3339(),
        chunk_id: None,
        similarity_score: None,
        embedding_model: None,
        priority: None,
    }
}

/// What the TMP-only rules need besides the field.
pub struct TmpRules<'a> {
    /// Perencanaan: the BRD page. Pengembangan: the Pengembang page. `None` = page not read.
    pub brd: Option<&'a crate::services::source_pages::TestBasisPage>,
    pub pengembang: Option<&'a crate::services::source_pages::TestBasisPage>,
}

fn clean_label(s: &str) -> String {
    s.trim().trim_end_matches('*').trim().to_lowercase()
}

/// (row, column) of a field label ("Perencanaan: Link"); a label without a row has an empty row.
fn row_col(f: &FieldInput) -> (String, String) {
    let l = f.label.as_deref().unwrap_or("");
    match l.rsplit_once(": ") {
        Some((r, c)) => (clean_label(r), clean_label(c)),
        None => (String::new(), clean_label(l)),
    }
}

/// TMP parts the user fills by hand (never generated, never Missing, not in the review list, so
/// untouched on publish), matched by heading path and column/row name, case-insensitive:
/// Constraint (Assumption stays generated), the UQA row, 5.1 Roles And Responsibilities, all of 6. Test
/// Status Report (the UQA issue is only a hint in the preview, see uqa_lookup::hints), and 7. Approval Form.
pub fn is_tmp_manual(f: &FieldInput) -> bool {
    let heads: Vec<String> = f.section_path.iter().map(|h| h.to_lowercase()).collect();
    let under = |k: &str| heads.iter().any(|h| h.contains(k));
    let (row, col) = row_col(f);
    under("approval form")
        || under("roles and responsibilities")
        || under("staffing")
        || under("test status report")
        || (under("assumption") && col == "constraint")
        || row == "uqa"
        || (row.is_empty() && col == "uqa")
}

/// TMP-only rules, in front of retrieval (no embedding, no LLM). `None` = the normal pipeline.
/// 1. Manual parts: Skipped with `MANUAL_REASON`.
/// 2. Checklist Perencanaan / Pengembangan: a page link, Composed + Suggested (as the gold TMP:
///    a link to the BRD page / the Pengembang page in the "Link" column).
pub fn draft_tmp_rules(project_id: &str, f: &FieldInput, x: &TmpRules<'_>) -> Option<FieldDraft> {
    let sec = tmp_section(&f.section_path).map(|s| s.name);
    if is_tmp_manual(f) {
        return Some(base(f, sec, FieldStatus::Skipped, MANUAL_REASON.into()));
    }
    if !is_fillable(f.class) {
        return None;
    }
    let (row, col) = row_col(f);
    if col == "link" && f.section_path.is_empty() && matches!(row.as_str(), "perencanaan" | "pengembangan") {
        let (page, missing, doc_type) = if row == "perencanaan" { (x.brd, "Page BRD tidak terbaca", "brd") } else { (x.pengembang, "Page Pengembang tidak terbaca", "pengembang") };
        let sec = Some("Checklist");
        let Some(p) = page else {
            let mut d = base(f, sec, FieldStatus::Missing, missing.into());
            d.link_field = true;
            return Some(d);
        };
        let mut d = base(f, sec, FieldStatus::Suggested, format!("link ke {}; perlu konfirmasi user", p.title));
        d.origin = Some(Origin::Composed);
        d.link_field = true;
        d.proposed = Some(p.title.clone());
        let anchor = f.label.as_deref().and_then(|l| l.rsplit_once(": ")).map(|(r, _)| r.trim().to_string())?;
        // text the template keeps before the placeholder ("Bagian : <Link>")
        let prefix = f.existing.split_once("<Link>").map(|(p, _)| p.trim().to_string()).unwrap_or_default();
        d.target = Some(FieldTarget::AnchoredCell { anchor, space_key: p.space_key.clone(), prefix });
        d.sources = vec![page_source(project_id, p, doc_type, f)];
        return Some(d);
    }
    None
}
/// Draft one field. `query` is the field's query embedding (or the reason it could not be made).
/// The caller runs fields one after another (FR-009: no parallel generation).
pub fn draft_field(
    ctx: &DraftContext<'_>,
    f: &FieldInput,
    query: Result<Vec<f64>, String>,
    composed: Option<&ComposedInput>,
) -> FieldDraft {
    let spec = tmp_section(&f.section_path);
    let sec = spec.map(|s| s.name);
    if is_fillable(f.class) && is_manual_only(f) {
        return base(f, sec, FieldStatus::Skipped, MANUAL_REASON.into());
    }
    // Protected content is never touched, whatever the sources say.
    if f.class == ContentClass::RequiresConfirmation {
        return base(f, sec, FieldStatus::RequiresConfirmation, "belum jelas ini contoh template atau isi project; cek dan isi manual".into());
    }
    if !is_fillable(f.class) {
        return base(f, sec, FieldStatus::Skipped, "bagian tetap dari template, tidak diubah".to_string());
    }
    // Row numbers and checklist ids ("1", "41 42 43 44 45") are template structure, never a value.
    let ex = f.existing.trim();
    if !ex.is_empty() && ex.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '.') {
        return base(f, sec, FieldStatus::Skipped, "nomor baris atau ID checklist template; tidak diisi".into());
    }
    // A cell in an "Item" / "No" column names its row ("Test Design Techniques"): template structure.
    if f.label.as_deref().map(|l| l.rsplit_once(": ").map_or(l, |(_, c)| c).trim().trim_end_matches('*').trim().to_lowercase()).is_some_and(|c| c == "item" || c == "no") {
        return base(f, sec, FieldStatus::Skipped, "nama baris template; tidak diisi".into());
    }
    // Dates, schedules and PIC are project data that BRD/Pengembang text does not settle: filled by hand.
    if f.label.as_deref().is_some_and(|l| {
        let l = l.to_lowercase();
        ["schedule", "jadwal", "tanggal", "date", "pic"].iter().any(|k| l.split(|c: char| !c.is_alphanumeric()).any(|w| w == *k))
    }) {
        return base(f, sec, FieldStatus::Missing, "tanggal, jadwal atau PIC diisi manual".into());
    }
    // Guideline text of the template ("Defines the specific name ...") sits in a cell with no column name: no source can answer it.
    if f.label.as_deref().map_or(true, |l| l.trim().is_empty()) && matches!(f.class, ContentClass::TemplateExample | ContentClass::ReplaceableContent) && f.section_path.len() > 1 && f.existing.split_whitespace().count() >= 6 && f.existing.trim_end().ends_with('.') {
        return base(f, sec, FieldStatus::Skipped, "teks panduan template tanpa nama kolom; tidak diisi".into());
    }
    if is_actual_result(f) {
        return base(f, sec, FieldStatus::Skipped, "hasil test yang sebenarnya (actual result) tidak pernah diisi sistem".into());
    }

    // Test Basis is filled by `draft_test_basis` from the pages themselves; nothing is retrieved for it.
    if spec.map(|s| s.section) == Some(TmpSection::TestBasis) {
        return base(f, sec, FieldStatus::Skipped, "Test Basis diisi dari page BRD/Pengembang".into());
    }
    if spec.map(|s| s.mechanism) == Some(Mechanism::Composed) {
        let s = spec.unwrap();
        return match composed {
            Some(c) if !c.text.trim().is_empty() && !c.source_document_id.trim().is_empty() => {
                let mut d = base(f, sec, FieldStatus::Filled, format!("disusun dari {}", s.primary_source));
                d.origin = Some(Origin::Composed);
                d.proposed = Some(c.text.trim().to_string());
                d.sources = vec![SourceRef {
                    project_id: ctx.project_id.to_string(),
                    source_document_id: c.source_document_id.clone(),
                    source_title: c.source_document_id.clone(),
                    source_page_id: None,
                    source_document_type: Some(c.source_document_type.clone()),
                    source_version: None,
                    source_section: sec.map(String::from),
                    source_field: f.label.clone(),
                    source_url: c.source_url.clone(),
                    retrieved_at: chrono::Utc::now().to_rfc3339(),
                    chunk_id: None,
                    similarity_score: None,
                    embedding_model: None,
                    priority: None,
                }];
                d
            }
            _ => base(f, sec, FieldStatus::Missing, format!("tidak ada data {} untuk section ini", s.primary_source)),
        };
    }

    if let Some(d) = draft_scope(ctx, f, &[]) {
        return d;
    }
    // A dash in a required (starred) column is the answer "none": already filled, left as it is.
    if matches!(f.existing.trim(), "-" | "\u{2013}" | "\u{2014}") && f.label.as_deref().is_some_and(|l| l.trim_end().ends_with('*')) {
        return base(f, sec, FieldStatus::Skipped, "sudah diisi \"-\" (tidak ada); dihitung sebagai nilai".into());
    }
    // Links are addresses: never written from prose. The automatic link replacement or Edit does it.
    if crate::services::field_label::is_link_label(f.label.as_deref()) {
        return base(f, sec, FieldStatus::Missing, "ini kolom link; alamat tidak diambil dari teks sumber, isi manual lewat Edit".into());
    }
    let q = match query {
        Ok(q) if !q.is_empty() => q,
        Ok(_) => return base(f, sec, FieldStatus::Missing, "pencarian sumber tidak bisa dijalankan (teks pencarian kosong)".into()),
        Err(e) => return base(f, sec, FieldStatus::Missing, format!("pencarian sumber tidak bisa dijalankan, model embedding tidak tersedia ({e})")),
    };
    let params = RetrievalParams {
        project_id: ctx.project_id,
        embedding_model: ctx.embedding_model,
        top_k: ctx.top_k,
        min_similarity: ctx.min_similarity,
        allow_draft: ctx.allow_draft,
        document_type: ctx.document_type,
        excluded_sources: ctx.excluded_sources,
    };
    let mut r = match retrieve(ctx.rag, &params, &q) {
        Ok(r) => r,
        Err(e) => return base(f, sec, FieldStatus::Missing, e),
    };
    // Every field must be about its topic.
    r.hits.retain(|h| names_the_topic(f, h));
    // Risk rows come from a risk section of the sources, not from any row that mentions a risk word.
    if matches!(spec.map(|s| s.section), Some(TmpSection::ProductRisk | TmpSection::ProjectRisk)) {
        r.hits.retain(|h| {
            let where_ = format!("{} {}", h.reference.source_section.as_deref().unwrap_or(""), h.reference.source_title).to_lowercase();
            ["risk", "risiko", "resiko"].iter().any(|w| where_.contains(w))
        });
    }
    let Some(top) = r.top_score else {
        return base(f, sec, FieldStatus::Missing, "Belum ada sumber yang cocok di page BRD/Pengembang".into());
    };
    if r.hits.is_empty() {
        let (status, reason) = if top >= ctx.min_similarity {
            (FieldStatus::Missing, format!("Sumber yang mirip tidak menyebut topik field ini (skor tertinggi {:.2})", top).replace('.', ","))
        } else {
            (FieldStatus::RequiresConfirmation, no_match_reason(top, ctx.min_similarity))
        };
        let mut d = base(f, sec, status, reason);
        d.top_score = Some(top);
        return d;
    }

    let (value, used): (String, &[Hit]) = match spec.map(|s| s.section) {
        Some(TmpSection::ItemsScope) => (
            r.hits.iter().map(|h| format!("- {}", quote(&h.content))).collect::<Vec<_>>().join("\n"),
            &r.hits[..],
        ),
        _ => {
            let h = &r.hits[0];
            (
                format!(
                    "\"{}\" (Sumber: {}{})",
                    quote(&h.content),
                    h.reference.source_title,
                    h.reference.source_section.as_ref().map(|s| format!(", {s}")).unwrap_or_default()
                ),
                &r.hits[..1],
            )
        }
    };
    // L3 (optional) runs afterwards in `llm_generation::refine_drafts`.
    let mut d = base(f, sec, FieldStatus::Filled, "Diambil dari page BRD/Pengembang".into());
    d.origin = Some(Origin::Extracted);
    d.proposed = Some(value);
    d.sources = used
        .iter()
        .map(|h| {
            let mut s = h.reference.clone();
            s.source_field = f.label.clone();
            s
        })
        .collect();
    d.top_score = Some(top);
    d
}

// ---------- Template Example Jira macros and links ----------

/// One Template Example value inside a Jira macro or a link that the generator may replace.
#[derive(Debug, Clone)]
pub struct ValueInput {
    pub key: String,
    pub section_path: Vec<String>,
    pub label: String,
    /// `None` = a link that cannot be addressed (`ac:link` to a Confluence page).
    pub target: Option<FieldTarget>,
    pub existing: String,
    /// Retrieval query for links.
    pub query_text: String,
}

/// Find the Template Example Jira macro params and link values of `storage` (the page the
/// elements were parsed from). Ordinals are counted over all macros/links, not only the examples.
pub fn value_inputs(els: &[Element], classes: &[Classification], storage: &str) -> Vec<ValueInput> {
    let (mut jira_n, mut link_n) = (0usize, 0usize);
    let mut out = Vec::new();
    for (el, cl) in els.iter().zip(classes) {
        let is_jira = el.kind == ElementKind::Macro && el.attrs.get("name").is_some_and(|n| n == "jira");
        let is_href = el.kind == ElementKind::Link && el.attrs.contains_key("href");
        let ordinal = if is_jira {
            jira_n += 1;
            jira_n - 1
        } else if is_href {
            link_n += 1;
            link_n - 1
        } else {
            0
        };
        if cl.class != ContentClass::TemplateExample {
            continue;
        }
        let mk = |suffix: &str, label: &str, target: Option<FieldTarget>, existing: String, q: &str| ValueInput {
            key: format!("{}#{suffix}", el.key),
            section_path: el.section_path.clone(),
            label: label.to_string(),
            target,
            existing,
            query_text: q.to_string(),
        };
        if is_jira {
            for param in ["jqlQuery", "key"] {
                let t = FieldTarget::JiraParam { ordinal, param: param.into() };
                if let Some(v) = tv::read(storage, &t) {
                    out.push(mk(param, &format!("Jira macro: {param}"), Some(t), v, ""));
                }
            }
        } else if is_href {
            let q = if el.text.trim().is_empty() { el.section_path.join(" ") } else { el.text.clone() };
            let t = FieldTarget::LinkHref { ordinal };
            if let Some(v) = tv::read(storage, &t) {
                out.push(mk("href", "Link: href", Some(t), v, &q));
            }
            let t = FieldTarget::LinkText { ordinal };
            if let Some(v) = tv::read(storage, &t) {
                out.push(mk("text", "Link: teks", Some(t), v, &q));
            }
        } else if el.kind == ElementKind::Link {
            out.push(mk("ac-link", "Link ke halaman Confluence", None, el.text.clone(), &el.text));
        }
    }
    out
}

fn value_field(v: &ValueInput) -> FieldInput {
    FieldInput { key: v.key.clone(), section_path: v.section_path.clone(), label: Some(v.label.clone()), class: ContentClass::TemplateExample, existing: v.existing.clone() }
}

fn composed_draft(v: &ValueInput, status: FieldStatus, reason: String, proposed: Option<String>, sources: Vec<SourceRef>) -> FieldDraft {
    let mut d = base(&value_field(v), None, status, reason);
    d.target = v.target.clone();
    d.section = Some(if matches!(v.target, Some(FieldTarget::JiraParam { .. })) { "Jira macro" } else { "Link" });
    if status == FieldStatus::Suggested {
        d.origin = Some(Origin::Composed);
        d.proposed = proposed;
        d.sources = sources;
    }
    d
}

/// Jira macro param: `jqlQuery` becomes `project = <active project key>`. The project key is
/// the session project; nothing else is ever used. A single-issue `key` needs an issue number
/// that no source gives, so it is left for the reviewer.
pub fn draft_jira_value(ctx: &DraftContext<'_>, v: &ValueInput) -> FieldDraft {
    let pid = ctx.project_id.trim();
    if !tv::is_project_key(pid) {
        return composed_draft(v, FieldStatus::Missing, "project aktif bukan project key Jira (huruf besar, mis. ABC); isi manual".into(), None, vec![]);
    }
    let Some(FieldTarget::JiraParam { param, .. }) = &v.target else {
        return composed_draft(v, FieldStatus::Missing, "target macro tidak dikenal".into(), None, vec![]);
    };
    if param == "key" {
        return composed_draft(v, FieldStatus::RequiresConfirmation, format!("key issue butuh nomor issue (mis. {pid}-123) yang tidak ada di sumber; isi lewat Edit"), None, vec![]);
    }
    let proposed = format!("project = {pid}");
    if v.existing.trim() == proposed {
        return composed_draft(v, FieldStatus::Skipped, "sudah memakai project aktif".into(), None, vec![]);
    }
    let source = SourceRef {
        project_id: pid.to_string(),
        source_document_id: format!("project:{pid}"),
        source_title: "Project aktif (project key Jira)".into(),
        source_page_id: None,
        source_document_type: Some("project".into()),
        source_version: None,
        source_section: Some("Jira project key".into()),
        source_field: Some(v.label.clone()),
        source_url: None,
        retrieved_at: chrono::Utc::now().to_rfc3339(),
        chunk_id: None,
        similarity_score: None,
        embedding_model: None,
        priority: None,
    };
    composed_draft(v, FieldStatus::Suggested, "diganti dengan project key dari project aktif".into(), Some(proposed), vec![source])
}

/// Link: href and text come from the best source of the active project at or above
/// `min_similarity`. `confluence_base` builds the URL when the source has only a page id.
/// Below the threshold or without a usable URL nothing is invented.
pub fn draft_link_values(ctx: &DraftContext<'_>, href: &ValueInput, text: Option<&ValueInput>, query: Result<Vec<f64>, String>, confluence_base: &str) -> Vec<FieldDraft> {
    let all = |status: FieldStatus, reason: String, top: Option<f64>| -> Vec<FieldDraft> {
        std::iter::once(href).chain(text).map(|v| {
            let mut d = composed_draft(v, status, reason.clone(), None, vec![]);
            d.top_score = top;
            d
        }).collect()
    };
    if href.target.is_none() {
        return all(FieldStatus::RequiresConfirmation, "link ke halaman Confluence (ac:link) tidak dapat diganti otomatis; ganti manual".into(), None);
    }
    let q = match query {
        Ok(q) if !q.is_empty() => q,
        Ok(_) => return all(FieldStatus::Missing, "pencarian sumber tidak bisa dijalankan (teks pencarian kosong)".into(), None),
        Err(e) => return all(FieldStatus::Missing, format!("pencarian sumber tidak bisa dijalankan, model embedding tidak tersedia ({e})"), None),
    };
    let params = RetrievalParams {
        project_id: ctx.project_id,
        embedding_model: ctx.embedding_model,
        top_k: ctx.top_k,
        min_similarity: ctx.min_similarity,
        allow_draft: ctx.allow_draft,
        document_type: ctx.document_type,
        excluded_sources: ctx.excluded_sources,
    };
    let r = match retrieve(ctx.rag, &params, &q) {
        Ok(r) => r,
        Err(e) => return all(FieldStatus::Missing, e, None),
    };
    let Some(top) = r.top_score else {
        return all(FieldStatus::Missing, "Belum ada sumber yang cocok di page BRD/Pengembang untuk link ini".into(), None);
    };
    let Some(hit) = r.hits.first() else {
        return all(FieldStatus::RequiresConfirmation, no_match_reason(top, ctx.min_similarity), Some(top));
    };
    let r = &hit.reference;
    let url = r.source_url.clone().or_else(|| {
        r.source_page_id.as_ref().filter(|_| !confluence_base.trim().is_empty()).map(|id| format!("{}/pages/viewpage.action?pageId={id}", confluence_base.trim_end_matches('/')))
    });
    let url_ok = url.as_ref().filter(|u| href.target.as_ref().is_some_and(|t| tv::validate(t, u).is_ok()));
    let Some(url) = url_ok else {
        return all(FieldStatus::RequiresConfirmation, format!("sumber '{}' tidak punya URL http(s)", r.source_title), Some(top));
    };
    let mut out = Vec::new();
    for (v, value) in std::iter::once((href, url.clone())).chain(text.map(|t| (t, r.source_title.clone()))) {
        let valid = v.target.as_ref().is_some_and(|t| tv::validate(t, &value).is_ok());
        let mut d = if valid {
            let mut src = r.clone();
            src.source_field = Some(v.label.clone());
            composed_draft(v, FieldStatus::Suggested, "diganti dengan sumber dari project aktif".into(), Some(value), vec![src])
        } else {
            composed_draft(v, FieldStatus::Missing, "judul sumber tidak valid untuk teks link".into(), None, vec![])
        };
        d.top_score = Some(top);
        out.push(d);
    }
    out
}

// ---------- FR-014 ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    pub key: String,
    pub rule: &'static str,
    pub detail: String,
}

/// Validate before preview. Any violation means the output is not a ready draft.
/// shortcut: field-type checks are not made (all fields are text); structure/protected content
/// is checked through classes, not by re-diffing the page (FR-017 does that).
pub fn validate_drafts(project_id: &str, drafts: &[FieldDraft]) -> Vec<Violation> {
    let mut v = Vec::new();
    let mut add = |d: &FieldDraft, rule: &'static str, detail: String| {
        v.push(Violation { key: d.key.clone(), rule, detail })
    };
    for d in drafts {
        let has_value = d.proposed.as_deref().map(|p| !p.trim().is_empty()).unwrap_or(false);
        for s in &d.sources {
            if s.project_id != project_id {
                add(d, "foreign_project_reference", format!("source {} belongs to {}", s.source_document_id, s.project_id));
            }
        }
        if d.status == FieldStatus::Filled {
            if !has_value {
                add(d, "empty_value", "Filled without a value".into());
            }
            if d.sources.is_empty() {
                add(d, "no_source_reference", "fact without source reference".into());
            }
            if d.actual_result {
                add(d, "actual_result_filled", "actual result must never be filled".into());
            }
            if !is_fillable(d.class) {
                add(d, "protected_content_changed", format!("{:?} must not change", d.class));
            }
            if d.origin.is_none() {
                add(d, "no_origin", "origin missing".into());
            }
        } else if has_value && d.status != FieldStatus::Suggested {
            add(d, "value_without_fill", format!("{:?} carries a value", d.status));
        }
        if d.status == FieldStatus::Suggested && d.sources.is_empty() && !has_value {
            add(d, "empty_value", "Suggested without a value".into());
        }
        // Suggested waits for the user; a manual-only field (PIC, DAST, Pentest) is the user's by rule.
        if d.class == ContentClass::RequiredEmptyField
            && !matches!(d.status, FieldStatus::Filled | FieldStatus::Missing | FieldStatus::RequiresConfirmation | FieldStatus::Suggested)
            && d.reason != MANUAL_REASON
        {
            add(d, "mandatory_not_marked", "required field must be filled or marked missing".into());
        }
        if d.origin == Some(Origin::Llm) && d.grounded != Some(true) {
            add(d, "llm_not_grounded", "LLM output has not passed the grounding check".into());
        }
    }
    v
}

// ---------- FR-008 ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSource {
    pub source_document_id: String,
    pub title: String,
    pub version: Option<String>,
    pub document_type: Option<String>,
    pub index_status: Option<IndexStatus>,
    pub sections: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPreview {
    pub project_id: String,
    pub document_type: String,
    pub template_id: String,
    pub template_version: String,
    pub sources: Vec<PreviewSource>,
    /// Fields/sections with no usable source.
    pub unavailable: Vec<String>,
    /// shortcut: conflict detection between sources needs semantic comparison; always empty now.
    pub conflicts: Vec<String>,
    pub excluded_sources: Vec<String>,
    /// "no_llm" or "llm".
    pub mode: &'static str,
    pub llm_model: Option<String>,
    /// Generate sources (developer + BRD pages): pages used, pages not read, index status, notes.
    pub source_pages: Option<crate::services::source_pages::SourcesReport>,
    /// Set when the page is filled by hand (Screen Capture): one collapsed line, no fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual_note: Option<&'static str>,
}

#[allow(clippy::too_many_arguments)]
pub fn build_preview(
    project_id: &str,
    document_type: &str,
    template_id: &str,
    template_version: &str,
    drafts: &[FieldDraft],
    index_status: &BTreeMap<String, IndexStatus>,
    excluded: &HashSet<String>,
    llm: Option<&str>,
) -> ContextPreview {
    let mut by_doc: BTreeMap<String, PreviewSource> = BTreeMap::new();
    let mut unavailable = Vec::new();
    for d in drafts {
        if matches!(d.status, FieldStatus::Missing | FieldStatus::RequiresConfirmation) {
            unavailable.push(d.section.map(|s| format!("{s} ({})", d.key)).unwrap_or_else(|| d.key.clone()));
        }
        for s in &d.sources {
            let e = by_doc.entry(s.source_document_id.clone()).or_insert_with(|| PreviewSource {
                source_document_id: s.source_document_id.clone(),
                title: s.source_title.clone(),
                version: s.source_version.clone(),
                document_type: s.source_document_type.clone(),
                index_status: index_status.get(&s.source_document_id).copied(),
                sections: vec![],
            });
            if let Some(sec) = &s.source_section {
                if !e.sections.contains(sec) {
                    e.sections.push(sec.clone());
                }
            }
        }
    }
    let mut excluded: Vec<String> = excluded.iter().cloned().collect();
    excluded.sort();
    ContextPreview {
        project_id: project_id.to_string(),
        document_type: document_type.to_string(),
        template_id: template_id.to_string(),
        template_version: template_version.to_string(),
        sources: by_doc.into_values().collect(),
        unavailable,
        conflicts: vec![],
        excluded_sources: excluded,
        mode: if llm.is_some() { "llm" } else { "no_llm" },
        llm_model: llm.map(String::from),
        source_pages: None,
        manual_note: None,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftReport {
    pub fields: Vec<FieldDraft>,
    pub violations: Vec<Violation>,
    /// False when any violation exists: the output must not be shown as a ready draft.
    pub ready: bool,
}

pub fn finish(project_id: &str, fields: Vec<FieldDraft>) -> DraftReport {
    let violations = validate_drafts(project_id, &fields);
    DraftReport { ready: violations.is_empty(), fields, violations }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "embeddinggemma";

    fn store() -> (RagService, std::path::PathBuf) {
        let p = std::env::temp_dir().join(format!("qab_draft_{}", uuid::Uuid::new_v4()));
        (RagService::open(p.clone()), p)
    }
    fn chunk(id: &str, project: &str, model: &str, doc_type: &str, emb: Vec<f64>) -> VectorChunk {
        VectorChunk {
            id: id.into(),
            source: "confluence".into(),
            source_id: format!("doc-{id}"),
            source_title: format!("Doc {id}"),
            content: format!("isi {id}"),
            embedding: emb,
            indexed_at: "2026-01-01T00:00:00Z".into(),
            project_id: Some(project.into()),
            embedding_model: Some(model.into()),
            document_type: Some(doc_type.into()),
            section: Some("Risk > Product Risk".into()),
            ..Default::default()
        }
    }
    fn field(class: ContentClass, section: &str) -> FieldInput {
        FieldInput { key: "k1".into(), section_path: vec![section.into()], label: None, class, existing: "".into() }
    }
    fn ctx<'a>(rag: &'a RagService, ex: &'a HashSet<String>) -> DraftContext<'a> {
        DraftContext { rag, project_id: "P1", embedding_model: M, top_k: 5, min_similarity: 0.5, allow_draft: false, document_type: None, excluded_sources: ex }
    }
    fn q() -> Result<Vec<f64>, String> {
        Ok(vec![1.0, 0.0])
    }
    /// unit vector at the given cosine to [1, 0]
    fn at(cos: f64) -> Vec<f64> {
        vec![cos, (1.0 - cos * cos).sqrt()]
    }

    #[test]
    fn below_min_similarity_is_never_filled() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", at(0.3))).unwrap();
        let ex = HashSet::new();
        let d = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Product Risk"), q(), None);
        assert_eq!(d.status, FieldStatus::RequiresConfirmation);
        assert!(d.proposed.is_none() && d.sources.is_empty());
        assert!((d.top_score.unwrap() - 0.3).abs() < 1e-9);
        assert!(d.reason.contains("skor tertinggi 0,30") && d.reason.contains("Belum ada sumber yang cocok"), "{}", d.reason);
        // nothing at all -> Missing
        let (empty, p2) = store();
        let d = draft_field(&ctx(&empty, &ex), &field(ContentClass::EmptyField, "Product Risk"), q(), None);
        assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::Missing, true));
        // failed embedding -> Missing
        let d = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Product Risk"), Err("down".into()), None);
        assert_eq!(d.status, FieldStatus::Missing);
        let d = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Product Risk"), Ok(vec![f64::NAN, 0.0]), None);
        assert!(d.proposed.is_none());
        drop((rag, empty));
        let _ = (std::fs::remove_dir_all(p), std::fs::remove_dir_all(p2));
    }

    #[test]
    fn boundary_exactly_min_passes_just_below_does_not() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        let ex = HashSet::new();
        let mut c = ctx(&rag, &ex);
        c.min_similarity = 1.0;
        assert_eq!(draft_field(&c, &field(ContentClass::EmptyField, "Product Risk"), q(), None).status, FieldStatus::Filled);
        c.min_similarity = 1.0000001;
        assert_eq!(draft_field(&c, &field(ContentClass::EmptyField, "Product Risk"), q(), None).status, FieldStatus::RequiresConfirmation);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn other_project_and_other_model_never_appear() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("x", "P2", M, "requirement", vec![1.0, 0.0])).unwrap(); // perfect match, other project
        rag.upsert_chunk(chunk("y", "P1", "bge-m3", "requirement", vec![1.0, 0.0])).unwrap(); // other model
        let mut legacy = chunk("z", "P1", M, "requirement", vec![1.0, 0.0]);
        legacy.project_id = None; // legacy chunk without project
        rag.upsert_chunk(legacy).unwrap();
        rag.upsert_chunk(chunk("w", "P1", M, "requirement", vec![1.0, 0.0, 0.0])).unwrap(); // other vector length
        let ex = HashSet::new();
        let d = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Product Risk"), q(), None);
        assert_eq!(d.status, FieldStatus::Missing);
        assert!(d.proposed.is_none() && d.sources.is_empty());
        // empty project id is rejected, not widened
        let mut c = ctx(&rag, &ex);
        c.project_id = " ";
        assert_eq!(draft_field(&c, &field(ContentClass::EmptyField, "Product Risk"), q(), None).status, FieldStatus::Missing);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn fills_with_full_source_reference_in_priority_order() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("g", "P1", M, "guideline", vec![1.0, 0.0])).unwrap(); // best score, weaker priority
        rag.upsert_chunk(chunk("r", "P1", M, "requirement", at(0.8))).unwrap();
        rag.upsert_chunk(chunk("t", "P1", M, "template", vec![1.0, 0.0])).unwrap(); // structure only
        rag.upsert_chunk(chunk("d", "P1", M, "tmp", vec![1.0, 0.0])).unwrap(); // draft, not allowed
        let ex = HashSet::new();
        let d = draft_field(&ctx(&rag, &ex), &field(ContentClass::RequiredEmptyField, "Product Risk"), q(), None);
        assert_eq!((d.status, d.origin), (FieldStatus::Filled, Some(Origin::Extracted)));
        let s = &d.sources[0];
        assert_eq!(s.chunk_id.as_deref(), Some("r"));
        assert_eq!((s.project_id.as_str(), s.embedding_model.as_deref()), ("P1", Some(M)));
        assert!((s.similarity_score.unwrap() - 0.8).abs() < 1e-9);
        assert!(d.proposed.unwrap().contains("isi r"));
        // draft allowed -> tmp draft becomes usable, template still not
        let mut c = ctx(&rag, &ex);
        c.allow_draft = true;
        let params = RetrievalParams { project_id: "P1", embedding_model: M, top_k: 5, min_similarity: 0.5, allow_draft: c.allow_draft, document_type: None, excluded_sources: &ex };
        let ids: Vec<_> = retrieve(&rag, &params, &[1.0, 0.0]).unwrap().hits.iter().map(|h| h.reference.chunk_id.clone().unwrap()).collect();
        assert_eq!(ids, vec!["r", "d", "g"]);
        // user-removed source is gone
        let mut ex2 = HashSet::new();
        ex2.insert("doc-r".to_string());
        let d = draft_field(&ctx(&rag, &ex2), &field(ContentClass::EmptyField, "Product Risk"), q(), None);
        assert_eq!(d.sources[0].chunk_id.as_deref(), Some("g"));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn protected_classes_and_actual_result_are_never_touched() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        let ex = HashSet::new();
        for class in [ContentClass::TemplateStructure, ContentClass::ReadOnly, ContentClass::ProjectData] {
            let d = draft_field(&ctx(&rag, &ex), &field(class, "Product Risk"), q(), None);
            assert_eq!(d.status, FieldStatus::Skipped, "{class:?}");
            assert!(d.proposed.is_none());
        }
        let d = draft_field(&ctx(&rag, &ex), &field(ContentClass::RequiresConfirmation, "Product Risk"), q(), None);
        assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::RequiresConfirmation, true));
        for class in [ContentClass::EmptyField, ContentClass::RequiredEmptyField, ContentClass::TemplateExample, ContentClass::ReplaceableContent] {
            let mut f = field(class, "Product Risk");
            f.label = Some("Risk".into());
            assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Filled, "{class:?}");
        }
        // template text with no column name is only replaced by a source whose title it names
        assert_eq!(draft_field(&ctx(&rag, &ex), &field(ContentClass::TemplateExample, "Product Risk"), q(), None).status, FieldStatus::Missing);
        // row numbers / checklist ids and dates are never filled
        let mut f = field(ContentClass::TemplateExample, "Product Risk");
        f.existing = "41 42 43".into();
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Skipped);
        let mut f = field(ContentClass::EmptyField, "Test Strategy");
        f.label = Some("Testing Schedule: Information".into());
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Missing);
        let mut f = field(ContentClass::TemplateExample, "Test Strategy");
        f.label = Some("Item".into());
        f.existing = "Test Design Techniques".into();
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Skipped);
        let mut f = field(ContentClass::EmptyField, "Product Risk");
        f.label = Some("Actual Result".into());
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Skipped);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn composed_sections_need_supplied_data() {
        let (rag, p) = store();
        let ex = HashSet::new();
        let f = field(ContentClass::EmptyField, "Approval Form");
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Missing);
        let blank = ComposedInput { text: "  ".into(), source_document_id: "WF".into(), source_document_type: "workflow".into(), source_url: None };
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), Some(&blank)).status, FieldStatus::Missing);
        let c = ComposedInput { text: "Maker: A".into(), source_document_id: "WF".into(), source_document_type: "workflow".into(), source_url: None };
        let d = draft_field(&ctx(&rag, &ex), &f, q(), Some(&c));
        assert_eq!((d.status, d.origin), (FieldStatus::Filled, Some(Origin::Composed)));
        assert_eq!(d.sources[0].project_id, "P1");
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn validation_blocks_foreign_refs_and_bad_output() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        let ex = HashSet::new();
        let good = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Product Risk"), q(), None);
        assert!(finish("P1", vec![good.clone()]).ready);
        let mut foreign = good.clone();
        foreign.sources[0].project_id = "P2".into();
        let r = finish("P1", vec![foreign]);
        assert!(!r.ready && r.violations[0].rule == "foreign_project_reference");
        let mut nosrc = good.clone();
        nosrc.sources.clear();
        assert!(!finish("P1", vec![nosrc]).ready);
        let mut prot = good.clone();
        prot.class = ContentClass::ReadOnly;
        assert!(finish("P1", vec![prot]).violations.iter().any(|v| v.rule == "protected_content_changed"));
        let mut llm = good.clone();
        llm.origin = Some(Origin::Llm);
        assert!(finish("P1", vec![llm.clone()]).violations.iter().any(|v| v.rule == "llm_not_grounded"));
        llm.grounded = Some(true);
        assert!(finish("P1", vec![llm]).ready);
        let mut ar = good.clone();
        ar.actual_result = true;
        assert!(finish("P1", vec![ar]).violations.iter().any(|v| v.rule == "actual_result_filled"));
        let mut sug = good;
        sug.status = FieldStatus::Suggested;
        assert!(!sug.is_fact());
        // required field silently skipped
        let mut req = field(ContentClass::RequiredEmptyField, "x");
        req.key = "r".into();
        let mut d = draft_field(&ctx(&rag, &ex), &req, Err("e".into()), None);
        assert_eq!(d.status, FieldStatus::Missing);
        assert!(finish("P1", vec![d.clone()]).ready);
        d.status = FieldStatus::Skipped;
        assert!(!finish("P1", vec![d]).ready);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn session_sections_status_and_preview() {
        assert!(require_project(&None).is_err());
        assert!(require_project(&Some("  ".into())).is_err());
        assert_eq!(require_project(&Some("P1".into())).unwrap(), "P1");

        let path = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(tmp_section(&path(&["Plan", "Product Risk"])).unwrap().section, TmpSection::ProductRisk);
        assert_eq!(tmp_section(&path(&["Items & Test Scope"])).unwrap().section, TmpSection::ItemsScope);
        assert_eq!(tmp_section(&path(&["Approval Form"])).unwrap().mechanism, Mechanism::Composed);
        assert!(tmp_section(&path(&["Risk"])).is_none());
        assert_eq!(TMP_SECTIONS.len(), 8);
        assert_eq!(DOCUMENT_TYPES.len(), 11);

        let mut c = chunk("a", "P1", M, "requirement", vec![1.0]);
        let refs = [&c];
        assert_eq!(index_status(&[], M, None, None), IndexStatus::NotIndexed);
        assert_eq!(index_status(&refs, M, None, None), IndexStatus::Indexed);
        assert_eq!(index_status(&refs, "other", None, None), IndexStatus::Outdated);
        assert_eq!(index_status(&refs, M, Some("2026-02-01T00:00:00Z"), None), IndexStatus::Outdated);
        assert_eq!(index_status(&refs, M, Some("2025-12-01T00:00:00Z"), None), IndexStatus::Indexed);
        assert_eq!(index_status(&refs, M, None, Some(JobState::Failed)), IndexStatus::Failed);
        assert_eq!(index_status(&[], M, None, Some(JobState::Running)), IndexStatus::Indexing);
        c.embedding_model = None;
        assert_eq!(index_status(&[&c], M, None, None), IndexStatus::Outdated);

        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        rag.upsert_chunk(chunk("b", "P2", M, "requirement", vec![1.0, 0.0])).unwrap();
        let pages = vec![
            PageInfo { id: "doc-a".into(), title: "A".into(), version: Some("2".into()), status: "current".into(), updated: None, related: vec![] },
            PageInfo { id: "doc-b".into(), title: "B".into(), version: None, status: "current".into(), updated: None, related: vec![] },
        ];
        let docs = list_documents(&rag, "P1", M, &pages).unwrap();
        assert_eq!(docs[0].index_status, IndexStatus::Indexed);
        assert_eq!(docs[1].index_status, IndexStatus::NotIndexed); // P2's chunks do not count for P1
        assert!(list_documents(&rag, "", M, &pages).is_err());

        let ex = HashSet::new();
        let mut risk = field(ContentClass::EmptyField, "Product Risk");
        risk.label = Some("Risk".into());
        let d = draft_field(&ctx(&rag, &ex), &risk, q(), None);
        assert!(d.proposed.as_ref().unwrap().contains("isi a"));
        // Test Basis is never retrieved
        let tbf = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Test Basis"), q(), None);
        assert_eq!((tbf.status, tbf.proposed.is_none()), (FieldStatus::Skipped, true));
        let miss = draft_field(&ctx(&rag, &ex), &field(ContentClass::EmptyField, "Staffing"), Ok(vec![0.0, 1.0]), None);
        let st = BTreeMap::from([("doc-a".to_string(), IndexStatus::Indexed)]);
        let pv = build_preview("P1", "tmp", "T1", "3", &[d, miss], &st, &HashSet::new(), None);
        assert_eq!(pv.sources.len(), 1);
        assert_eq!(pv.sources[0].index_status, Some(IndexStatus::Indexed));
        assert_eq!((pv.unavailable.len(), pv.mode), (1, "no_llm"));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn link_cells_are_never_filled_from_prose_and_reasons_are_plain() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        let ex = HashSet::new();
        let mut f = field(ContentClass::EmptyField, "Test Strategy");
        f.label = Some("Perencanaan: Link".into());
        let d = draft_field(&ctx(&rag, &ex), &f, q(), None);
        assert_eq!((d.status, d.proposed.is_none(), d.sources.is_empty()), (FieldStatus::Missing, true, true));
        assert!(d.link_field && d.reason.contains("kolom link"), "{}", d.reason);
        // a prose field with a weak source: plain words and comma decimals
        let (weak, p2) = store();
        weak.upsert_chunk(chunk("w", "P1", M, "requirement", at(0.21))).unwrap();
        let d = draft_field(&ctx(&weak, &ex), &field(ContentClass::EmptyField, "Product Risk"), q(), None);
        assert_eq!(d.reason, "Belum ada sumber yang cocok di page BRD/Pengembang (skor tertinggi 0,21; batas 0,50)");
        drop((rag, weak));
        let _ = (std::fs::remove_dir_all(p), std::fs::remove_dir_all(p2));
    }

    fn rtm_chunk(id: &str, title: &str, content: &str) -> VectorChunk {
        let mut c = chunk(id, "P1", M, "pengembang", vec![1.0, 0.0]);
        c.source_title = title.into();
        c.content = content.into();
        c
    }

    #[test]
    fn in_scope_is_copied_from_the_rtm_table_of_the_developer_pages() {
        let (rag, p) = store();
        rag.upsert_chunk(rtm_chunk("h", "Requirement Traceability Matrix (RTM)", "No | Functional Requirement / Product Backlog Item di BRD | System Design Link")).unwrap();
        rag.upsert_chunk(rtm_chunk("r1", "Requirement Traceability Matrix (RTM)", "1 | Update Parameter Prescreen | BRD 2.1.3 | Design A")).unwrap();
        rag.upsert_chunk(rtm_chunk("r2", "Requirement Traceability Matrix (RTM)", "2 | Update Parameter Dedup LOS | BRD 2.1.3 | Design B")).unwrap();
        // not the RTM, so never used
        rag.upsert_chunk(rtm_chunk("x", "Design A", "1 | Hal lain | bukan RTM | x")).unwrap();
        let ex = HashSet::new();
        let mut f = field(ContentClass::TemplateExample, "Items & Test Scope");
        f.section_path = vec!["3. Items & Test Scope".into(), "Feature / Requirement".into()];
        f.label = Some("In Scope *".into());
        let d = draft_field(&ctx(&rag, &ex), &f, Err("no embedding needed".into()), None);
        assert_eq!(d.status, FieldStatus::Suggested);
        assert_eq!(d.proposed.as_deref(), Some("- Update Parameter Prescreen\n- Update Parameter Dedup LOS"));
        assert_eq!(d.sources.len(), 2);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn a_similar_chunk_that_does_not_name_the_topic_is_not_used() {
        let (rag, p) = store();
        let mut c = chunk("a", "P1", M, "pengembang", vec![1.0, 0.0]);
        c.content = "40 | Nama Emergency Contact | Nama kontak darurat".into();
        c.section = Some("Data Fields".into());
        rag.upsert_chunk(c).unwrap();
        let ex = HashSet::new();
        let mut f = field(ContentClass::EmptyField, "Test Data & Environment");
        f.label = Some("Test Data".into()); // only generic words
        let d = draft_field(&ctx(&rag, &ex), &f, q(), None);
        assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::Missing, true));
        // a label that names the topic in another language still matches
        let mut c = chunk("b", "P1", M, "pengembang", vec![1.0, 0.0]);
        c.content = "Risiko data URL referral tidak akurat".into();
        rag.upsert_chunk(c).unwrap();
        let mut f = field(ContentClass::EmptyField, "Product Risk");
        f.label = Some("Risk".into());
        let d = draft_field(&ctx(&rag, &ex), &f, q(), None);
        assert_eq!(d.status, FieldStatus::Filled);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn template_guideline_text_without_a_column_name_is_left_alone() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        let ex = HashSet::new();
        let mut f = field(ContentClass::TemplateExample, "Test Data");
        f.section_path = vec!["Test Data & Environment".into(), "Test Data Requirement".into()];
        f.existing = "Defines the specific name and required values or ranges of the test data.".into();
        let d = draft_field(&ctx(&rag, &ex), &f, q(), None);
        assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::Skipped, true));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn risk_rows_come_only_from_a_risk_section_and_generic_labels_never_match() {
        let (rag, p) = store();
        let mut c = chunk("a", "P1", M, "pengembang", vec![1.0, 0.0]);
        c.content = "6. | Availability | risk of downtime is low".into();
        c.section = Some("1. Design Non Functional".into());
        rag.upsert_chunk(c).unwrap();
        let ex = HashSet::new();
        let mut f = field(ContentClass::EmptyField, "Project Risk");
        f.label = Some("Risk".into());
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Missing);
        // "Test Data Requirement" is only generic words: nothing fits
        let mut f = field(ContentClass::EmptyField, "Test Data & Environment");
        f.label = Some("Test Data Requirement".into());
        assert_eq!(draft_field(&ctx(&rag, &ex), &f, q(), None).status, FieldStatus::Missing);
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[tokio::test]
    async fn a_screen_capture_page_gets_no_draft_fields_and_no_llm_calls() {
        for (title, ty) in [
            ("02-02. CCPIABKKA Screen Capture UAT", "uat"),
            ("01-01. CCPIABKKA - Scenario Detail & Screen Capture SIT dan UAT", "sit"),
            ("03-03. CCPIABKKA - Screen  Capture Deployment Test", "dt"),
            ("anything", "screen_capture"),
        ] {
            assert!(is_screen_capture_page(title, ty), "{title}");
        }
        for title in ["01. System Integration Test For CCPIABKKA", "03. Deployment Test For X", "Screening parameter"] {
            assert!(!is_screen_capture_page(title, "sit"), "{title}");
        }
        let pv = manual_page_preview("P1", "uat", "uat", "3");
        assert_eq!(pv.manual_note, Some(SCREEN_CAPTURE_NOTE));
        assert!(pv.sources.is_empty() && pv.unavailable.is_empty(), "no source list and no Missing list");
        let report = finish("P1", vec![]);
        assert!(report.fields.is_empty() && report.ready);
        // the L3 step has nothing to send
        let calls = std::cell::Cell::new(0);
        let mut drafts = report.fields;
        let mut rx = tokio::sync::watch::channel(false).1;
        crate::services::llm_generation::refine_drafts("P1", &mut drafts, &std::collections::HashMap::new(), &crate::services::llm_generation::GenConfig::default(), &mut rx, |_p| {
            calls.set(calls.get() + 1);
            async { Ok(String::new()) }
        })
        .await;
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn pic_dast_and_pentest_are_manual_only_never_retrieved_or_missing() {
        let (rag, p) = store();
        rag.upsert_chunk(chunk("a", "P1", M, "requirement", vec![1.0, 0.0])).unwrap();
        let ex = HashSet::new();
        for (label, existing) in [
            (Some("DAST: Link"), "-"),
            (Some("Pentest: Link"), "-"),
            (Some("Penetration Test Ticket"), ""),
            (Some("Person in Charge"), ""),
            (Some("PIC *"), ""),
            (Some("Team Leader *: Responsibilities"), "PIC :"),
        ] {
            let mut f = field(ContentClass::RequiredEmptyField, "Staffing");
            f.label = label.map(String::from);
            f.existing = existing.into();
            assert!(is_manual_only(&f), "{label:?}");
            let d = draft_field(&ctx(&rag, &ex), &f, q(), None);
            assert_eq!((d.status, d.reason.as_str(), d.proposed.is_none(), d.sources.is_empty()), (FieldStatus::Skipped, MANUAL_REASON, true, true), "{label:?}");
            assert!(validate_drafts("P1", &[d]).is_empty(), "{label:?}");
            assert!(draft_qa_input("P1", "sit", &f, &Default::default()).is_none());
        }
        // a word that only contains the letters is not PIC
        let mut f = field(ContentClass::EmptyField, "Staffing");
        f.label = Some("Topic".into());
        assert!(!is_manual_only(&f));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn isian_qa_values_are_composed_suggested_and_empty_ones_point_to_the_form() {
        use crate::services::qa_inputs::QaInputs;
        let inputs = QaInputs(BTreeMap::from([
            ("test_data_sit".to_string(), "Data Nasabah".to_string()),
            ("test_data_dt".to_string(), "Data production".to_string()),
        ]));
        let mut f = field(ContentClass::RequiredEmptyField, "Test Data Requirement & Readiness");
        f.label = Some("Test Data Requirement *".into());
        // the phase comes from the template the page is made from
        assert_eq!(draft_qa_input("P1", "dt", &f, &inputs).unwrap().proposed.as_deref(), Some("Data production"));
        assert_eq!(draft_qa_input("P1", "tmp", &f, &inputs).unwrap().proposed.as_deref(), Some("Data Nasabah"));
        let uat = draft_qa_input("P1", "uat", &f, &inputs).unwrap();
        assert_eq!((uat.status, uat.reason.as_str(), uat.proposed.is_none()), (FieldStatus::Missing, "Isi Data uji UAT di form Isian QA", true));
        let d = draft_qa_input("P1", "sit", &f, &inputs).unwrap();
        assert_eq!((d.status, d.origin, d.proposed.as_deref()), (FieldStatus::Suggested, Some(Origin::Composed), Some("Data Nasabah")));
        assert!(!d.is_fact());
        assert_eq!((d.sources[0].source_title.as_str(), d.sources[0].project_id.as_str()), ("Isian QA", "P1"));
        assert!(validate_drafts("P1", std::slice::from_ref(&d)).is_empty());
        // mapped but empty: Missing with a pointer to the form
        let mut f = field(ContentClass::EmptyField, "Test Environment");
        f.label = Some("Hardware / Software".into());
        let d = draft_qa_input("P1", "sit", &f, &inputs).unwrap();
        assert_eq!((d.status, d.reason.as_str(), d.proposed.is_none()), (FieldStatus::Missing, "Isi Aplikasi / tools uji SIT di form Isian QA", true));
        // the template already says it (an item of the typed list): kept, not changed
        let mut tools = field(ContentClass::TemplateExample, "Test Environment");
        tools.label = Some("Hardware / Software".into());
        tools.existing = "Chrome".into();
        let both = QaInputs(BTreeMap::from([("test_tools_sit".to_string(), "DBEaver, Chrome".to_string())]));
        let d = draft_qa_input("P1", "sit", &tools, &both).unwrap();
        assert_eq!((d.status, d.proposed.is_none()), (FieldStatus::Skipped, true));
        tools.existing = "Postman".into();
        assert_eq!(draft_qa_input("P1", "sit", &tools, &both).unwrap().status, FieldStatus::Suggested);
        // not mapped, protected or actual result: not an Isian QA field
        f.label = Some("Exit Criteria: Information".into());
        assert!(draft_qa_input("P1", "sit", &f, &inputs).is_none());
        let mut ro = field(ContentClass::ReadOnly, "Test Data");
        ro.label = Some("Test Data Requirement".into());
        assert!(draft_qa_input("P1", "sit", &ro, &inputs).is_none());
    }

    #[test]
    fn risk_rows_are_routed_by_section_and_project_scoped() {
        let (rag, p) = store();
        let mk = |id: &str, project: &str, ty: &str, section: &str, cos: f64| {
            let mut c = chunk(id, project, M, ty, at(cos));
            c.section = Some(section.into());
            c
        };
        rag.upsert_chunk(mk("fr", "P1", "brd", "2. Kebutuhan Fungsional > 2.1.3 Fungsi-Fungsi", 0.5)).unwrap();
        rag.upsert_chunk(mk("nfr", "P1", "pengembang", "1. Design Non Functional Requirement", 0.9)).unwrap();
        rag.upsert_chunk(mk("jadwal", "P1", "brd", "Kendali Dokumen > Jadwal Testing", 0.8)).unwrap();
        rag.upsert_chunk(mk("other", "P2", "brd", "2. Kebutuhan Fungsional", 0.99)).unwrap();
        let ex = HashSet::new();
        let mut f = field(ContentClass::TemplateExample, "Product Risk");
        f.label = Some("Risk *".into());
        assert!(is_risk_field(&f));
        let rows = risk_rows(&ctx(&rag, &ex), &f, &[1.0, 0.0]);
        assert_eq!(rows.iter().map(|r| r.source.chunk_id.clone().unwrap()).collect::<Vec<_>>(), vec!["fr"]);
        assert!(rows[0].text.starts_with("[Doc fr / 2. Kebutuhan Fungsional"));
        f.section_path = vec!["Project Risk".into()];
        let rows = risk_rows(&ctx(&rag, &ex), &f, &[1.0, 0.0]);
        assert_eq!(rows.iter().map(|r| r.source.chunk_id.clone().unwrap()).collect::<Vec<_>>(), vec!["jadwal"]);
        // mitigation and other columns are not risk fields
        f.label = Some("Mitigation *".into());
        assert!(!is_risk_field(&f));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    fn tb_page(id: &str, title: &str, space: &str) -> crate::services::source_pages::TestBasisPage {
        crate::services::source_pages::TestBasisPage {
            page_id: id.into(),
            title: title.into(),
            space_key: space.into(),
            url: format!("https://c.example/pages/viewpage.action?pageId={id}"),
            version: Some("3".into()),
            note: format!("System Design: {title} (child page)"),
        }
    }

    #[test]
    fn test_basis_links_the_brd_and_system_design_pages_or_is_missing() {
        let mut req = field(ContentClass::TemplateExample, "1. Test Basis");
        req.label = Some("Requirement *: Information *".into());
        req.existing = "BRD :".into();
        let mut dsn = req.clone();
        dsn.label = Some("System Design *: Information *".into());
        dsn.existing = "DSN :".into();
        let brd = tb_page("10", "BRD 2026 043 Kartu Kredit", "BRD2022");
        let sd = tb_page("21", "CR261003_System Design", "SKU");
        let d = draft_test_basis("P1", &req, Some(&brd), Some(&sd)).unwrap();
        assert_eq!((d.status, d.origin, d.proposed.as_deref(), d.link_field), (FieldStatus::Suggested, Some(Origin::Composed), Some("BRD 2026 043 Kartu Kredit"), true));
        assert_eq!(d.target, Some(FieldTarget::PageLink { prefix: "BRD :".into(), space_key: "BRD2022".into() }));
        assert_eq!((d.sources[0].source_page_id.as_deref(), d.sources[0].source_document_type.as_deref()), (Some("10"), Some("brd")));
        assert!(validate_drafts("P1", std::slice::from_ref(&d)).is_empty());
        let d = draft_test_basis("P1", &dsn, Some(&brd), Some(&sd)).unwrap();
        assert_eq!((d.proposed.as_deref(), d.sources[0].source_document_type.as_deref()), (Some("CR261003_System Design"), Some("pengembang")));
        // a page that could not be read: Missing with the reason
        let d = draft_test_basis("P1", &req, None, Some(&sd)).unwrap();
        assert_eq!((d.status, d.reason.as_str(), d.proposed.is_none()), (FieldStatus::Missing, "Page BRD tidak terbaca", true));
        let d = draft_test_basis("P1", &dsn, Some(&brd), None).unwrap();
        assert_eq!(d.reason, "Page Pengembang tidak terbaca");
        // other fields are not Test Basis links
        let mut other = req.clone();
        other.section_path = vec!["2. Risk of Testing".into()];
        assert!(draft_test_basis("P1", &other, Some(&brd), Some(&sd)).is_none());
    }

    /// The real TMP template: the cell text is unique, the link lands in the gold form, and a
    /// reviewer's edit (another title or a URL) wins.
    #[test]
    fn test_basis_link_is_written_into_the_real_template_like_the_gold() {
        use crate::models::qa_workflow::ReviewStatus;
        let tmpl = std::fs::read_to_string(format!("{}/tests/fixtures/templates/tmp.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let t = FieldTarget::PageLink { prefix: "BRD :".into(), space_key: "BRD2022".into() };
        assert_eq!(tv::read(&tmpl, &t).as_deref(), Some("BRD :"));
        let mut f = crate::services::qa_store::fixtures::field("tb", "BRD :", "BRD 2026 043 <Kartu> & Kredit", crate::models::qa_workflow::ContextStatus::Suggested);
        f.target = Some(t.clone());
        f.review_status = ReviewStatus::Accepted;
        f.final_value = f.suggested_value.clone();
        let (body, unplaced) = crate::services::qa_store::render_body(&tmpl, std::slice::from_ref(&f));
        assert!(unplaced.is_empty());
        assert!(body.contains(r#"BRD : <ac:link><ri:page ri:space-key="BRD2022" ri:content-title="BRD 2026 043 &lt;Kartu&gt; &amp; Kredit" /></ac:link>"#), "escaped page link");
        // edit in review wins
        f.review_status = ReviewStatus::Edited;
        f.final_value = "https://c.example/x/DRW5Yw".into();
        let (body, _) = crate::services::qa_store::render_body(&tmpl, std::slice::from_ref(&f));
        assert!(body.contains(r#"BRD : <a href="https://c.example/x/DRW5Yw">https://c.example/x/DRW5Yw</a>"#));
    }

    #[test]
    fn product_risk_rows_are_seeded_from_the_in_scope_items() {
        let (rag, p) = store();
        let mk = |id: &str, title: &str, section: &str, emb: Vec<f64>| {
            let mut c = chunk(id, "P1", M, "brd", emb);
            c.source_title = title.into();
            c.section = Some(section.into());
            c.content = format!("isi {id}");
            c
        };
        rag.upsert_chunk(mk("slik", "BRD X", "2. Kebutuhan Fungsional > A", vec![1.0, 0.0])).unwrap();
        rag.upsert_chunk(mk("way4", "BRD X", "2. Kebutuhan Fungsional > C", vec![0.0, 1.0])).unwrap();
        rag.upsert_chunk(mk("rtm", "CR1_Requirement Traceability Matrix (RTM)", "1. RTM", vec![1.0, 0.1])).unwrap();
        rag.upsert_chunk(mk("nfr", "CR1_Non-Functional Requirement Design", "1. NFR", vec![0.1, 1.0])).unwrap();
        let ex = HashSet::new();
        let mut scope = base(&field(ContentClass::RequiredEmptyField, "Items & Test Scope"), Some("Items & Test Scope"), FieldStatus::Filled, String::new());
        scope.origin = Some(Origin::Extracted);
        scope.proposed = Some("- Pre-Screening SLIK\n- Scheduler ke Way4".into());
        let mut src = chunk("rtm", "P1", M, "pengembang", vec![]);
        src.source_title = "CR1_Requirement Traceability Matrix (RTM)".into();
        scope.sources = vec![SourceRef { project_id: "P1".into(), source_document_id: "rtm".into(), source_title: src.source_title.clone(), source_page_id: None, source_document_type: None, source_version: None, source_section: None, source_field: None, source_url: None, retrieved_at: String::new(), chunk_id: None, similarity_score: None, embedding_model: None, priority: None }];
        let items = scope_items(std::slice::from_ref(&scope));
        assert_eq!(items, vec!["Pre-Screening SLIK", "Scheduler ke Way4"]);
        let iv = vec![(items[0].clone(), vec![1.0, 0.0]), (items[1].clone(), vec![0.0, 1.0])];
        let rows = risk_rows_for_scope(&ctx(&rag, &ex), &iv);
        // one functional row per feature, never the RTM or the NFR page
        assert_eq!(rows.iter().map(|r| r.source.chunk_id.clone().unwrap()).collect::<Vec<_>>(), vec!["slik", "way4"]);
        assert!(rows[0].text.contains("Fitur yang diuji: Pre-Screening SLIK") && rows[0].text.contains("isi slik"));
        // nothing filled from the RTM: no items, no rows
        assert!(scope_items(&[]).is_empty());
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    // ---- TMP rules: Checklist links, manual parts, Test Status (UQA), In / Out Scope ----

    use crate::services::source_pages::TestBasisPage;
    use crate::services::uqa_lookup::{Candidate, Lookup};

    fn page(id: &str, title: &str, space: &str) -> TestBasisPage {
        TestBasisPage { page_id: id.into(), title: title.into(), space_key: space.into(), url: format!("https://c.example/pages/viewpage.action?pageId={id}"), version: Some("3".into()), note: title.into() }
    }

    fn cand(key: &str, summary: &str, score: f64) -> Candidate {
        Candidate { key: key.into(), summary: summary.into(), score }
    }

    struct NoEmbedding;
    impl crate::services::template_classifier::SimilarityProvider for NoEmbedding {
        fn similarity(&self, _: &str, _: &str) -> Result<f32, String> {
            panic!("the template compared with itself needs no embedding")
        }
    }

    /// Every field of the real TMP template, classified as the app does, with the draft of the TMP rules.
    fn tmp_template_drafts(brd: Option<&TestBasisPage>, dev: Option<&TestBasisPage>) -> (String, Vec<(FieldInput, Option<FieldDraft>)>) {
        let storage = std::fs::read_to_string(format!("{}/tests/fixtures/templates/tmp.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let els = crate::services::template_parser::parse_storage(&storage);
        let meta = crate::services::template_loader::official_metadata("tmp", &els);
        let th = crate::models::template::Thresholds::new(0.9, 0.5);
        let classes = crate::services::template_classifier::Classifier::new(&els, &meta, th, &NoEmbedding, &crate::services::template_classifier::NoProjectReference).classify_all(&els);
        let rules = TmpRules { brd, pengembang: dev };
        let out = els
            .iter()
            .zip(&classes)
            .filter(|(e, _)| !e.kind.is_structure())
            .map(|(el, cl)| {
                let label = match (el.attrs.get("row"), &el.label) {
                    (Some(r), Some(l)) => Some(format!("{r}: {l}")),
                    (Some(r), None) => Some(r.clone()),
                    _ => el.label.clone(),
                };
                let f = FieldInput { key: el.key.clone(), section_path: el.section_path.clone(), label, class: cl.class, existing: el.text.clone() };
                let d = draft_tmp_rules("P1", &f, &rules);
                (f, d)
            })
            .collect();
        (storage, out)
    }

    fn by_label<'a>(v: &'a [(FieldInput, Option<FieldDraft>)], label: &str) -> Vec<&'a (FieldInput, Option<FieldDraft>)> {
        v.iter().filter(|(f, _)| f.label.as_deref().map(clean_label).as_deref() == Some(label)).collect()
    }

    #[test]
    fn checklist_perencanaan_and_pengembangan_link_the_source_pages_like_the_gold() {
        let brd = page("200", "BRD 2026 043 Kartu Kredit", "BRD2022");
        let dev = page("100", "CR261003_Pengembangan Instant Approval", "SKU");
        let (storage, v) = tmp_template_drafts(Some(&brd), Some(&dev));
        for (label, p, doc_type, current) in [("perencanaan: link", &brd, "brd", "<Link>"), ("pengembangan: link", &dev, "pengembang", "Bagian : <Link>")] {
            let hits = by_label(&v, label);
            assert_eq!(hits.len(), 1, "{label}");
            let (f, d) = hits[0];
            let d = d.as_ref().expect(label);
            // no retrieval, no LLM: Composed + Suggested, a link field with the source page
            assert_eq!((d.status, d.origin, d.link_field), (FieldStatus::Suggested, Some(Origin::Composed), true), "{label}");
            assert_eq!(d.proposed.as_deref(), Some(p.title.as_str()));
            assert_eq!(d.sources.len(), 1);
            assert_eq!((d.sources[0].source_page_id.as_deref(), d.sources[0].source_document_type.as_deref()), (Some(p.page_id.as_str()), Some(doc_type)));
            assert!(!d.is_fact(), "Suggested is never published as fact");
            // the target finds the placeholder cell of its own row and writes an ac:link like the gold
            let t = d.target.as_ref().unwrap();
            assert_eq!(tv::read(&storage, t).as_deref(), Some(current));
            assert_eq!(f.existing, current);
            let w = tv::write(&storage, t, &p.title).unwrap();
            assert!(w.contains(&format!(r#"<ri:page ri:space-key="{}" ri:content-title="{}" />"#, p.space_key, p.title)), "{w}");
            // Pengembangan keeps the template prefix "Bagian :" before the link; Perencanaan has none
            assert_eq!(w.contains("<p>Bagian : <ac:link>"), label.starts_with("pengembangan"), "{w}");
        }
        // both rows written one after the other (as the publish does) still find their cells
        let mut body = storage.clone();
        for label in ["perencanaan: link", "pengembangan: link"] {
            let t = by_label(&v, label)[0].1.as_ref().unwrap().target.clone().unwrap();
            let title = if label.starts_with("perencanaan") { &brd.title } else { &dev.title };
            body = tv::write(&body, &t, title).unwrap();
        }
        assert_eq!(body.matches("<ac:link><ri:page ").count(), 2);
        // the first column keeps its fixed choices; the other rows (Jira, CM, DAST) are not touched by this rule
        for (f, d) in &v {
            let l = f.label.as_deref().map(clean_label).unwrap_or_default();
            if l == "checklist" || l == "jira: link" || l == "cm: link" || l == "dast: link" {
                assert!(d.is_none(), "{l}");
            }
        }
        // a page that could not be read is Missing with the reason, never invented
        let (_, v) = tmp_template_drafts(None, None);
        let d = by_label(&v, "perencanaan: link")[0].1.as_ref().unwrap();
        assert_eq!((d.status, d.reason.as_str(), d.proposed.is_none()), (FieldStatus::Missing, "Page BRD tidak terbaca", true));
        let d = by_label(&v, "pengembangan: link")[0].1.as_ref().unwrap();
        assert_eq!((d.status, d.reason.as_str()), (FieldStatus::Missing, "Page Pengembang tidak terbaca"));
    }

    #[test]
    fn manual_parts_are_skipped_not_missing_and_never_reach_the_review_list() {
        let brd = page("200", "BRD", "B");
        let (_, v) = tmp_template_drafts(Some(&brd), Some(&brd));
        let manual: Vec<_> = v.iter().filter(|(f, d)| d.as_ref().is_some_and(|d| d.reason == MANUAL_REASON) && is_tmp_manual(f)).collect();
        assert!(manual.len() >= 10, "{}", manual.len());
        for (f, d) in &manual {
            let d = d.as_ref().unwrap();
            assert_eq!((d.status, d.proposed.is_none(), d.sources.is_empty()), (FieldStatus::Skipped, true, true), "{:?}", f.label);
            // the review list shows only what the generator did not skip: so publish never touches it
            let json = serde_json::to_value(d).unwrap();
            assert!(crate::commands::qa_workflow::to_suggestion(serde_json::from_value(json).unwrap()).is_none());
        }
        let in_section = |h: &str| v.iter().filter(|(f, _)| f.section_path.iter().any(|p| p.to_lowercase().contains(h))).collect::<Vec<_>>();
        for h in ["approval form", "staffing", "roles and responsibilities", "test status report"] {
            let all = in_section(h);
            // the Approval Form table holds only header cells in the template: nothing to generate
            assert!(!all.is_empty() || h == "approval form", "{h}");
            assert!(all.iter().all(|(_, d)| d.as_ref().is_some_and(|d| d.status == FieldStatus::Skipped && d.reason == MANUAL_REASON)), "{h}");
        }
        // 6. Test Status Report: all manual, including Test Status & Progress
        let status = in_section("test status report");
        assert!(status.len() >= 4 && status.iter().all(|(_, d)| d.as_ref().is_some_and(|d| d.reason == MANUAL_REASON)));
        // Constraint is manual, Assumption is not; the UQA row of the Checklist is manual
        let col = |name: &str| v.iter().filter(|(f, _)| row_col(f).1 == name).collect::<Vec<_>>();
        let c = col("constraint");
        assert!(!c.is_empty() && c.iter().all(|(_, d)| d.as_ref().is_some_and(|d| d.reason == MANUAL_REASON)));
        let a = col("assumption");
        assert!(!a.is_empty() && a.iter().all(|(_, d)| d.is_none()));
        let u = by_label(&v, "uqa: link");
        assert!(!u.is_empty() && u.iter().all(|(_, d)| d.as_ref().is_some_and(|d| d.reason == MANUAL_REASON)));
        // In Scope / Out Scope and Test Basis are not manual
        for l in ["in scope", "out scope"] {
            assert!(by_label(&v, l).iter().all(|(f, d)| d.is_none() && !is_tmp_manual(f)), "{l}");
        }
        // manual-only rules apply to TMP only: a SIT field under an "Approval" heading is not claimed here
        assert!(!is_tmp_manual(&FieldInput { key: "k".into(), section_path: vec!["Test Strategy".into()], label: Some("Approval: Link".into()), class: ContentClass::EmptyField, existing: String::new() }));
    }

    #[test]
    fn test_status_report_and_uqa_row_are_manual_and_the_uqa_hint_is_never_a_value() {
        use crate::services::uqa_lookup::hints;
        let (_, v) = tmp_template_drafts(None, None);
        let status: Vec<_> = v.iter().filter(|(f, _)| f.section_path.iter().any(|h| h.to_lowercase().contains("test status report"))).collect();
        assert!(status.len() >= 4, "info (3) + Test Status & Progress");
        for (f, d) in &status {
            let d = d.as_ref().unwrap_or_else(|| panic!("{:?}", f.label));
            // no value, no candidate, not Missing, not in the review list: nothing to publish
            assert_eq!((d.status, d.reason.as_str(), d.proposed.is_none(), d.sources.is_empty(), d.target.is_none()), (FieldStatus::Skipped, MANUAL_REASON, true, true, true));
        }
        assert!(status.iter().any(|(f, _)| f.label.as_deref().is_some_and(|l| l.to_lowercase().starts_with("test status"))));
        // the hint: top 3 candidates, read only, text for the preview
        let c = |k: &str, s: &str, sc: f64| Candidate { key: k.into(), summary: s.into(), score: sc };
        let amb = Lookup::Ambiguous { candidates: vec![c("UQA26-1", "satu", 0.7), c("UQA26-2", "dua", 0.6), c("UQA26-3", "tiga", 0.5)], jql: "q".into() };
        assert_eq!(hints(&amb), vec!["Kandidat UQA dari Jira: UQA26-1 - satu", "Kandidat UQA dari Jira: UQA26-2 - dua", "Kandidat UQA dari Jira: UQA26-3 - tiga"]);
        let m = Lookup::Match { best: c("UQA26-9", "sembilan", 1.0), jql: "q".into(), others: vec![c("UQA26-8", "delapan", 0.3), c("UQA26-7", "tujuh", 0.2), c("UQA26-6", "enam", 0.1)] };
        assert_eq!(hints(&m).len(), 3);
        // Jira down, not configured or nothing found: no hint and no error
        assert!(hints(&Lookup::Unavailable("x".into())).is_empty() && hints(&Lookup::NoMatch { jql: "q".into() }).is_empty());
        // the hint is text in the preview notes; no draft field carries a Jira value
        assert!(v.iter().all(|(_, d)| d.as_ref().is_none_or(|d| d.sources.iter().all(|s| s.source_document_type.as_deref() != Some("jira")))));
    }
    fn scope_field(label: &str, existing: &str) -> FieldInput {
        let mut f = field(ContentClass::TemplateExample, "Items & Test Scope");
        f.section_path = vec!["3. Items & Test Scope".into(), "Feature / Requirement".into()];
        f.label = Some(label.into());
        f.existing = existing.into();
        f
    }

    fn text_chunk(id: &str, doc_type: &str, section: &str, content: &str) -> VectorChunk {
        let mut c = chunk(id, "P1", M, doc_type, vec![1.0, 0.0]);
        c.section = Some(section.into());
        c.content = content.into();
        c
    }

    #[test]
    fn in_scope_joins_the_rtm_and_the_brd_scope_section_and_out_scope_comes_from_exclusions() {
        let (rag, p) = store();
        rag.upsert_chunk(rtm_chunk("r1", "Requirement Traceability Matrix (RTM)", "1 | Update Parameter Prescreen | BRD 2.1.3 | Design A")).unwrap();
        // BRD scope section: a new item, one the RTM already names, a caption, a table row and a line of another section
        rag.upsert_chunk(text_chunk("s1", "brd", "2. Kebutuhan > B. Ruang Lingkup Pengembangan", "Redirect halaman portal lama")).unwrap();
        rag.upsert_chunk(text_chunk("s2", "brd", "2. Kebutuhan > B. Ruang Lingkup Pengembangan", "Update Parameter Prescreen")).unwrap();
        rag.upsert_chunk(text_chunk("s3", "brd", "2. Kebutuhan > B. Ruang Lingkup Pengembangan", "OLD ARCHITECTURE")).unwrap();
        rag.upsert_chunk(text_chunk("s4", "brd", "2. Kebutuhan > B. Ruang Lingkup Pengembangan", "OS | Ubuntu 12 | Ubuntu 24 | -")).unwrap();
        rag.upsert_chunk(text_chunk("s5", "brd", "3. Non Fungsional", "Volume transaksi per hari")).unwrap();
        // exclusions
        rag.upsert_chunk(text_chunk("o1", "brd", "2.2.6 Hal-Hal Lain > Di Luar Lingkup", "Integrasi dengan sistem pelaporan OJK")).unwrap();
        let ex = HashSet::new();
        let c = ctx(&rag, &ex);
        let d = draft_field(&c, &scope_field("In Scope *", "Filtering data pengiriman notifikasi"), Err("not needed".into()), None);
        assert_eq!((d.status, d.origin), (FieldStatus::Suggested, Some(Origin::Extracted)));
        assert_eq!(d.proposed.as_deref(), Some("- Redirect halaman portal lama\n- Update Parameter Prescreen"));
        assert_eq!(d.sources.len(), 2);
        assert!(d.sources.iter().all(|s| s.project_id == "P1"));
        let o = draft_field(&c, &scope_field("Out Scope *", "-"), Err("not needed".into()), None);
        assert_eq!((o.status, o.origin), (FieldStatus::Suggested, Some(Origin::Extracted)));
        assert_eq!(o.proposed.as_deref(), Some("- Integrasi dengan sistem pelaporan OJK"));
        assert_eq!(o.sources.len(), 1);
        // the exclusion line is not an in-scope item even though its heading says "lingkup"
        assert!(!d.proposed.as_deref().unwrap().contains("OJK"));
        // no exclusion section: "-" (Suggested), or left alone when the cell already says "-"
        let (rag2, p2) = store();
        let c2 = ctx(&rag2, &ex);
        let o = draft_field(&c2, &scope_field("Out Scope *", "Contoh: fitur lain"), Err("not needed".into()), None);
        assert_eq!((o.status, o.proposed.as_deref(), o.sources.len()), (FieldStatus::Suggested, Some("-"), 0));
        let o = draft_field(&c2, &scope_field("Out Scope *", "-"), Err("not needed".into()), None);
        assert_eq!((o.status, o.proposed.is_none()), (FieldStatus::Skipped, true));
        // another project's page never counts
        let mut foreign = text_chunk("f1", "brd", "Di Luar Lingkup", "Fitur milik project lain");
        foreign.project_id = Some("P2".into());
        rag2.upsert_chunk(foreign).unwrap();
        assert_eq!(draft_field(&c2, &scope_field("Out Scope *", "-"), Err("x".into()), None).status, FieldStatus::Skipped);
        drop((rag, rag2));
        let _ = (std::fs::remove_dir_all(p), std::fs::remove_dir_all(p2));
    }

    use crate::services::source_pages::ScopeFeature;

    fn feat(id: &str, name: &str, parts: &[&str]) -> ScopeFeature {
        ScopeFeature { name: name.into(), parts: parts.iter().map(|p| p.to_string()).collect(), page_id: id.into(), title: format!("CR1_Functional Requirement Design - {name}"), url: format!("https://c.example/pages/viewpage.action?pageId={id}"), version: Some("2".into()) }
    }

    #[test]
    fn in_scope_is_worked_out_from_the_page_bodies_and_stays_suggested_with_a_link() {
        let (rag, p) = store();
        // RTM table, a BRD scope line, and a System Design feature page whose body was read
        rag.upsert_chunk(rtm_chunk("r1", "Requirement Traceability Matrix (RTM)", "1 | Update Parameter Prescreen | BRD 2.1.3 | Design A")).unwrap();
        rag.upsert_chunk(text_chunk("s1", "brd", "2. Kebutuhan > B. Ruang Lingkup Pengembangan", "Redirect halaman portal lama")).unwrap();
        let ex = HashSet::new();
        let c = ctx(&rag, &ex);
        let feats = vec![
            feat("f1", "Update Parameter Prescreen", &["Tambah Parameter Automasi"]), // already in the RTM: not repeated
            feat("f2", "Dashboard URL Referral", &["Buat Referral Baru", "Referral Dashboard"]),
        ];
        let d = draft_scope(&c, &scope_field("In Scope *", "Filtering"), &feats).unwrap();
        assert_eq!((d.status, d.origin), (FieldStatus::Suggested, Some(Origin::Extracted)));
        assert_eq!(d.proposed.as_deref(), Some("- Redirect halaman portal lama\n- Update Parameter Prescreen\n- Dashboard URL Referral (Buat Referral Baru; Referral Dashboard)"));
        // one source ref per item, the feature one links the page the body was read from
        assert_eq!(d.sources.len(), 3);
        let s = &d.sources[2];
        assert_eq!((s.source_page_id.as_deref(), s.source_section.as_deref(), s.project_id.as_str()), (Some("f2"), Some("Buat Referral Baru"), "P1"));
        assert!(s.source_url.as_deref().is_some_and(|u| u.ends_with("pageId=f2")));
        assert!(d.reason.contains("isi page System Design") && d.reason.contains("Requirement Traceability Matrix"), "{}", d.reason);
        assert!(!d.is_fact());
        // other fields are not scope fields
        assert!(draft_scope(&c, &field(ContentClass::EmptyField, "Product Risk"), &feats).is_none());
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn in_scope_falls_back_to_brd_functional_headings_and_gives_nothing_without_any_body() {
        let (rag, p) = store();
        let ex = HashSet::new();
        // nothing at all (an empty page, or pages that only list their children, give no features)
        assert!(draft_scope(&ctx(&rag, &ex), &scope_field("In Scope *", "x"), &[]).is_none());
        rag.upsert_chunk(text_chunk("b1", "brd", "2. Kebutuhan Fungsional > A. Pengembangan Automasi Pre-Washed", "Isi bagian A dari BRD.")).unwrap();
        rag.upsert_chunk(text_chunk("b2", "brd", "2. Kebutuhan Fungsional > B. Pengembangan UI/UX di BRImo > Input & Output", "Isi bagian B dari BRD.")).unwrap();
        rag.upsert_chunk(text_chunk("b3", "brd", "3. Kebutuhan Non Fungsional > A. Volume Transaksi", "Isi NFR.")).unwrap();
        let d = draft_scope(&ctx(&rag, &ex), &scope_field("In Scope *", "x"), &[]).unwrap();
        assert_eq!(d.proposed.as_deref(), Some("- Pengembangan Automasi Pre-Washed\n- Pengembangan UI/UX di BRImo"));
        assert!(d.reason.contains("kebutuhan fungsional di BRD"));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }

    #[test]
    fn out_scope_comes_from_explicit_statements_else_a_dash() {
        let (rag, p) = store();
        let ex = HashSet::new();
        let o = draft_scope(&ctx(&rag, &ex), &scope_field("Out Scope *", "Contoh fitur lain"), &[]).unwrap();
        assert_eq!((o.status, o.proposed.as_deref(), o.sources.len()), (FieldStatus::Suggested, Some("-"), 0));
        // a dash that is already there is left alone
        assert_eq!(draft_scope(&ctx(&rag, &ex), &scope_field("Out Scope *", "-"), &[]).unwrap().status, FieldStatus::Skipped);
        // a statement inside a paragraph, and a line under an out-of-scope heading; a table row and another project do not count
        rag.upsert_chunk(text_chunk("o1", "pengembang", "1. Pendahuluan", "Migrasi data historis berada di luar ruang lingkup pengembangan ini.")).unwrap();
        rag.upsert_chunk(text_chunk("o2", "brd", "2.2.6 Hal Lain > Out of Scope", "Integrasi dengan sistem pelaporan OJK")).unwrap();
        rag.upsert_chunk(text_chunk("o3", "brd", "Tabel", "Fitur | di luar lingkup | catatan")).unwrap();
        let mut foreign = text_chunk("o4", "brd", "Out of Scope", "Fitur milik project lain");
        foreign.project_id = Some("P2".into());
        rag.upsert_chunk(foreign).unwrap();
        let o = draft_scope(&ctx(&rag, &ex), &scope_field("Out Scope *", "-"), &[]).unwrap();
        assert_eq!(o.status, FieldStatus::Suggested);
        let v = o.proposed.unwrap();
        assert!(v.contains("- Migrasi data historis berada di luar ruang lingkup") && v.contains("- Integrasi dengan sistem pelaporan OJK"), "{v}");
        assert!(!v.contains("catatan") && !v.contains("project lain"), "{v}");
        assert_eq!(o.sources.len(), 2);
        // In Scope never takes the out-of-scope line
        let d = draft_scope(&ctx(&rag, &ex), &scope_field("In Scope *", "x"), &[]);
        assert!(d.map_or(true, |d| !d.proposed.unwrap_or_default().contains("OJK")));
        drop(rag);
        let _ = std::fs::remove_dir_all(p);
    }
}