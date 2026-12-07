//! Tauri commands for FR-015/016/018-025: preview decisions, review, versions, approval,
//! publication and audit. All rules live in `services::qa_*`; this file only loads/saves the
//! workflow file, resolves WHO is acting and calls them.
//!
//! The caller's role is looked up in the users table here, never taken from the frontend, and an
//! unknown user or an unreachable database means no role, which means no permission.
//! shortcut: `user` itself is still sent by the UI, like every other db command in this app.

use crate::commands::load_config;
use crate::models::qa_workflow::*;
use crate::services::qa_approval::{allowed, Actor, Perm, Role, Transition};
use crate::services::qa_audit::{read_events, AuditEvent, FileAudit};
use crate::services::qa_publication::{run_publish, ConfluenceHttp, PubError, Publisher};
use crate::services::coverage::Matrix;
use crate::services::qa_review::{coverage_matrix, review, ReviewCase, ReviewConfig, ReviewRequirement};
use crate::services::qa_store::{blockers, Decision, NewDraft, Wf, WfError, WfResult};
use crate::AppState;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};

/// One writer at a time: the store is a single JSON file.
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) struct Paths {
    pub(crate) store: PathBuf,
    audit: PathBuf,
}

pub(crate) fn paths(app: &AppHandle) -> Result<Paths, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("qa-workflow");
    Ok(Paths { store: dir.join("store.json"), audit: dir.join("audit.jsonl") })
}

