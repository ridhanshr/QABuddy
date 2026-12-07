//! Eval harness for QA Documentation "Generate" against two real, correctly filled QA documents.
//!
//! For each project (CCPIABKKA, ENGBRICC) and each template (tmp, sit, uat, dt) it runs the real
//! draft pipeline (`prepare_sources` -> parse/classify -> `field_query` -> `draft_field`) with the
//! project's BRD and Pengembang fixtures as the ONLY sources, then grades every generated field
//! against the matching field of the gold document (matched by heading > table > row > column).
//!
//! No Ollama, no Confluence: pages come from `tests/fixtures/gold/<project>/...` (anonymized, read
//! once through the read-only atlassian MCP) and embeddings from a deterministic hashed bag-of-words
//! server on loopback.
//!
//! shortcut: the fake embedder is lexical, so scores measure the pipeline (query, chunking, section
//! priority, composition), not embeddinggemma. Re-check thresholds with the real model before tuning them.
//!
//! Run: `cargo test --lib generate_eval -- --nocapture` (set `GEN_EVAL_REPORT=<file>` to also write the report).

use crate::models::app_config::RagConfig;
use crate::models::template::{ContentClass, Element, Thresholds};
use crate::services::context_retrieval::{norm_text, restrict_to_pages, PrecomputedSimilarity, RagProjectReference};
use crate::services::draft_generator::{draft_field, field_query, is_fillable, DraftContext, FieldDraft, FieldInput, FieldStatus};
use crate::services::ollama::embed_tests::{mock_ollama, Handler};
use crate::services::ollama::OllamaClient;
use crate::services::rag::{EmbedTask, RagService, RAG_EMBEDDING_MODEL};
use crate::services::source_pages::{prepare_sources, IndexTarget, PageSource, SourceSelection};
use crate::services::template_classifier::Classifier;
use crate::services::template_loader::official_metadata;
use crate::services::template_parser::parse_storage;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

// ---------- fixtures ----------

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

struct Page {
    id: String,
    title: String,
    body: String,
}

fn load_dir(project: &str, kind: &str) -> Vec<Page> {
    let dir = root().join("gold").join(project).join(kind);
    let mut out: Vec<Page> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .map(|e| {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
            Page { id: v["id"].to_string().trim_matches('"').into(), title: v["title"].as_str().unwrap().into(), body: v["body"].as_str().unwrap().into() }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn template_storage(id: &str) -> String {
    std::fs::read_to_string(root().join("templates").join(format!("{id}.xml"))).unwrap()
}

fn as_json(p: &Page, space: &str) -> Value {
    json!({"id": p.id, "title": p.title, "version": {"number": 1}, "space": {"key": space}, "body": {"storage": {"value": p.body}}})
}

/// Real space keys of the fixture pages (read from Confluence with the pages).
fn space_of(project: &str, kind: &str) -> &'static str {
    match (project, kind) {
        ("CCPIABKKA", "brd") => "BRD2022",
        ("ENGBRICC", "brd") => "RTPE",
        _ => "SKU",
    }
}

/// Page id behind a Confluence tiny link (`/x/<code>`): url-safe base64 of the little-endian id.
fn tiny_to_id(code: &str) -> Option<String> {
    use base64::Engine;
    let mut s = code.replace('-', "+").replace('_', "/");
    while s.len() % 4 != 0 {
        s.push('=');
    }
    let b = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
    let mut a = [0u8; 8];
    for (i, x) in b.iter().take(8).enumerate() {
        a[i] = *x;
    }
    Some(u64::from_le_bytes(a).to_string())
}

/// The page the gold Test Basis cell links to, after its text ("BRD :" / "DSN :"): the content title
/// of an `ac:link`, or the page id of a tiny link.
fn gold_test_basis_link(gold: &str, prefix: &str) -> Option<(Option<String>, Option<String>)> {
    let i = gold.find(prefix)?;
    let cell = &gold[i..i + gold[i..].find("</td>")?];
    if let Some(c) = regex::Regex::new(r#"ri:content-title="([^"]+)""#).unwrap().captures(cell) {
        return Some((Some(c[1].replace("&amp;", "&")), None));
    }
    let c = regex::Regex::new(r#"href="[^"]*/x/([A-Za-z0-9_-]+)""#).unwrap().captures(cell)?;
    Some((None, tiny_to_id(&c[1])))
}

/// The page a gold Checklist row ("Perencanaan", "Pengembangan") links in its "Link" cell: the content
/// title of an `ac:link`, or the page id behind a tiny link. `None` = the cell holds no link.
fn gold_checklist_link(gold: &str, row: &str) -> Option<(Option<String>, Option<String>)> {
    let i = gold.find(&format!(">{row}</p>"))?;
    let rest = &gold[i..];
    let first = rest.find("</td>")?;
    let cell = &rest[first..first + rest[first..].find("</td></tr>").unwrap_or(rest.len() - first)];
    if let Some(c) = regex::Regex::new(r#"ri:content-title="([^"]+)""#).unwrap().captures(cell) {
        return Some((Some(c[1].replace("&amp;", "&")), None));
    }
    let c = regex::Regex::new(r#"href="[^"]*/x/([A-Za-z0-9_-]+)""#).unwrap().captures(cell)?;
    Some((None, tiny_to_id(&c[1])))
}

/// Read-only fake of Confluence: the BRD (no children) and the Pengembang root with its tree.
struct Fixtures {
    pages: HashMap<String, Value>,
    dev_root: String,
    dev_tree: Vec<Value>,
}

impl PageSource for Fixtures {
    async fn resolve_short(&self, _url: &str) -> Result<String, String> {
        Err("short links are not used in the eval".into())
    }
    async fn page(&self, id: &str) -> Result<Value, String> {
        self.pages.get(id).cloned().ok_or_else(|| "HTTP 404 Not Found".to_string())
    }
    async fn tree(&self, id: &str) -> Result<Vec<Value>, String> {
        Ok(if id == self.dev_root { self.dev_tree.clone() } else { vec![] })
    }
    async fn child_titles(&self, _id: &str) -> Result<Vec<(String, String)>, String> {
        Ok(vec![])
    }
}

// ---------- deterministic fake embedder ----------

const DIM: usize = 512;
const STOP: &[&str] = &[
    "yang", "dan", "dari", "untuk", "dengan", "pada", "atau", "dalam", "akan", "ini", "itu", "adalah", "the", "and", "for", "with", "dapat", "jika", "oleh", "ke", "di",
    "task", "search", "result", "query", "title", "none", "text",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !STOP.contains(w) && !w.chars().any(|c| c.is_ascii_digit()))
        .map(String::from)
        .collect()
}

fn hash(s: &str) -> usize {
    let mut h: u64 = 1469598103934665603;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    (h % DIM as u64) as usize
}

/// Inverse document frequency per word over every fixture page, one line = one document. Fixed and
/// deterministic, so common words ("data", "nama") weigh little, like in a real embedding model.
fn idf() -> &'static HashMap<String, f64> {
    static IDF: std::sync::OnceLock<HashMap<String, f64>> = std::sync::OnceLock::new();
    IDF.get_or_init(|| {
        let mut df: HashMap<String, usize> = HashMap::new();
        let mut n = 0usize;
        let re = regex::Regex::new(r"<[^>]*>").unwrap();
        let mut docs: Vec<String> = Vec::new();
        for proj in ["CCPIABKKA", "ENGBRICC"] {
            for kind in ["brd", "pengembang", "tmp", "sit", "uat", "dt"] {
                for p in load_dir(proj, kind) {
                    docs.extend(re.replace_all(&p.body, "\n").lines().map(String::from));
                }
            }
        }
        for line in docs {
            let ws: HashSet<String> = words(&line).into_iter().collect();
            if ws.is_empty() {
                continue;
            }
            n += 1;
            for w in ws {
                *df.entry(w).or_default() += 1;
            }
        }
        df.into_iter().map(|(w, d)| (w, (1.0 + n as f64 / (1.0 + d as f64)).ln())).collect()
    })
}

fn embed(text: &str) -> Vec<f64> {
    let mut v = vec![0.0; DIM];
    let idf = idf();
    for w in words(text) {
        let weight = idf.get(&w).copied().unwrap_or(3.0);
        v[hash(&w)] += weight;
        let stem: String = w.chars().take(5).collect();
        v[hash(&format!("~{stem}"))] += 0.5 * weight;
    }
    if v.iter().all(|x| *x == 0.0) {
        v[0] = 1.0;
    }
    v
}

fn fake_handler() -> Handler {
    Arc::new(|path, body| {
        if path == "/api/embed" {
            let vecs: Vec<Vec<f64>> = body["input"].as_array().map(|a| a.iter().map(|t| embed(t.as_str().unwrap_or(""))).collect()).unwrap_or_default();
            (200, json!({ "embeddings": vecs }).to_string())
        } else {
            (404, "404 page not found".to_string())
        }
    })
}

// ---------- matching and grading ----------

fn strip_num(s: &str) -> String {
    let t = s.trim().to_lowercase();
    t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ').trim().to_string()
}

fn norm(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// heading > table > row > column; the n-th field with the same path is paired with the n-th of the gold.
fn path_key(e: &Element) -> String {
    let heads: Vec<String> = e.section_path.iter().map(|h| strip_num(h)).collect();
    let label = e.label.as_deref().map(norm).unwrap_or_default();
    // In the template the row of "Out Scope" is named by the example text of "In Scope"; the gold has no row name.
    let row = if label.starts_with("in scope") || label.starts_with("out scope") { String::new() } else { e.attrs.get("row").map(|r| norm(r)).unwrap_or_default() };
    format!("{} | {} | {}", heads.join(" > "), row, label)
}

fn keyed(els: &[Element]) -> Vec<(String, &Element)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    els.iter()
        .filter(|e| !e.kind.is_structure())
        .map(|e| {
            let k = path_key(e);
            let n = seen.entry(k.clone()).or_insert(0);
            *n += 1;
            (format!("{k} #{n}"), e)
        })
        .collect()
}

fn tokens(s: &str) -> HashSet<String> {
    words(s).into_iter().collect()
}

/// Share of `a` found in `b`.
fn contain(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() {
        return 1.0;
    }
    a.intersection(b).count() as f64 / a.len() as f64
}

fn plain(html: &str) -> String {
    let re = regex::Regex::new(r"<[^>]*>").unwrap();
    re.replace_all(html, " ").replace("&amp;", "&").replace("&nbsp;", " ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Grade {
    Correct,
    WrongSource,
    WrongValue,
    Missed,
    ShouldNotFill,
    OverFilled,
    /// Gold field kept as in the template and the draft left it alone.
    Kept,
}

impl Grade {
    fn name(self) -> &'static str {
        match self {
            Grade::Correct => "correct",
            Grade::WrongSource => "wrong source",
            Grade::WrongValue => "wrong value",
            Grade::Missed => "missed",
            Grade::ShouldNotFill => "should not fill",
            Grade::OverFilled => "over-filled",
            Grade::Kept => "kept",
        }
    }
    fn ok(self) -> bool {
        matches!(self, Grade::Correct | Grade::ShouldNotFill | Grade::Kept)
    }
}

struct Row {
    project: String,
    template: String,
    path: String,
    grade: Grade,
    gold: String,
    draft: String,
    status: String,
    why: String,
    source: String,
    /// Best eligible similarity for the field (before the topic guard), when retrieval ran.
    top: Option<f64>,
    /// Value before the L3 step, and what L3 did: "" (not a candidate), suggested, rejected, not found, timeout, skipped.
    extracted: String,
    llm: String,
    /// Grounding result of an L3 value.
    grounded: Option<bool>,
    origin: String,
    src_text: String,
    /// Product Risk only: best cosine (embedding similarity task) between the gold risk and one drafted risk.
    meaning: Option<f64>,
}

fn cut(s: &str, n: usize) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n {
        format!("{}...", t.chars().take(n).collect::<String>())
    } else {
        t
    }
}

fn is_filled(d: &FieldDraft) -> bool {
    matches!(d.status, FieldStatus::Filled | FieldStatus::Suggested)
}

/// Settings of one eval run.
#[derive(Clone, Copy)]
struct Cfg {
    min_similarity: f64,
    top_k: usize,
    /// Real local Ollama (opt-in, see `generate_eval_ollama`) instead of the fake lexical embedder.
    real: bool,
    /// Run the real L3 step (`refine_drafts`) with the chat model from GEN_EVAL_LLM_MODEL / saved Settings.
    llm: bool,
}

/// The Isian QA form as the user would fill it for this project (fixture), while `QA_ON` is set.
fn qa_inputs_for(project: &str) -> crate::services::qa_inputs::QaInputs {
    if !QA_ON.with(|q| q.get()) {
        return Default::default();
    }
    // Loaded the way the app loads it, so an old single-value file is migrated to the phases.
    let name = QA_FILE.with(|f| f.get());
    let src = root().join("gold").join(project.to_lowercase()).join(name);
    let tmp = std::env::temp_dir().join(format!("qab_eval_inputs_{}.json", uuid::Uuid::new_v4()));
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(src).unwrap()).unwrap();
    std::fs::write(&tmp, json!({ project: raw }).to_string()).unwrap();
    let v = crate::services::qa_inputs::load(&tmp, project);
    let _ = std::fs::remove_file(tmp);
    v
}

