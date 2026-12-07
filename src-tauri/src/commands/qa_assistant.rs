//! Tauri commands for the QA documentation assistant: project session (FR-001), document list
//! (FR-002), document types (FR-003), template load / parse / classify (FR-004..006), context
//! preview (FR-008) and draft generation (FR-009..014).

use crate::commands::load_config;
use crate::commands::rag::embedding_client;
use crate::models::app_config::AppConfig;
use crate::models::template::{Classification, Element, TemplateBaseline, TemplateKey, Thresholds};
use crate::models::app_config::ConfluenceConfig;
use crate::services::confluence::ConfluenceService;
use crate::services::jira::client::JiraClient;
use crate::services::uqa_lookup::{self, IssueSearch, Lookup};
use crate::services::context_retrieval::{norm_text, restrict_to_pages, PrecomputedSimilarity, RagProjectReference};
use crate::services::source_pages::{prepare_sources, IndexTarget, PageSource, SourceSelection, SourcesReport};
use crate::services::draft_generator::{
    build_preview, draft_field, draft_qa_input, is_manual_only, is_screen_capture_page, manual_page_preview, draft_jira_value, draft_link_values, value_inputs, field_query, finish, index_status, is_fillable, list_documents,
    require_project, ComposedInput, ContextPreview, DocumentTypeOption, DraftContext, DraftReport,
    FieldDraft, FieldInput, IndexStatus, PageInfo, ProjectDocument, DOCUMENT_TYPES,
};
use crate::services::llm_generation::{generate_via_ollama, refine_drafts, register_cancel, unregister_cancel, GenConfig};
use crate::services::ollama::OllamaClient;
use crate::services::rag::{EmbedTask, RagService};
use crate::services::template_classifier::Classifier;
use crate::services::template_loader::{load_template, official_metadata, TemplateRegistry};
use crate::services::template_parser::parse_storage;
use crate::services::template_values::FieldTarget;
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use tauri::{AppHandle, Manager, State};

/// Page title from Confluence (read only).
async fn fetch_title(state: &State<'_, AppState>, config: &AppConfig, page_id: &str) -> Result<String, String> {
    if config.confluence.base_url.is_empty() || config.confluence.token.is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    let svc = state.confluence_service.lock().await;
    let (title, _storage, _ver) = svc.get_page_preview(&config.confluence, page_id).await.map_err(|e| e.to_string())?;
    Ok(title)
}

/// Page storage body from Confluence.
async fn fetch_storage(state: &State<'_, AppState>, config: &AppConfig, page_id: &str) -> Result<String, String> {
    if config.confluence.base_url.is_empty() || config.confluence.token.is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    let svc = state.confluence_service.lock().await;
    let (_title, storage, _ver) = svc
        .get_page_preview(&config.confluence, page_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(storage)
}

async fn session_project(state: &State<'_, AppState>) -> Result<String, String> {
    let s = state.qa_session.lock().await;
    require_project(&s).map(String::from)
}

// ---------- FR-001 ----------

fn recent_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("qa-workflow").join("qa_recent.json"))
}

/// Projects that have stored data (drafts, Isian QA, RAG chunks by project_id) plus recent ones, sorted.
/// Settings keys are not used.
#[tauri::command]
pub async fn qa_list_projects(state: State<'_, AppState>, app: AppHandle) -> Result<Vec<String>, String> {
    let data = crate::commands::qa_workflow::load_data(&crate::commands::qa_workflow::paths(&app)?.store).unwrap_or_default();
    let inputs = crate::services::qa_inputs::load_all(&inputs_path(&app)?);
    let rag_ids = state.rag_service.lock().await.project_ids();
    let recent = crate::services::qa_projects::Recent::load(&recent_path(&app)?);
    Ok(crate::services::qa_projects::stored_projects(&data.documents, &inputs, rag_ids, &recent))
}