/// A missing file is an empty store; a corrupt file is an error (never silently reset).
pub(crate) fn load_data(p: &PathBuf) -> Result<WorkflowData, String> {
    match std::fs::read_to_string(p) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| format!("store.json rusak: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(WorkflowData::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_data(p: &PathBuf, d: &WorkflowData) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(d).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

async fn run<T>(app: &AppHandle, write: bool, f: impl FnOnce(&mut Wf<'_>) -> WfResult<T>) -> Result<T, String> {
    let _guard = LOCK.lock().await;
    let p = paths(app)?;
    let mut data = load_data(&p.store)?;
    let mut audit = FileAudit { path: p.audit };
    let out = f(&mut Wf::new(&mut data, &mut audit)).map_err(|e| e.to_string())?;
    if write {
        save_data(&p.store, &data)?;
    }
    Ok(out)
}

/// FR-001: a document can only be acted on inside its own project's session.
/// A cross-project refusal is audited with ids only (user, both projects, document, action),
/// never the document's content. The refusal stands even if the audit write fails.
fn in_session(wf: &mut Wf<'_>, a: &Actor, action: &str, document_id: &str, session: Option<&str>) -> WfResult<()> {
    let doc_project = wf.get(document_id)?.project_id.clone();
    match session.map(str::trim) {
        Some(p) if !p.is_empty() && p == doc_project => Ok(()),
        Some(p) if !p.is_empty() => {
            let mut ev = AuditEvent::new(&a.user, a.role_label(), action, p, document_id);
            ev.outcome = "denied".into();
            ev.document_project_id = Some(doc_project);
            ev.error = Some("cross_project: dokumen bukan milik project sesi".into());
            let _ = wf.log(&ev);
            Err(WfError::Denied(format!("dokumen {document_id} bukan milik project aktif {p}")))
        }
        _ => Err(WfError::Invalid("pilih project dulu".into())),
    }
}

/// `run` for every command keyed by `document_id`: the session check comes before the action.
async fn run_doc<T>(
    state: &State<'_, AppState>,
    app: &AppHandle,
    write: bool,
    a: &Actor,
    action: &str,
    document_id: &str,
    f: impl FnOnce(&mut Wf<'_>) -> WfResult<T>,
) -> Result<T, String> {
    let session = state.qa_session.lock().await.clone();
    run(app, write, |wf| {
        in_session(wf, a, action, document_id, session.as_deref())?;
        f(wf)
    })
    .await
}

/// Role comes from the database, not from the caller.
async fn actor(state: &State<'_, AppState>, user: &str) -> Actor {
    let pool = state.db_pool.lock().await.clone();
    let role = match pool {
        Some(pool) => sqlx::query("SELECT role FROM users WHERE pn = ?")
            .bind(user)
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten()
            .and_then(|r| r.try_get::<String, _>("role").ok())
            .and_then(|r| Role::from_app_role(&r)),
        None => None,
    };
    Actor { user: user.trim().to_string(), role }
}

// ---------- draft registration (maps task C's FieldDraft JSON) ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceIn {
    #[serde(default)]
    pub source_document_id: String,
    #[serde(default)]
    pub source_section: Option<String>,
    #[serde(default)]
    pub chunk_id: Option<String>,
    #[serde(default)]
    pub similarity_score: Option<f64>,
    #[serde(default)]
    pub embedding_model: Option<String>,
}

/// The subset of `draft_generator::FieldDraft` (as serialized) that the preview needs.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftFieldIn {
    pub key: String,
    #[serde(default)]
    pub section: Option<String>,
    pub class: String,
    pub status: String,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub existing: String,
    #[serde(default)]
    pub proposed: Option<String>,
    #[serde(default)]
    pub sources: Vec<SourceIn>,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub grounded: Option<bool>,
    #[serde(default)]
    pub target: Option<crate::services::template_values::FieldTarget>,
    /// Human name, section group and badge from `field_label` (empty = old callers).
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub element_type: String,
}

/// `None` = the generator skipped the field (protected or never filled): not shown for review.
pub fn to_suggestion(f: DraftFieldIn) -> Option<FieldSuggestion> {
    let context_status = match f.status.as_str() {
        "Filled" => ContextStatus::Confirmed,
        "Suggested" => ContextStatus::Suggested,
        "Missing" => ContextStatus::Missing,
        "Skipped" => return None,
        // Unknown or RequiresConfirmation: the safe reading.
        _ => ContextStatus::RequiresConfirmation,
    };
    let origin = match f.origin.as_deref() {
        Some(o) if o.eq_ignore_ascii_case("llm") => "LLM".to_string(),
        Some(o) => o.to_string(),
        None => "-".to_string(),
    };
    let llm = (origin == "LLM").then(|| serde_json::json!({ "grounded": f.grounded }));
    Some(FieldSuggestion {
        suggestion_id: format!("SUG-{}", uuid::Uuid::new_v4().simple()),
        label: match (&f.title, &f.section) {
            (t, _) if !t.is_empty() => t.clone(),
            (_, Some(s)) => format!("{s} / {}", f.key),
            _ => f.key.clone(),
        },
        group: f.group,
        element_type: f.element_type,
        field_id: f.key,
        classification: f.class,
        current_value: f.existing,
        suggested_value: f.proposed.unwrap_or_default(),
        final_value: String::new(),
        context_status,
        origin,
        reason: f.reason,
        source_references: f
            .sources
            .into_iter()
            .map(|s| SourceReference {
                source_document_id: s.source_document_id,
                source_section: s.source_section,
                chunk_id: s.chunk_id,
                similarity_score: s.similarity_score,
                embedding_model: s.embedding_model,
            })
            .collect(),
        llm,
        review_status: ReviewStatus::Pending,
        target: f.target,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    pub document_id: String,
    pub project_id: String,
    pub document_type: String,
    pub title: String,
    #[serde(default)]
    pub confluence_page_id: Option<String>,
    #[serde(default)]
    pub space_key: Option<String>,
    pub template_id: String,
    pub template_version: String,
    pub baseline_storage: String,
    #[serde(default)]
    pub base_remote_version: Option<u32>,
    pub fields: Vec<DraftFieldIn>,
    #[serde(default)]
    pub embedding_model: Option<String>,
    #[serde(default)]
    pub llm_model: Option<String>,
}

fn new_draft(r: RegisterRequest) -> NewDraft {
    NewDraft {
        document_id: r.document_id,
        project_id: r.project_id,
        document_type: r.document_type,
        title: r.title,
        confluence_page_id: r.confluence_page_id,
        space_key: r.space_key,
        template_id: r.template_id,
        template_version: r.template_version,
        baseline_storage: r.baseline_storage,
        page_storage: String::new(),
        base_remote_version: r.base_remote_version,
        fields: r.fields.into_iter().filter_map(to_suggestion).collect(),
        models: ModelInfo { embedding_model: r.embedding_model, llm_model: r.llm_model },
    }
}

#[tauri::command]
pub async fn qa_wf_register_draft(state: State<'_, AppState>, app: AppHandle, user: String, request: RegisterRequest) -> Result<QaDocument, String> {
    let a = actor(&state, &user).await;
    let mut draft = new_draft(request);
    // The page being completed is read here: its body is what the decided fields are applied
    // to, and its version is the base for the conflict check. Neither comes from the caller.
    if let Some(pid) = draft.confluence_page_id.clone().filter(|p| !p.trim().is_empty()) {
        let config = load_config(state.clone()).await?;
        confluence_ready(&config.confluence)?;
        let page = ConfluenceHttp::new(&config.confluence).get_page(&pid).await.map_err(|e: PubError| e.to_string())?;
        draft.page_storage = page.body;
        draft.base_remote_version = Some(page.version);
    }
    run(&app, true, |wf| wf.register_draft(&a, draft)).await
}

// ---------- reads ----------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    pub version: u32,
    pub status: DocStatus,
    pub created_by: String,
    pub created_at: String,
    pub note: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub edit: bool,
    pub review: bool,
    pub approve: bool,
    pub publish: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocView {
    pub document: QaDocument,
    /// Page body that would be published for the current version.
    pub body: String,
    pub blockers: Vec<String>,
    pub versions: Vec<VersionMeta>,
    pub publications: Vec<Publication>,
    pub review: Option<ReviewRecord>,
    pub role: String,
    /// UI hint only: the backend re-checks every action.
    pub permissions: Permissions,
}

/// FR-001: documents of ONE project only. A blank project is refused, never read as "all".
fn list_project(wf: &mut Wf<'_>, a: &Actor, project_id: &str) -> WfResult<Vec<QaDocument>> {
    let p = project_id.trim();
    if p.is_empty() {
        return Err(WfError::Invalid("project_id wajib diisi".into()));
    }
    wf.authorize(a, Perm::View, "view", p, "-")?;
    Ok(wf.data.documents.iter().filter(|d| d.project_id == p).cloned().collect())
}

#[tauri::command]
pub async fn qa_wf_list(state: State<'_, AppState>, app: AppHandle, user: String, project_id: String) -> Result<Vec<QaDocument>, String> {
    let a = actor(&state, &user).await;
    run(&app, false, |wf| list_project(wf, &a, &project_id)).await
}

#[tauri::command]
pub async fn qa_wf_get(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String) -> Result<DocView, String> {
    let a = actor(&state, &user).await;
    run_doc(&state, &app, false, &a, "get", &document_id, |wf| {
        let doc = wf.get(&document_id)?.clone();
        wf.authorize(&a, Perm::View, "view", &doc.project_id, &document_id)?;
        let body = wf.version_body(&document_id, doc.version).unwrap_or_default().to_string();
        let s = &wf.data.settings;
        Ok(DocView {
            blockers: blockers(&doc, &body, s),
            versions: wf
                .data
                .versions
                .iter()
                .filter(|v| v.document_id == document_id)
                .map(|v| VersionMeta { version: v.version, status: v.status, created_by: v.created_by.clone(), created_at: v.created_at.clone(), note: v.note.clone() })
                .collect(),
            publications: wf.data.publications.iter().filter(|p| p.document_id == document_id).cloned().collect(),
            review: wf.data.reviews.iter().find(|r| r.document_id == document_id && r.version == doc.version).cloned(),
            role: a.role_label().to_string(),
            permissions: Permissions {
                edit: allowed(&a, Perm::Edit, s),
                review: allowed(&a, Perm::Review, s),
                approve: allowed(&a, Perm::Approve, s),
                publish: allowed(&a, Perm::Publish, s),
            },
            body,
            document: doc,
        })
    })
    .await
}

/// Audit of ONE document, authorized against that document's project (never all projects).
#[tauri::command]
pub async fn qa_wf_audit(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String) -> Result<Vec<AuditEvent>, String> {
    let a = actor(&state, &user).await;
    let p = paths(&app)?;
    run_doc(&state, &app, false, &a, "audit", &document_id, |wf| {
        let project = wf.get(&document_id)?.project_id.clone();
        wf.authorize(&a, Perm::View, "view_audit", &project, &document_id)
    })
    .await?;
    Ok(read_events(&p.audit, Some(&document_id)))
}

// ---------- writes ----------

#[tauri::command]
pub async fn qa_wf_decide(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String, field_id: String, decision: Decision) -> Result<QaDocument, String> {
    let a = actor(&state, &user).await;
    run_doc(&state, &app, true, &a, "decide", &document_id, |wf| wf.decide_field(&a, &document_id, &field_id, decision)).await
}

#[tauri::command]
pub async fn qa_wf_transition(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String, transition: String, comment: Option<String>) -> Result<QaDocument, String> {
    let t = match transition.as_str() {
        "submit_for_review" => Transition::SubmitForReview,
        "request_revision" => Transition::RequestRevision,
        "approve" => Transition::Approve,
        "confirm_for_publication" => Transition::ConfirmForPublication,
        "reject" => Transition::Reject,
        "archive" => Transition::Archive,
        other => return Err(format!("transisi tidak dikenal: {other}")),
    };
    let a = actor(&state, &user).await;
    run_doc(&state, &app, true, &a, t.name(), &document_id, |wf| wf.transition(&a, &document_id, t, comment.as_deref().unwrap_or(""))).await
}

#[tauri::command]
pub async fn qa_wf_set_target(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String, page_id: Option<String>, space_key: Option<String>) -> Result<QaDocument, String> {
    let a = actor(&state, &user).await;
    run_doc(&state, &app, true, &a, "set_target", &document_id, |wf| wf.set_target(&a, &document_id, page_id, space_key)).await
}

#[tauri::command]
pub async fn qa_wf_update_settings(state: State<'_, AppState>, app: AppHandle, user: String, settings: WorkflowSettings) -> Result<WorkflowSettings, String> {
    let a = actor(&state, &user).await;
    run(&app, true, |wf| {
        wf.update_settings(&a, settings)?;
        Ok(wf.data.settings.clone())
    })
    .await
}

/// Best effort: inputs without a vector get one; on failure they stay empty (ID links only).
async fn embed_missing(state: &State<'_, AppState>, config: &crate::models::app_config::AppConfig, reqs: &mut [ReviewRequirement], cases: &mut [ReviewCase]) {
    let Ok((client, _model)) = crate::commands::rag::embedding_client(state, config).await else { return };
    for r in reqs.iter_mut().filter(|r| r.embedding.is_empty()) {
        if let Ok(v) = client.embed(&r.text, None).await {
            r.embedding = v;
        }
    }
    for c in cases.iter_mut().filter(|c| c.embedding.is_empty()) {
        let text = format!("{} {}", c.title, c.steps.join(" "));
        if let Ok(v) = client.embed(&text, None).await {
            c.embedding = v;
        }
    }
}

/// FR-030: requirement to test case matrix for one document's project. Read-only.
#[tauri::command]
pub async fn qa_wf_coverage(
    state: State<'_, AppState>,
    app: AppHandle,
    user: String,
    document_id: String,
    mut requirements: Vec<ReviewRequirement>,
    mut test_cases: Vec<ReviewCase>,
) -> Result<Matrix, String> {
    let a = actor(&state, &user).await;
    let config = load_config(state.clone()).await?;
    run_doc(&state, &app, false, &a, "coverage", &document_id, |wf| {
        let doc = wf.get(&document_id)?.clone();
        wf.authorize(&a, Perm::View, "view_coverage", &doc.project_id, &document_id)
    })
    .await?;
    embed_missing(&state, &config, &mut requirements, &mut test_cases).await;
    Ok(coverage_matrix(&requirements, &test_cases, config.rag.thresholds.coverage_threshold))
}

/// FR-018 + FR-016 "review ulang". Embeddings are best effort: without them the review still
/// runs (ID coverage and the deterministic rules) and says so in a finding.
#[tauri::command]
pub async fn qa_wf_review(
    state: State<'_, AppState>,
    app: AppHandle,
    user: String,
    document_id: String,
    mut requirements: Vec<ReviewRequirement>,
    mut test_cases: Vec<ReviewCase>,
    require_evidence: Option<bool>,
) -> Result<Vec<ReviewFinding>, String> {
    let a = actor(&state, &user).await;
    let config = load_config(state.clone()).await?;
    let fields = run_doc(&state, &app, false, &a, "review", &document_id, |wf| {
        let doc = wf.get(&document_id)?.clone();
        wf.authorize(&a, Perm::Review, "review", &doc.project_id, &document_id)?;
        Ok(doc.fields)
    })
    .await?;
    embed_missing(&state, &config, &mut requirements, &mut test_cases).await;
    let t = &config.rag.thresholds;
    let cfg = ReviewConfig { coverage_threshold: t.coverage_threshold, duplicate_threshold: t.duplicate_threshold, require_evidence: require_evidence.unwrap_or(false) };
    let findings = review(&fields, &requirements, &test_cases, &cfg);
    run_doc(&state, &app, true, &a, "review", &document_id, |wf| {
        wf.record_review(&a, &document_id, findings.clone())?;
        Ok(findings)
    })
    .await
}

// ---------- publication ----------

fn confluence_ready(c: &crate::models::app_config::ConfluenceConfig) -> Result<(), String> {
    if c.base_url.trim().is_empty() || c.token.trim().is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn qa_wf_publish(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String) -> Result<Publication, String> {
    let a = actor(&state, &user).await;
    let config = load_config(state.clone()).await?;
    confluence_ready(&config.confluence)?;
    // Gates, Publishing mark and audit are committed before anything is sent.
    let plan = run_doc(&state, &app, true, &a, "publish", &document_id, |wf| wf.begin_publish(&a, &document_id)).await?;
    let outcome = run_publish(&ConfluenceHttp::new(&config.confluence), &plan).await;
    run_doc(&state, &app, true, &a, "publish", &document_id, |wf| wf.finish_publish(&a, &plan, outcome)).await
}

#[tauri::command]
pub async fn qa_wf_cancel_publication(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String) -> Result<QaDocument, String> {
    let a = actor(&state, &user).await;
    run_doc(&state, &app, true, &a, "cancel_publication", &document_id, |wf| wf.cancel_publication(&a, &document_id)).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDiff {
    pub remote_version: u32,
    pub remote_body: String,
    pub local_body: String,
}

/// FR-023: after a version conflict, show the newer remote page next to the local one.
#[tauri::command]
pub async fn qa_wf_remote_diff(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String) -> Result<RemoteDiff, String> {
    let a = actor(&state, &user).await;
    let config = load_config(state.clone()).await?;
    confluence_ready(&config.confluence)?;
    let (page_id, local_body) = run_doc(&state, &app, false, &a, "remote_diff", &document_id, |wf| {
        let d = wf.get(&document_id)?.clone();
        wf.authorize(&a, Perm::Review, "remote_diff", &d.project_id, &document_id)?;
        Ok((d.confluence_page_id, wf.version_body(&document_id, d.version).unwrap_or_default().to_string()))
    })
    .await?;
    let page_id = page_id.ok_or("dokumen belum punya page ID Confluence")?;
    let remote = ConfluenceHttp::new(&config.confluence).get_page(&page_id).await.map_err(|e: PubError| e.to_string())?;
    Ok(RemoteDiff { remote_version: remote.version, remote_body: remote.body, local_body })
}

/// Adopt the current remote version as the base. The version is read from Confluence here, not
/// supplied by the caller. The document returns to Draft and must be reviewed and approved again.
#[tauri::command]
pub async fn qa_wf_rebase(state: State<'_, AppState>, app: AppHandle, user: String, document_id: String) -> Result<QaDocument, String> {
    let a = actor(&state, &user).await;
    let config = load_config(state.clone()).await?;
    confluence_ready(&config.confluence)?;
    let page_id = run_doc(&state, &app, false, &a, "rebase", &document_id, |wf| {
        let d = wf.get(&document_id)?.clone();
        wf.authorize(&a, Perm::Edit, "rebase_remote", &d.project_id, &document_id)?;
        Ok(d.confluence_page_id)
    })
    .await?
    .ok_or("dokumen belum punya page ID Confluence")?;
    let remote = ConfluenceHttp::new(&config.confluence).get_page(&page_id).await.map_err(|e: PubError| e.to_string())?;
    run_doc(&state, &app, true, &a, "rebase", &document_id, |wf| wf.rebase_on_remote(&a, &document_id, remote.version)).await
}

// ---------- FR-025 demo ----------

pub const DEMO_BASELINE: &str = "<h1>Product Risk</h1><table><tbody><tr><th>Risk</th></tr><tr><td>Contoh product risk dari template</td></tr></tbody></table>\
<h1>Project Risk</h1><table><tbody><tr><th>Risk</th></tr><tr><td>Contoh project risk dari template</td></tr></tbody></table>\
<h1>Items and Test Scope</h1><table><tbody><tr><th>Scope</th></tr><tr><td>Contoh scope dari template</td></tr></tbody></table>\
<h1>PIC</h1><table><tbody><tr><th>Nama</th></tr><tr><td></td></tr></tbody></table>";

#[allow(clippy::too_many_arguments)] // shortcut: fixture helper, mirrors DraftFieldIn fields
fn demo_field(key: &str, section: &str, class: &str, status: &str, origin: Option<&str>, existing: &str, proposed: Option<&str>, score: Option<f64>) -> DraftFieldIn {
    DraftFieldIn {
        key: key.into(),
        section: Some(section.into()),
        class: class.into(),
        status: status.into(),
        origin: origin.map(Into::into),
        existing: existing.into(),
        proposed: proposed.map(Into::into),
        sources: score
            .map(|s| SourceIn { source_document_id: "BRD-CCEDUR-001".into(), source_section: Some(section.into()), chunk_id: Some(format!("CHK-{key}")), similarity_score: Some(s), embedding_model: Some("embeddinggemma".into()) })
            .into_iter()
            .collect(),
        reason: if proposed.is_some() { "Ditemukan pada BRD project aktif".into() } else { "Tidak ada sumber yang cukup mirip".into() },
        grounded: None,
        target: None,
        title: String::new(),
        group: String::new(),
        element_type: String::new(),
    }
}

/// Fixed sample data. It is registered like any other draft but has no Confluence target, so
/// nothing can be published until the user chooses a page.
pub fn demo_request() -> RegisterRequest {
    RegisterRequest {
        document_id: "TMP-CCEDUR-DEMO".into(),
        project_id: "CCEDUR".into(),
        document_type: "TMP".into(),
        title: "[DEMO] TMP CCEDUR - Dashboard URL Referral".into(),
        confluence_page_id: None,
        space_key: None,
        template_id: "TMP-CONFLUENCE".into(),
        template_version: "1.0".into(),
        baseline_storage: DEMO_BASELINE.into(),
        base_remote_version: None,
        fields: vec![
            demo_field("product-risk", "Product Risk", "Replaceable Content", "Suggested", Some("Extracted"), "Contoh product risk dari template", Some("Data URL referral ganda tidak terdeteksi (BRD, bagian Risk)"), Some(0.78)),
            demo_field("project-risk", "Project Risk", "Replaceable Content", "Suggested", Some("Extracted"), "Contoh project risk dari template", Some("Jadwal UAT bergantung pada ketersediaan integrasi BRISILK"), Some(0.74)),
            demo_field("test-scope", "Items and Test Scope", "Replaceable Content", "Filled", Some("Composed"), "Contoh scope dari template", Some("Dashboard URL Referral: tambah, ubah, aktif/nonaktifkan URL"), Some(0.81)),
            demo_field("pic", "PIC", "Required Empty Field", "Missing", None, "", None, None),
        ],
        embedding_model: Some("embeddinggemma".into()),
        llm_model: None,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoStart {
    pub document: QaDocument,
    pub requirements: Vec<ReviewRequirement>,
    pub test_cases: Vec<ReviewCase>,
}

/// Works with no AI server and no Confluence: sample draft plus sample requirements and test
/// cases for the review step (one requirement has no test case; two cases are near duplicates).
#[tauri::command]
pub async fn qa_wf_demo_start(state: State<'_, AppState>, app: AppHandle, user: String) -> Result<DemoStart, String> {
    let a = actor(&state, &user).await;
    let document = run(&app, true, |wf| wf.register_draft(&a, new_draft(demo_request()))).await?;
    let req = |id: &str, t: &str| ReviewRequirement { id: id.into(), text: t.into(), embedding: vec![] };
    let case = |id: &str, title: &str, steps: &[&str], exp: &str, e: Vec<f64>| ReviewCase {
        id: id.into(),
        title: title.into(),
        steps: steps.iter().map(|s| s.to_string()).collect(),
        expected: exp.into(),
        has_evidence: true,
        embedding: e,
    };
    Ok(DemoStart {
        document,
        requirements: vec![req("FR-001", "Tambah URL referral"), req("FR-002", "Nonaktifkan URL referral"), req("FR-003", "Ekspor daftar URL referral")],
        test_cases: vec![
            case("TC-001", "FR-001 tambah URL valid", &["Buka dashboard URL referral", "Isi URL valid lalu simpan"], "URL baru tampil di daftar", vec![1.0, 0.0]),
            case("TC-002", "FR-001 tambah URL valid (ulang)", &["Buka dashboard URL referral", "Isi URL valid lalu simpan"], "URL baru tampil di daftar", vec![1.0, 0.02]),
            case("TC-003", "FR-002 nonaktifkan URL", &["Pilih URL aktif", "Klik nonaktifkan"], "OK", vec![0.0, 1.0]),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::qa_audit::MemAudit;
    use crate::services::qa_store::Decision;

    fn actor(user: &str, role: Role) -> Actor {
        Actor { user: user.into(), role: Some(role) }
    }

    #[test]
    fn draft_json_from_the_generator_maps_status_and_origin_safely() {
        let json = serde_json::json!({
            "key": "k", "section": "Product Risk", "class": "ReplaceableContent", "status": "Filled",
            "origin": "Llm", "existing": "old", "proposed": "new text here", "sources": [
                { "sourceDocumentId": "BRD-1", "sourceSection": "Risk", "chunkId": "c1", "similarityScore": 0.8, "embeddingModel": "m", "extra": 1 }],
            "reason": "r", "grounded": true, "topScore": 0.8
        });
        let f: DraftFieldIn = serde_json::from_value(json).unwrap();
        let s = to_suggestion(f).unwrap();
        assert_eq!((s.origin.as_str(), s.context_status, s.label.as_str()), ("LLM", ContextStatus::Confirmed, "Product Risk / k"));
        assert_eq!(s.source_references[0].similarity_score, Some(0.8));
        // Skipped fields are not reviewable; unknown statuses fall back to the strict reading.
        let skipped: DraftFieldIn = serde_json::from_value(serde_json::json!({"key":"a","class":"ReadOnly","status":"Skipped"})).unwrap();
        assert!(to_suggestion(skipped).is_none());
        let odd: DraftFieldIn = serde_json::from_value(serde_json::json!({"key":"a","class":"x","status":"???"})).unwrap();
        assert_eq!(to_suggestion(odd).unwrap().context_status, ContextStatus::RequiresConfirmation);
    }

    #[test]
    fn llm_origin_is_never_registered_as_confirmed() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let mut r = demo_request();
        r.fields[2].origin = Some("llm".into()); // Filled + LLM
        let d = wf.register_draft(&actor("e", Role::QaEngineer), new_draft(r)).unwrap();
        let f = d.fields.iter().find(|f| f.field_id == "test-scope").unwrap();
        assert_eq!((f.origin.as_str(), f.context_status), ("LLM", ContextStatus::Suggested));
    }

    /// FR-025 end to end on the mock-free parts: the demo draft cannot be published until a
    /// target is set, every step is audited, and a rejected suggestion stays out of the page.
    #[test]
    fn demo_flow_reaches_approved_for_publication_with_one_rejection() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, new_draft(demo_request())).unwrap();
        wf.decide_field(&eng, "TMP-CCEDUR-DEMO", "product-risk", Decision::Accept).unwrap();
        wf.decide_field(&eng, "TMP-CCEDUR-DEMO", "product-risk", Decision::Confirm).unwrap();
        wf.decide_field(&eng, "TMP-CCEDUR-DEMO", "project-risk", Decision::Reject).unwrap();
        wf.decide_field(&eng, "TMP-CCEDUR-DEMO", "test-scope", Decision::Accept).unwrap();
        wf.decide_field(&eng, "TMP-CCEDUR-DEMO", "pic", Decision::Reject).unwrap();
        let rev = review(&wf.get("TMP-CCEDUR-DEMO").unwrap().fields, &[], &[], &ReviewConfig { coverage_threshold: 0.5, duplicate_threshold: 0.77, require_evidence: false });
        assert!(rev.iter().any(|f| f.area == "Kelengkapan field" && f.location == "pic"), "{rev:?}");
        wf.record_review(&eng, "TMP-CCEDUR-DEMO", rev).unwrap();
        wf.transition(&eng, "TMP-CCEDUR-DEMO", Transition::SubmitForReview, "").unwrap();
        wf.transition(&lead, "TMP-CCEDUR-DEMO", Transition::Approve, "").unwrap();
        // No Confluence target yet: publication confirmation is blocked.
        assert!(wf.transition(&lead, "TMP-CCEDUR-DEMO", Transition::ConfirmForPublication, "").is_err());
        // Setting the target is a content change: back to Draft, approve again.
        let d = wf.set_target(&eng, "TMP-CCEDUR-DEMO", None, Some("CDA".into())).unwrap();
        assert_eq!(d.status, DocStatus::Draft);
        let body = wf.version_body("TMP-CCEDUR-DEMO", d.version).unwrap();
        assert!(body.contains("Data URL referral ganda") && body.contains("Dashboard URL Referral: tambah"));
        assert!(!body.contains("BRISILK") && body.contains("Contoh project risk dari template"));
        let actions: Vec<_> = audit.events.iter().map(|e| e.action.as_str()).collect();
        assert!(actions.contains(&"set_target") && actions.contains(&"approve") && actions.iter().filter(|a| **a == "edit_field").count() == 5);
    }

    #[test]
    fn list_never_returns_another_projects_documents() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let eng = actor("e", Role::QaEngineer);
        wf.register_draft(&eng, new_draft(demo_request())).unwrap();
        let mut other = demo_request();
        other.document_id = "TMP-OTHER-1".into();
        other.project_id = "OTHER".into();
        wf.register_draft(&eng, new_draft(other)).unwrap();
        let mine = list_project(&mut wf, &eng, "CCEDUR").unwrap();
        assert_eq!(mine.iter().map(|d| d.document_id.as_str()).collect::<Vec<_>>(), ["TMP-CCEDUR-DEMO"]);
        let theirs = list_project(&mut wf, &eng, " OTHER ").unwrap();
        assert!(theirs.iter().all(|d| d.project_id == "OTHER") && theirs.len() == 1);
        assert!(list_project(&mut wf, &eng, "").is_err());
        assert!(list_project(&mut wf, &eng, "   ").is_err());
        assert!(list_project(&mut wf, &eng, "NONE").unwrap().is_empty());
    }

    #[test]
    fn document_commands_refuse_a_document_from_another_session_project() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let e = actor("e", Role::QaEngineer);
        wf.register_draft(&e, new_draft(demo_request())).unwrap();
        let id = "TMP-CCEDUR-DEMO";
        assert!(in_session(&mut wf, &e, "get", id, Some("CCEDUR")).is_ok());
        assert!(in_session(&mut wf, &e, "get", id, Some(" CCEDUR ")).is_ok());
        assert!(matches!(in_session(&mut wf, &e, "get", id, Some("ccedur")), Err(WfError::Denied(_))));
        assert!(matches!(in_session(&mut wf, &e, "get", id, None), Err(WfError::Invalid(_))));
        assert!(matches!(in_session(&mut wf, &e, "get", id, Some("  ")), Err(WfError::Invalid(_))));
        assert!(matches!(in_session(&mut wf, &e, "get", "missing", Some("CCEDUR")), Err(WfError::NotFound(_))));
        assert!(matches!(in_session(&mut wf, &e, "publish", id, Some("OTHER")), Err(WfError::Denied(_))));
    }

    #[test]
    fn cross_project_refusal_is_audited_with_ids_only() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let e = actor("eng", Role::QaEngineer);
        wf.register_draft(&e, new_draft(demo_request())).unwrap();
        let before = wf.data.clone();
        assert!(in_session(&mut wf, &e, "approve", "TMP-CCEDUR-DEMO", Some("OTHER")).is_err());
        // Missing session or unknown document is not a cross-project attempt: no event.
        let _ = in_session(&mut wf, &e, "get", "TMP-CCEDUR-DEMO", None);
        let _ = in_session(&mut wf, &e, "get", "missing", Some("OTHER"));
        assert_eq!(serde_json::to_value(&wf.data).unwrap(), serde_json::to_value(&before).unwrap(), "refusal must not change the store");
        let denied: Vec<_> = audit.events.iter().filter(|ev| ev.outcome == "denied").collect();
        assert_eq!(denied.len(), 1);
        let ev = denied[0];
        assert_eq!(
            (ev.user.as_str(), ev.project_id.as_str(), ev.document_id.as_str(), ev.document_project_id.as_deref(), ev.action.as_str()),
            ("eng", "OTHER", "TMP-CCEDUR-DEMO", Some("CCEDUR"), "approve")
        );
        // No content of the other project's document is copied into the event.
        let json = serde_json::to_string(ev).unwrap();
        for leak in ["Data URL referral ganda", "Contoh product risk", "Dashboard URL Referral"] {
            assert!(!json.contains(leak), "leaked {leak}: {json}");
        }
        assert!(ev.before.is_none() && ev.after.is_none() && ev.source_references.is_empty());
    }

    #[test]
    fn corrupt_store_is_an_error_not_a_reset() {
        let dir = std::env::temp_dir().join(format!("qa-wf-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("store.json");
        assert!(load_data(&p).unwrap().documents.is_empty());
        std::fs::write(&p, "{ not json").unwrap();
        assert!(load_data(&p).is_err());
        let mut d = WorkflowData::default();
        d.settings.block_unconfirmed = false;
        save_data(&p, &d).unwrap();
        assert!(!load_data(&p).unwrap().settings.block_unconfirmed);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn file_audit_survives_a_reload_and_skips_corrupt_lines() {
        let dir = std::env::temp_dir().join(format!("qa-audit-{}", uuid::Uuid::new_v4()));
        let mut sink = FileAudit { path: dir.join("audit.jsonl") };
        let mut data = WorkflowData::default();
        Wf::new(&mut data, &mut sink).register_draft(&actor("e", Role::QaEngineer), new_draft(demo_request())).unwrap();
        std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(&sink.path).unwrap(), b"garbage\n").unwrap();
        let ev = read_events(&sink.path, Some("TMP-CCEDUR-DEMO"));
        assert_eq!((ev.len(), ev[0].action.as_str(), ev[0].user.as_str()), (1, "generate", "e"));
        assert!(read_events(&sink.path, Some("other")).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
