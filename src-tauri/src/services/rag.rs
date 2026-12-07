//! RAG (Retrieval-Augmented Generation) service — sled-backed vector store with
//! cosine-similarity search. Ports `rag-service.ts`. Chunks Confluence pages,
//! Jira issues, and (scoped) Bitbucket PR source code, embeds them via Ollama,
//! and retrieves the most similar chunks for a query.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::models::rag::{CodeChunkMeta, RagSearchResult, RagStats};
use crate::services::error::{Result, ServiceError};

/// v2: `VectorChunk` gained project / embedding-model / document metadata
/// (all optional, so v1 chunks still deserialize).
const STORE_VERSION: u32 = 2;
/// Model name used only by tests (it has a task prefix); production reads the embedding model from Settings.
#[cfg(test)]
pub const RAG_EMBEDDING_MODEL: &str = "embeddinggemma";

/// What a text is being embedded for. Some models need a task prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedTask {
    /// A search query.
    Query,
    /// A passage that will be stored and searched.
    Document,
    /// Symmetric comparison (duplicate detection, classification).
    Similarity,
}

/// Prepend the model's official task prefix to `text` (EmbeddingGemma and Nomic
/// require it; other models are used as-is).
pub fn embedding_prompt(model: &str, task: EmbedTask, text: &str) -> String {
    let base = model.split(':').next().unwrap_or(model);
    let prefix = match (base, task) {
        ("embeddinggemma", EmbedTask::Query) => "task: search result | query: ",
        ("embeddinggemma", EmbedTask::Document) => "title: none | text: ",
        ("embeddinggemma", EmbedTask::Similarity) => "task: sentence similarity | query: ",
        ("nomic-embed-text", EmbedTask::Query) => "search_query: ",
        ("nomic-embed-text", EmbedTask::Document) => "search_document: ",
        ("nomic-embed-text", EmbedTask::Similarity) => "clustering: ",
        _ => "",
    };
    format!("{prefix}{text}")
}

fn base_model_name(name: &str) -> &str {
    name.strip_suffix(":latest").unwrap_or(name)
}

/// Ollama treats a name without a tag as :latest: x and x:latest are the same model.
pub fn same_model(a: &str, b: &str) -> bool {
    base_model_name(a.trim()) == base_model_name(b.trim())
}

/// Choose the embedding model to use: `primary` if installed, else `fallback` if
/// installed. `None` when neither is installed (FRD FR-027).
pub fn pick_embedding_model(primary: &str, fallback: &str, installed: &[String]) -> Option<String> {
    [primary, fallback]
        .into_iter()
        .filter(|m| !m.trim().is_empty())
        .find(|m| installed.iter().any(|i| same_model(i, m)))
        .map(str::to_string)
}

/// Reject an Ollama endpoint that is not loopback unless an Admin allowed it
/// (FRD FR-027, BRD BR-031). Document text must not leave the device.
pub fn ensure_local_endpoint(endpoint: &str, allow_remote: bool) -> Result<()> {
    if allow_remote {
        return Ok(());
    }
    let raw = endpoint.trim();
    let with_scheme = if raw.contains("://") { raw.to_string() } else { format!("http://{raw}") };
    let host = reqwest::Url::parse(&with_scheme)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase()));
    match host.as_deref() {
        Some("127.0.0.1") | Some("::1") | Some("localhost") => Ok(()),
        _ => Err(ServiceError::Config(format!(
            "Ollama endpoint '{endpoint}' bukan alamat lokal (127.0.0.1). Endpoint non-lokal ditolak."
        ))),
    }
}

const MAX_CHUNK_SIZE: usize = 800;
const CHUNK_OVERLAP: usize = 100;

/// Bitbucket code chunks expire after this long since their last use (sliding
/// TTL), so stale PR code is cleaned up automatically.
pub const BITBUCKET_TTL_SECS: u64 = 30 * 60;
/// Line-based chunk size used when indexing Bitbucket source files.
pub const CODE_CHUNK_LINES: usize = 80;
/// Overlap between neighbouring line-based code chunks.
pub const CODE_CHUNK_OVERLAP: usize = 20;

/// A single embedded text chunk.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorChunk {
    pub id: String,
    /// "confluence" | "jira" | "bitbucket"
    pub source: String,
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_id: Option<String>,
    pub source_title: String,
    pub source_url: String,
    pub content: String,
    pub embedding: Vec<f64>,
    pub indexed_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeChunkMeta>,
    /// RFC3339 instant after which the chunk may be pruned (Bitbucket TTL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// RFC3339 instant of the last retrieval (used for the sliding TTL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
    /// Project the chunk belongs to. Required for project-scoped retrieval
    /// (`search_scoped`); `None` on legacy chunks, which are never returned by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Embedding model that produced `embedding`. Vectors from different models
    /// are not comparable even when their dimensions match (e.g. `nomic-embed-text`
    /// and `embeddinggemma` are both 768-d). `None` on legacy chunks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