/// Normalize and keep `project_id` in the process session; remember it for the next start.
#[tauri::command]
pub async fn qa_select_project(state: State<'_, AppState>, app: AppHandle, project_id: String) -> Result<String, String> {
    let id = crate::services::qa_projects::normalize_project(&project_id)?;
    *state.qa_session.lock().await = Some(id.clone());
    let path = recent_path(&app)?;
    let mut r = crate::services::qa_projects::Recent::load(&path);
    r.push(&id);
    r.save(&path)?;
    Ok(id)
}

/// The session project; after a restart the last remembered project is restored into the session.
#[tauri::command]
pub async fn qa_get_project(state: State<'_, AppState>, app: AppHandle) -> Result<Option<String>, String> {
    let mut s = state.qa_session.lock().await;
    if s.is_none() {
        *s = crate::services::qa_projects::Recent::load(&recent_path(&app)?)
            .last
            .and_then(|p| crate::services::qa_projects::normalize_project(&p).ok());
    }
    Ok(s.clone())
}

/// Next free `<PROJECT>-<TYPE>-NN` document id, unique across all projects.
#[tauri::command]
pub async fn qa_suggest_document_id(app: AppHandle, project_id: String, document_type: String) -> Result<String, String> {
    let project = crate::services::qa_projects::normalize_project(&project_id)?;
    let data = crate::commands::qa_workflow::load_data(&crate::commands::qa_workflow::paths(&app)?.store)?;
    Ok(crate::services::qa_projects::next_document_id(&project, &document_type, data.documents.iter().map(|d| d.document_id.as_str())))
}
// ---------- FR-002 / FR-003 ----------

#[tauri::command]
pub async fn qa_list_documents(state: State<'_, AppState>) -> Result<Vec<ProjectDocument>, String> {
    let project = session_project(&state).await?;
    let config = load_config(state.clone()).await?;
    if config.confluence.base_url.is_empty() || config.confluence.token.is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    let pages = {
        let svc = state.confluence_service.lock().await;
        // shortcut: the project id doubles as the Confluence space key.
        svc.list_pages(&config.confluence, &project).await.map_err(|e| e.to_string())?
    };
    let infos: Vec<PageInfo> = pages
        .iter()
        .map(|p| PageInfo {
            id: p["id"].as_str().unwrap_or("").to_string(),
            title: p["title"].as_str().unwrap_or("").to_string(),
            version: p["version"]["number"].as_u64().map(|n| n.to_string()),
            status: p["status"].as_str().unwrap_or("current").to_string(),
            updated: p["version"]["when"].as_str().map(String::from),
            related: p["ancestors"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x["id"].as_str().map(String::from)).collect())
                .unwrap_or_default(),
        })
        .collect();
    let rag = state.rag_service.lock().await;
    list_documents(&rag, &project, &config.rag.embedding_model, &infos)
}

#[tauri::command]
pub fn qa_list_document_types() -> Vec<DocumentTypeOption> {
    DOCUMENT_TYPES.to_vec()
}

// ---------- FR-004..006 ----------

/// One registry entry for the Generate form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateOption {
    pub template_id: String,
    pub document_type: String,
    pub page_id: String,
    pub version: String,
    pub label: String,
}

/// Entries of `registry`, sorted by id. Version and document type come from the official list;
/// shortcut: admin-added ids without an official entry use the id as type and version "current".
pub fn template_options(registry: &BTreeMap<String, String>) -> Vec<TemplateOption> {
    registry
        .iter()
        .map(|(id, page_id)| {
            let off = crate::models::template::OFFICIAL_TEMPLATES.iter().find(|t| t.template_id.eq_ignore_ascii_case(id));
            let document_type = off.map_or(id.as_str(), |t| t.document_type).to_string();
            let version = off.map_or("current", |t| t.version).to_string();
            let code = document_type.to_uppercase();
            let label = match document_type.as_str() {
                "tmp" => format!("{code} - Project Test Plan (v{version})"),
                "sit" => format!("{code} - System Integration Test (v{version})"),
                "uat" => format!("{code} - User Acceptance Test (v{version})"),
                "dt" => format!("{code} - Deployment Test (v{version})"),
                "itcc" => format!("{code} - IT Control Checklist (v{version})"),
                _ => format!("{code} (v{version})"),
            };
            TemplateOption {
                label,
                template_id: id.clone(),
                document_type,
                page_id: page_id.clone(),
                version,
            }
        })
        .collect()
}

