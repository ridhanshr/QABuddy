//! Commands of the Coverage step (QA Documentation): analyze SIT scenarios against BRD requirements.
//!
//! Read-only toward Confluence (`get_page`, `list_child_titles`), no LLM. Ollama is used only for
//! embeddings, with the model saved in Settings and nothing else (no fallback, no default).

use crate::commands::load_config;
use crate::models::app_config::{AppConfig, NO_EMBEDDING_MODEL_MSG};
use crate::services::confluence::ConfluenceService;
use crate::services::jira::client::JiraClient;
use crate::services::uqa_lookup::IssueSearch;
use crate::services::coverage_analysis::{
    apply_jira_titles, build_report, extract_requirements, jira_keys_needing_title, heading_texts, norm, parse_scenarios, requirement_embed_text, scenario_embed_text, CoverageReport, Level, PathType, ReportInput, Requirement, Scenario, Suggestion, SuggestionStatus, MAX_ITEMS,
};
use crate::services::rag::{ensure_local_endpoint, same_model};
use crate::services::source_pages::{classify_error, parse_page_input, FailReason, PageInput, PageSource};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, State};

const PROGRESS_EVENT: &str = "coverage-progress";
const CANCELLED: &str = "Dibatalkan";

// ---------- input and output ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageInput {
    pub project: String,
    pub run_id: String,
    pub brd_page: String,
    pub sit_page: String,
    #[serde(default)]
    pub pengembang_page: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub role: String,
    pub page_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageResponse {
    #[serde(flatten)]
    pub report: CoverageReport,
    pub pages: Vec<PageInfo>,
    pub sit_page_id: String,
}

/// Everything read from Confluence, before embeddings.
#[derive(Debug, Clone)]
pub struct Gathered {
    pub requirements: Vec<Requirement>,
    pub scenarios: Vec<Scenario>,
    pub pages: Vec<PageInfo>,
    pub notices: Vec<String>,
    pub pengembang_headings: Vec<String>,
    pub sit_page_id: String,
}

fn reason_text(msg: &str) -> &'static str {
    match classify_error(msg) {
        FailReason::NotFound => "halaman tidak ditemukan",
        FailReason::NoPermission => "tidak ada izin akses",
        FailReason::Unreachable => "Confluence tidak terjangkau",
        FailReason::Invalid => "input tidak valid",
    }
}

async fn resolve_id<P: PageSource>(p: &P, raw: &str, label: &str) -> Result<String, String> {
    match parse_page_input(raw).map_err(|e| format!("Page {label}: {e}"))? {
        PageInput::Id(id) => Ok(id),
        PageInput::ShortLink(url) => p.resolve_short(&url).await.map_err(|e| format!("Page {label}: {} ({e})", reason_text(&e))),
    }
}

async fn read_page<P: PageSource>(p: &P, id: &str, label: &str) -> Result<(String, String), String> {
    let v = p.page(id).await.map_err(|e| format!("Page {label} ({id}): {}", reason_text(&e)))?;
    let title = v["title"].as_str().unwrap_or("").to_string();
    let storage = v["body"]["storage"]["value"].as_str().unwrap_or("").to_string();
    Ok((title, storage))
}

fn check(cancelled: &(dyn Fn() -> bool + Sync)) -> Result<(), String> {
    if cancelled() {
        Err(CANCELLED.to_string())
    } else {
        Ok(())
    }
}

/// Says whether the heading is missing or present without items of its own (common for the
/// "Kebutuhan Fungsional" heading, whose content sits in the numbered sub-sections).
pub fn missing_section_notice(s: crate::services::coverage_analysis::Section, heading_absent: bool) -> String {
    use crate::services::coverage_analysis::Section;
    if heading_absent {
        return format!("Bagian \"{}\" tidak ditemukan di page BRD (judul tidak cocok).", s.label());
    }
    match s {
        Section::KebutuhanFungsional => "Bagian \"Kebutuhan Fungsional\" ada, tetapi tidak berisi daftar fitur sendiri (isinya ada di sub-bagian). Requirement diambil dari bagian lain.".to_string(),
        _ => format!("Bagian \"{}\" ada, tetapi tidak berisi butir yang bisa diambil.", s.label()),
    }
}