async fn run_one(project: &str, template: &str, cfg: Cfg) -> Vec<Row> {
    let brd = load_dir(project, "brd");
    let dev = load_dir(project, "pengembang");
    let gold = load_dir(project, template).remove(0);
    // User rule: Screen Capture pages are filled by hand and never scored.
    if crate::services::draft_generator::is_screen_capture_page(&gold.title, template) {
        SC_EXCLUDED.with(|s| s.set(s.get() + parse_storage(&gold.body).iter().filter(|e| !e.kind.is_structure()).count()));
        return vec![];
    }

    let dev_root = match project {
        "CCPIABKKA" => "2191420992",
        _ => "1670958457",
    };
    let mut pages = HashMap::new();
    for p in &brd {
        pages.insert(p.id.clone(), as_json(p, space_of(project, "brd")));
    }
    for p in &dev {
        pages.insert(p.id.clone(), as_json(p, space_of(project, "pengembang")));
    }
    let fx = Fixtures {
        dev_tree: dev.iter().map(|p| as_json(p, space_of(project, "pengembang"))).collect(),
        dev_root: dev_root.into(),
        pages,
    };

    let model: String = if cfg.real { real_model() } else { RAG_EMBEDDING_MODEL.to_string() };
    let (endpoint, _seen) = mock_ollama(if cfg.real { proxy_handler() } else { fake_handler() }).await;
    let client = OllamaClient::new(&endpoint, &model);
    let dir = std::env::temp_dir().join(format!("qab_eval_{}", uuid::Uuid::new_v4()));
    let rag = RagService::open(dir.clone());
    let pid = project;
    let target = IndexTarget { rag: &rag, client: &client, project_id: pid, embedding_model: &model, confluence_base_url: "https://c.example.test" };
    let sel = SourceSelection { pengembang_page_id: dev_root.into(), brd_page_id: brd[0].id.clone(), include_brd_children: false };
    let report = prepare_sources(&fx, &target, &sel).await;
    assert!(report.pages.len() > 1, "sources not read: {:?}", report.failures.iter().map(|f| f.message.clone()).collect::<Vec<_>>());

    // Template: a new page is a copy of the official template, so baseline == target.
    let storage = template_storage(template);
    let elements = parse_storage(&storage);
    let content: Vec<&Element> = elements.iter().filter(|e| !e.kind.is_structure()).collect();
    let mut texts: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for e in &content {
        let t = norm_text(&e.text);
        if !t.is_empty() && seen.insert(t.clone()) {
            texts.push(t);
        }
    }
    let vectors: HashMap<String, Vec<f64>> = client.embed_batch(&texts, &model, EmbedTask::Document).await.map(|v| texts.iter().cloned().zip(v).collect()).unwrap_or_default();
    let rc = RagConfig::default().thresholds;
    let th = Thresholds::new(rc.template_example_threshold as f32, rc.project_data_threshold as f32);
    let sim = PrecomputedSimilarity { vectors: vectors.clone() };
    let pref = RagProjectReference { rag: &rag, project_id: pid, embedding_model: &model, min_similarity: cfg.min_similarity, vectors: &vectors };
    let meta = official_metadata(template, &elements);
    let classes = Classifier::new(&elements, &meta, th, &sim, &pref).classify_all(&elements);

    let allowed = report.page_ids();
    let all = rag.project_chunks(pid);
    let excluded = restrict_to_pages(&all, &allowed, &[]);
    let chunk_text: HashMap<String, String> = all.iter().map(|c| (c.id.clone(), c.content.clone())).collect();
    let chunk_tokens: Vec<HashSet<String>> = all.iter().map(|c| tokens(&c.content)).collect();
    let all_source_tokens: HashSet<String> = chunk_tokens.iter().flatten().cloned().collect();
    let ctx = DraftContext {
        rag: &rag,
        project_id: pid,
        embedding_model: &model,
        top_k: cfg.top_k,
        min_similarity: cfg.min_similarity,
        allow_draft: false,
        document_type: None,
        excluded_sources: &excluded,
    };

    let gold_els = parse_storage(&gold.body);
    let gold_by_key: HashMap<String, &Element> = keyed(&gold_els).into_iter().collect();
    let url_re = regex::Regex::new(r"https?://\S+").unwrap();
    let mut qcache: HashMap<String, Result<Vec<f64>, String>> = HashMap::new();
    let mut seen_keys: HashMap<String, usize> = HashMap::new();
    let mut rows = Vec::new();
    let mut pending: Vec<(&Element, &crate::models::template::Classification, FieldDraft)> = Vec::new();
    let mut qinfo: HashMap<String, (String, Option<Vec<f64>>)> = HashMap::new();
    let mut variants: HashMap<String, Vec<String>> = HashMap::new();
    let inputs = qa_inputs_for(project);
    let (tb_brd, tb_design) = crate::services::source_pages::test_basis_pages(&report);
    if template == "tmp" {
        TB_NOTE.with(|n| n.borrow_mut().push(format!("{project}: {}", tb_design.as_ref().map(|p| format!("{} [{}]", p.note, p.page_id)).unwrap_or_else(|| "System Design: -".into()))));
    }
    let mut risk_jobs: Vec<(usize, String, Vec<crate::services::llm_generation::RiskRow>)> = Vec::new();
    // TMP-only rules: Checklist links, manual parts, UQA lookup (Jira mocked with the gold key).
    let (ck_brd, ck_dev) = crate::services::source_pages::checklist_pages(&report);
    let scope_feats = crate::services::source_pages::scope_features(&report);
    let tmp_rules = crate::services::draft_generator::TmpRules { brd: ck_brd.as_ref(), pengembang: ck_dev.as_ref() };

    for (el, cl) in elements.iter().zip(&classes).filter(|(e, _)| !e.kind.is_structure()) {
        let f = FieldInput {
            key: el.key.clone(),
            section_path: el.section_path.clone(),
            label: match (el.attrs.get("row"), &el.label) {
                (Some(r), Some(l)) => Some(format!("{r}: {l}")),
                (Some(r), None) => Some(r.clone()),
                _ => el.label.clone(),
            },
            class: cl.class,
            existing: el.text.clone(),
        };
        if let Some(d) = crate::services::draft_generator::draft_test_basis(pid, &f, tb_brd.as_ref(), tb_design.as_ref()) {
            pending.push((el, cl, d));
            continue;
        }
        if template == "tmp" {
            if let Some(d) = crate::services::draft_generator::draft_scope(&ctx, &f, &scope_feats) {
                pending.push((el, cl, d));
                continue;
            }
        }
        if template == "tmp" {
            if let Some(d) = crate::services::draft_generator::draft_tmp_rules(pid, &f, &tmp_rules) {
                pending.push((el, cl, d));
                continue;
            }
        }
        if let Some(d) = crate::services::draft_generator::draft_qa_input(pid, template, &f, &inputs) {
            pending.push((el, cl, d));
            continue;
        }
        let query = if is_fillable(f.class) && !crate::services::draft_generator::is_manual_only(&f) {
            let q = field_query(&f);
            match qcache.get(&q) {
                Some(r) => r.clone(),
                None => {
                    let r = client.embed_task(&q, &model, EmbedTask::Query).await.map_err(|e| e.to_string());
                    qcache.insert(q, r.clone());
                    r
                }
            }
        } else {
            Err("not needed".into())
        };
        if cfg.llm && crate::services::draft_generator::is_risk_field(&f) {
            if let Ok(q) = &query {
                risk_jobs.push((pending.len(), f.label.clone().unwrap_or_default(), crate::services::draft_generator::risk_rows(&ctx, &f, q)));
            }
        }
        if is_fillable(f.class) {
            qinfo.insert(el.key.clone(), (field_query(&f), query.clone().ok()));
            variants.insert(el.key.clone(), vec![
                f.label.clone().unwrap_or_default(),
                format!("{} {}", f.label.clone().unwrap_or_default(), f.existing).trim().to_string(),
                format!("{} {}", f.section_path.last().cloned().unwrap_or_default(), f.label.clone().unwrap_or_default()).trim().to_string(),
            ]);
        }
        pending.push((el, cl, draft_field(&ctx, &f, query, None)));
    }
    // FR-028 (L3): the same call the app makes, after the L1/L2 drafts, one field at a time.
    let mut drafts: Vec<FieldDraft> = pending.iter().map(|p| p.2.clone()).collect();
    let before: Vec<Option<String>> = drafts.iter().map(|d| d.proposed.clone()).collect();
    let mut llm_seconds = 0.0;
    if cfg.llm {
        let llm = OllamaClient::new(&format!("http://{OLLAMA_ADDR}"), &llm_model());
        let gen = crate::services::llm_generation::GenConfig::default();
        let mut rx = tokio::sync::watch::channel(false).1;
        let t0 = std::time::Instant::now();
        crate::services::llm_generation::refine_drafts(pid, &mut drafts, &chunk_text, &gen, &mut rx, |p| crate::services::llm_generation::generate_via_ollama(&llm, p)).await;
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
            let out = crate::services::llm_generation::draft_risks(pid, &mut drafts[*i], label, rows, &gen, &mut rx, |p| crate::services::llm_generation::generate_via_ollama(&llm, p)).await;
            RISK_LOG.with(|l| l.borrow_mut().push(format!("{project} {template} {label}: {} rows -> {}", rows.len(), match &out {
                crate::services::llm_generation::Outcome::Drafts { drafts } => format!("{} risiko, {} tidak grounded", drafts.len(), drafts.iter().filter(|d| !d.grounded).count()),
                crate::services::llm_generation::Outcome::Rejected { reason, claims } => format!("ditolak: {reason} {claims:?}"),
                o => format!("{o:?}"),
            })));
            if matches!(out, crate::services::llm_generation::Outcome::Unavailable { .. } | crate::services::llm_generation::Outcome::Cancelled) {
                break;
            }
        }
        llm_seconds = t0.elapsed().as_secs_f64();
    }
    LLM_SECONDS.with(|s| s.set(s.get() + llm_seconds));
    for (((el, cl, _), d), extracted) in pending.into_iter().zip(drafts).zip(before) {
        let llm_note = if d.origin == Some(crate::services::draft_generator::Origin::Llm) {
            "suggested"
        } else if d.reason.contains("LLM ditolak") {
            "rejected"
        } else if d.reason.contains("LLM: tidak ditemukan") {
            "not found"
        } else if d.reason.contains("timeout") {
            "timeout"
        } else if d.reason.contains("LLM tidak tersedia") || d.reason.contains("LLM dilewati") {
            "skipped"
        } else {
            ""
        };

        let k = path_key(el);
        let n = seen_keys.entry(k.clone()).or_insert(0);
        *n += 1;
        let key = format!("{k} #{n}");
        let Some(g) = gold_by_key.get(&key) else { continue };
        // Meaning check for LLM risk drafts: embeddinggemma "sentence similarity" vectors, best line.
        let mut meaning = None;
        if cfg.llm && d.origin == Some(crate::services::draft_generator::Origin::Llm) && key.starts_with("risk of testing") && !g.text.trim().is_empty() {
            if let Ok(gv) = client.embed_task(&g.text, &model, EmbedTask::Similarity).await {
                for line in d.proposed.as_deref().unwrap_or("").lines() {
                    if let Ok(lv) = client.embed_task(line.trim_start_matches("- "), &model, EmbedTask::Similarity).await {
                        let c = RagService::cosine_similarity(&gv, &lv);
                        meaning = Some(meaning.map_or(c, |m: f64| m.max(c)));
                    }
                }
            }
        }

        let gold_raw_has_link = g.text.contains("http");
        let gold_t = tokens(&url_re.replace_all(&g.text, " "));
        let tmpl_t = tokens(&el.text);
        let gold_empty = gold_t.is_empty();
        let same_as_template = !gold_empty && contain(&gold_t, &tmpl_t) >= 0.9 && contain(&tmpl_t, &gold_t) >= 0.9;
        let filled = is_filled(&d);
        let draft_t = tokens(d.proposed.as_deref().unwrap_or(""));
        let cited: HashSet<String> = d.sources.iter().filter_map(|s| s.chunk_id.as_ref()).filter_map(|c| chunk_text.get(c)).flat_map(|t| tokens(t)).collect();
        let protected = matches!(d.status, FieldStatus::Skipped) && !is_fillable(cl.class);

        let expected_type = if key.starts_with("test basis | requirement") { Some("brd") } else if key.starts_with("test basis | system design") { Some("pengembang") } else { None };
        // The gold value of a Test Basis row is a link to the BRD / design page: the right page is the right value.
        let link_to_right_page = gold_raw_has_link && filled && expected_type.is_some() && !d.sources.is_empty() && d.sources.iter().all(|s| s.source_document_type.as_deref() == expected_type);
        let from_form = d.sources.iter().any(|s| s.source_title == crate::services::qa_inputs::SOURCE_NAME);
        let manual = d.reason == crate::services::draft_generator::MANUAL_REASON;
        // Test Basis: the gold links a page after "BRD :" / "DSN :"; right when the draft links the same page.
        let tb_prefix = if key.starts_with("test basis | requirement") { Some("BRD :") } else if key.starts_with("test basis | system design") { Some("DSN :") } else { None };
        let tb_gold = tb_prefix.and_then(|p| gold_test_basis_link(&gold.body, p));
        let tb_draft = matches!(d.target, Some(crate::services::template_values::FieldTarget::PageLink { .. }));
        let anchor = match &d.target {
            Some(crate::services::template_values::FieldTarget::AnchoredCell { anchor, .. }) => Some(anchor.clone()),
            _ => None,
        };
        let (grade, why) = if let Some(a) = anchor.filter(|_| filled) {
            match gold_checklist_link(&gold.body, &a) {
                Some((Some(title), _)) if d.proposed.as_deref() == Some(title.as_str()) => (Grade::Correct, "same page link (title)".to_string()),
                Some((_, Some(id))) if d.sources.iter().any(|s| s.source_page_id.as_deref() == Some(id.as_str())) => (Grade::Correct, "same page link (tiny link)".to_string()),
                Some((_, Some(id))) if !fx.pages.contains_key(&id) => (Grade::Correct, format!("gold links page {id}, the parent of the fixture root (not in fixtures); draft links the page entered")),
                Some(_) => (Grade::WrongValue, "links another page than the gold".to_string()),
                None => (Grade::OverFilled, "gold has no link".to_string()),
            }
        } else if tb_draft && filled {
            match &tb_gold {
                Some((Some(title), _)) if d.proposed.as_deref() == Some(title.as_str()) => (Grade::Correct, "same page link (title)".to_string()),
                Some((_, Some(id))) if d.sources.iter().any(|s| s.source_page_id.as_deref() == Some(id.as_str())) => (Grade::Correct, "same page link (tiny link)".to_string()),
                Some(_) => (Grade::WrongValue, "links another page than the gold".to_string()),
                None => (Grade::OverFilled, "gold has no link".to_string()),
            }
        } else if tb_draft {
            if tb_gold.is_some() { (Grade::Missed, d.reason.clone()) } else { (Grade::Kept, String::new()) }
        } else if manual {
            (Grade::Kept, "manual by rule (PIC/DAST/Pentest)".to_string())
        } else if from_form && filled {
            // The form is the source: right when the gold is (nearly) all in the typed value.
            if gold_empty || same_as_template {
                (Grade::OverFilled, "gold stays empty/template".to_string())
            } else if contain(&gold_t, &draft_t) >= 0.8 {
                (Grade::Correct, "Isian QA".to_string())
            } else {
                (Grade::WrongValue, "Isian QA value does not match gold".to_string())
            }
        } else if filled && !gold_empty && !same_as_template && gold_t.len() >= 2 && contain(&gold_t, &draft_t) >= 0.5 {
            (Grade::Correct, String::new())
        } else if link_to_right_page {
            (Grade::Correct, "gold is a link to this kind of page".to_string())
        } else if gold_empty || same_as_template {
            if filled {
                (Grade::OverFilled, "gold stays empty/template".to_string())
            } else {
                (Grade::Kept, String::new())
            }
        } else if protected {
            // The template marks it as fixed; the author edited it anyway. Not the generator's job.
            (Grade::Kept, "protected by template".to_string())
        } else {
            // Derivable = one indexed chunk carries (nearly) all of the gold. One-word values ("Chrome") are QA-authored, not derivable.
            // A long gold built from many rows (a scope list) may be spread over several chunks of the sources.
            let derivable = gold_t.len() >= 2 && (chunk_tokens.iter().any(|c| contain(&gold_t, c) >= 0.8) || (gold_t.len() >= 6 && contain(&gold_t, &all_source_tokens) >= 0.8));
            if derivable {
                if filled {
                    if contain(&gold_t, &draft_t) >= 0.5 {
                        (Grade::Correct, String::new())
                    } else if contain(&gold_t, &cited) >= 0.5 {
                        (Grade::WrongValue, "right chunk, value does not carry the gold meaning".to_string())
                    } else {
                        (Grade::WrongSource, format!("{}% of gold in cited chunks", (contain(&gold_t, &cited) * 100.0) as u32))
                    }
                } else {
                    let mut diag = diagnose(&gold_t, &all, &chunk_tokens, qinfo.get(&el.key));
                    if cfg.real {
                        for (n, v) in variants.get(&el.key).cloned().unwrap_or_default().into_iter().enumerate() {
                            let vec = client.embed_task(&v, &model, EmbedTask::Query).await.ok();
                            diag.push_str(&format!(" || variant{n} {}", diagnose(&gold_t, &all, &chunk_tokens, Some(&(v, vec))).split(" query=").next().unwrap_or("").rsplit(" len ").next().unwrap_or("")));
                        }
                    }
                    (Grade::Missed, format!("{} || {}", d.reason, diag))
                }
            } else if filled {
                (Grade::WrongValue, "gold is project data not in BRD/Pengembang; draft filled it".to_string())
            } else {
                (Grade::ShouldNotFill, String::new())
            }
        };
        rows.push(Row {
            project: project.into(),
            template: template.into(),
            path: key.clone(),
            grade,
            gold: cut(&g.text, 160),
            draft: cut(d.proposed.as_deref().unwrap_or(""), if key.starts_with("risk of testing") || key.starts_with("items & test scope") { 1200 } else { 160 }),
            status: format!("{:?}{}", d.status, d.top_score.map(|s| format!(" top={s:.2}")).unwrap_or_default()),
            why,
            top: d.top_score,
            extracted: cut(extracted.as_deref().unwrap_or(""), 160),
            llm: llm_note.into(),
            grounded: d.grounded,
            origin: format!("{:?}", d.origin),
            src_text: d.sources.iter().filter_map(|s| s.chunk_id.as_ref()).filter_map(|c| chunk_text.get(c)).next().map(|t| cut(t, 160)).unwrap_or_default(),
            meaning,
            source: d.sources.first().map(|s| format!("{} / {}", cut(&s.source_title, 50), s.source_section.clone().unwrap_or_default())).unwrap_or_default(),
        });
    }
    let _ = std::fs::remove_dir_all(dir);
    rows
}