#[tauri::command]
pub async fn qa_list_templates(state: State<'_, AppState>) -> Result<Vec<TemplateOption>, String> {
    let config = load_config(state).await?;
    Ok(template_options(&with_official_templates(&config.rag.template_registry)))
}

/// A config saved by an older version holds the registry it had then. Official templates added
/// later (such as `itcc`) are added to it in memory, never written back. An explicitly empty
/// registry stays empty (admin choice), and an entry the admin set is never replaced.
pub fn with_official_templates(registry: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut r = registry.clone();
    if !r.is_empty() {
        for t in crate::models::template::OFFICIAL_TEMPLATES.iter() {
            r.entry(t.template_id.to_string()).or_insert_with(|| t.page_id.to_string());
        }
    }
    r
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRef {
    pub document_type: String,
    pub template_id: String,
    pub template_version: String,
}

async fn load_baseline(
    state: &State<'_, AppState>,
    config: &AppConfig,
    project: &str,
    t: &TemplateRef,
) -> Result<TemplateBaseline, String> {
    let registry = TemplateRegistry(with_official_templates(&config.rag.template_registry).into_iter().collect());
    let key = TemplateKey {
        project_id: project.to_string(),
        document_type: t.document_type.clone(),
        template_id: t.template_id.clone(),
        template_version: t.template_version.clone(),
    };
    let cfg = config.clone();
    load_template(&key, &registry, |page_id, _version| async move { fetch_storage(state, &cfg, &page_id).await }).await
}

#[tauri::command]
pub async fn qa_load_template(state: State<'_, AppState>, template: TemplateRef) -> Result<TemplateBaseline, String> {
    let project = session_project(&state).await?;
    let config = load_config(state.clone()).await?;
    load_baseline(&state, &config, &project, &template).await
}

#[tauri::command]
pub async fn qa_parse_page(state: State<'_, AppState>, page_id: String) -> Result<Vec<Element>, String> {
    session_project(&state).await?;
    let config = load_config(state.clone()).await?;
    Ok(parse_storage(&fetch_storage(&state, &config, &page_id).await?))
}

struct Classified {
    /// Storage of the classified page; Jira/link targets are positions in it.
    storage: String,
    elements: Vec<Element>,
    classes: Vec<Classification>,
}

/// Parse `page_id`, then classify against the baseline with the real embedder.
#[allow(clippy::too_many_arguments)] // shortcut: shared by two commands, group into a struct if it grows
async fn classify_page(
    state: &State<'_, AppState>,
    config: &AppConfig,
    project: &str,
    baseline: &TemplateBaseline,
    page_id: &str,
    client: &OllamaClient,
    model: &str,
    rag: &RagService,
) -> Result<Classified, String> {
    let storage = fetch_storage(state, config, page_id).await?;
    let elements = parse_storage(&storage);
    let base_by_key: HashMap<&str, &Element> = baseline.elements.iter().map(|e| (e.key.as_str(), e)).collect();
    // The classifier is sync, so every vector it may ask for is embedded up front.
    let mut texts: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for e in elements.iter().filter(|e| !e.kind.is_structure()) {
        let own = norm_text(&e.text);
        let base = base_by_key.get(e.key.as_str()).map(|b| norm_text(&b.text));
        for t in std::iter::once(own).chain(base) {
            if !t.is_empty() && seen.insert(t.clone()) {
                texts.push(t);
            }
        }
    }
    // If embedding fails the vectors stay empty and the classifier marks ambiguous content
    // RequiresConfirmation instead of guessing.
    let vectors: HashMap<String, Vec<f64>> = match client.embed_batch(&texts, model, EmbedTask::Document).await {
        Ok(v) => texts.iter().cloned().zip(v).collect(),
        Err(_) => HashMap::new(),
    };
    let t = &config.rag.thresholds;
    let thresholds = Thresholds::new(t.template_example_threshold as f32, t.project_data_threshold as f32);
    let sim = PrecomputedSimilarity { vectors: vectors.clone() };
    let pref = RagProjectReference {
        rag,
        project_id: project,
        embedding_model: model,
        min_similarity: t.min_similarity,
        vectors: &vectors,
    };
    // shortcut: no Admin-managed `classification` metadata store yet; built-in rules for the official templates only.
    let meta = official_metadata(&baseline.key.template_id, &baseline.elements);
    let classes = Classifier::new(&baseline.elements, &meta, thresholds, &sim, &pref).classify_all(&elements);
    Ok(Classified { storage, elements, classes })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedElement {
    pub element: Element,
    pub classification: Classification,
}

#[tauri::command]
pub async fn qa_classify_template(
    state: State<'_, AppState>,
    template: TemplateRef,
    page_id: String,
) -> Result<Vec<ClassifiedElement>, String> {
    let project = session_project(&state).await?;
    let config = load_config(state.clone()).await?;
    let baseline = load_baseline(&state, &config, &project, &template).await?;
    let (client, model) = embedding_client(&state, &config).await?;
    let rag = state.rag_service.lock().await.clone();
    let c = classify_page(&state, &config, &project, &baseline, &page_id, &client, &model, &rag).await?;
    Ok(c.elements.into_iter().zip(c.classes).map(|(element, classification)| ClassifiedElement { element, classification }).collect())
}

// ---------- FR-008..014 ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftRequest {
    pub template: TemplateRef,
    /// Confluence page of the QA document being completed.
    pub target_page_id: String,
    #[serde(default)]
    pub allow_draft_sources: bool,
    #[serde(default)]
    pub use_llm: bool,
    /// Id for `cancel_request` while the L3 step runs.
    #[serde(default)]
    pub request_id: Option<String>,
    /// `source_id`s removed in the context preview.
    #[serde(default)]
    pub excluded_sources: Vec<String>,
    /// Data for Composed sections, keyed by section name ("Test Status Report", "Approval Form").
    #[serde(default)]
    pub composed: HashMap<String, ComposedInput>,
    /// The developer page and the BRD page the draft is generated from.
    #[serde(default)]
    pub sources: SourceSelection,
}

/// Read-only Confluence access for Generate sources, through the app's own client.
struct LivePages<'a> {
    svc: ConfluenceService,
    cfg: &'a ConfluenceConfig,
}