/// Read the pages and extract requirements and scenarios. Writes nothing anywhere.
pub async fn gather<P: PageSource>(p: &P, input: &CoverageInput, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Gathered, String> {
    if input.brd_page.trim().is_empty() {
        return Err("Page BRD belum diisi.".into());
    }
    if input.sit_page.trim().is_empty() {
        return Err("Page SIT Scenario belum diisi.".into());
    }
    check(cancelled)?;
    let brd_id = resolve_id(p, &input.brd_page, "BRD").await?;
    let sit_id = resolve_id(p, &input.sit_page, "SIT Scenario").await?;
    let mut pages = Vec::new();
    let mut notices = Vec::new();

    check(cancelled)?;
    let (brd_title, brd_body) = read_page(p, &brd_id, "BRD").await?;
    pages.push(PageInfo { role: "brd".into(), page_id: brd_id, title: brd_title });
    check(cancelled)?;
    let (sit_title, sit_body) = read_page(p, &sit_id, "SIT Scenario").await?;
    pages.push(PageInfo { role: "sit".into(), page_id: sit_id.clone(), title: sit_title });

    let mut pengembang_headings = Vec::new();
    if let Some(raw) = input.pengembang_page.as_deref().filter(|s| !s.trim().is_empty()) {
        check(cancelled)?;
        let id = resolve_id(p, raw, "Pengembangan").await?;
        let (title, body) = read_page(p, &id, "Pengembangan").await?;
        pengembang_headings = heading_texts(&body);
        pages.push(PageInfo { role: "pengembang".into(), page_id: id, title });
    }

    check(cancelled)?;
    let extraction = extract_requirements(&brd_body).map_err(|e| e.to_string())?;
    for s in &extraction.missing_sections {
        notices.push(missing_section_notice(*s, extraction.absent_sections.contains(s)));
    }
    let mut requirements = extraction.requirements;
    let mut scenarios = parse_scenarios(&sit_body).map_err(|e| e.to_string())?;
    if requirements.len() > MAX_ITEMS {
        requirements.truncate(MAX_ITEMS);
        notices.push(format!("Requirement dipotong ke {MAX_ITEMS} item pertama."));
    }
    if scenarios.len() > MAX_ITEMS {
        scenarios.truncate(MAX_ITEMS);
        notices.push(format!("Scenario dipotong ke {MAX_ITEMS} item pertama."));
    }
    Ok(Gathered { requirements, scenarios, pages, notices, pengembang_headings, sit_page_id: sit_id })
}

// ---------- scenario titles from Jira ----------

/// Most issues asked per Jira search.
const JIRA_BATCH: usize = 40;

/// Read-only Jira search through the app's own client: one `search`, nothing is created or edited.
struct LiveJira<'a>(&'a crate::models::app_config::JiraConfig);

impl IssueSearch for LiveJira<'_> {
    async fn search(&self, jql: &str) -> Result<Vec<(String, String)>, String> {
        let client = JiraClient::new(self.0).map_err(|e| e.to_string())?;
        let issues = client.search_issues(jql, JIRA_BATCH as u32, "summary").await.map_err(|e| e.to_string())?;
        Ok(issues.iter().filter_map(|i| Some((i["key"].as_str()?.to_string(), i["fields"]["summary"].as_str().unwrap_or("").to_string()))).collect())
    }
}

/// Used when Jira is not configured: every lookup fails with a message the user can act on.
struct NoJira;

impl IssueSearch for NoJira {
    async fn search(&self, _jql: &str) -> Result<Vec<(String, String)>, String> {
        Err("Jira belum dikonfigurasi di Settings".into())
    }
}

/// Scenarios whose Scenario cell holds only a Jira macro get their title from the Jira issue summary.
/// Keys are checked by `is_jira_key` before they reach the JQL. Returns notices for the report.
pub async fn resolve_jira_titles<S: IssueSearch>(jira: &S, scenarios: &mut [Scenario]) -> Vec<String> {
    let keys = jira_keys_needing_title(scenarios);
    if keys.is_empty() {
        return Vec::new();
    }
    let mut titles: HashMap<String, String> = HashMap::new();
    let mut notices = Vec::new();
    let mut failed = false;
    for chunk in keys.chunks(JIRA_BATCH) {
        match jira.search(&format!("key in ({})", chunk.join(","))).await {
            Ok(rows) => {
                for (k, t) in rows {
                    titles.insert(k.to_uppercase(), t);
                }
            }
            Err(e) => {
                notices.push(format!("Judul scenario dari Jira tidak terbaca ({e}). Kunci Jira dipakai sebagai judul."));
                failed = true;
                break;
            }
        }
    }
    let missing = apply_jira_titles(scenarios, &titles);
    if !failed && !missing.is_empty() {
        notices.push(format!("Judul Jira tidak ditemukan untuk: {}. Kunci Jira dipakai sebagai judul.", missing.join(", ")));
    }
    notices
}

// ---------- embeddings ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbeddingState {
    Ready(String),
    NoModel,
    NotInstalled(String),
    Unavailable,
}

/// The model saved in Settings, and nothing else. `x` and `x:latest` are the same model.
/// `installed` is `None` when Ollama could not be reached.
pub fn resolve_embedding_model(saved: &str, installed: Option<&[String]>) -> EmbeddingState {
    let saved = saved.trim();
    if saved.is_empty() {
        return EmbeddingState::NoModel;
    }
    match installed {
        None => EmbeddingState::Unavailable,
        Some(list) if list.iter().any(|m| same_model(m, saved)) => EmbeddingState::Ready(saved.to_string()),
        Some(_) => EmbeddingState::NotInstalled(saved.to_string()),
    }
}

