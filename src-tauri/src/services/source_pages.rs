//! Generate sources: the developer ("Pengembang") page and the BRD page the user names.
//!
//! Both are read through a [`PageSource`] (read only), indexed into the RAG store under the
//! session project with `document_type` "pengembang" / "brd", and re-indexed only when the page
//! version changed. Draft retrieval is then limited to the page IDs in the returned report.
//!
//! Developer page: its child pages are always read. BRD page: only the page itself, unless
//! the user ticks "ikut child page"; whether children exist is always checked first with a
//! light call (titles only). A failing child check is a note and never blocks the draft.

use crate::services::draft_generator::IndexStatus;
use crate::services::ollama::OllamaClient;
use crate::services::rag::RagService;
use crate::services::rag_indexer::{index_confluence_page, is_current, ConfluencePage, PageOutcome};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// shortcut: a root page with more descendants than this is cut; raise it if real trees are larger.
pub const MAX_PAGES_PER_ROOT: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Brd,
    Pengembang,
}

impl Role {
    pub fn document_type(self) -> &'static str {
        match self {
            Role::Brd => "brd",
            Role::Pengembang => "pengembang",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Role::Brd => "BRD",
            Role::Pengembang => "Pengembang",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSelection {
    /// Page ID or pasted Confluence URL.
    pub pengembang_page_id: String,
    pub brd_page_id: String,
    /// Read the BRD's child pages too (only offered when the BRD has children).
    #[serde(default)]
    pub include_brd_children: bool,
}

// ---------- input parsing ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageInput {
    Id(String),
    /// `/x/AbCd` short link: needs the Confluence client to resolve.
    ShortLink(String),
}

fn digits_after(s: &str, marker: &str) -> Option<String> {
    let rest = &s[s.find(marker)? + marker.len()..];
    let d: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!d.is_empty()).then_some(d)
}

/// Trimmed page ID, or a page ID taken from a pasted URL (`/pages/<id>/`, `pageId=<id>`).
pub fn parse_page_input(raw: &str) -> Result<PageInput, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("Page ID kosong.".into());
    }
    if s.chars().all(|c| c.is_ascii_digit()) {
        return Ok(PageInput::Id(s.to_string()));
    }
    let is_url = s.starts_with("http://") || s.starts_with("https://");
    if is_url {
        if let Some(id) = digits_after(s, "pageId=").or_else(|| digits_after(s, "/pages/")) {
            return Ok(PageInput::Id(id));
        }
        if s.contains("/x/") {
            return Ok(PageInput::ShortLink(s.to_string()));
        }
    }
    Err(format!("'{s}' bukan page ID. Isi angka saja, atau tempel URL halaman Confluence yang memuat pageId."))
}

// ---------- page access ----------

/// Read-only Confluence access. The live implementation wraps `ConfluenceService`; tests mock it.
#[allow(async_fn_in_trait)] // only used with concrete types inside this crate
pub trait PageSource {
    async fn resolve_short(&self, url: &str) -> Result<String, String>;
    async fn page(&self, id: &str) -> Result<Value, String>;
    /// The page itself and all its descendants, with storage bodies.
    async fn tree(&self, id: &str) -> Result<Vec<Value>, String>;
    /// Direct children as `(id, title)` without bodies.
    async fn child_titles(&self, id: &str) -> Result<Vec<(String, String)>, String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailReason {
    Invalid,
    NotFound,
    NoPermission,
    Unreachable,
}

impl FailReason {
    fn text(self) -> &'static str {
        match self {
            FailReason::Invalid => "input tidak valid",
            FailReason::NotFound => "halaman tidak ditemukan",
            FailReason::NoPermission => "tidak ada izin akses",
            FailReason::Unreachable => "Confluence tidak terjangkau",
        }
    }
}

pub fn classify_error(msg: &str) -> FailReason {
    let m = msg.to_lowercase();
    if m.contains("404") || m.contains("not found") {
        FailReason::NotFound
    } else if m.contains("401") || m.contains("403") || m.contains("authentication") || m.contains("permission") {
        FailReason::NoPermission
    } else {
        FailReason::Unreachable
    }
}

// ---------- report ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePage {
    pub role: Role,
    pub page_id: String,
    pub title: String,
    pub version: Option<String>,
    pub url: String,
    /// The page the user typed (true) or one of its child pages (false).
    pub is_root: bool,
    #[serde(default)]
    pub space_key: String,
    /// Levels below the root (0 = the root, 1 = direct child). Unknown ancestry counts as 1.
    #[serde(default)]
    pub depth: usize,
    /// Order among its siblings when Confluence gives it, else the order read.
    #[serde(default)]
    pub position: i64,
    pub index_status: IndexStatus,
    /// Why indexing did not happen or failed.
    pub index_note: Option<String>,
    /// What the page body holds (read from its storage text, not from its title).
    #[serde(skip)]
    pub body: BodyInfo,
}

/// Facts read from a page body, used to tell a page with real design content from an empty page or a
/// page that only lists its children.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BodyInfo {
    /// Headings other than the template's own (contents, revision history, sequence diagram, front end).
    pub headings: Vec<String>,
    /// Characters of visible text outside headings, tables of contents and macro parameters.
    pub text_chars: usize,
    pub images: usize,
}