impl PageSource for LivePages<'_> {
    async fn resolve_short(&self, url: &str) -> Result<String, String> {
        let p = self.svc.get_page_by_url(self.cfg, url).await.map_err(|e| e.to_string())?;
        p["id"].as_str().map(String::from).ok_or_else(|| "halaman tidak punya id".to_string())
    }
    async fn page(&self, id: &str) -> Result<serde_json::Value, String> {
        self.svc.get_page(self.cfg, id).await.map_err(|e| e.to_string())
    }
    async fn tree(&self, id: &str) -> Result<Vec<serde_json::Value>, String> {
        self.svc.list_pages(self.cfg, id).await.map_err(|e| e.to_string())
    }
    async fn child_titles(&self, id: &str) -> Result<Vec<(String, String)>, String> {
        self.svc.list_child_titles(self.cfg, id).await.map_err(|e| e.to_string())
    }
}

/// Read-only Jira search for the UQA lookup: one `search` call, nothing is created or edited.
struct LiveJira<'a>(&'a crate::models::app_config::JiraConfig);

impl IssueSearch for LiveJira<'_> {
    async fn search(&self, jql: &str) -> Result<Vec<(String, String)>, String> {
        let client = JiraClient::new(self.0).map_err(|e| e.to_string())?;
        let issues = client.search_issues(jql, uqa_lookup::FETCH, "summary").await.map_err(|e| e.to_string())?;
        Ok(issues.iter().filter_map(|i| Some((i["key"].as_str()?.to_string(), i["fields"]["summary"].as_str().unwrap_or("").to_string()))).collect())
    }
}