pub fn embedding_notice(state: &EmbeddingState) -> Option<String> {
    match state {
        EmbeddingState::Ready(_) => None,
        EmbeddingState::NoModel => Some(format!("{NO_EMBEDDING_MODEL_MSG} Tautan lewat kemiripan dilewati; tautan lewat ID tetap dihitung.")),
        EmbeddingState::NotInstalled(m) => Some(format!("Model embedding \"{m}\" tidak terpasang di Ollama. Pilih model yang terpasang di Settings. Tautan lewat kemiripan dilewati; tautan lewat ID tetap dihitung.")),
        EmbeddingState::Unavailable => Some("Ollama tidak terjangkau. Tautan lewat kemiripan dilewati; tautan lewat ID tetap dihitung.".into()),
    }
}

/// Extra context for a requirement: Pengembangan headings that name the same feature.
fn requirement_text(r: &Requirement, headings: &[String]) -> String {
    let t = norm(&r.title);
    let extra: Vec<&str> = headings.iter().filter(|h| t.chars().count() >= 4 && (h.contains(&t) || t.contains(h.as_str()))).map(String::as_str).collect();
    let mut s = requirement_embed_text(r);
    if !extra.is_empty() {
        let joined: String = extra.join(" ").chars().take(500).collect();
        s.push(' ');
        s.push_str(&joined);
    }
    s
}

async fn embed_all(state: &State<'_, AppState>, config: &AppConfig, g: &Gathered, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<(Vec<Vec<f64>>, Vec<Vec<f64>>, Option<String>), String> {
    let none = |n: Option<String>| (Vec::new(), Vec::new(), n);
    if let Err(e) = ensure_local_endpoint(&config.ollama.endpoint, config.rag.allow_remote_endpoint) {
        return Ok(none(Some(format!("{e}. Tautan lewat kemiripan dilewati."))));
    }
    let service = state.ollama_service.lock().await;
    let saved = config.rag.embedding_model.trim().to_string();
    let probe = service.client_for(&config.ollama.endpoint, &saved).await;
    let installed = if saved.is_empty() { None } else { probe.list_models().await.ok() };
    let st = if saved.is_empty() { EmbeddingState::NoModel } else { resolve_embedding_model(&saved, installed.as_deref()) };
    let EmbeddingState::Ready(model) = st.clone() else { return Ok(none(embedding_notice(&st))) };
    let client = probe;
    let mut reqs = Vec::with_capacity(g.requirements.len());
    for r in &g.requirements {
        check(cancelled)?;
        match client.embed(&requirement_text(r, &g.pengembang_headings), Some(&model)).await {
            Ok(v) => reqs.push(v),
            Err(e) => return Ok(none(Some(format!("Embedding gagal ({e}). Tautan lewat kemiripan dilewati."))),),
        }
    }
    let mut cases = Vec::with_capacity(g.scenarios.len());
    for s in &g.scenarios {
        check(cancelled)?;
        match client.embed(&scenario_embed_text(s), Some(&model)).await {
            Ok(v) => cases.push(v),
            Err(e) => return Ok(none(Some(format!("Embedding gagal ({e}). Tautan lewat kemiripan dilewati."))),),
        }
    }
    Ok((reqs, cases, None))
}

// ---------- local state ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectState {
    #[serde(default)]
    pub overrides: HashMap<String, (PathType, Level)>,
    #[serde(default)]
    pub suggestions: Vec<Suggestion>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    projects: HashMap<String, ProjectState>,
}

fn store_key(project: &str, sit_page_id: &str) -> String {
    format!("{}|{}", project.trim().to_uppercase(), sit_page_id.trim())
}

/// A missing file is an empty store; an unreadable one is an empty store plus a notice.
fn read_store(path: &Path) -> (Store, Option<String>) {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Store>(&text) {
            Ok(s) => (s, None),
            Err(_) => (Store::default(), Some("Berkas usulan lokal rusak dan diabaikan; override dan usulan dimulai dari kosong.".into())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Store::default(), None),
        Err(_) => (Store::default(), Some("Berkas usulan lokal tidak bisa dibaca; override dan usulan dimulai dari kosong.".into())),
    }
}

/// Write to a temporary file, then replace: an interrupted write never leaves half a file.
fn write_store(path: &Path, store: &Store) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn store_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("qa-workflow").join("qa_coverage.json"))
}

fn store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn add_suggestion_to(path: &Path, project: &str, sit_page_id: &str, mut s: Suggestion) -> Result<ProjectState, String> {
    let _g = store_lock().lock().map_err(|_| "kunci penyimpanan rusak".to_string())?;
    let (mut store, _) = read_store(path);
    let st = store.projects.entry(store_key(project, sit_page_id)).or_default();
    if st.suggestions.iter().any(|x| x.key == s.key) {
        return Err("Usulan ini sudah ada di daftar.".into());
    }
    s.status = SuggestionStatus::Usulan;
    st.suggestions.push(s);
    let out = st.clone();
    write_store(path, &store)?;
    Ok(out)
}

