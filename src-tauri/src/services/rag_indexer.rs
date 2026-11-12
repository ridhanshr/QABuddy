//! Indexing of one Confluence page into the vector store. Shared by the
//! `rag_index_confluence` command and the live smoke test so both exercise the
//! same code.

use chrono::Utc;

use crate::services::error::Result;
use crate::services::ollama::OllamaClient;
use crate::services::rag::{chunk_text, EmbedTask, RagService, VectorChunk};
use crate::services::structural_chunker::chunk_confluence_storage;
use crate::services::text_utils::strip_html;

/// Pages with less text than this are not worth indexing.
const MIN_PAGE_TEXT_LEN: usize = 50;

pub struct ConfluencePage<'a> {
    /// Project the page belongs to (FR-026); chunks are only searchable within it.
    pub project_id: &'a str,
    /// Embedding model used for the chunks; must equal the query model.
    pub embedding_model: &'a str,
    pub page_id: &'a str,
    pub title: &'a str,
    pub url: &'a str,
    pub space_key: &'a str,
    /// Confluence storage-format body.
    pub storage_html: &'a str,
    /// Stored on every chunk: "confluence_page", or "brd" / "pengembang" for Generate sources.
    pub document_type: &'a str,
    /// Confluence page version, stored on every chunk (FR-012 source reference).
    pub version: Option<&'a str>,
}