/// TMP only: the UQA issue of the project by its title (the QA page title, else the BRD page title).
async fn uqa_for(config: &AppConfig, project: &str, qa_title: &str, report: &SourcesReport) -> Lookup {
    if config.jira.base_url.trim().is_empty() || config.jira.token.trim().is_empty() {
        return Lookup::Unavailable("Jira belum dikonfigurasi di Settings".into());
    }
    let brd_title = report.pages.iter().find(|p| p.role == crate::services::source_pages::Role::Brd && p.is_root).map(|p| p.title.as_str()).unwrap_or("");
    uqa_lookup::lookup(&LiveJira(&config.jira), &config.jira.uqa_project, &[qa_title, brd_title], project).await
}

/// Read and index the two pages. Refuses when neither can be read.
async fn prepare(config: &AppConfig, project: &str, client: &OllamaClient, model: &str, rag: &RagService, sel: &SourceSelection) -> Result<SourcesReport, String> {
    if config.confluence.base_url.is_empty() || config.confluence.token.is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    let src = LivePages { svc: ConfluenceService::new(), cfg: &config.confluence };
    let target = IndexTarget { rag, client, project_id: project, embedding_model: model, confluence_base_url: &config.confluence.base_url };
    let report = prepare_sources(&src, &target, sel).await;
    if report.pages.is_empty() {
        return Err(report.refusal());
    }
    Ok(report)
}