pub fn remove_suggestion_from(path: &Path, project: &str, sit_page_id: &str, key: &str) -> Result<ProjectState, String> {
    let _g = store_lock().lock().map_err(|_| "kunci penyimpanan rusak".to_string())?;
    let (mut store, _) = read_store(path);
    let st = store.projects.entry(store_key(project, sit_page_id)).or_default();
    st.suggestions.retain(|x| x.key != key);
    let out = st.clone();
    write_store(path, &store)?;
    Ok(out)
}

pub fn save_override_to(path: &Path, project: &str, sit_page_id: &str, test_case_no: &str, p: PathType, l: Level) -> Result<(), String> {
    let _g = store_lock().lock().map_err(|_| "kunci penyimpanan rusak".to_string())?;
    let (mut store, _) = read_store(path);
    store.projects.entry(store_key(project, sit_page_id)).or_default().overrides.insert(test_case_no.to_string(), (p, l));
    write_store(path, &store)
}

fn load_state_from(path: &Path, project: &str, sit_page_id: &str) -> (ProjectState, Option<String>) {
    let (store, notice) = read_store(path);
    (store.projects.get(&store_key(project, sit_page_id)).cloned().unwrap_or_default(), notice)
}

// ---------- cancel registry ----------

fn runs() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static RUNS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    RUNS.get_or_init(|| Mutex::new(HashMap::new()))
}

struct RunGuard(String);

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Ok(mut m) = runs().lock() {
            m.remove(&self.0);
        }
    }
}

fn register_run(run_id: &str) -> (Arc<AtomicBool>, RunGuard) {
    let flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut m) = runs().lock() {
        m.insert(run_id.to_string(), Arc::clone(&flag));
    }
    (flag, RunGuard(run_id.to_string()))
}

#[tauri::command]
pub async fn qa_cov_cancel(run_id: String) -> Result<(), String> {
    if let Ok(m) = runs().lock() {
        if let Some(f) = m.get(&run_id) {
            f.store(true, Ordering::SeqCst);
        }
    }
    Ok(())
}

// ---------- Confluence access ----------

struct LivePages<'a> {
    svc: ConfluenceService,
    cfg: &'a crate::models::app_config::ConfluenceConfig,
}

impl PageSource for LivePages<'_> {
    async fn resolve_short(&self, url: &str) -> Result<String, String> {
        let p = self.svc.get_page_by_url(self.cfg, url).await.map_err(|e| e.to_string())?;
        p["id"].as_str().map(String::from).ok_or_else(|| "halaman tidak punya id".to_string())
    }
    async fn page(&self, id: &str) -> Result<serde_json::Value, String> {
        self.svc.get_page(self.cfg, id).await.map_err(|e| e.to_string())
    }
    async fn tree(&self, _id: &str) -> Result<Vec<serde_json::Value>, String> {
        Err("tidak dipakai oleh Coverage".into())
    }
    async fn child_titles(&self, id: &str) -> Result<Vec<(String, String)>, String> {
        self.svc.list_child_titles(self.cfg, id).await.map_err(|e| e.to_string())
    }
}

fn confluence_ready(c: &crate::models::app_config::ConfluenceConfig) -> Result<(), String> {
    if c.base_url.trim().is_empty() || c.token.trim().is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    Ok(())
}

fn emit(app: &AppHandle, run_id: &str, stage: &str, message: &str) {
    let _ = app.emit(PROGRESS_EVENT, serde_json::json!({ "runId": run_id, "stage": stage, "message": message }));
}

// ---------- commands ----------

#[tauri::command]
pub async fn qa_cov_analyze(state: State<'_, AppState>, app: AppHandle, input: CoverageInput) -> Result<CoverageResponse, String> {
    let config = load_config(state.clone()).await?;
    confluence_ready(&config.confluence)?;
    let (flag, _guard) = register_run(&input.run_id);
    let cancelled = {
        let flag = Arc::clone(&flag);
        move || flag.load(Ordering::SeqCst)
    };

    emit(&app, &input.run_id, "read", "Membaca page Confluence...");
    let live = LivePages { svc: ConfluenceService::new(), cfg: &config.confluence };
    let mut g = gather(&live, &input, &cancelled).await?;

    if !jira_keys_needing_title(&g.scenarios).is_empty() {
        emit(&app, &input.run_id, "jira", "Membaca judul scenario dari Jira...");
        let jira_ready = !config.jira.base_url.trim().is_empty() && !config.jira.token.trim().is_empty();
        let notes = if jira_ready { resolve_jira_titles(&LiveJira(&config.jira), &mut g.scenarios).await } else { resolve_jira_titles(&NoJira, &mut g.scenarios).await };
        g.notices.extend(notes);
    }
    emit(&app, &input.run_id, "embed", "Menghitung kemiripan...");
    let (req_emb, case_emb, notice) = embed_all(&state, &config, &g, &cancelled).await?;
    g.notices.extend(notice);

    check(&cancelled)?;
    emit(&app, &input.run_id, "report", "Menyusun laporan...");
    let path = store_path(&app)?;
    let (st, store_notice) = load_state_from(&path, &input.project, &g.sit_page_id);
    g.notices.extend(store_notice);
    let report = build_report(ReportInput {
        requirements: g.requirements,
        scenarios: g.scenarios,
        req_embeddings: &req_emb,
        scenario_embeddings: &case_emb,
        coverage_threshold: config.rag.thresholds.coverage_threshold,
        overrides: &st.overrides,
        saved: &st.suggestions,
        notices: g.notices,
    });
    emit(&app, &input.run_id, "done", "Selesai");
    Ok(CoverageResponse { report, pages: g.pages, sit_page_id: g.sit_page_id })
}