fn summarize(label: &str, rows: &[Row], out: &mut String) {
    let mut by: BTreeMap<(String, String), BTreeMap<Grade, usize>> = BTreeMap::new();
    for r in rows {
        *by.entry((r.project.clone(), r.template.clone())).or_default().entry(r.grade).or_default() += 1;
    }
    out.push_str(&format!("\n## {label}\n\n| project | tpl | n | correct | wrong src | wrong val | missed | should-not-fill | over-filled | kept | accuracy | fill recall |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n"));
    let mut tot: BTreeMap<Grade, usize> = BTreeMap::new();
    let line = |p: &str, t: &str, m: &BTreeMap<Grade, usize>| {
        let g = |x: Grade| *m.get(&x).unwrap_or(&0);
        let n: usize = m.values().sum();
        let ok: usize = m.iter().filter(|(k, _)| k.ok()).map(|(_, v)| v).sum();
        let derivable = g(Grade::Correct) + g(Grade::WrongSource) + g(Grade::Missed) + g(Grade::WrongValue);
        format!(
            "| {p} | {t} | {n} | {} | {} | {} | {} | {} | {} | {} | {:.0}% | {:.0}% |\n",
            g(Grade::Correct),
            g(Grade::WrongSource),
            g(Grade::WrongValue),
            g(Grade::Missed),
            g(Grade::ShouldNotFill),
            g(Grade::OverFilled),
            g(Grade::Kept),
            100.0 * ok as f64 / n.max(1) as f64,
            100.0 * g(Grade::Correct) as f64 / derivable.max(1) as f64
        )
    };
    for ((p, t), m) in &by {
        out.push_str(&line(p, t, m));
        for (k, v) in m {
            *tot.entry(*k).or_default() += v;
        }
    }
    out.push_str(&line("ALL", "-", &tot));
}