/// Check and index the sources without generating (the "Cek sumber" button).
#[tauri::command]
pub async fn qa_prepare_sources(state: State<'_, AppState>, sources: SourceSelection) -> Result<SourcesReport, String> {
    let project = session_project(&state).await?;
    let config = load_config(state.clone()).await?;
    let (client, model) = embedding_client(&state, &config).await?;
    let rag = state.rag_service.lock().await.clone();
    prepare(&config, &project, &client, &model, &rag, &sources).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftResult {
    pub preview: ContextPreview,
    pub report: DraftReport,
}

/// `run_llm` is false for the context preview: it shows what would be used without calling L3.
async fn run_draft(state: &State<'_, AppState>, app: &AppHandle, req: &DraftRequest, run_llm: bool) -> Result<DraftResult, String> {
    // FR-001: no project, no generate.
    let project = session_project(state).await?;
    let config = load_config(state.clone()).await?;
    // Screen Capture pages are filled by hand: no sources read, no embedding, no LLM, no Missing.
    let title = fetch_title(state, &config, &req.target_page_id).await?;
    if is_screen_capture_page(&title, &req.template.document_type) {
        let t = &req.template;
        return Ok(DraftResult { preview: manual_page_preview(&project, &t.document_type, &t.template_id, &t.template_version), report: finish(&project, vec![]) });
    }
    if config.ollama.endpoint.is_empty() {
        return Err("Ollama belum dikonfigurasi.".into());
    }
    let (client, model) = embedding_client(state, &config).await?;
    let rag = state.rag_service.lock().await.clone();
    // Sources first: nothing is generated when neither page can be read.
    let report = prepare(&config, &project, &client, &model, &rag, &req.sources).await?;
    let baseline = load_baseline(state, &config, &project, &req.template).await?;
    let c = classify_page(state, &config, &project, &baseline, &req.target_page_id, &client, &model, &rag).await?;

    // Project-scoped and limited to the pages above: the draft and the LLM only see these.
    let allowed = report.page_ids();
    let all = rag.project_chunks(&project);
    let excluded: HashSet<String> = restrict_to_pages(&all, &allowed, &req.excluded_sources);
    let chunks: Vec<_> = all.into_iter().filter(|c| allowed.contains(&c.source_id)).collect();
    let ctx = DraftContext {
        rag: &rag,
        project_id: &project,
        embedding_model: &model,
        top_k: 5,
        min_similarity: config.rag.thresholds.min_similarity,
        allow_draft: req.allow_draft_sources,
        document_type: None,
        excluded_sources: &excluded,
    };

    // One field at a time (FR-009): no parallel embedding or generation.
    let mut query_cache: HashMap<String, Result<Vec<f64>, String>> = HashMap::new();
    let mut drafts: Vec<FieldDraft> = Vec::new();
    let inputs = crate::services::qa_inputs::load(&inputs_path(app)?, &project);
    // TMP Test Basis: BRD page and Pengembang "System Design" page, by the user rule.
    let (tb_brd, tb_design) = crate::services::source_pages::test_basis_pages(&report);
    // TMP only: Checklist links, manual parts and the UQA lookup (Jira, read only).
    let is_tmp = req.template.template_id.eq_ignore_ascii_case("tmp");
    let (ck_brd, ck_dev) = crate::services::source_pages::checklist_pages(&report);
    let uqa = if is_tmp { uqa_for(&config, &project, &title, &report).await } else { Lookup::Unavailable(String::new()) };
    let scope_feats = crate::services::source_pages::scope_features(&report);
    let tmp_rules = crate::services::draft_generator::TmpRules { brd: ck_brd.as_ref(), pengembang: ck_dev.as_ref() };
    // ITCC only: Type and check columns come from the text of the BRD and Pengembang pages (no LLM).
    let is_itcc = req.template.template_id.eq_ignore_ascii_case("itcc");
    let itcc_rows = if is_itcc { crate::services::itcc::row_map(&c.elements) } else { HashMap::new() };
    let itcc_src = crate::services::itcc::ItccSource::new(chunks.iter().map(|c| c.content.as_str()));
    let mut risk_jobs: Vec<(usize, String, Vec<crate::services::llm_generation::RiskRow>)> = Vec::new();
    for (el, cl) in c.elements.iter().zip(&c.classes).filter(|(e, _)| !e.kind.is_structure()) {
        let f = FieldInput {
            key: el.key.clone(),
            section_path: el.section_path.clone(),
            // key/value tables: the row name ("Entry Criteria") tells fields in one column apart
            label: match (el.attrs.get("row"), &el.label) {
                (Some(r), Some(l)) => Some(format!("{r}: {l}")),
                (Some(r), None) => Some(r.clone()),
                _ => el.label.clone(),
            },
            class: cl.class,
            existing: el.text.clone(),
        };
        if is_itcc {
            let refs: Vec<_> = [(ck_brd.as_ref(), "brd"), (ck_dev.as_ref(), "pengembang")]
                .into_iter()
                .filter_map(|(p, t)| p.map(|p| crate::services::draft_generator::page_source(&project, p, t, &f)))
                .collect();
            drafts.push(crate::services::itcc::draft_itcc(&f, itcc_rows.get(&el.key), &itcc_src, &refs));
            continue;
        }
        if let Some(d) = crate::services::draft_generator::draft_test_basis(&project, &f, tb_brd.as_ref(), tb_design.as_ref()) {
            drafts.push(d);
            continue;
        }
        if is_tmp {
            if let Some(d) = crate::services::draft_generator::draft_scope(&ctx, &f, &scope_feats) {
                drafts.push(d);
                continue;
            }
        }
        if is_tmp {
            if let Some(d) = crate::services::draft_generator::draft_tmp_rules(&project, &f, &tmp_rules) {
                drafts.push(d);
                continue;
            }
        }
        // Isian QA fields are Composed from the form, never retrieved.
        if let Some(d) = draft_qa_input(&project, &req.template.template_id, &f, &inputs) {
            drafts.push(d);
            continue;
        }
        let query = if is_fillable(f.class) && !is_manual_only(&f) {
            let q = field_query(&f);
            match query_cache.get(&q) {
                Some(r) => r.clone(),
                None => {
                    let r = client.embed_task(&q, &model, EmbedTask::Query).await.map_err(|e| e.to_string());
                    query_cache.insert(q, r.clone());
                    r
                }
            }
        } else {
            Err("not needed".into())
        };
        let composed = crate::services::draft_generator::tmp_section(&f.section_path)
            .and_then(|s| req.composed.get(s.name));
        // L3 risk drafts (Part C): remember the field and its requirement rows; filled after L1/L2.
        if req.use_llm && run_llm && crate::services::draft_generator::is_risk_field(&f) {
            if let Ok(q) = &query {
                risk_jobs.push((drafts.len(), f.label.clone().unwrap_or_default(), crate::services::draft_generator::risk_rows(&ctx, &f, q)));
            }
        }
        drafts.push(draft_field(&ctx, &f, query, composed));
    }

    // Template Example Jira macros and links: replaced from the active project, never invented.
    let inputs = value_inputs(&c.elements, &c.classes, &c.storage);
    let mut i = 0;
    while i < inputs.len() {
        let v = &inputs[i];
        match &v.target {
            Some(FieldTarget::JiraParam { .. }) => drafts.push(draft_jira_value(&ctx, v)),
            Some(FieldTarget::LinkText { .. }) => {} // handled with its href
            _ => {
                let text = inputs.get(i + 1).filter(|n| matches!(n.target, Some(FieldTarget::LinkText { .. })));
                let q = match query_cache.get(&v.query_text) {
                    Some(r) => r.clone(),
                    None => {
                        let r = client.embed_task(&v.query_text, &model, EmbedTask::Query).await.map_err(|e| e.to_string());
                        query_cache.insert(v.query_text.clone(), r.clone());
                        r
                    }
                };
                drafts.extend(draft_link_values(&ctx, v, text, q, &config.confluence.base_url));
            }
        }
        i += 1;
    }

    crate::services::field_label::apply_meta(&mut drafts, &c.elements);
    // FR-028 (L3): opt-in per request. Fields one by one, 120 s each, ungrounded output rejected;
    // off, down, timeout or cancel keep the L1/L2 value.
    if req.use_llm && run_llm {
        let chunk_text: HashMap<String, String> = chunks.iter().map(|c| (c.id.clone(), c.content.clone())).collect();
        let llm = OllamaClient::new(&config.ollama.endpoint, &config.ollama.model);
        let id = req.request_id.clone().unwrap_or_else(|| format!("qa-draft-{}", uuid::Uuid::new_v4().simple()));
        let mut cancel = register_cancel(&id);
        refine_drafts(&project, &mut drafts, &chunk_text, &GenConfig::default(), &mut cancel, |p| generate_via_ollama(&llm, p)).await;
        // Risk drafts, one field after another; a timeout or cancel stops the rest.
        // Product Risk: rows about the features in scope (the In Scope items filled from the RTM).
        let items = crate::services::draft_generator::scope_items(&drafts);
        if !items.is_empty() {
            let mut iv = Vec::new();
            for it in &items {
                if let Ok(v) = client.embed_task(it, &model, EmbedTask::Query).await {
                    iv.push((it.clone(), v));
                }
            }
            let rows = crate::services::draft_generator::risk_rows_for_scope(&ctx, &iv);
            if !rows.is_empty() {
                for job in risk_jobs.iter_mut().filter(|j| drafts[j.0].section == Some("Product Risk")) {
                    job.2 = rows.clone();
                }
            }
        }
        for (i, label, rows) in &risk_jobs {
            let out = crate::services::llm_generation::draft_risks(&project, &mut drafts[*i], label, rows, &GenConfig::default(), &mut cancel, |p| generate_via_ollama(&llm, p)).await;
            if matches!(out, crate::services::llm_generation::Outcome::Unavailable { .. } | crate::services::llm_generation::Outcome::Cancelled) {
                break;
            }
        }
        unregister_cancel(&id);
    }

    let status: BTreeMap<String, IndexStatus> = {
        let ids: HashSet<&str> = drafts.iter().flat_map(|d| d.sources.iter().map(|s| s.source_document_id.as_str())).collect();
        ids.into_iter()
            .map(|id| {
                let mine: Vec<_> = chunks.iter().filter(|c| c.source_id == id).collect();
                (id.to_string(), index_status(&mine, &model, None, None))
            })
            .collect()
    };
    let mut preview = build_preview(
        &project,
        &req.template.document_type,
        &req.template.template_id,
        &req.template.template_version,
        &drafts,
        &status,
        &excluded,
        req.use_llm.then_some(config.ollama.model.as_str()),
    );
    let mut report = report;
    if is_tmp {
        report.notes.extend(tb_design.iter().chain(tb_brd.iter()).map(|p| p.note.clone()));
        // hint only: shown next to the manual UQA cells, never a draft value
        report.notes.extend(uqa_lookup::hints(&uqa));
    }
    preview.source_pages = Some(report);
    Ok(DraftResult { preview, report: finish(&project, drafts) })
}

/// FR-008: what would be used, before the user accepts anything. Same pipeline as generate,
/// nothing is published.
#[tauri::command]
pub async fn qa_context_preview(state: State<'_, AppState>, app: AppHandle, request: DraftRequest) -> Result<ContextPreview, String> {
    Ok(run_draft(&state, &app, &request, false).await?.preview)
}

#[tauri::command]
pub async fn qa_generate_draft(state: State<'_, AppState>, app: AppHandle, request: DraftRequest) -> Result<DraftResult, String> {
    run_draft(&state, &app, &request, true).await
}

// ---------- Isian QA ----------

fn inputs_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("qa-workflow").join("qa_inputs.json"))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QaInputForm {
    pub fields: Vec<QaInputFieldInfo>,
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct QaInputFieldInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

fn form(values: crate::services::qa_inputs::QaInputs) -> QaInputForm {
    let fields = crate::services::qa_inputs::INPUT_FIELDS.iter().map(|f| QaInputFieldInfo { key: f.key, label: f.label, hint: f.hint }).collect();
    QaInputForm { fields, values: values.0 }
}

/// The Isian QA form of the session project: input list and saved values.
#[tauri::command]
pub async fn qa_inputs_get(state: State<'_, AppState>, app: AppHandle) -> Result<QaInputForm, String> {
    let project = session_project(&state).await?;
    Ok(form(crate::services::qa_inputs::load(&inputs_path(&app)?, &project).visible()))
}

/// Save the form for the session project (unknown keys dropped, text sanitized).
#[tauri::command]
pub async fn qa_inputs_save(state: State<'_, AppState>, app: AppHandle, values: BTreeMap<String, String>) -> Result<QaInputForm, String> {
    let project = session_project(&state).await?;
    Ok(form(crate::services::qa_inputs::save(&inputs_path(&app)?, &project, &values)?))
}

#[cfg(test)]
mod template_option_tests {
    use super::*;

    #[test]
    fn an_old_saved_registry_gets_the_newer_official_templates() {
        let old: BTreeMap<String, String> = [("tmp", "1644049317"), ("dt", "1")].into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let r = with_official_templates(&old);
        assert_eq!(r.get("itcc").map(String::as_str), Some("1644049344"));
        assert_eq!(r.get("dt").map(String::as_str), Some("1"), "an admin entry is kept");
        assert!(with_official_templates(&BTreeMap::new()).is_empty(), "empty stays empty");
    }

    #[test]
    fn options_come_from_the_registry() {
        let reg = crate::models::app_config::RagConfig::default().template_registry;
        let o = template_options(&reg);
        let tmp = o.iter().find(|t| t.template_id == "tmp").unwrap();
        assert_eq!((tmp.document_type.as_str(), tmp.version.as_str(), tmp.page_id.as_str()), ("tmp", "5", "1644049317"));
        assert_eq!(tmp.label, "TMP - Project Test Plan (v5)");
        assert_eq!(o.len(), 5);
        let itcc = o.iter().find(|t| t.template_id == "itcc").unwrap();
        assert_eq!((itcc.page_id.as_str(), itcc.label.as_str()), ("1644049344", "ITCC - IT Control Checklist (v1)"));
        assert!(template_options(&BTreeMap::new()).is_empty());
    }
}