#[tauri::command]
pub async fn qa_cov_load_state(app: AppHandle, project: String, sit_page_id: String) -> Result<ProjectState, String> {
    Ok(load_state_from(&store_path(&app)?, &project, &sit_page_id).0)
}

fn parse_enum<T: serde::de::DeserializeOwned>(v: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(v.to_string())).map_err(|_| format!("Nilai tidak dikenal: {v}"))
}

#[tauri::command]
pub async fn qa_cov_save_override(app: AppHandle, project: String, sit_page_id: String, test_case_no: String, path: String, level: String) -> Result<(), String> {
    save_override_to(&store_path(&app)?, &project, &sit_page_id, &test_case_no, parse_enum(&path)?, parse_enum(&level)?)
}

#[tauri::command]
pub async fn qa_cov_add_suggestion(app: AppHandle, project: String, sit_page_id: String, suggestion: Suggestion) -> Result<ProjectState, String> {
    add_suggestion_to(&store_path(&app)?, &project, &sit_page_id, suggestion)
}

#[tauri::command]
pub async fn qa_cov_remove_suggestion(app: AppHandle, project: String, sit_page_id: String, key: String) -> Result<ProjectState, String> {
    remove_suggestion_from(&store_path(&app)?, &project, &sit_page_id, &key)
}

// ---------- discovery ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub page_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverResult {
    pub brd: Option<Candidate>,
    pub pengembang: Option<Candidate>,
    pub sit: Option<Candidate>,
    /// Roles with more than one title match: left empty, candidates listed here.
    pub notes: Vec<String>,
}

const DISCOVER_DEPTH: usize = 4;
const DISCOVER_MAX_PAGES: usize = 200;

fn pick(role: &str, matches: Vec<Candidate>, notes: &mut Vec<String>) -> Option<Candidate> {
    match matches.len() {
        0 => None,
        1 => matches.into_iter().next(),
        _ => {
            let list: Vec<String> = matches.iter().map(|c| format!("{} ({})", c.title, c.page_id)).collect();
            notes.push(format!("{role}: lebih dari satu page cocok, isi manual. Kandidat: {}", list.join("; ")));
            None
        }
    }
}

/// From one anchor page, look through its descendants (titles only) for the three pages.
pub async fn discover<P: PageSource>(p: &P, anchor: &str) -> Result<DiscoverResult, String> {
    let anchor_id = resolve_id(p, anchor, "induk").await?;
    let mut frontier = vec![anchor_id];
    let mut seen = 0usize;
    let (mut brd, mut dev, mut sit) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..DISCOVER_DEPTH {
        let mut next = Vec::new();
        for id in &frontier {
            let kids = p.child_titles(id).await.map_err(|e| format!("Page induk ({id}): {}", reason_text(&e)))?;
            for (cid, title) in kids {
                seen += 1;
                if seen > DISCOVER_MAX_PAGES {
                    break;
                }
                let n = norm(&title);
                let cand = Candidate { page_id: cid.clone(), title };
                if n.contains("scenario detail and screen capture") {
                    sit.push(cand);
                } else if n.split(' ').next() == Some("brd") {
                    brd.push(cand);
                } else if n.split(' ').any(|w| w.starts_with("pengembang")) {
                    dev.push(cand);
                }
                next.push(cid);
            }
        }
        if next.is_empty() || seen > DISCOVER_MAX_PAGES {
            break;
        }
        frontier = next;
    }
    let mut notes = Vec::new();
    // an SIT page title carries the "SIT" suffix; prefer exact SIT matches over other scenario pages
    let sit_exact: Vec<Candidate> = sit.iter().filter(|c| norm(&c.title).split(' ').any(|w| w == "sit")).cloned().collect();
    let sit = if sit_exact.is_empty() { sit } else { sit_exact };
    Ok(DiscoverResult { brd: pick("BRD", brd, &mut notes), pengembang: pick("Pengembangan", dev, &mut notes), sit: pick("SIT Scenario", sit, &mut notes), notes })
}