fn worst(rows: &[Row], n: usize, out: &mut String) {
    let mut bad: Vec<&Row> = rows.iter().filter(|r| !r.grade.ok()).collect();
    // wrong facts first, then misses, then over-fills
    let rank = |g: Grade| match g {
        Grade::WrongSource | Grade::WrongValue => 0,
        Grade::Missed => 1,
        _ => 2,
    };
    bad.sort_by_key(|r| (rank(r.grade), r.project.clone(), r.template.clone()));
    out.push_str(&format!("\nTop {n} wrong or missed fields:\n"));
    for r in bad.into_iter().take(n) {
        out.push_str(&format!(
            "- [{} {}] {} => {}\n    gold : {}\n    draft: {} ({})\n    note : {}\n",
            r.project, r.template, r.path, r.grade.name(), r.gold, r.draft, r.status, r.why
        ));
    }
}

/// Readable side-by-side report in Indonesian for one project (user-facing, no person names in fixtures).
fn report_id(project: &str, label: &str, rows: &[Row]) -> String {
    let rows: Vec<&Row> = rows.iter().filter(|r| r.project == project).collect();
    let mut s = format!("# Laporan evaluasi Generate: {project} ({label})\n\nTemplate: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Embedding: tiruan leksikal (tanpa Ollama), jadi angka menilai alur Generate, bukan model embedding.\n\n## Ringkasan skor\n\n| Template | Jumlah field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Tetap dari template | Akurasi | Recall isi |\n|---|---|---|---|---|---|---|---|---|---|---|\n");
    for t in ["tmp", "sit", "uat", "dt"] {
        let m: Vec<&&Row> = rows.iter().filter(|r| r.template == t).collect();
        let g = |x: Grade| m.iter().filter(|r| r.grade == x).count();
        let n = m.len();
        let ok = m.iter().filter(|r| r.grade.ok()).count();
        let der = g(Grade::Correct) + g(Grade::WrongSource) + g(Grade::Missed) + g(Grade::WrongValue);
        s.push_str(&format!("| {t} | {n} | {} | {} | {} | {} | {} | {} | {} | {:.0}% | {:.0}% |\n", g(Grade::Correct), g(Grade::WrongSource), g(Grade::WrongValue), g(Grade::Missed), g(Grade::ShouldNotFill), g(Grade::OverFilled), g(Grade::Kept), 100.0 * ok as f64 / n.max(1) as f64, 100.0 * g(Grade::Correct) as f64 / der.max(1) as f64));
    }
    s.push_str("\nAkurasi = (benar + memang tidak diisi + tetap dari template) / jumlah field. Recall isi = benar / semua field yang nilainya ada di BRD/Pengembang.\n");
    for t in ["tmp", "sit", "uat", "dt"] {
        s.push_str(&format!("\n## Template {t}\n\nHanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.\n\n| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |\n|---|---|---|---|---|\n"));
        for r in rows.iter().filter(|r| r.template == t && r.grade != Grade::Kept && r.grade != Grade::ShouldNotFill) {
            let esc = |x: &str| x.replace('|', "/");
            let nilai = match r.grade { Grade::Correct => "benar", Grade::WrongSource => "salah sumber", Grade::WrongValue => "salah nilai", Grade::Missed => "terlewat", Grade::OverFilled => "terisi berlebih", _ => "" };
            s.push_str(&format!("| {} | {} | {} | {} | {} |\n", esc(&r.path), esc(&cut(&r.gold, 90)), esc(&cut(&r.draft, 90)), nilai, esc(&r.source)));
        }
    }
    s
}