/// Mandatory scope for [`RagService::search_scoped`]. Metadata is filtered first,
/// similarity is only computed on the chunks that pass.
#[derive(Debug, Clone, Default)]
pub struct ScopedQuery<'a> {
    /// Active project. Must be non-empty.
    pub project_id: &'a str,
    /// Model that produced the query embedding. Must be non-empty; chunks from any
    /// other model (or of unknown model) are skipped.
    pub embedding_model: &'a str,
    pub source: Option<&'a str>,
    pub document_type: Option<&'a str>,
    /// Chunks scoring below this are dropped (abstention threshold).
    pub min_similarity: Option<f64>,
}

/// A chunk together with its similarity to the query.
#[derive(Debug, Clone)]
pub struct ScoredChunk {
    pub score: f64,
    pub chunk: VectorChunk,
}

/// Persisted vector store metadata (sled stores the chunks as individual keys).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoreMeta {
    version: u32,
    last_confluence_sync: Option<String>,
    last_jira_sync: Option<String>,
    last_bitbucket_sync: Option<String>,
}

/// Split source code into overlapping line-based chunks, tagging the changed
/// line numbers that fall inside each chunk.
/// Returns `(start_line, end_line, content, changed_lines_in_chunk)`.
pub fn code_chunks(
    content: &str,
    changed: &std::collections::HashSet<usize>,
    chunk_lines: usize,
    overlap: usize,
) -> Vec<(usize, usize, String, Vec<usize>)> {
    let lines: Vec<(usize, &str)> = content
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l))
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let step = chunk_lines.saturating_sub(overlap).max(1);
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < lines.len() {
        let end = std::cmp::min(start + chunk_lines, lines.len());
        let (s_line, _) = lines[start];
        let (e_line, _) = lines[end - 1];
        let body = lines[start..end]
            .iter()
            .map(|(_, l)| *l)
            .collect::<Vec<_>>()
            .join("\n");
        let changed_in: Vec<usize> = (s_line..=e_line).filter(|n| changed.contains(n)).collect();
        out.push((s_line, e_line, body, changed_in));
        if end >= lines.len() {
            break;
        }
        start += step;
    }
    out
}

#[derive(Clone)]
pub struct RagService {
    db: sled::Db,
}

impl RagService {
    /// Open (or create) the sled vector store under the app data dir.
    /// Falls back to a temp directory when no app dir is available (tests).
    pub fn new() -> Self {
        Self::open(Self::store_path())
    }

    /// Open a store at an explicit path.
    pub fn open(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let db = sled::open(&path).unwrap_or_else(|_| {
            // Last-resort: in-memory-ish temp dir.
            let tmp = std::env::temp_dir().join("qa-buddy-rag-fallback");
            let _ = std::fs::create_dir_all(&tmp);
            sled::open(tmp).expect("failed to open fallback RAG store")
        });
        Self { db }
    }

    fn store_path() -> PathBuf {
        // Prefer the OS app-data dir; fall back to a local cwd folder.
        if let Some(dir) = dirs_or_appdata() {
            return dir.join("rag-store");
        }
        PathBuf::from(".qa-buddy-rag")
    }