/// True when the page already has chunks for this project, model, document type and version,
/// so re-indexing would change nothing.
pub fn is_current(rag: &RagService, p: &ConfluencePage<'_>) -> bool {
    let Some(v) = p.version else { return false };
    let chunks = rag.chunks_by_source_id("confluence", p.page_id);
    !chunks.is_empty()
        && chunks.iter().all(|c| {
            c.project_id.as_deref() == Some(p.project_id)
                && c.embedding_model.as_deref() == Some(p.embedding_model)
                && c.document_type.as_deref() == Some(p.document_type)
                && c.version.as_deref() == Some(v)
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOutcome {
    Skipped,
    Indexed { chunks: usize },
}

/// Chunk a page by structure, embed the chunks and replace the page's chunks in
/// the store. Embedding happens before anything is removed, so a failed embedding
/// leaves the previously indexed chunks of the page untouched.
pub async fn index_confluence_page(
    rag: &RagService,
    client: &OllamaClient,
    page: &ConfluencePage<'_>,
) -> Result<PageOutcome> {
    let plain = strip_html(page.storage_html);
    if plain.trim().len() < MIN_PAGE_TEXT_LEN {
        return Ok(PageOutcome::Skipped);
    }

    let mut chunks: Vec<(String, String)> = chunk_confluence_storage(page.storage_html)
        .into_iter()
        .map(|c| (c.section, c.text))
        .collect();
    if chunks.is_empty() {
        chunks = chunk_text(&plain)
            .into_iter()
            .map(|t| (String::new(), t))
            .collect();
    }
    if chunks.is_empty() {
        return Ok(PageOutcome::Skipped);
    }

    let texts: Vec<String> = chunks.iter().map(|(_, t)| t.clone()).collect();
    let embeddings = client
        .embed_batch(&texts, page.embedding_model, EmbedTask::Document)
        .await?;

    rag.remove_namespace("confluence", page.page_id)?;
    let indexed_at = Utc::now().to_rfc3339();
    let count = chunks.len();
    for (i, ((section, text), embedding)) in chunks.into_iter().zip(embeddings).enumerate() {
        rag.upsert_chunk(VectorChunk {
            id: format!("conf-{}-{}", page.page_id, i),
            source: "confluence".into(),
            source_id: page.page_id.to_string(),
            container_id: Some(page.space_key.to_string()),
            source_title: page.title.to_string(),
            source_url: page.url.to_string(),
            content: text,
            embedding,
            indexed_at: indexed_at.clone(),
            embedding_model: Some(page.embedding_model.to_string()),
            project_id: Some(page.project_id.to_string()),
            document_type: Some(page.document_type.to_string()),
            version: page.version.map(String::from),
            section: if section.is_empty() { None } else { Some(section) },
            ..Default::default()
        })?;
    }
    Ok(PageOutcome::Indexed { chunks: count })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::rag::RAG_EMBEDDING_MODEL;
    use crate::services::ollama::embed_tests::{batch_handler, mock_ollama, Handler};
    use std::path::PathBuf;
    use std::sync::Arc;

    fn temp_store() -> (RagService, PathBuf) {
        let tmp = std::env::temp_dir().join(format!("qa-buddy-indexer-test-{}", uuid::Uuid::new_v4()));
        (RagService::open(tmp.clone()), tmp)
    }

    fn page<'a>(html: &'a str) -> ConfluencePage<'a> {
        ConfluencePage {
            project_id: "PRJ",
            embedding_model: RAG_EMBEDDING_MODEL,
            page_id: "42",
            title: "TMP Contoh",
            url: "https://confluence.example/pages/viewpage.action?pageId=42",
            space_key: "SPC",
            storage_html: html,
            document_type: "confluence_page",
            version: None,
        }
    }

    const TWO_SECTIONS: &str = "<h1>Risk</h1><h2>Product Risk</h2>\
        <p>Data URL referral dapat tidak akurat karena database.</p>\
        <h2>Project Risk</h2><p>Jadwal sangat ketat untuk rilis produksi.</p>";

    #[tokio::test]
    async fn indexes_structural_chunks_with_section_and_model() {
        let (rag, tmp) = temp_store();
        let (endpoint, seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, RAG_EMBEDDING_MODEL);

        let outcome = index_confluence_page(&rag, &client, &page(TWO_SECTIONS)).await.unwrap();

        assert_eq!(outcome, PageOutcome::Indexed { chunks: 2 });
        let chunks = rag.chunks_by_source_id("confluence", "42");
        assert_eq!(chunks.len(), 2);
        let mut sections: Vec<_> = chunks.iter().map(|c| c.section.clone().unwrap()).collect();
        sections.sort();
        assert_eq!(sections, vec!["Risk > Product Risk", "Risk > Project Risk"]);
        assert!(chunks.iter().all(|c| c.embedding_model.as_deref() == Some(RAG_EMBEDDING_MODEL)));
        assert!(chunks.iter().all(|c| c.container_id.as_deref() == Some("SPC")));
        assert!(chunks.iter().all(|c| c.project_id.as_deref() == Some("PRJ")));
        // One batched request, with the document prefix applied.
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0].1["input"][0],
            "title: none | text: Data URL referral dapat tidak akurat karena database."
        );
        drop(seen);
        drop(rag);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn reindexing_replaces_chunks_that_no_longer_exist() {
        let (rag, tmp) = temp_store();
        let (endpoint, _seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, RAG_EMBEDDING_MODEL);

        index_confluence_page(&rag, &client, &page(TWO_SECTIONS)).await.unwrap();
        assert_eq!(rag.chunks_by_source_id("confluence", "42").len(), 2);

        let shorter = "<h1>Risk</h1><p>Hanya tersisa satu paragraf risiko produk yang masih berlaku.</p>";
        let outcome = index_confluence_page(&rag, &client, &page(shorter)).await.unwrap();

        assert_eq!(outcome, PageOutcome::Indexed { chunks: 1 });
        assert_eq!(rag.chunks_by_source_id("confluence", "42").len(), 1);
        drop(rag);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn pages_without_enough_text_are_skipped_without_calling_ollama() {
        let (rag, tmp) = temp_store();
        let (endpoint, seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, RAG_EMBEDDING_MODEL);

        let outcome = index_confluence_page(&rag, &client, &page("<p>Pendek</p>")).await.unwrap();

        assert_eq!(outcome, PageOutcome::Skipped);
        assert!(seen.lock().unwrap().is_empty());
        drop(rag);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn a_failed_embedding_keeps_the_previously_indexed_chunks() {
        let (rag, tmp) = temp_store();
        let (good, _s1) = mock_ollama(batch_handler()).await;
        let good_client = OllamaClient::new(&good, RAG_EMBEDDING_MODEL);
        index_confluence_page(&rag, &good_client, &page(TWO_SECTIONS)).await.unwrap();

        let broken: Handler = Arc::new(|_, _| (200, r#"{"embeddings":[]}"#.to_string()));
        let (bad, _s2) = mock_ollama(broken).await;
        let bad_client = OllamaClient::new(&bad, RAG_EMBEDDING_MODEL);
        let result = index_confluence_page(&rag, &bad_client, &page(TWO_SECTIONS)).await;

        assert!(result.is_err());
        assert_eq!(rag.chunks_by_source_id("confluence", "42").len(), 2);
        drop(rag);
        let _ = std::fs::remove_dir_all(tmp);
    }
}