fn reasons(rows: &[Row], out: &mut String) {
    let mut m: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.grade == Grade::Missed) {
        let why: String = r.why.split('(').next().unwrap_or("").trim().chars().take(70).collect();
        *m.entry(why).or_default() += 1;
    }
    out.push_str("\nWhy fields were missed:\n");
    for (k, v) in m {
        out.push_str(&format!("- {v}x {k}\n"));
    }
}

#[tokio::test]
async fn generate_eval_real_projects() {
    let mut out = String::new();
    let mut all_rows: Vec<Row> = Vec::new();
    for (name, cfg) in [
        ("shipped settings (min_similarity 0.37, top_k 5)", Cfg { min_similarity: RagConfig::default().thresholds.min_similarity, top_k: 5, real: false, llm: false }),
        ("ranking only (min_similarity 0.10, top_k 5): isolates retrieval from the threshold", Cfg { min_similarity: 0.10, top_k: 5, real: false, llm: false }),
    ] {
        let mut rows = Vec::new();
        for project in ["CCPIABKKA", "ENGBRICC"] {
            for template in ["tmp", "sit", "uat", "dt"] {
                rows.extend(run_one(project, template, cfg).await);
            }
        }
        summarize(name, &rows, &mut out);
        worst(&rows, 15, &mut out);
        reasons(&rows, &mut out);
        if cfg.min_similarity > 0.2 {
            all_rows = rows;
        }
    }
    println!("{out}");
    if let Ok(p) = std::env::var("GEN_EVAL_REPORT") {
        std::fs::write(p, &out).unwrap();
    }
    // GEN_EVAL_LABEL=sebelum|sesudah writes tools/generate-eval/report_<project>.md (sebelum also keeps a copy).
    if let Ok(label) = std::env::var("GEN_EVAL_LABEL") {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/generate-eval");
        std::fs::create_dir_all(&dir).unwrap();
        for project in ["CCPIABKKA", "ENGBRICC"] {
            let md = report_id(project, &label, &all_rows);
            std::fs::write(dir.join(format!("report_{project}.md")), &md).unwrap();
            std::fs::write(dir.join(format!("report_{project}_{label}.md")), &md).unwrap();
        }
    }
    if let Ok(p) = std::env::var("GEN_EVAL_ROWS") {
        let mut tsv = String::new();
        for r in &all_rows {
            tsv.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", r.project, r.template, r.grade.name(), r.path, r.gold, r.draft, r.status, r.why));
        }
        std::fs::write(p, tsv).unwrap();
    }
}

#[test]
fn fake_embedder_is_deterministic_and_lexical() {
    let cosine_similarity = RagService::cosine_similarity;
    assert_eq!(embed("risiko produk"), embed("risiko produk"));
    let near = cosine_similarity(&embed("parameter dedup los"), &embed("Update Parameter Dedup LOS"));
    let far = cosine_similarity(&embed("parameter dedup los"), &embed("retensi data tahun"));
    assert!(near > 0.7 && far < 0.1, "near={near} far={far}");
    // the ollama task prefixes must not matter
    assert_eq!(embed("task: search result | query: x1 y2z"), embed("title: none | text: x1 y2z"));
    let _ = ContentClass::EmptyField;
}

// ---------- opt-in: real local Ollama embedder ----------
//
// Run (one project at a time keeps memory low):
//   $env:GEN_EVAL_EMBEDDER="ollama"; $env:GEN_EVAL_MODEL="embeddinggemma:latest"; $env:GEN_EVAL_PROJECT="CCPIABKKA"
//   cargo test --lib generate_eval_ollama -j 2 -- --ignored --nocapture
// The model comes only from GEN_EVAL_MODEL (no default). Embeddings are cached in
// %TEMP%/qab_eval_embed_cache_<model>.json, so reruns do not call Ollama again.

const OLLAMA_ADDR: &str = "127.0.0.1:11434";

fn real_model() -> String {
    std::env::var("GEN_EVAL_MODEL").ok().filter(|m| !m.trim().is_empty()).expect("set GEN_EVAL_MODEL (the embedding model installed in Ollama)")
}

fn cache_path(model: &str) -> std::path::PathBuf {
    let safe: String = model.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    std::env::temp_dir().join(format!("qab_eval_embed_cache_{safe}.json"))
}

type Cache = std::sync::Mutex<HashMap<String, HashMap<String, Vec<f64>>>>;

fn cache() -> &'static Cache {
    static C: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    C.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// One blocking `/api/embed` call to the local Ollama (HTTP/1.0, so the body ends at close).