    fn meta_key() -> &'static [u8] {
        b"__meta__"
    }

    fn load_meta(&self) -> StoreMeta {
        match self.db.get(Self::meta_key()) {
            Ok(Some(bytes)) => {
                serde_json::from_slice::<StoreMeta>(&bytes).unwrap_or(StoreMeta {
                    version: STORE_VERSION,
                    last_confluence_sync: None,
                    last_jira_sync: None,
                    last_bitbucket_sync: None,
                })
            }
            _ => StoreMeta {
                version: STORE_VERSION,
                last_confluence_sync: None,
                last_jira_sync: None,
                last_bitbucket_sync: None,
            },
        }
    }

    fn save_meta(&self, meta: &StoreMeta) -> Result<()> {
        let bytes = serde_json::to_vec(meta)?;
        self.db.insert(Self::meta_key(), bytes)?;
        self.db.flush()?;
        Ok(())
    }

    /// Insert/replace a chunk by id.
    pub fn upsert_chunk(&self, chunk: VectorChunk) -> Result<()> {
        let key = chunk.id.as_bytes().to_vec();
        let bytes = serde_json::to_vec(&chunk)?;
        self.db.insert(key, bytes)?;
        Ok(())
    }

    /// Remove all chunks for a given source id (page/issue).
    pub fn remove_by_source(&self, source_id: &str) -> Result<()> {
        let mut to_remove: Vec<Vec<u8>> = Vec::new();
        for item in self.db.iter() {
            let (key, val) = item?;
            if let Ok(chunk) = serde_json::from_slice::<VectorChunk>(&val) {
                if chunk.source_id == source_id {
                    to_remove.push(key.to_vec());
                }
            }
        }
        for k in to_remove {
            self.db.remove(k)?;
        }
        Ok(())
    }

    /// Iterate all chunks.
    fn all_chunks(&self) -> Vec<VectorChunk> {
        let mut out = Vec::new();
        for item in self.db.iter() {
            let (_key, val) = match item {
                Ok((k, v)) => (k, v),
                Err(_) => continue,
            };
            if let Ok(chunk) = serde_json::from_slice::<VectorChunk>(&val) {
                out.push(chunk);
            }
        }
        out
    }

    /// All chunks of one project (FR-002 index status). Empty `project_id` returns nothing.
    pub fn project_chunks(&self, project_id: &str) -> Vec<VectorChunk> {
        if project_id.trim().is_empty() {
            return Vec::new();
        }
        self.all_chunks()
            .into_iter()
            .filter(|c| c.project_id.as_deref() == Some(project_id))
            .collect()
    }

    /// Distinct project ids that have stored chunks.
    pub fn project_ids(&self) -> Vec<String> {
        self.all_chunks().into_iter().filter_map(|c| c.project_id).collect()
    }

    /// Return chunks for a specific source type and source id.
    pub fn chunks_by_source_id(&self, source: &str, source_id: &str) -> Vec<VectorChunk> {
        self.all_chunks()
            .into_iter()
            .filter(|chunk| chunk.source == source && chunk.source_id == source_id)
            .collect()
    }

    /// Remove all chunks for a given source type + source id namespace.
    pub fn remove_namespace(&self, source: &str, source_id: &str) -> Result<()> {
        let mut to_remove: Vec<Vec<u8>> = Vec::new();
        for item in self.db.iter() {
            let (key, val) = item?;
            if let Ok(chunk) = serde_json::from_slice::<VectorChunk>(&val) {
                if chunk.source == source && chunk.source_id == source_id {
                    to_remove.push(key.to_vec());
                }
            }
        }
        for k in to_remove {
            self.db.remove(k)?;
        }
        Ok(())
    }

    /// Refresh the sliding TTL (last_used_at / expires_at) for every Bitbucket
    /// chunk belonging to a PR namespace.
    pub fn touch_bitbucket(&self, source_id: &str) -> Result<()> {
        let now = chrono::Utc::now();
        let expires = now + chrono::Duration::seconds(BITBUCKET_TTL_SECS as i64);
        let mut to_update: Vec<(Vec<u8>, VectorChunk)> = Vec::new();
        for item in self.db.iter() {
            let (key, val) = match item {
                Ok((k, v)) => (k, v),
                Err(_) => continue,
            };
            if let Ok(mut chunk) = serde_json::from_slice::<VectorChunk>(&val) {
                if chunk.source == "bitbucket" && chunk.source_id == source_id {
                    chunk.last_used_at = Some(now.to_rfc3339());
                    chunk.expires_at = Some(expires.to_rfc3339());
                    to_update.push((key.to_vec(), chunk));
                }
            }
        }
        for (key, chunk) in to_update {
            self.db.insert(key, serde_json::to_vec(&chunk)?)?;
        }
        Ok(())
    }

    /// Remove expired Bitbucket code chunks (sliding TTL). Returns the number
    /// of removed chunks.
    pub fn prune_expired_bitbucket(&self) -> Result<u64> {
        let now = chrono::Utc::now();
        let mut to_remove: Vec<Vec<u8>> = Vec::new();
        for item in self.db.iter() {
            let (key, val) = match item {
                Ok((k, v)) => (k, v),
                Err(_) => continue,
            };
            if let Ok(chunk) = serde_json::from_slice::<VectorChunk>(&val) {
                if chunk.source == "bitbucket" {
                    if let Some(exp) = chunk.expires_at.as_deref() {
                        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(exp) {
                            if dt.with_timezone(&chrono::Utc) < now {
                                to_remove.push(key.to_vec());
                            }
                        }
                    }
                }
            }
        }
        let count = to_remove.len() as u64;
        for k in to_remove {
            self.db.remove(k)?;
        }
        Ok(count)
    }

    /// Count Bitbucket PR namespaces and their chunks.
    pub fn bitbucket_stats(&self) -> (u64, u64) {
        let chunks = self.all_chunks();
        let bb: Vec<&VectorChunk> = chunks.iter().filter(|c| c.source == "bitbucket").collect();
        let repos = bb
            .iter()
            .map(|c| c.source_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len() as u64;
        (repos, bb.len() as u64)
    }

    /// Compute cosine similarity between two vectors.
    pub fn cosine_similarity(a: &[f64], b: &[f64]) -> f64 {
        // Vectors of different length come from different models; comparing a
        // truncated prefix would give a meaningless score instead of an error.
        if a.is_empty() || a.len() != b.len() {
            return 0.0;
        }
        let dot = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum::<f64>();
        let norm_a = a.iter().map(|x| x * x).sum::<f64>().sqrt();
        let norm_b = b.iter().map(|y| y * y).sum::<f64>().sqrt();
        let denom = norm_a * norm_b;
        if denom == 0.0 {
            0.0
        } else {
            dot / denom
        }
    }

    /// Search the store for chunks most similar to `query_embedding`, returning
    /// the top `limit` results sorted by descending similarity.
    pub fn search(
        &self,
        query_embedding: &[f64],
        limit: usize,
        source_filter: Option<&str>,
    ) -> Vec<RagSearchResult> {
        let chunks = self.all_chunks();
        let mut scored: Vec<(f64, VectorChunk)> = chunks
            .into_iter()
            .filter(|c| source_filter.map_or(true, |s| c.source == s))
            .map(|c| (Self::cosine_similarity(query_embedding, &c.embedding), c))
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored
            .into_iter()
            .take(limit)
            .map(|(score, c)| RagSearchResult {
                content: c.content,
                source_title: c.source_title,
                source_url: c.source_url,
                score,
            })
            .collect()
    }

    /// Like [`search`](Self::search) but only considers chunks produced by `model`.
    /// Chunks of another model, or from before the model was recorded, are skipped
    /// instead of being scored against an incompatible query vector.
    pub fn search_model(
        &self,
        query_embedding: &[f64],
        limit: usize,
        source_filter: Option<&str>,
        model: &str,
    ) -> Vec<RagSearchResult> {
        let mut scored: Vec<(f64, VectorChunk)> = self
            .all_chunks()
            .into_iter()
            .filter(|c| source_filter.map_or(true, |s| c.source == s))
            .filter(|c| c.embedding_model.as_deref() == Some(model))
            .map(|c| (Self::cosine_similarity(query_embedding, &c.embedding), c))
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored
            .into_iter()
            .take(limit)
            .map(|(score, c)| RagSearchResult {
                content: c.content,
                source_title: c.source_title,
                source_url: c.source_url,
                score,
            })
            .collect()
    }

    /// Namespace-scoped semantic search: only chunks from a given source +
    /// source_id are scored, and the full chunks (with code metadata) are
    /// returned for rendering.
    pub fn search_in_source(
        &self,
        query_embedding: &[f64],
        limit: usize,
        source: &str,
        source_id: &str,
    ) -> Vec<VectorChunk> {
        let chunks = self.all_chunks();
        let mut scored: Vec<(f64, VectorChunk)> = chunks
            .into_iter()
            .filter(|c| c.source == source && c.source_id == source_id)
            .map(|c| (Self::cosine_similarity(query_embedding, &c.embedding), c))
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().take(limit).map(|(_, c)| c).collect()
    }

    /// Project-scoped semantic search (FRD FR-007). Rejects queries without a
    /// `project_id` or `embedding_model`, filters on metadata first, skips chunks
    /// produced by another model or with a different vector length, then ranks by
    /// cosine similarity and applies the optional `min_similarity` threshold.
    pub fn search_scoped(
        &self,
        query_embedding: &[f64],
        limit: usize,
        scope: &ScopedQuery<'_>,
    ) -> Result<Vec<ScoredChunk>> {
        if scope.project_id.trim().is_empty() {
            return Err(ServiceError::Config(
                "project_id is required for scoped retrieval".into(),
            ));
        }
        if scope.embedding_model.trim().is_empty() {
            return Err(ServiceError::Config(
                "embedding_model is required for scoped retrieval".into(),
            ));
        }
        let mut scored: Vec<ScoredChunk> = Vec::new();
        for item in self.db.iter() {
            let (_key, val) = match item {
                Ok(kv) => kv,
                Err(_) => continue,
            };
            let chunk = match serde_json::from_slice::<VectorChunk>(&val) {
                Ok(c) => c,
                Err(_) => continue,
            };
            if chunk.project_id.as_deref() != Some(scope.project_id)
                || chunk.embedding_model.as_deref() != Some(scope.embedding_model)
                || chunk.embedding.len() != query_embedding.len()
                || scope.source.is_some_and(|s| chunk.source != s)
                || scope
                    .document_type
                    .is_some_and(|d| chunk.document_type.as_deref() != Some(d))
            {
                continue;
            }
            let score = Self::cosine_similarity(query_embedding, &chunk.embedding);
            if scope.min_similarity.is_some_and(|m| score < m) {
                continue;
            }
            scored.push(ScoredChunk { score, chunk });
        }
        scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(limit);
        Ok(scored)
    }

    /// [`search_scoped`](Self::search_scoped) flattened to display results, for
    /// callers that only render text. Same rejection rules.
    pub fn search_project(
        &self,
        query_embedding: &[f64],
        limit: usize,
        scope: &ScopedQuery<'_>,
    ) -> Result<Vec<RagSearchResult>> {
        Ok(self
            .search_scoped(query_embedding, limit, scope)?
            .into_iter()
            .map(|h| RagSearchResult {
                content: h.chunk.content,
                source_title: h.chunk.source_title,
                source_url: h.chunk.source_url,
                score: h.score,
            })
            .collect())
    }

    /// Number of chunks per embedding model (`"unknown"` for legacy chunks). More
    /// than one entry means the store mixes vector spaces.
    pub fn embedding_model_counts(&self) -> std::collections::BTreeMap<String, u64> {
        let mut out = std::collections::BTreeMap::new();
        for chunk in self.all_chunks() {
            let key = chunk.embedding_model.unwrap_or_else(|| "unknown".to_string());
            *out.entry(key).or_insert(0u64) += 1;
        }
        out
    }

    /// Remove every chunk not produced by `model` (legacy chunks of unknown model
    /// included), optionally limited to one source. Use when switching embedding
    /// models, before re-indexing. Returns the number of removed chunks.
    pub fn purge_not_model(&self, model: &str, source: Option<&str>) -> Result<u64> {
        let mut to_remove: Vec<Vec<u8>> = Vec::new();
        for item in self.db.iter() {
            let (key, val) = item?;
            if key == Self::meta_key() {
                continue;
            }
            if let Ok(chunk) = serde_json::from_slice::<VectorChunk>(&val) {
                let in_scope = source.map_or(true, |s| chunk.source == s);
                if in_scope && chunk.embedding_model.as_deref() != Some(model) {
                    to_remove.push(key.to_vec());
                }
            }
        }
        let count = to_remove.len() as u64;
        for k in to_remove {
            self.db.remove(k)?;
        }
        self.db.flush()?;
        Ok(count)
    }

    /// Stats where chunks not embedded with `model` count as stale.
    pub fn stats_for_model(&self, model: &str) -> RagStats {
        let chunks = self.all_chunks();
        let total = chunks.len() as u64;
        let confluence: Vec<&VectorChunk> =
            chunks.iter().filter(|c| c.source == "confluence").collect();
        let jira: Vec<&VectorChunk> = chunks.iter().filter(|c| c.source == "jira").collect();
        let bitbucket: Vec<&VectorChunk> =
            chunks.iter().filter(|c| c.source == "bitbucket").collect();
        let confluence_pages = confluence
            .iter()
            .map(|c| c.source_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len() as u64;
        let jira_issues = jira
            .iter()
            .map(|c| c.source_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len() as u64;
        let bitbucket_repos = bitbucket
            .iter()
            .map(|c| c.source_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len() as u64;
        // Confluence/Jira chunks not embedded with the current RAG model cannot be
        // searched and need a re-index. Bitbucket chunks use their own model.
        let stale_chunks = chunks
            .iter()
            .filter(|c| c.source != "bitbucket" && c.embedding_model.as_deref() != Some(model))
            .count() as u64;
        let meta = self.load_meta();
        RagStats {
            total_chunks: total,
            stale_chunks,
            embedding_model: model.to_string(),
            confluence_pages,
            confluence_chunks: confluence.len() as u64,
            jira_issues,
            jira_chunks: jira.len() as u64,
            bitbucket_repos,
            bitbucket_chunks: bitbucket.len() as u64,
            last_confluence_sync: meta.last_confluence_sync,
            last_jira_sync: meta.last_jira_sync,
            last_bitbucket_sync: meta.last_bitbucket_sync,
        }
    }

    /// Record a sync timestamp for a source.
    pub fn record_sync(&self, source: &str, timestamp: &str) -> Result<()> {
        let mut meta = self.load_meta();
        if source == "confluence" {
            meta.last_confluence_sync = Some(timestamp.to_string());
        } else if source == "jira" {
            meta.last_jira_sync = Some(timestamp.to_string());
        } else if source == "bitbucket" {
            meta.last_bitbucket_sync = Some(timestamp.to_string());
        }
        self.save_meta(&meta)
    }

    /// Clear all chunks, optionally limited to one source.
    pub fn clear(&self, source: Option<&str>) -> Result<()> {
        let mut to_remove: Vec<Vec<u8>> = Vec::new();
        for item in self.db.iter() {
            let (key, val) = item?;
            if key == Self::meta_key() {
                continue;
            }
            let keep = match serde_json::from_slice::<VectorChunk>(&val) {
                Ok(chunk) => source.map_or(true, |s| chunk.source != s),
                Err(_) => true,
            };
            if !keep {
                to_remove.push(key.to_vec());
            }
        }
        for k in to_remove {
            self.db.remove(k)?;
        }
        self.db.flush()?;
        Ok(())
    }
}

/// Split cleaned text into overlapping chunks, preferring sentence boundaries.
pub fn chunk_text(text: &str) -> Vec<String> {
    let ws = regex::Regex::new(r"\s+").unwrap();
    let cleaned = ws.replace_all(text.trim(), " ").to_string();
    if cleaned.len() <= MAX_CHUNK_SIZE {
        return if cleaned.len() > 20 {
            vec![cleaned]
        } else {
            vec![]
        };
    }
    let bytes: Vec<char> = cleaned.chars().collect();
    let mut chunks: Vec<String> = Vec::new();
    let mut start = 0usize;
    let total = bytes.len();
    while start < total {
        let mut end = std::cmp::min(start + MAX_CHUNK_SIZE, total);
        if end < total {
            let slice: String = bytes[start..end].iter().collect();
            // Break at the last sentence boundary if it falls far enough in.
            if let Some(rel) = slice.rfind(". ") {
                if rel > MAX_CHUNK_SIZE * 3 / 10 {
                    end = start + rel + 1;
                }
            }
        }
        let chunk: String = bytes[start..end].iter().collect();
        let trimmed = chunk.trim().to_string();
        if trimmed.len() > 20 {
            chunks.push(trimmed);
        }
        if end >= total {
            break;
        }
        start = end.saturating_sub(CHUNK_OVERLAP);
    }
    chunks
}

// The `.map_map` above is a typo-guard artifact; replace with a clean closure.
// (kept the logic simple above so this helper is unused.)

fn dirs_or_appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("qa-buddy"))
}

impl Default for RagService {
    fn default() -> Self {
        Self::new()
    }
}

/// Mark unused helper import to avoid dead-code warnings in some cfgs.
#[allow(dead_code)]
fn _unused(_e: ServiceError) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_similarity_identical() {
        let v = vec![1.0, 2.0, 3.0];
        let s = RagService::cosine_similarity(&v, &v);
        assert!((s - 1.0).abs() < 1e-9);
    }

    #[test]
    fn cosine_similarity_orthogonal() {
        let s = RagService::cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]);
        assert!(s.abs() < 1e-9);
    }

    #[test]
    fn chunk_text_short() {
        let chunks = chunk_text("hello world this is a short text");
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn code_chunks_splits_by_lines_and_tags_changed() {
        let mut content = String::new();
        for i in 1..=200 {
            content.push_str(&format!("line {i}\n"));
        }
        let changed = std::collections::HashSet::from([5, 150]);
        let chunks = code_chunks(&content, &changed, 80, 20);
        // ~200 lines, step 60 -> 3-4 chunks.
        assert!(chunks.len() >= 3);
        // First chunk starts at line 1 and contains changed line 5.
        let first = &chunks[0];
        assert_eq!(first.0, 1);
        assert!(first.3.contains(&5));
        // Some chunk contains changed line 150.
        assert!(chunks.iter().any(|c| c.3.contains(&150)));
        // All chunks are contiguous and non-overlapping-in-start.
        for w in chunks.windows(2) {
            assert!(w[1].0 > w[0].0);
        }
    }

    #[test]
    fn code_chunks_empty_content() {
        let chunks = code_chunks("", &std::collections::HashSet::new(), 80, 20);
        assert!(chunks.is_empty());
    }

    #[test]
    fn store_upsert_and_search() {
        let tmp = std::env::temp_dir().join(format!("qa-buddy-rag-test-{}", uuid::Uuid::new_v4()));
        let svc = RagService::open(tmp);
        svc.upsert_chunk(VectorChunk {
            id: "c1".into(),
            source: "confluence".into(),
            source_id: "page-1".into(),
            container_id: Some("SPACE".into()),
            source_title: "Page One".into(),
            source_url: "/page/1".into(),
            content: "alpha beta".into(),
            embedding: vec![1.0, 0.0],
            indexed_at: "2026-06-18".into(),
            code: None,
            expires_at: None,
            last_used_at: None,
            ..Default::default()
        })
        .unwrap();
        svc.upsert_chunk(VectorChunk {
            id: "c2".into(),
            source: "confluence".into(),
            source_id: "page-2".into(),
            container_id: None,
            source_title: "Page Two".into(),
            source_url: "/page/2".into(),
            content: "gamma delta".into(),
            embedding: vec![0.0, 1.0],
            indexed_at: "2026-06-18".into(),
            code: None,
            expires_at: None,
            last_used_at: None,
            ..Default::default()
        })
        .unwrap();
        let results = svc.search(&[1.0, 0.0], 2, None);
        assert_eq!(results.len(), 2);
        assert!(results[0].score > results[1].score);
        assert_eq!(results[0].source_title, "Page One");

        let stats = svc.stats_for_model(RAG_EMBEDDING_MODEL);
        assert_eq!(stats.total_chunks, 2);
        assert_eq!(stats.confluence_pages, 2);
    }

    fn scoped_chunk(id: &str, project: Option<&str>, model: Option<&str>, emb: Vec<f64>) -> VectorChunk {
        VectorChunk {
            id: id.into(),
            source: "confluence".into(),
            source_id: format!("page-{id}"),
            content: format!("content {id}"),
            embedding: emb,
            project_id: project.map(String::from),
            embedding_model: model.map(String::from),
            ..Default::default()
        }
    }

    fn temp_store() -> (RagService, PathBuf) {
        let tmp = std::env::temp_dir().join(format!("qa-buddy-rag-test-{}", uuid::Uuid::new_v4()));
        (RagService::open(tmp.clone()), tmp)
    }

    #[test]
    fn legacy_chunk_without_new_fields_still_deserializes() {
        let json = r#"{"id":"c1","source":"confluence","sourceId":"p1","sourceTitle":"T","sourceUrl":"/u","content":"x","embedding":[1.0,0.0],"indexedAt":"2026-01-01"}"#;
        let chunk: VectorChunk = serde_json::from_str(json).unwrap();
        assert!(chunk.project_id.is_none());
        assert!(chunk.embedding_model.is_none());
    }

    #[test]
    fn cosine_similarity_dimension_mismatch_is_zero() {
        assert_eq!(RagService::cosine_similarity(&[1.0, 0.0], &[1.0, 0.0, 0.0]), 0.0);
        assert_eq!(RagService::cosine_similarity(&[], &[]), 0.0);
    }

    #[test]
    fn scoped_search_requires_project_and_model() {
        let (svc, tmp) = temp_store();
        let no_project = ScopedQuery { project_id: " ", embedding_model: "m", ..Default::default() };
        assert!(svc.search_scoped(&[1.0, 0.0], 5, &no_project).is_err());
        let no_model = ScopedQuery { project_id: "P", embedding_model: "", ..Default::default() };
        assert!(svc.search_scoped(&[1.0, 0.0], 5, &no_model).is_err());
        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn scoped_search_isolates_project_model_and_dimension() {
        let (svc, tmp) = temp_store();
        svc.upsert_chunk(scoped_chunk("a", Some("CCEDUR"), Some("m1"), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("b", Some("OTHER"), Some("m1"), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("c", Some("CCEDUR"), Some("m2"), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("d", Some("CCEDUR"), None, vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("e", None, Some("m1"), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("f", Some("CCEDUR"), Some("m1"), vec![1.0, 0.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("g", Some("CCEDUR"), Some("m1"), vec![0.0, 1.0])).unwrap();

        let scope = ScopedQuery { project_id: "CCEDUR", embedding_model: "m1", ..Default::default() };
        let hits = svc.search_scoped(&[1.0, 0.0], 10, &scope).unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.chunk.id.as_str()).collect();
        // Only same project, same model, same vector length; best match first.
        assert_eq!(ids, vec!["a", "g"]);

        // Abstention threshold drops the orthogonal chunk.
        let strict = ScopedQuery { min_similarity: Some(0.5), ..scope.clone() };
        let hits = svc.search_scoped(&[1.0, 0.0], 10, &strict).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chunk.id, "a");

        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn purge_not_model_removes_other_and_legacy_chunks() {
        let (svc, tmp) = temp_store();
        svc.upsert_chunk(scoped_chunk("keep", Some("P"), Some("m1"), vec![1.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("other", Some("P"), Some("m2"), vec![1.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("legacy", Some("P"), None, vec![1.0])).unwrap();

        let counts = svc.embedding_model_counts();
        assert_eq!(counts.len(), 3);
        assert_eq!(counts.get("unknown"), Some(&1));

        assert_eq!(svc.purge_not_model("m1", None).unwrap(), 2);
        let counts = svc.embedding_model_counts();
        assert_eq!(counts.len(), 1);
        assert_eq!(counts.get("m1"), Some(&1));

        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn embedding_prompt_uses_model_specific_prefixes() {
        assert_eq!(
            embedding_prompt("embeddinggemma", EmbedTask::Query, "q"),
            "task: search result | query: q"
        );
        assert_eq!(
            embedding_prompt("embeddinggemma:latest", EmbedTask::Document, "d"),
            "title: none | text: d"
        );
        assert_eq!(
            embedding_prompt("embeddinggemma", EmbedTask::Similarity, "s"),
            "task: sentence similarity | query: s"
        );
        assert_eq!(
            embedding_prompt("nomic-embed-text", EmbedTask::Document, "d"),
            "search_document: d"
        );
        // Unknown models are left untouched.
        assert_eq!(embedding_prompt("bge-m3", EmbedTask::Query, "q"), "q");
    }

    #[test]
    fn search_model_skips_other_and_unknown_models() {
        let (svc, tmp) = temp_store();
        svc.upsert_chunk(scoped_chunk("cur", None, Some(RAG_EMBEDDING_MODEL), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("old", None, Some("nomic-embed-text"), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("legacy", None, None, vec![1.0, 0.0])).unwrap();

        let hits = svc.search_model(&[1.0, 0.0], 10, None, RAG_EMBEDDING_MODEL);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].content, "content cur");
        assert!(svc.search_model(&[1.0, 0.0], 10, Some("jira"), RAG_EMBEDDING_MODEL).is_empty());

        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn stats_report_stale_chunks_but_not_bitbucket() {
        let (svc, tmp) = temp_store();
        svc.upsert_chunk(scoped_chunk("cur", None, Some(RAG_EMBEDDING_MODEL), vec![1.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("old", None, Some("nomic-embed-text"), vec![1.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("legacy", None, None, vec![1.0])).unwrap();
        let mut bb = scoped_chunk("bb", None, Some("nomic-embed-text"), vec![1.0]);
        bb.source = "bitbucket".into();
        svc.upsert_chunk(bb).unwrap();

        let stats = svc.stats_for_model(RAG_EMBEDDING_MODEL);
        assert_eq!(stats.total_chunks, 4);
        assert_eq!(stats.stale_chunks, 2);
        assert_eq!(stats.embedding_model, RAG_EMBEDDING_MODEL);

        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn search_project_rejects_empty_project_and_applies_threshold() {
        let (svc, tmp) = temp_store();
        svc.upsert_chunk(scoped_chunk("hit", Some("P"), Some("m1"), vec![1.0, 0.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("weak", Some("P"), Some("m1"), vec![0.2, 1.0])).unwrap();
        let none = ScopedQuery { project_id: "", embedding_model: "m1", ..Default::default() };
        assert!(svc.search_project(&[1.0, 0.0], 5, &none).is_err());
        let q = ScopedQuery { project_id: "P", embedding_model: "m1", min_similarity: Some(0.37), ..Default::default() };
        let hits = svc.search_project(&[1.0, 0.0], 5, &q).unwrap();
        assert_eq!(hits.len(), 1);
        // A different project and a different model see nothing.
        let other = ScopedQuery { project_id: "Q", embedding_model: "m1", ..Default::default() };
        assert!(svc.search_project(&[1.0, 0.0], 5, &other).unwrap().is_empty());
        let other_model = ScopedQuery { project_id: "P", embedding_model: "m2", ..Default::default() };
        assert!(svc.search_project(&[1.0, 0.0], 5, &other_model).unwrap().is_empty());
        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn untagged_and_latest_are_the_same_model() {
        assert!(same_model("embeddinggemma", "embeddinggemma:latest"));
        assert!(same_model("embeddinggemma:latest", "embeddinggemma"));
        assert!(same_model(" m:latest ", "m"));
        assert!(!same_model("embeddinggemma", "embeddinggemma:300m"));
        assert!(!same_model("bge-m3", "embeddinggemma:latest"));
        let installed = vec!["embeddinggemma:latest".to_string()];
        assert_eq!(pick_embedding_model("embeddinggemma", "", &installed).as_deref(), Some("embeddinggemma"));
    }

    #[test]
    fn picks_primary_then_fallback_embedding_model() {
        let installed = vec!["embeddinggemma:latest".to_string(), "bge-m3:latest".to_string()];
        assert_eq!(pick_embedding_model("embeddinggemma", "bge-m3", &installed).as_deref(), Some("embeddinggemma"));
        let only_fb = vec!["bge-m3:latest".to_string()];
        assert_eq!(pick_embedding_model("embeddinggemma", "bge-m3", &only_fb).as_deref(), Some("bge-m3"));
        assert_eq!(pick_embedding_model("embeddinggemma", "bge-m3", &[]), None);
        assert_eq!(pick_embedding_model("", "", &installed), None);
        // A name that merely starts with an installed one is not a match.
        let near = vec!["bge-m3-large".to_string()];
        assert_eq!(pick_embedding_model("embeddinggemma", "bge-m3", &near), None);
    }

    #[test]
    fn only_loopback_endpoints_are_allowed_by_default() {
        for ok in ["http://127.0.0.1:11434", "127.0.0.1:11434", "http://localhost:11434", "http://[::1]:11434", "HTTP://LOCALHOST:11434/"] {
            assert!(ensure_local_endpoint(ok, false).is_ok(), "{ok}");
        }
        for bad in ["http://192.168.1.5:11434", "https://ollama.example.com", "http://127.0.0.1.evil.com:11434", "http://localhost@evil.com", "", "not a url"] {
            assert!(ensure_local_endpoint(bad, false).is_err(), "{bad}");
        }
        assert!(ensure_local_endpoint("http://10.0.0.9:11434", true).is_ok());
    }

    #[test]
    fn stats_for_model_marks_other_model_chunks_stale() {
        let (svc, tmp) = temp_store();
        svc.upsert_chunk(scoped_chunk("a", Some("P"), Some("bge-m3"), vec![1.0])).unwrap();
        svc.upsert_chunk(scoped_chunk("b", Some("P"), Some("embeddinggemma"), vec![1.0])).unwrap();
        let stats = svc.stats_for_model("bge-m3");
        assert_eq!(stats.stale_chunks, 1);
        assert_eq!(stats.embedding_model, "bge-m3");
        drop(svc);
        let _ = std::fs::remove_dir_all(tmp);
    }
}