const BOILERPLATE_HEADINGS: [&str; 6] = ["daftar isi", "revision history", "sequence diagram", "sequence flow", "desain front end", "table of contents"];

/// Read the body facts of a storage page. shortcut: regex scanning, not a XML parser.
pub fn analyze_body(storage: &str) -> BodyInfo {
    let re = |p: &str| regex::Regex::new(p).unwrap();
    let clean = |s: &str| re(r"<[^>]*>").replace_all(s, " ").replace("&nbsp;", " ").replace("&amp;", "&").split_whitespace().collect::<Vec<_>>().join(" ");
    let headings: Vec<String> = re(r"(?s)<h[1-6][^>]*>(.*?)</h[1-6]>").captures_iter(storage).map(|c| clean(&c[1])).filter(|h| !h.is_empty()).collect();
    // text outside headings, macro parameters and the macros that only list (contents, children)
    let body = re(r"(?s)<h[1-6][^>]*>.*?</h[1-6]>").replace_all(storage, " ");
    let body = re(r"(?s)<ac:parameter[^>]*>.*?</ac:parameter>").replace_all(&body, " ");
    let text_chars = clean(&body).chars().count();
    BodyInfo {
        headings: headings.into_iter().filter(|h| { let l = h.to_lowercase(); let l = l.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' '); !BOILERPLATE_HEADINGS.contains(&l) }).collect(),
        text_chars,
        images: storage.matches("<ac:image").count(),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRoot {
    pub role: Role,
    pub page_id: String,
    pub title: String,
    pub version: Option<String>,
    pub child_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceFailure {
    pub role: Role,
    pub input: String,
    pub reason: FailReason,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourcesReport {
    pub roots: Vec<SourceRoot>,
    /// Every page that was read (roots and children): the only sources a draft may use.
    pub pages: Vec<SourcePage>,
    pub failures: Vec<SourceFailure>,
    pub notes: Vec<String>,
    /// BRD children found by the light check (id, title). Read only when asked.
    pub brd_children: Vec<(String, String)>,
    pub brd_children_read: bool,
}

impl SourcesReport {
    pub fn page_ids(&self) -> std::collections::HashSet<String> {
        self.pages.iter().map(|p| p.page_id.clone()).collect()
    }
    /// Why nothing could be read, for the refusal message.
    pub fn refusal(&self) -> String {
        let why: Vec<String> = self.failures.iter().map(|f| format!("{}: {}", f.role.label(), f.message)).collect();
        format!("Tidak ada page sumber yang bisa dibaca. {}", why.join(" | "))
    }
}

pub struct IndexTarget<'a> {
    pub rag: &'a RagService,
    pub client: &'a OllamaClient,
    pub project_id: &'a str,
    pub embedding_model: &'a str,
    pub confluence_base_url: &'a str,
}

fn version_of(p: &Value) -> Option<String> {
    p["version"]["number"].as_u64().map(|n| n.to_string())
}

fn as_str(p: &Value, k: &str) -> String {
    p[k].as_str().unwrap_or("").to_string()
}

async fn index_one(t: &IndexTarget<'_>, role: Role, page: &Value, is_root: bool) -> SourcePage {
    let page_id = as_str(page, "id");
    let title = as_str(page, "title");
    let version = version_of(page);
    let url = format!("{}/pages/viewpage.action?pageId={}", t.confluence_base_url.trim_end_matches('/'), page_id);
    let space = page["space"]["key"].as_str().unwrap_or("");
    let storage = page["body"]["storage"]["value"].as_str().unwrap_or("");
    let cp = ConfluencePage {
        project_id: t.project_id,
        embedding_model: t.embedding_model,
        page_id: &page_id,
        title: &title,
        url: &url,
        space_key: space,
        storage_html: storage,
        document_type: role.document_type(),
        version: version.as_deref(),
    };
    let (index_status, index_note) = if is_current(t.rag, &cp) {
        (IndexStatus::Indexed, Some("versi tidak berubah, tidak diindeks ulang".to_string()))
    } else {
        match index_confluence_page(t.rag, t.client, &cp).await {
            Ok(PageOutcome::Indexed { .. }) => (IndexStatus::Indexed, None),
            Ok(PageOutcome::Skipped) => (IndexStatus::NotIndexed, Some("teks halaman terlalu pendek untuk diindeks".to_string())),
            Err(e) => (IndexStatus::Failed, Some(e.to_string())),
        }
    };
    SourcePage { role, page_id, title, version, url, is_root, space_key: space.to_string(), depth: 0, position: 0, index_status, index_note, body: analyze_body(storage) }
}

/// Levels between `page` and the root `root_id`, from Confluence `ancestors` (1 when unknown).
fn depth_below(page: &Value, root_id: &str) -> usize {
    match page["ancestors"].as_array() {
        Some(a) => match a.iter().position(|x| x["id"].as_str() == Some(root_id)) {
            Some(i) => a.len() - i,
            None => 1,
        },
        None => 1,
    }
}

/// A page used for a TMP Test Basis link.
#[derive(Debug, Clone, PartialEq)]
pub struct TestBasisPage {
    pub page_id: String,
    pub title: String,
    pub space_key: String,
    pub url: String,
    pub version: Option<String>,
    /// Shown in the context preview.
    pub note: String,
}

fn tb(p: &SourcePage, note: String) -> TestBasisPage {
    TestBasisPage { page_id: p.page_id.clone(), title: p.title.clone(), space_key: p.space_key.clone(), url: p.url.clone(), version: p.version.clone(), note }
}

/// User rule for TMP Test Basis. Requirement = the BRD page the user entered. System Design = the
/// child page of the Pengembang page whose title contains "System Design" (case-insensitive;
/// shallowest first, then by position), else the Pengembang page itself. `None` = page not read.
pub fn test_basis_pages(r: &SourcesReport) -> (Option<TestBasisPage>, Option<TestBasisPage>) {
    let brd = r.pages.iter().find(|p| p.role == Role::Brd && p.is_root).map(|p| tb(p, format!("Requirement: {} (page BRD)", p.title)));
    let child = r
        .pages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.role == Role::Pengembang && !p.is_root && p.title.to_lowercase().contains("system design"))
        .min_by_key(|(i, p)| (p.depth, p.position, *i))
        .map(|(_, p)| tb(p, format!("System Design: {} (child page)", p.title)));
    let design = child.or_else(|| {
        r.pages
            .iter()
            .find(|p| p.role == Role::Pengembang && p.is_root)
            .map(|p| tb(p, format!("System Design: {} (page Pengembang, tidak ada child System Design)", p.title)))
    });
    (brd, design)
}

/// A feature found by reading the body of a Pengembang page (Generate In Scope).
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeFeature {
    pub name: String,
    /// The body headings that show what the page designs (at most 3).
    pub parts: Vec<String>,
    pub page_id: String,
    pub title: String,
    pub url: String,
    pub version: Option<String>,
}

/// Titles of pages that are not a feature: the System Design page itself, the RTM, the NFR page, revision pages.
fn is_support_page(title: &str) -> bool {
    let t = title.to_lowercase();
    ["system design", "traceability", "non-functional", "non functional", "nfr", "revision"].iter().any(|k| t.contains(k))
}

/// "CR260403_Functional Requirement Design - Update Parameter Dedup LOS" -> "Update Parameter Dedup LOS".
fn feature_name(title: &str) -> String {
    let t = title.rsplit(" - ").next().unwrap_or(title).trim();
    t.trim_start_matches('#').trim_start_matches(|c: char| c.is_ascii_digit()).trim().to_string()
}

/// In Scope from the pages below the Pengembang page (the System Design pages): a page is a feature only
/// when its BODY holds design content (its own headings, text or images). An empty page, a page that only
/// lists its children, the RTM and the NFR page are not features. The title only names the feature.
pub fn scope_features(r: &SourcesReport) -> Vec<ScopeFeature> {
    r.pages
        .iter()
        .filter(|p| p.role == Role::Pengembang && !p.is_root && !is_support_page(&p.title))
        .filter(|p| p.body.text_chars >= 20 || p.body.images > 0 || !p.body.headings.is_empty())
        .map(|p| {
            let name = feature_name(&p.title);
            let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<std::collections::HashSet<_>>();
            let nw = words(&name);
            // a heading that only repeats the feature name adds nothing
            let parts = p.body.headings.iter().filter(|h| !words(h).is_subset(&nw)).take(3).cloned().collect();
            (name, parts, p)
        })
        .map(|(name, parts, p)| ScopeFeature { name, parts, page_id: p.page_id.clone(), title: p.title.clone(), url: p.url.clone(), version: p.version.clone() })
        .filter(|f| !f.name.is_empty())
        .collect()
}
/// User rule for the TMP Checklist table (as the gold TMP pages): Perencanaan = the BRD page the
/// user entered, Pengembangan = the Pengembang page the user entered. `None` = page not read.
pub fn checklist_pages(r: &SourcesReport) -> (Option<TestBasisPage>, Option<TestBasisPage>) {
    let root = |role: Role| r.pages.iter().find(|p| p.role == role && p.is_root).map(|p| tb(p, format!("{}: {}", role.label(), p.title)));
    (root(Role::Brd), root(Role::Pengembang))
}

/// Read both pages (and children as described in the module doc), index what changed.
pub async fn prepare_sources<S: PageSource>(src: &S, t: &IndexTarget<'_>, sel: &SourceSelection) -> SourcesReport {
    let mut r = SourcesReport::default();
    for (role, raw) in [(Role::Brd, sel.brd_page_id.as_str()), (Role::Pengembang, sel.pengembang_page_id.as_str())] {
        let fail = |r: &mut SourcesReport, reason: FailReason, msg: String| {
            r.failures.push(SourceFailure { role, input: raw.trim().to_string(), reason, message: format!("{} ({msg})", reason.text()) });
        };
        let id = match parse_page_input(raw) {
            Ok(PageInput::Id(id)) => id,
            Ok(PageInput::ShortLink(url)) => match src.resolve_short(&url).await {
                Ok(id) if !id.trim().is_empty() => id,
                _ => {
                    fail(&mut r, FailReason::Invalid, "link pendek tidak bisa diurai; isi page ID".into());
                    continue;
                }
            },
            Err(m) => {
                fail(&mut r, FailReason::Invalid, m);
                continue;
            }
        };
        if r.pages.iter().any(|p| p.page_id == id) {
            r.notes.push(format!("{}: page {id} sudah dipakai oleh sumber lain, dilewati.", role.label()));
            continue;
        }
        let root = match src.page(&id).await {
            Ok(p) => p,
            Err(e) => {
                fail(&mut r, classify_error(&e), e);
                continue;
            }
        };

        // Which pages besides the root are read.
        let mut tree: Vec<Value> = Vec::new();
        match role {
            Role::Pengembang => match src.tree(&id).await {
                Ok(v) => tree = v,
                Err(e) => r.notes.push(format!("Pengembang: child page tidak terbaca, {} ({e}).", classify_error(&e).text())),
            },
            Role::Brd => {
                match src.child_titles(&id).await {
                    Ok(kids) if kids.is_empty() => r.notes.push("BRD: tidak ada child page".into()),
                    Ok(kids) => {
                        if sel.include_brd_children {
                            r.brd_children_read = true;
                        } else {
                            let titles: Vec<&str> = kids.iter().map(|k| k.1.as_str()).collect();
                            r.notes.push(format!("BRD punya {} child page, tidak dibaca: {}", kids.len(), titles.join(", ")));
                        }
                        r.brd_children = kids;
                    }
                    Err(e) => r.notes.push(format!("Pengecekan child page BRD gagal, {} ({e}). Hanya page BRD yang dibaca.", classify_error(&e).text())),
                }
                if r.brd_children_read {
                    match src.tree(&id).await {
                        Ok(v) => tree = v,
                        Err(e) => {
                            r.brd_children_read = false;
                            r.notes.push(format!("BRD: child page tidak terbaca, {} ({e}).", classify_error(&e).text()));
                        }
                    }
                }
            }
        }

        let children: Vec<&Value> = tree.iter().filter(|p| as_str(p, "id") != id).collect();
        if children.len() + 1 > MAX_PAGES_PER_ROOT {
            r.notes.push(format!("{}: hanya {MAX_PAGES_PER_ROOT} page pertama yang dibaca.", role.label()));
        }
        r.roots.push(SourceRoot { role, page_id: id.clone(), title: as_str(&root, "title"), version: version_of(&root), child_count: children.len() });
        let root_page = index_one(t, role, &root, true).await;
        r.pages.push(root_page);
        for (n, c) in children.into_iter().take(MAX_PAGES_PER_ROOT - 1).enumerate() {
            if r.pages.iter().any(|p| p.page_id == as_str(c, "id")) {
                continue;
            }
            let mut p = index_one(t, role, c, false).await;
            p.depth = depth_below(c, &id);
            p.position = c["extensions"]["position"].as_i64().unwrap_or(n as i64);
            r.pages.push(p);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::draft_generator::{draft_field, DraftContext, FieldInput, FieldStatus};
    use crate::models::template::ContentClass;
    use crate::services::context_retrieval::restrict_to_pages;
    use crate::services::ollama::embed_tests::{batch_handler, mock_ollama};
    use crate::services::rag::{VectorChunk, RAG_EMBEDDING_MODEL};
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Mock {
        pages: HashMap<String, Value>,
        trees: HashMap<String, Vec<Value>>,
        kids: HashMap<String, Vec<(String, String)>>,
        page_err: HashMap<String, String>,
        kids_err: HashMap<String, String>,
        short: HashMap<String, String>,
        calls: Mutex<Vec<String>>,
    }

    impl Mock {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl PageSource for Mock {
        async fn resolve_short(&self, url: &str) -> Result<String, String> {
            self.short.get(url).cloned().ok_or_else(|| "Unsupported Confluence URL".to_string())
        }
        async fn page(&self, id: &str) -> Result<Value, String> {
            self.calls.lock().unwrap().push(format!("page:{id}"));
            if let Some(e) = self.page_err.get(id) {
                return Err(e.clone());
            }
            self.pages.get(id).cloned().ok_or_else(|| "HTTP 404 Not Found".to_string())
        }
        async fn tree(&self, id: &str) -> Result<Vec<Value>, String> {
            self.calls.lock().unwrap().push(format!("tree:{id}"));
            Ok(self.trees.get(id).cloned().unwrap_or_default())
        }
        async fn child_titles(&self, id: &str) -> Result<Vec<(String, String)>, String> {
            self.calls.lock().unwrap().push(format!("kids:{id}"));
            if let Some(e) = self.kids_err.get(id) {
                return Err(e.clone());
            }
            Ok(self.kids.get(id).cloned().unwrap_or_default())
        }
    }

    fn page(id: &str, title: &str, version: u64, body: &str) -> Value {
        json!({"id": id, "title": title, "version": {"number": version}, "space": {"key": "SP"}, "body": {"storage": {"value": body}}})
    }
    const RISK: &str = "<h1>Risk</h1><h2>Product Risk</h2><p>Data URL referral dapat tidak akurat karena database.</p>";

    fn store() -> (RagService, std::path::PathBuf) {
        let p = std::env::temp_dir().join(format!("qab_src_{}", uuid::Uuid::new_v4()));
        (RagService::open(p.clone()), p)
    }

    async fn run(mock: &Mock, rag: &RagService, sel: &SourceSelection, project: &str) -> SourcesReport {
        let (endpoint, _seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, RAG_EMBEDDING_MODEL);
        let t = IndexTarget { rag, client: &client, project_id: project, embedding_model: RAG_EMBEDDING_MODEL, confluence_base_url: "https://c.example" };
        prepare_sources(mock, &t, sel).await
    }

    fn sel(dev: &str, brd: &str, kids: bool) -> SourceSelection {
        SourceSelection { pengembang_page_id: dev.into(), brd_page_id: brd.into(), include_brd_children: kids }
    }

    /// BRD 200 (no children) + developer 100 with one child 101.
    fn two_pages() -> Mock {
        let mut m = Mock::default();
        m.pages.insert("100".into(), page("100", "DSN Proyek", 3, RISK));
        m.trees.insert("100".into(), vec![page("100", "DSN Proyek", 3, RISK), page("101", "DSN Detail", 1, RISK)]);
        m.pages.insert("200".into(), page("200", "BRD Proyek", 7, RISK));
        m
    }

    #[test]
    fn parses_ids_and_urls_and_rejects_bad_input() {
        let id = |s: &str| parse_page_input(s);
        assert_eq!(id("  12345 "), Ok(PageInput::Id("12345".into())));
        assert_eq!(id("https://c.example/pages/viewpage.action?pageId=987&x=1"), Ok(PageInput::Id("987".into())));
        assert_eq!(id("https://c.example/spaces/CDA/pages/555/Judul+Halaman"), Ok(PageInput::Id("555".into())));
        assert_eq!(id("https://c.example/x/AbCd"), Ok(PageInput::ShortLink("https://c.example/x/AbCd".into())));
        for bad in ["", "   ", "12a4", "12 34", "abc", "-5", "https://c.example/display/CDA/Judul", "https://c.example/pages/viewpage.action?pageId=", "pageId=123"] {
            assert!(id(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn errors_are_classified() {
        assert_eq!(classify_error("HTTP 404 Not Found: x"), FailReason::NotFound);
        assert_eq!(classify_error("HTTP 403 Forbidden"), FailReason::NoPermission);
        assert_eq!(classify_error("HTTP 401 Unauthorized"), FailReason::NoPermission);
        assert_eq!(classify_error("error sending request: connection refused"), FailReason::Unreachable);
    }

    #[tokio::test]
    async fn both_pages_are_read_indexed_and_used_with_refs_to_them() {
        let (rag, path) = store();
        let m = two_pages();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert!(rep.failures.is_empty(), "{:?}", rep.failures);
        let ids: Vec<_> = rep.pages.iter().map(|p| (p.page_id.as_str(), p.role)).collect();
        assert_eq!(ids, vec![("200", Role::Brd), ("100", Role::Pengembang), ("101", Role::Pengembang)]);
        let dev_root = rep.roots.iter().find(|r| r.role == Role::Pengembang).unwrap();
        assert_eq!((dev_root.child_count, dev_root.version.as_deref()), (1, Some("3")));
        assert!(rep.pages.iter().all(|p| p.index_status == IndexStatus::Indexed));
        // chunks carry project, role type, version and section
        let c = rag.chunks_by_source_id("confluence", "200");
        assert!(!c.is_empty());
        assert!(c.iter().all(|c| c.project_id.as_deref() == Some("PRJ")
            && c.document_type.as_deref() == Some("brd")
            && c.version.as_deref() == Some("7")
            && c.section.is_some()));
        assert_eq!(rag.chunks_by_source_id("confluence", "101")[0].document_type.as_deref(), Some("pengembang"));

        // draft: the BRD ranks first and the reference points at the page
        let chunks = rag.project_chunks("PRJ");
        let excluded = restrict_to_pages(&chunks, &rep.page_ids(), &[]);
        let ctx = DraftContext { rag: &rag, project_id: "PRJ", embedding_model: RAG_EMBEDDING_MODEL, top_k: 5, min_similarity: 0.0, allow_draft: false, document_type: None, excluded_sources: &excluded };
        let f = FieldInput { key: "k".into(), section_path: vec!["Product Risk".into()], label: None, class: ContentClass::EmptyField, existing: String::new() };
        let q = Ok(rag.chunks_by_source_id("confluence", "200")[0].embedding.clone());
        let d = draft_field(&ctx, &f, q, None);
        assert_eq!(d.status, FieldStatus::Filled);
        assert_eq!(d.sources[0].source_document_id, "200");
        assert_eq!(d.sources[0].source_version.as_deref(), Some("7"));
        assert_eq!(d.sources[0].source_title, "BRD Proyek");
        assert!(d.sources[0].source_section.is_some());
        assert!(d.sources[0].source_url.as_deref().unwrap().ends_with("pageId=200"));
        assert!(d.sources.iter().all(|s| ["200", "100", "101"].contains(&s.source_document_id.as_str())));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn chunks_of_other_pages_and_other_projects_are_never_used() {
        let (rag, path) = store();
        let m = two_pages();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        let q = rag.chunks_by_source_id("confluence", "200")[0].embedding.clone();
        let stray = |id: &str, source_id: &str, project: &str| VectorChunk {
            id: id.into(),
            source: "confluence".into(),
            source_id: source_id.into(),
            source_title: "Stray".into(),
            content: "stray".into(),
            embedding: q.clone(),
            project_id: Some(project.into()),
            embedding_model: Some(RAG_EMBEDDING_MODEL.into()),
            document_type: Some("requirement".into()),
            ..Default::default()
        };
        rag.upsert_chunk(stray("s1", "999", "PRJ")).unwrap(); // same project, page not chosen
        rag.upsert_chunk(stray("s2", "200", "OTHER")).unwrap(); // other project, even same page id
        let excluded = restrict_to_pages(&rag.project_chunks("PRJ"), &rep.page_ids(), &[]);
        let ctx = DraftContext { rag: &rag, project_id: "PRJ", embedding_model: RAG_EMBEDDING_MODEL, top_k: 20, min_similarity: 0.0, allow_draft: true, document_type: None, excluded_sources: &excluded };
        let f = FieldInput { key: "k".into(), section_path: vec!["Product Risk".into()], label: None, class: ContentClass::EmptyField, existing: String::new() };
        let d = draft_field(&ctx, &f, Ok(q), None);
        assert_eq!(d.status, FieldStatus::Filled);
        assert!(d.sources.iter().all(|s| s.source_document_id != "999" && s.chunk_id.as_deref() != Some("s2")));
        assert!(!d.proposed.unwrap().contains("stray"));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn one_unreadable_page_gives_a_partial_result_with_a_reason() {
        let (rag, path) = store();
        let mut m = two_pages();
        m.page_err.insert("200".into(), "HTTP 403 Forbidden".into());
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert_eq!(rep.pages.iter().filter(|p| p.role == Role::Pengembang).count(), 2);
        assert_eq!(rep.failures.len(), 1);
        assert_eq!((rep.failures[0].role, rep.failures[0].reason), (Role::Brd, FailReason::NoPermission));
        // unknown page -> not found; transport failure -> unreachable
        let rep = run(&m, &rag, &sel("100", "404", false), "PRJ").await;
        assert_eq!(rep.failures[0].reason, FailReason::NotFound);
        m.page_err.insert("200".into(), "error sending request".into());
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert_eq!(rep.failures[0].reason, FailReason::Unreachable);
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn both_unreadable_leaves_no_pages_and_a_refusal_message() {
        let (rag, path) = store();
        let m = Mock::default();
        let rep = run(&m, &rag, &sel("1", "abc", false), "PRJ").await;
        assert!(rep.pages.is_empty());
        assert_eq!(rep.failures.len(), 2);
        let msg = rep.refusal();
        assert!(msg.contains("BRD") && msg.contains("Pengembang") && msg.contains("tidak ditemukan"), "{msg}");
        // blank input is a failure too, never a silent skip
        let rep = run(&m, &rag, &sel(" ", "", false), "PRJ").await;
        assert!(rep.pages.is_empty() && rep.failures.iter().all(|f| f.reason == FailReason::Invalid));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn an_unchanged_version_is_not_reindexed_a_new_one_is() {
        let (rag, path) = store();
        let mut m = two_pages();
        let (endpoint, seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, RAG_EMBEDDING_MODEL);
        let t = IndexTarget { rag: &rag, client: &client, project_id: "PRJ", embedding_model: RAG_EMBEDDING_MODEL, confluence_base_url: "https://c.example" };
        prepare_sources(&m, &t, &sel("100", "200", false)).await;
        let first = seen.lock().unwrap().len();
        assert_eq!(first, 3, "one embed request per page");
        let again = prepare_sources(&m, &t, &sel("100", "200", false)).await;
        assert_eq!(seen.lock().unwrap().len(), first, "same versions: no embedding call");
        assert!(again.pages.iter().all(|p| p.index_status == IndexStatus::Indexed && p.index_note.is_some()));
        // BRD gets version 8 -> only that page is embedded again
        m.pages.insert("200".into(), page("200", "BRD Proyek", 8, RISK));
        prepare_sources(&m, &t, &sel("100", "200", false)).await;
        assert_eq!(seen.lock().unwrap().len(), first + 1);
        assert_eq!(rag.chunks_by_source_id("confluence", "200")[0].version.as_deref(), Some("8"));
        // another project does not count as current
        let t2 = IndexTarget { project_id: "OTHER", ..t };
        prepare_sources(&m, &t2, &sel("100", "200", false)).await;
        assert_eq!(seen.lock().unwrap().len(), first + 1 + 3);
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn short_links_resolve_or_ask_for_the_page_id() {
        let (rag, path) = store();
        let mut m = two_pages();
        m.short.insert("https://c.example/x/AbCd".into(), "200".into());
        let rep = run(&m, &rag, &sel("100", "https://c.example/x/AbCd", false), "PRJ").await;
        assert!(rep.pages.iter().any(|p| p.page_id == "200"));
        let rep = run(&m, &rag, &sel("100", "https://c.example/x/Zzzz", false), "PRJ").await;
        assert_eq!(rep.failures.len(), 1);
        assert!(rep.failures[0].message.contains("isi page ID"), "{}", rep.failures[0].message);
        assert_eq!(rep.pages.iter().filter(|p| p.role == Role::Pengembang).count(), 2); // other page still works
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn brd_without_children_is_checked_and_says_so() {
        let (rag, path) = store();
        let m = two_pages();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert!(rep.notes.contains(&"BRD: tidak ada child page".to_string()), "{:?}", rep.notes);
        assert!(rep.brd_children.is_empty() && !rep.brd_children_read);
        assert!(m.calls().contains(&"kids:200".to_string()));
        assert!(!m.calls().contains(&"tree:200".to_string()), "no body fetch for the BRD");
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    fn with_brd_children() -> Mock {
        let mut m = two_pages();
        m.kids.insert("200".into(), vec![("201".into(), "BRD Lampiran A".into()), ("202".into(), "BRD Lampiran B".into())]);
        m.trees.insert("200".into(), vec![page("200", "BRD Proyek", 7, RISK), page("201", "BRD Lampiran A", 1, RISK), page("202", "BRD Lampiran B", 2, RISK)]);
        m
    }

    #[tokio::test]
    async fn brd_children_are_listed_but_not_read_by_default() {
        let (rag, path) = store();
        let m = with_brd_children();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert!(rep.pages.iter().all(|p| p.page_id != "201" && p.page_id != "202"));
        assert_eq!(rep.brd_children.len(), 2);
        assert!(!rep.brd_children_read);
        let note = rep.notes.iter().find(|n| n.starts_with("BRD punya")).expect("note");
        assert!(note.contains("2 child page, tidak dibaca") && note.contains("BRD Lampiran A") && note.contains("BRD Lampiran B"), "{note}");
        assert!(!m.calls().contains(&"tree:200".to_string()));
        assert!(rag.chunks_by_source_id("confluence", "201").is_empty());
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn ticking_the_box_reads_and_indexes_the_brd_children() {
        let (rag, path) = store();
        let m = with_brd_children();
        let rep = run(&m, &rag, &sel("100", "200", true), "PRJ").await;
        let brd: Vec<_> = rep.pages.iter().filter(|p| p.role == Role::Brd).map(|p| p.page_id.as_str()).collect();
        assert_eq!(brd, vec!["200", "201", "202"]);
        assert!(rep.brd_children_read);
        assert_eq!(rep.roots.iter().find(|r| r.role == Role::Brd).unwrap().child_count, 2);
        assert_eq!(rag.chunks_by_source_id("confluence", "201")[0].document_type.as_deref(), Some("brd"));
        // ticking it for a BRD without children changes nothing
        let m2 = two_pages();
        let rep = run(&m2, &rag, &sel("100", "200", true), "PRJ").await;
        assert_eq!(rep.pages.iter().filter(|p| p.role == Role::Brd).count(), 1);
        assert!(!m2.calls().contains(&"tree:200".to_string()));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn a_failing_child_check_is_a_note_and_never_blocks() {
        let (rag, path) = store();
        let mut m = with_brd_children();
        m.kids_err.insert("200".into(), "HTTP 403 Forbidden".into());
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert!(rep.pages.iter().any(|p| p.page_id == "200") && rep.pages.iter().any(|p| p.page_id == "100"));
        assert!(rep.failures.is_empty());
        let note = rep.notes.iter().find(|n| n.starts_with("Pengecekan child page BRD gagal")).expect("note");
        assert!(note.contains("tidak ada izin"), "{note}");
        assert!(rep.pages.iter().all(|p| p.page_id != "201"));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    #[tokio::test]
    async fn developer_children_are_always_read() {
        let (rag, path) = store();
        let m = two_pages();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        assert!(rep.pages.iter().any(|p| p.page_id == "101" && !p.is_root));
        assert!(!m.calls().contains(&"kids:100".to_string()));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    fn page_in(id: &str, title: &str, ancestors: &[&str], pos: i64) -> Value {
        let a: Vec<Value> = ancestors.iter().map(|x| json!({"id": x})).collect();
        json!({"id": id, "title": title, "version": {"number": 1}, "space": {"key": "SKU"}, "ancestors": a, "extensions": {"position": pos}, "body": {"storage": {"value": RISK}}})
    }

    async fn design_for(tree: Vec<Value>) -> Option<TestBasisPage> {
        let mut m = Mock::default();
        m.pages.insert("100".into(), page_in("100", "CR1_Pengembangan X", &[], 0));
        m.trees.insert("100".into(), tree);
        m.pages.insert("200".into(), page("200", "BRD X", 7, RISK));
        let (rag, path) = store();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        let (brd, design) = test_basis_pages(&rep);
        assert_eq!(brd.map(|b| b.page_id).as_deref(), Some("200"));
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
        design
    }

    #[tokio::test]
    async fn system_design_is_the_child_page_shallowest_first_else_the_pengembang_page() {
        // direct child
        let d = design_for(vec![page_in("101", "CR1_FRD", &["100"], 0), page_in("102", "CR1_System Design", &["100"], 1)]).await.unwrap();
        assert_eq!((d.page_id.as_str(), d.space_key.as_str()), ("102", "SKU"));
        assert!(d.note.contains("(child page)"));
        // nested only: found; shallowest wins over position; ties by position
        let d = design_for(vec![
            page_in("101", "CR1_FRD", &["100"], 0),
            page_in("111", "Detail system design", &["100", "101"], 0),
        ])
        .await
        .unwrap();
        assert_eq!(d.page_id, "111");
        let d = design_for(vec![
            page_in("111", "Old SYSTEM DESIGN", &["100", "101"], 0),
            page_in("103", "B System Design", &["100"], 5),
            page_in("104", "A System Design", &["100"], 2),
        ])
        .await
        .unwrap();
        assert_eq!(d.page_id, "104");
        // no child: the Pengembang page itself
        let d = design_for(vec![page_in("101", "CR1_FRD", &["100"], 0)]).await.unwrap();
        assert_eq!(d.page_id, "100");
        assert!(d.note.contains("tidak ada child System Design"));
    }

    #[tokio::test]
    async fn unreadable_pages_give_no_test_basis_page() {
        let mut m = Mock::default();
        m.pages.insert("100".into(), page_in("100", "CR1_Pengembangan X", &[], 0));
        m.page_err.insert("200".into(), "HTTP 404 Not Found".into());
        let (rag, path) = store();
        let rep = run(&m, &rag, &sel("100", "200", false), "PRJ").await;
        let (brd, design) = test_basis_pages(&rep);
        assert!(brd.is_none() && design.is_some());
        drop(rag);
        let _ = std::fs::remove_dir_all(path);
    }

    fn sp(id: &str, title: &str, is_root: bool, storage: &str) -> SourcePage {
        SourcePage { role: Role::Pengembang, page_id: id.into(), title: title.into(), version: None, url: format!("https://c/p/{id}"), is_root, space_key: "SKU".into(), depth: 1, position: 0, index_status: IndexStatus::Indexed, index_note: None, body: analyze_body(storage) }
    }

    #[test]
    fn a_page_is_a_scope_feature_only_when_its_body_holds_design_content() {
        const FRD: &str = "<ac:structured-macro ac:name=\"toc\"><ac:parameter ac:name=\"maxLevel\">6</ac:parameter></ac:structured-macro><h1>DAFTAR ISI</h1><h1>1. Desain Front End</h1><h2>Tambah Parameter Automasi</h2><p><ac:image><ri:attachment ri:filename=\"a.png\" /></ac:image></p><h1>2. Sequence Diagram</h1><h1>3. Revision History</h1>";
        let info = analyze_body(FRD);
        assert_eq!((info.headings.clone(), info.images, info.text_chars), (vec!["Tambah Parameter Automasi".to_string()], 1, 0));
        let r = SourcesReport {
            pages: vec![
                sp("1", "CR1_System Design", true, "<p><ac:structured-macro ac:name=\"children\" ac:schema-version=\"2\" /></p>"),
                sp("2", "CR1_Functional Requirement Design - #1 Update Parameter Dedup LOS", false, FRD),
                sp("3", "CR1_Functional Requirement Design - Halaman Kosong", false, ""),
                sp("4", "CR1_Functional Requirement Design - Hanya Daftar Anak", false, "<p><ac:structured-macro ac:name=\"children\" ac:schema-version=\"2\" /></p><h1>DAFTAR ISI</h1>"),
                sp("5", "CR1_Requirement Traceability Matrix (RTM)", false, "<h1>1. Requirement Traceability Matrix (RTM)</h1><table><tr><td>Isi tabel RTM yang panjang</td></tr></table>"),
                sp("6", "CR1_Functional Requirement Design - Fitur Dengan Teks", false, "<p>Fitur ini mengubah alur persetujuan kartu kredit.</p>"),
                sp("7", "CR1_Non-Functional Requirement Design - X", false, "<h1>1. Security</h1><p>Teks panjang tentang keamanan aplikasi.</p>"),
            ],
            ..Default::default()
        };
        let f = scope_features(&r);
        assert_eq!(f.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["Update Parameter Dedup LOS", "Fitur Dengan Teks"]);
        assert_eq!(f[0].parts, vec!["Tambah Parameter Automasi"]);
        assert_eq!((f[0].page_id.as_str(), f[0].url.as_str()), ("2", "https://c/p/2"));
        // no pages at all: no features
        assert!(scope_features(&SourcesReport::default()).is_empty());
    }}