fn ollama_embed_sync(model: &str, inputs: &[String]) -> Result<Vec<Vec<f64>>, String> {
    use std::io::{Read, Write};
    let body = json!({ "model": model, "input": inputs, "keep_alive": "10m" }).to_string();
    let mut s = std::net::TcpStream::connect(OLLAMA_ADDR).map_err(|e| format!("Ollama {OLLAMA_ADDR}: {e}"))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(600))).ok();
    write!(s, "POST /api/embed HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let pos = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no HTTP header from Ollama")?;
    let head = String::from_utf8_lossy(&buf[..pos]).to_string();
    let payload = &buf[pos + 4..];
    if !head.lines().next().unwrap_or("").contains(" 200") {
        return Err(format!("{} {}", head.lines().next().unwrap_or(""), String::from_utf8_lossy(payload).chars().take(200).collect::<String>()));
    }
    let v: Value = serde_json::from_slice(payload).map_err(|e| e.to_string())?;
    let out: Vec<Vec<f64>> = v["embeddings"].as_array().ok_or("no embeddings")?.iter().map(|e| e.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default()).collect();
    if out.len() != inputs.len() {
        return Err(format!("{} embeddings for {} inputs", out.len(), inputs.len()));
    }
    Ok(out)
}

/// Forwards `/api/embed` to the real Ollama, through the file cache. The inputs already carry the
/// app's per-model prefix (`embedding_prompt`), so the vectors are exactly what the app would get.
fn proxy_handler() -> Handler {
    Arc::new(|path, body| {
        if path != "/api/embed" {
            return (404, "404 page not found".to_string());
        }
        let model = body["model"].as_str().unwrap_or("").to_string();
        let inputs: Vec<String> = body["input"].as_array().map(|a| a.iter().map(|t| t.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let mut all = cache().lock().unwrap();
        let m = all.entry(model.clone()).or_insert_with(|| std::fs::read_to_string(cache_path(&model)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
        let missing: Vec<String> = inputs.iter().filter(|i| !m.contains_key(*i)).cloned().collect::<HashSet<_>>().into_iter().collect();
        if !missing.is_empty() {
            match ollama_embed_sync(&model, &missing) {
                Ok(vs) => {
                    for (i, v) in missing.into_iter().zip(vs) {
                        m.insert(i, v);
                    }
                    let _ = std::fs::write(cache_path(&model), serde_json::to_string(&*m).unwrap());
                }
                Err(e) => return (500, json!({ "error": e }).to_string()),
            }
        }
        let vecs: Vec<&Vec<f64>> = inputs.iter().map(|i| &m[i]).collect();
        (200, json!({ "embeddings": vecs }).to_string())
    })
}

fn counts(rows: &[&Row]) -> BTreeMap<Grade, usize> {
    let mut m = BTreeMap::new();
    for r in rows {
        *m.entry(r.grade).or_insert(0) += 1;
    }
    m
}

/// correct / (correct + wrong source + wrong value + missed); "should not fill" is not a win here.
fn recall(m: &BTreeMap<Grade, usize>) -> (usize, usize) {
    let g = |x: Grade| *m.get(&x).unwrap_or(&0);
    (g(Grade::Correct), g(Grade::Correct) + g(Grade::WrongSource) + g(Grade::WrongValue) + g(Grade::Missed))
}

fn score_line(name: &str, rows: &[&Row]) -> String {
    let m = counts(rows);
    let g = |x: Grade| *m.get(&x).unwrap_or(&0);
    let (c, d) = recall(&m);
    let wrong = g(Grade::WrongSource) + g(Grade::WrongValue) + g(Grade::OverFilled);
    format!(
        "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {}/{} = {:.0}% |\n",
        rows.len(),
        g(Grade::Correct),
        g(Grade::WrongSource),
        g(Grade::WrongValue),
        g(Grade::Missed),
        g(Grade::ShouldNotFill),
        g(Grade::OverFilled),
        wrong,
        c,
        d,
        100.0 * c as f64 / d.max(1) as f64
    )
}

fn spread(xs: &mut [f64]) -> String {
    if xs.is_empty() {
        return "-".into();
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| xs[((xs.len() - 1) as f64 * p).round() as usize];
    format!("n={} min {:.2} / p25 {:.2} / median {:.2} / p75 {:.2} / max {:.2}", xs.len(), q(0.0), q(0.25), q(0.5), q(0.75), q(1.0))
}

/// Top-hit score of each field, by grade: where correct and incorrect fills sit on the scale.
fn score_spread(rows: &[&Row]) -> String {
    let pick = |f: &dyn Fn(&Row) -> bool| -> Vec<f64> { rows.iter().filter(|r| f(r)).filter_map(|r| r.top).collect() };
    let mut s = String::from("| Kelompok | Sebaran skor top-hit |\n|---|---|\n");
    for (name, mut v) in [
        ("benar (terisi, sesuai gold)", pick(&|r| r.grade == Grade::Correct)),
        ("salah (salah sumber/nilai, terisi berlebih)", pick(&|r| matches!(r.grade, Grade::WrongSource | Grade::WrongValue | Grade::OverFilled))),
        ("terlewat (gold ada di sumber)", pick(&|r| r.grade == Grade::Missed)),
        ("memang tidak diisi (gold bukan dari sumber)", pick(&|r| r.grade == Grade::ShouldNotFill)),
    ] {
        s.push_str(&format!("| {name} | {} |\n", spread(&mut v)));
    }
    s
}

fn esc(x: &str) -> String {
    x.replace('|', "/")
}

fn nilai(g: Grade) -> &'static str {
    match g {
        Grade::Correct => "benar",
        Grade::WrongSource => "salah sumber",
        Grade::WrongValue => "salah nilai",
        Grade::Missed => "terlewat",
        Grade::OverFilled => "terisi berlebih",
        Grade::ShouldNotFill => "memang tidak diisi",
        Grade::Kept => "tetap",
    }
}

fn report_real(project: &str, model: &str, fake: &[Row], real: &[Row], sweep: &[(f64, Vec<Row>)]) -> String {
    fn pick<'a>(rows: &'a [Row], project: &str, t: Option<&str>) -> Vec<&'a Row> {
        rows.iter().filter(|r| r.project == project && t.map_or(true, |t| r.template == t)).collect()
    }
    let head = "| Embedder | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |\n|---|---|---|---|---|---|---|---|---|---|\n";
    let mut s = format!(
        "# Laporan evaluasi Generate dengan embedding asli: {project} ({model})\n\nTemplate: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Batas min_similarity: {:.2} (default aplikasi).\n\n## Ringkasan skor: tiruan vs asli\n\n{head}",
        RagConfig::default().thresholds.min_similarity
    );
    s.push_str(&score_line("tiruan (leksikal)", &pick(fake, project, None)));
    s.push_str(&score_line(&format!("asli ({model})"), &pick(real, project, None)));
    s.push_str("\nRecall = benar / (benar + salah sumber + salah nilai + terlewat). \"Memang tidak diisi\" tidak dihitung sebagai menang.\n\n### Per template\n\n");
    s.push_str(&head.replace("| Embedder | Field |", "| Template / embedder | Field |"));
    for t in ["tmp", "sit", "uat", "dt"] {
        s.push_str(&score_line(&format!("{t} tiruan"), &pick(fake, project, Some(t))));
        s.push_str(&score_line(&format!("{t} asli"), &pick(real, project, Some(t))));
    }
    s.push_str(&format!("\n## Sebaran skor top-hit ({model}, batas default)\n\n{}\n", score_spread(&pick(real, project, None))));
    s.push_str("## Coba batas lain (hanya evaluasi; default aplikasi tidak diubah)\n\n");
    s.push_str(&head.replace("| Embedder |", "| min_similarity |"));
    for (th, rows) in sweep {
        s.push_str(&score_line(&format!("{th:.2}"), &pick(rows, project, None)));
    }
    for t in ["tmp", "sit", "uat", "dt"] {
        s.push_str(&format!("\n## Template {t} (embedding asli)\n\nField yang tidak berubah dari template tidak ditampilkan.\n\n| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |\n|---|---|---|---|---|---|\n"));
        for r in pick(real, project, Some(t)).into_iter().filter(|r| r.grade != Grade::Kept) {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                esc(&r.path),
                esc(&cut(&r.gold, 90)),
                esc(&cut(&r.draft, 90)),
                nilai(r.grade),
                r.top.map(|x| format!("{x:.2}")).unwrap_or_else(|| "-".into()),
                esc(&r.source)
            ));
        }
    }
    s
}