#[tauri::command]
pub async fn qa_cov_discover(state: State<'_, AppState>, anchor_page: String) -> Result<DiscoverResult, String> {
    let config = load_config(state.clone()).await?;
    confluence_ready(&config.confluence)?;
    let live = LivePages { svc: ConfluenceService::new(), cfg: &config.confluence };
    discover(&live, &anchor_page).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::sync::Mutex as StdMutex;

    const BRD: &str = include_str!("../../tests/fixtures/coverage/brd_sample.xml");
    const SIT: &str = include_str!("../../tests/fixtures/coverage/sit_vertical.xml");

    #[derive(Default)]
    struct Mock {
        pages: HashMap<String, Value>,
        errors: HashMap<String, String>,
        kids: HashMap<String, Vec<(String, String)>>,
        calls: StdMutex<Vec<String>>,
    }

    impl PageSource for Mock {
        async fn resolve_short(&self, url: &str) -> Result<String, String> {
            self.calls.lock().unwrap().push(format!("short:{url}"));
            Err("Unsupported Confluence URL".into())
        }
        async fn page(&self, id: &str) -> Result<Value, String> {
            self.calls.lock().unwrap().push(format!("get:{id}"));
            if let Some(e) = self.errors.get(id) {
                return Err(e.clone());
            }
            self.pages.get(id).cloned().ok_or_else(|| "404 not found".to_string())
        }
        async fn tree(&self, _id: &str) -> Result<Vec<Value>, String> {
            Err("unused".into())
        }
        async fn child_titles(&self, id: &str) -> Result<Vec<(String, String)>, String> {
            self.calls.lock().unwrap().push(format!("kids:{id}"));
            Ok(self.kids.get(id).cloned().unwrap_or_default())
        }
    }

    fn page(title: &str, body: &str) -> Value {
        json!({ "id": "x", "title": title, "body": { "storage": { "value": body } } })
    }

    fn mock() -> Mock {
        let mut m = Mock::default();
        m.pages.insert("1".into(), page("BRD 2026", BRD));
        m.pages.insert("2".into(), page("Scenario Detail and Screen Capture SIT", SIT));
        m.pages.insert("3".into(), page("Pengembang", "<h2>Screening Awal Whitelist</h2>"));
        m
    }

    fn input() -> CoverageInput {
        CoverageInput { project: "abc".into(), run_id: "r1".into(), brd_page: "1".into(), sit_page: "2".into(), pengembang_page: None }
    }

    fn never() -> bool {
        false
    }

    #[tokio::test]
    async fn gather_reads_only_and_returns_requirements_and_scenarios() {
        let m = mock();
        let g = gather(&m, &input(), &never).await.unwrap();
        assert_eq!(g.requirements.len(), 4);
        assert_eq!(g.scenarios.len(), 3);
        assert_eq!(g.pages.len(), 2);
        assert_eq!(g.sit_page_id, "2");
        assert!(m.calls.lock().unwrap().iter().all(|c| c.starts_with("get:") || c.starts_with("kids:") || c.starts_with("short:")), "no write call exists on PageSource");
    }

    #[tokio::test]
    async fn gather_includes_pengembangan_page_when_given() {
        let m = mock();
        let mut i = input();
        i.pengembang_page = Some("3".into());
        let g = gather(&m, &i, &never).await.unwrap();
        assert_eq!(g.pages.len(), 3);
        assert!(g.pengembang_headings.iter().any(|h| h.contains("screening")));
    }

    #[tokio::test]
    async fn missing_inputs_and_page_errors_name_the_page_and_the_cause() {
        let m = mock();
        let mut i = input();
        i.brd_page = " ".into();
        assert!(gather(&m, &i, &never).await.unwrap_err().contains("BRD"));
        let mut i = input();
        i.sit_page = "".into();
        assert!(gather(&m, &i, &never).await.unwrap_err().contains("SIT"));
        let mut i = input();
        i.brd_page = "999".into();
        let e = gather(&m, &i, &never).await.unwrap_err();
        assert!(e.contains("BRD") && e.contains("999") && e.contains("tidak ditemukan"), "{e}");
        let mut m2 = mock();
        m2.errors.insert("2".into(), "403 Forbidden".into());
        let e = gather(&m2, &input(), &never).await.unwrap_err();
        assert!(e.contains("SIT") && e.contains("izin"), "{e}");
        let mut m3 = mock();
        m3.errors.insert("1".into(), "connection refused".into());
        assert!(gather(&m3, &input(), &never).await.unwrap_err().contains("tidak terjangkau"));
        let mut i = input();
        i.brd_page = "bukan id".into();
        assert!(gather(&mock(), &i, &never).await.unwrap_err().contains("BRD"));
    }

    #[tokio::test]
    async fn cancel_stops_before_any_read() {
        let m = mock();
        let e = gather(&m, &input(), &(|| true)).await.unwrap_err();
        assert_eq!(e, CANCELLED);
        assert!(m.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn page_without_scenarios_or_requirements_is_a_clear_error() {
        let mut m = mock();
        m.pages.insert("2".into(), page("SIT", "<p>kosong</p>"));
        assert!(gather(&m, &input(), &never).await.unwrap_err().contains("scenario"));
        let mut m = mock();
        m.pages.insert("1".into(), page("BRD", "<h1>Lain</h1>"));
        assert!(gather(&m, &input(), &never).await.unwrap_err().contains("tidak ditemukan"));
    }

    struct MockJira {
        rows: Vec<(String, String)>,
        fail: Option<String>,
        queries: StdMutex<Vec<String>>,
    }

    impl IssueSearch for MockJira {
        async fn search(&self, jql: &str) -> Result<Vec<(String, String)>, String> {
            self.queries.lock().unwrap().push(jql.to_string());
            match &self.fail {
                Some(e) => Err(e.clone()),
                None => Ok(self.rows.clone()),
            }
        }
    }

    const SIT_JIRA: &str = r#"<table><tbody>
<tr><th>No. Test Case</th><td>TC-1</td></tr>
<tr><th>Scenario</th><td><ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">ABC-1</ac:parameter></ac:structured-macro></td></tr>
<tr><th>Steps</th><td>Klik</td></tr>
</tbody></table>
<table><tbody>
<tr><th>No. Test Case</th><td>TC-2</td></tr>
<tr><th>Scenario</th><td><ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">ABC-2</ac:parameter></ac:structured-macro></td></tr>
<tr><th>Steps</th><td>Buka</td></tr>
</tbody></table>"#;

    #[tokio::test]
    async fn macro_only_scenarios_get_the_jira_summary_as_title_with_one_read_only_query() {
        let mut m = mock();
        m.pages.insert("2".into(), page("SIT", SIT_JIRA));
        let mut g = gather(&m, &input(), &never).await.unwrap();
        let jira = MockJira { rows: vec![("ABC-1".into(), "Nasabah login lalu klik kirim".into())], fail: None, queries: StdMutex::new(vec![]) };
        let notes = resolve_jira_titles(&jira, &mut g.scenarios).await;
        assert_eq!(g.scenarios[0].scenario, "Nasabah login lalu klik kirim");
        assert!(g.scenarios[0].scenario_from_jira);
        assert_eq!(g.scenarios[1].scenario, "ABC-2");
        assert!(notes.iter().any(|n| n.contains("ABC-2")));
        let q = jira.queries.lock().unwrap();
        assert_eq!(q.as_slice(), ["key in (ABC-1,ABC-2)"]);
    }

    #[tokio::test]
    async fn jira_failure_keeps_the_keys_and_says_why() {
        let mut m = mock();
        m.pages.insert("2".into(), page("SIT", SIT_JIRA));
        let mut g = gather(&m, &input(), &never).await.unwrap();
        let notes = resolve_jira_titles(&NoJira, &mut g.scenarios).await;
        assert_eq!(g.scenarios[0].scenario, "ABC-1");
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("Jira belum dikonfigurasi"));
        let failing = MockJira { rows: vec![], fail: Some("401".into()), queries: StdMutex::new(vec![]) };
        let mut g2 = gather(&m, &input(), &never).await.unwrap();
        assert!(resolve_jira_titles(&failing, &mut g2.scenarios).await[0].contains("401"));
    }

    #[tokio::test]
    async fn no_jira_call_when_every_scenario_has_its_own_title() {
        let m = mock();
        let mut g = gather(&m, &input(), &never).await.unwrap();
        let jira = MockJira { rows: vec![], fail: None, queries: StdMutex::new(vec![]) };
        assert!(resolve_jira_titles(&jira, &mut g.scenarios).await.is_empty());
        assert!(jira.queries.lock().unwrap().is_empty());
    }

    #[test]
    fn missing_section_notice_tells_absent_from_empty() {
        use crate::services::coverage_analysis::Section;
        assert!(missing_section_notice(Section::KebutuhanFungsional, true).contains("tidak ditemukan"));
        let empty = missing_section_notice(Section::KebutuhanFungsional, false);
        assert!(empty.contains("ada, tetapi tidak berisi daftar fitur sendiri") && !empty.contains("tidak ditemukan"));
        assert!(missing_section_notice(Section::AlurProsesBisnis, false).contains("ada, tetapi"));
    }

    #[test]
    fn embedding_model_comes_only_from_settings() {
        let installed = vec!["embeddinggemma:latest".to_string(), "bge-m3".to_string()];
        assert_eq!(resolve_embedding_model("", Some(&installed)), EmbeddingState::NoModel);
        assert_eq!(resolve_embedding_model("  ", Some(&installed)), EmbeddingState::NoModel);
        assert_eq!(resolve_embedding_model("embeddinggemma", Some(&installed)), EmbeddingState::Ready("embeddinggemma".into()));
        assert_eq!(resolve_embedding_model("bge-m3:latest", Some(&installed)), EmbeddingState::Ready("bge-m3:latest".into()));
        assert_eq!(resolve_embedding_model("lain", Some(&installed)), EmbeddingState::NotInstalled("lain".into()));
        assert_eq!(resolve_embedding_model("embeddinggemma", None), EmbeddingState::Unavailable);
        assert!(embedding_notice(&EmbeddingState::NoModel).unwrap().contains("Settings"));
        assert!(embedding_notice(&EmbeddingState::NotInstalled("lain".into())).unwrap().contains("lain"));
        assert!(embedding_notice(&EmbeddingState::Ready("x".into())).is_none());
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qa_cov_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("qa_coverage.json")
    }

    fn sugg(key: &str) -> Suggestion {
        Suggestion { key: key.into(), requirement_id: "R1".into(), title: "t".into(), path: PathType::Negative, level: Level::Ui, steps: vec![], expected: "e".into(), status: SuggestionStatus::Draft }
    }

    #[test]
    fn suggestions_are_stored_once_removed_and_survive_reload() {
        let p = tmp("sugg");
        let st = add_suggestion_to(&p, "abc", "2", sugg("R1|negative")).unwrap();
        assert_eq!(st.suggestions[0].status, SuggestionStatus::Usulan);
        assert!(add_suggestion_to(&p, "ABC", "2", sugg("R1|negative")).unwrap_err().contains("sudah ada"));
        add_suggestion_to(&p, "abc", "2", sugg("R1|positive")).unwrap();
        assert_eq!(load_state_from(&p, "abc", "2").0.suggestions.len(), 2);
        assert_eq!(load_state_from(&p, "abc", "9").0.suggestions.len(), 0);
        let st = remove_suggestion_from(&p, "abc", "2", "R1|negative").unwrap();
        assert_eq!(st.suggestions.len(), 1);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn overrides_are_stored_and_a_corrupt_file_falls_back_to_empty_with_a_notice() {
        let p = tmp("ovr");
        assert_eq!(load_state_from(&p, "abc", "2").1, None);
        save_override_to(&p, "abc", "2", "TC-1", PathType::Edge, Level::Unit).unwrap();
        let (st, n) = load_state_from(&p, "abc", "2");
        assert_eq!(st.overrides.get("TC-1"), Some(&(PathType::Edge, Level::Unit)));
        assert!(n.is_none());
        std::fs::write(&p, "{ bukan json").unwrap();
        let (st, n) = load_state_from(&p, "abc", "2");
        assert!(st.overrides.is_empty() && n.unwrap().contains("rusak"));
        // a write after a corrupt read repairs the file
        save_override_to(&p, "abc", "2", "TC-2", PathType::Negative, Level::Api).unwrap();
        assert!(load_state_from(&p, "abc", "2").1.is_none());
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn enum_strings_parse_and_unknown_values_are_rejected() {
        assert_eq!(parse_enum::<PathType>("edge").unwrap(), PathType::Edge);
        assert_eq!(parse_enum::<Level>("api").unwrap(), Level::Api);
        assert!(parse_enum::<Level>("lain").is_err());
    }

    #[test]
    fn cancel_flag_is_registered_and_released() {
        let (flag, guard) = register_run("run-x");
        assert!(!flag.load(Ordering::SeqCst));
        runs().lock().unwrap().get("run-x").unwrap().store(true, Ordering::SeqCst);
        assert!(flag.load(Ordering::SeqCst));
        drop(guard);
        assert!(runs().lock().unwrap().get("run-x").is_none());
    }

    fn tree_mock() -> Mock {
        let mut m = Mock::default();
        m.kids.insert("root".into(), vec![("10".into(), "BRD 2026 043 Contoh".into()), ("20".into(), "SIT".into()), ("30".into(), "Pengembang".into())]);
        m.kids.insert("20".into(), vec![("21".into(), "Scenario Detail and Screen Capture SIT".into())]);
        m
    }

    #[tokio::test]
    async fn discover_picks_unique_titles_and_leaves_ambiguous_ones_empty() {
        let r = discover(&tree_mock(), "123").await;
        // "123" is not a known id in the mock tree, so nothing is found but no error is raised
        assert_eq!(r.unwrap(), DiscoverResult::default());
        let mut m = tree_mock();
        m.kids.insert("123".into(), m.kids.get("root").cloned().unwrap());
        let r = discover(&m, "123").await.unwrap();
        assert_eq!(r.brd.unwrap().page_id, "10");
        assert_eq!(r.pengembang.unwrap().page_id, "30");
        assert_eq!(r.sit.unwrap().page_id, "21");
        assert!(r.notes.is_empty());
        m.kids.get_mut("123").unwrap().push(("11".into(), "BRD kedua".into()));
        let r = discover(&m, "123").await.unwrap();
        assert!(r.brd.is_none());
        assert!(r.notes.iter().any(|n| n.contains("BRD") && n.contains("11")));
        assert!(r.sit.is_some());
    }

    #[tokio::test]
    async fn discover_with_nothing_found_is_empty_not_an_error() {
        let r = discover(&Mock::default(), "5").await.unwrap();
        assert_eq!(r, DiscoverResult::default());
    }
}