/// Same eval with the real local embedder. Ignored by default: a normal `cargo test` never needs Ollama.
#[tokio::test]
#[ignore = "needs a local Ollama; set GEN_EVAL_EMBEDDER=ollama and GEN_EVAL_MODEL"]
async fn generate_eval_ollama() {
    if std::env::var("GEN_EVAL_EMBEDDER").as_deref() != Ok("ollama") {
        eprintln!("skipped: set GEN_EVAL_EMBEDDER=ollama");
        return;
    }
    let model = real_model();
    let shipped = RagConfig::default().thresholds.min_similarity;
    let projects: Vec<String> = match std::env::var("GEN_EVAL_PROJECT") {
        Ok(p) if !p.trim().is_empty() => vec![p.trim().to_uppercase()],
        _ => vec!["CCPIABKKA".into(), "ENGBRICC".into()],
    };
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/generate-eval");
    std::fs::create_dir_all(&dir).unwrap();
    let base = model.split(':').next().unwrap_or(&model).to_string();
    for project in &projects {
        let run = |th: f64, real: bool, llm: bool| {
            let p = project.clone();
            async move {
                let mut rows = Vec::new();
                for t in ["tmp", "sit", "uat", "dt"] {
                    rows.extend(run_one(&p, t, Cfg { min_similarity: th, top_k: 5, real, llm }).await);
                }
                rows
            }
        };
        // GEN_EVAL_QA=1: the same run without and with the Isian QA form filled (fixture).
        if std::env::var("GEN_EVAL_QA").as_deref() == Ok("1") && std::env::var("GEN_EVAL_LLM").as_deref() != Ok("1") {
            QA_ON.with(|q| q.set(false));
            let off = run(shipped, true, false).await;
            QA_ON.with(|q| q.set(true));
            QA_FILE.with(|f| f.set("qa_inputs_shared.json"));
            let shared = run(shipped, true, false).await;
            QA_FILE.with(|f| f.set("qa_inputs.json"));
            let on = run(shipped, true, false).await;
            let fake_on = run(shipped, false, false).await;
            QA_ON.with(|q| q.set(false));
            let md = report_qa(project, &model, &off, &shared, &on, &fake_on);
            std::fs::write(dir.join(format!("report_{project}_qa_phase.md")), &md).unwrap();
            println!("== {project} (Isian QA)\n{}", md.lines().take(14).collect::<Vec<_>>().join("\n"));
            continue;
        }
        if std::env::var("GEN_EVAL_LLM").as_deref() == Ok("1") {
            let llm = llm_model();
            QA_ON.with(|q| q.set(std::env::var("GEN_EVAL_QA").as_deref() == Ok("1")));
            RISK_LOG.with(|l| l.borrow_mut().clear());
            let off = run(shipped, true, false).await;
            LLM_SECONDS.with(|s| s.set(0.0));
            let t0 = std::time::Instant::now();
            let on = run(shipped, true, true).await;
            let secs = (LLM_SECONDS.with(|s| s.get()), t0.elapsed().as_secs_f64());
            let md = report_llm(project, &model, &llm, &off, &on, secs);
            std::fs::write(dir.join(format!("report_{project}_llm.md")), &md).unwrap();
            println!("== {project} (LLM {llm})\n{}", md.lines().take(30).collect::<Vec<_>>().join("\n"));
            if let Ok(p) = std::env::var("GEN_EVAL_ROWS") {
                let tsv: String = on.iter().filter(|r| !r.llm.is_empty()).map(|r| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{}\t{}\n", r.template, r.grade.name(), r.llm, r.path, r.gold, r.extracted, r.draft, r.grounded, r.origin, r.src_text)).collect();
                std::fs::write(format!("{p}.{project}.llm"), tsv).unwrap();
            }
            continue;
        }
        let fake = run(shipped, false, false).await;
        let real = run(shipped, true, false).await;
        let mut sweep = Vec::new();
        for th in [0.30, 0.33, shipped, 0.40, 0.45, 0.50] {
            sweep.push((th, run(th, true, false).await));
        }
        let md = report_real(project, &model, &fake, &real, &sweep);
        std::fs::write(dir.join(format!("report_{project}_{base}.md")), &md).unwrap();
        let mut out = String::new();
        out.push_str(&score_line("fake", &fake.iter().collect::<Vec<_>>()));
        out.push_str(&score_line("real", &real.iter().collect::<Vec<_>>()));
        for (th, rows) in &sweep {
            out.push_str(&score_line(&format!("real@{th:.2}"), &rows.iter().collect::<Vec<_>>()));
        }
        out.push_str(&score_spread(&real.iter().collect::<Vec<_>>()));
        let mut w = String::new();
        worst(&real, 15, &mut w);
        println!("== {project}\n{out}{w}");
        if let Ok(p) = std::env::var("GEN_EVAL_ROWS") {
            let tsv: String = real.iter().map(|r| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", r.project, r.template, r.grade.name(), r.path, r.gold, r.draft, r.status, r.why, r.source)).collect();
            std::fs::write(format!("{p}.{project}"), tsv).unwrap();
        }
    }
}

thread_local! {
    static LLM_SECONDS: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    static SC_EXCLUDED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static QA_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TB_NOTE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static QA_FILE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("qa_inputs.json") };
    static RISK_LOG: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Chat model for the L3 step: GEN_EVAL_LLM_MODEL, else the model saved in the user's Settings.
/// Never a built-in default.
fn llm_model() -> String {
    if let Ok(m) = std::env::var("GEN_EVAL_LLM_MODEL") {
        if !m.trim().is_empty() {
            return m;
        }
    }
    let p = std::path::PathBuf::from(std::env::var("APPDATA").expect("APPDATA")).join("com.qabuddy.desktop/qa-buddy-config.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap();
    v["ollama"]["model"].as_str().filter(|m| !m.trim().is_empty()).expect("no chat model saved in Settings (ollama.model); set GEN_EVAL_LLM_MODEL").to_string()
}

fn report_llm(project: &str, emb: &str, llm: &str, off: &[Row], on: &[Row], secs: (f64, f64)) -> String {
    let head = "| Mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |\n|---|---|---|---|---|---|---|---|---|---|\n";
    let n = |k: &str| on.iter().filter(|r| r.llm == k).count();
    let cand = on.iter().filter(|r| !r.llm.is_empty()).count();
    let breach = on.iter().filter(|r| r.origin.contains("Llm") && (r.grounded != Some(true) || !r.status.starts_with("Suggested"))).count();
    let mut s = format!(
        "# Laporan evaluasi Generate dengan LLM (L3): {project}\n\nEmbedding: {emb}. Model chat: {llm} (dari Settings). Template resmi TMP 1644049317, SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang. Batas min_similarity {:.2}. Halaman Screen Capture tidak diisi dan tidak dinilai ({} field dikeluarkan; halaman TMP/SIT/UAT/DT yang dinilai bukan halaman Screen Capture).\n\n## Ringkasan skor: LLM mati vs nyala\n\n{head}",
        RagConfig::default().thresholds.min_similarity,
        SC_EXCLUDED.with(|c| c.get())
    );
    s.push_str(&score_line("LLM mati", &off.iter().collect::<Vec<_>>()));
    s.push_str(&score_line("LLM nyala", &on.iter().collect::<Vec<_>>()));
    s.push_str(&format!(
        "\nRecall = benar / (benar + salah sumber + salah nilai + terlewat).\n\n## Langkah LLM\n\n| Ukuran | Nilai |\n|---|---|\n| Field kandidat (dikirim ke LLM) | {cand} |\n| Diterima (origin LLM, Suggested) | {} |\n| Ditolak (grounding / format / hanya ulang nama field) | {} |\n| Tidak ditemukan di sumber | {} |\n| Timeout (120 dtk) | {} |\n| Dilewati (LLM berhenti setelah gagal) | {} |\n| Waktu LLM | {:.0} dtk |\n| Waktu total run | {:.0} dtk |\n| Nilai LLM tidak grounded / bukan Suggested | {breach} |\n",
        n("suggested"), n("rejected"), n("not found"), n("timeout"), n("skipped"), secs.0, secs.1
    ));
    let risk = |r: &&Row| r.path.starts_with("risk of testing") && r.path.contains("| risk #");
    s.push_str("\n## Field risiko (Product / Project Risk)\n\n");
    s.push_str(&head.replace("| Mode |", "| Risiko, mode |"));
    s.push_str(&score_line("LLM mati", &off.iter().filter(risk).collect::<Vec<_>>()));
    s.push_str(&score_line("LLM nyala", &on.iter().filter(risk).collect::<Vec<_>>()));
    s.push_str("\nPanggilan LLM risiko:\n\n");
    for l in RISK_LOG.with(|l| l.borrow().clone()) {
        s.push_str(&format!("- {}\n", esc(&l)));
    }
    s.push_str("\n### Draft risiko di samping gold\n\nKemiripan makna = cosine terbaik antara gold dan satu risiko draft (embeddinggemma, task sentence similarity). Patokan baca: >= 0,80 makna sama, 0,65-0,80 mirip, < 0,65 beda. Nilai di tabel skor tetap dari penilai kata; kemiripan makna hanya informasi.\n\n| Field | Baris sumber | Draft LLM | Gold | Nilai (kata) | Kemiripan makna |\n|---|---|---|---|---|---|\n");
    for r in on.iter().filter(risk).take(3) {
        s.push_str(&format!("| {} | {} | {} | {} | {} | {} |\n", esc(&r.path), esc(&cut(&r.src_text, 120)), esc(&r.draft.replace('\n', " <br> ")), esc(&cut(&r.gold, 120)), nilai(r.grade), r.meaning.map(|m| format!("{m:.2}").replace('.', ",")).unwrap_or_else(|| "-".into())));
    }
    s.push_str("\n## Contoh field (sumber, ekstraksi, LLM, gold)\n\n| Field | Teks sumber | Nilai ekstraksi | Nilai LLM | Nilai gold | Hasil LLM |\n|---|---|---|---|---|---|\n");
    for r in on.iter().filter(|r| !r.llm.is_empty()).take(5) {
        let llm_val = if r.llm == "suggested" { r.draft.as_str() } else { "-" };
        s.push_str(&format!("| {} | {} | {} | {} | {} | {} |\n", esc(&r.path), esc(&cut(&r.src_text, 90)), esc(&cut(&r.extracted, 90)), esc(&cut(llm_val, 90)), esc(&cut(&r.gold, 90)), r.llm));
    }
    for t in ["tmp", "sit", "uat", "dt"] {
        s.push_str(&format!("\n## Template {t} (LLM nyala)\n\nField yang tidak berubah dari template tidak ditampilkan.\n\n| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |\n|---|---|---|---|---|---|\n"));
        for r in on.iter().filter(|r| r.template == t && r.grade != Grade::Kept) {
            s.push_str(&format!("| {} | {} | {} | {} | {} | {} |\n", esc(&r.path), esc(&cut(&r.gold, 90)), esc(&cut(&r.draft, 90)), nilai(r.grade), if r.llm.is_empty() { "-" } else { &r.llm }, esc(&r.source)));
        }
    }
    s
}
/// Why a derivable field was missed: the chunk that holds the gold, its rank and score for the field's query.
fn diagnose(gold: &HashSet<String>, all: &[crate::services::rag::VectorChunk], toks: &[HashSet<String>], q: Option<&(String, Option<Vec<f64>>)>) -> String {
    let Some((i, cover)) = toks.iter().map(|t| contain(gold, t)).enumerate().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()) else { return "no chunks".into() };
    let c = &all[i];
    let (qtext, rank) = match q {
        Some((qt, Some(v))) => {
            let scores: Vec<f64> = all.iter().map(|c| RagService::cosine_similarity(v, &c.embedding)).collect();
            let s = scores[i];
            let top = scores.iter().cloned().fold(f64::MIN, f64::max);
            (qt.clone(), format!("rank {}/{} score {s:.2} (top {top:.2})", 1 + scores.iter().filter(|x| **x > s).count(), scores.len()))
        }
        Some((qt, None)) => (qt.clone(), "no query vector".into()),
        None => ("-".into(), "not a retrieval field".into()),
    };
    format!(
        "holder [{}] / [{}] cover {:.0}% len {} {rank}; query=\"{}\"; chunk=\"{}\"",
        cut(&c.source_title, 60),
        c.section.clone().unwrap_or_default(),
        cover * 100.0,
        c.content.chars().count(),
        cut(&qtext, 120),
        cut(&c.content, 140)
    )
}
fn report_qa(project: &str, emb: &str, off: &[Row], shared: &[Row], on: &[Row], fake_on: &[Row]) -> String {
    let head = "| Run | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |\n|---|---|---|---|---|---|---|---|---|---|\n";
    fn v(r: &[Row]) -> Vec<&Row> {
        r.iter().collect()
    }
    let mut s = format!(
        "# Laporan Isian QA per fase: {project}\n\nEmbedding {emb}, batas min_similarity {:.2}. Isian QA disimulasikan dari dokumen QA yang benar. Sebelum: satu nilai untuk semua fase (`qa_inputs_shared.json`, format lama, dimigrasi seperti di aplikasi). Sesudah: Data uji, tools dan periode per fase SIT / UAT / DT (`tests/fixtures/gold/{}/qa_inputs.json`). Fase dipilih dari template halaman (sit / uat / dt), bukan dari teks. Field PIC, DAST dan Pentest diisi manual oleh user dan tidak dinilai. Halaman Screen Capture tidak diisi dan tidak dinilai.\n\n## Skor: tanpa vs dengan Isian QA\n\n{head}",
        RagConfig::default().thresholds.min_similarity,
        project.to_lowercase()
    );
    s.push_str(&score_line("asli, tanpa Isian QA", &v(off)));
    s.push_str(&score_line("asli, Isian QA satu nilai (sebelum)", &v(shared)));
    s.push_str(&score_line("asli, Isian QA per fase (sesudah)", &v(on)));
    s.push_str(&score_line("tiruan, Isian QA per fase", &v(fake_on)));
    s.push_str("\nRecall = benar / (benar + salah sumber + salah nilai + terlewat). Nilai dari Isian QA berstatus Suggested: user tetap memilih Accept/Edit/Keep/Reject.\n");
    s.push_str("\n## Test Basis (TMP)\n\n");
    for n in TB_NOTE.with(|n| n.borrow().clone()).into_iter().filter(|n| n.starts_with(project)).take(1) {
        s.push_str(&format!("Halaman System Design yang dipilih: {}\n\n", esc(&n)));
    }
    s.push_str("| Field | Gold | Generate | Nilai |\n|---|---|---|---|\n");
    for r in on.iter().filter(|r| r.template == "tmp" && r.path.starts_with("test basis")) {
        s.push_str(&format!("| {} | {} | {} | {} |\n", esc(&r.path), esc(&cut(&r.gold, 80)), esc(&cut(&r.draft, 80)), nilai(r.grade)));
    }
    s.push_str("\n## Field yang diisi dari Isian QA\n\n| Template | Field | Nilai gold | Nilai Generate | Nilai |\n|---|---|---|---|---|\n");
    for r in on.iter().filter(|r| r.source.starts_with(crate::services::qa_inputs::SOURCE_NAME) || r.why.starts_with("Isian QA")) {
        s.push_str(&format!("| {} | {} | {} | {} | {} |\n", r.template, esc(&r.path), esc(&cut(&r.gold, 80)), esc(&cut(&r.draft, 80)), nilai(r.grade)));
    }
    for t in ["tmp", "sit", "uat", "dt"] {
        s.push_str(&format!("\n## Template {t} (dengan Isian QA)\n\n| Field | Nilai gold | Hasil Generate | Nilai | Sumber |\n|---|---|---|---|---|\n"));
        for r in on.iter().filter(|r| r.template == t && r.grade != Grade::Kept) {
            s.push_str(&format!("| {} | {} | {} | {} | {} |\n", esc(&r.path), esc(&cut(&r.gold, 90)), esc(&cut(&r.draft, 90)), nilai(r.grade), esc(&r.source)));
        }
    }
    s
}
/// Diagnostic: Isian QA fields per template and table in the gold docs (cargo test dump_qa_fields -- --ignored --nocapture).
#[test]
#[ignore = "diagnostic print"]
fn dump_qa_fields() {
    for project in ["CCPIABKKA", "ENGBRICC"] {
        for tpl in ["sit", "uat", "dt"] {
            let tmpl = parse_storage(&template_storage(tpl));
            let gold = parse_storage(&load_dir(project, tpl).remove(0).body);
            let g: HashMap<String, &Element> = keyed(&gold).into_iter().collect();
            for (k, e) in keyed(&tmpl) {
                let label = match (e.attrs.get("row"), &e.label) {
                    (Some(r), Some(l)) => Some(format!("{r}: {l}")),
                    (Some(r), None) => Some(r.clone()),
                    _ => e.label.clone(),
                };
                if let Some(key) = crate::services::qa_inputs::key_for(label.as_deref()) {
                    println!("{project}\t{tpl}\t{key}\t{}\t{}\t{}", e.section_path.last().cloned().unwrap_or_default(), cut(&e.text, 40), g.get(&k).map(|x| cut(&x.text, 60)).unwrap_or_default());
                }
            }
        }
    }
}
