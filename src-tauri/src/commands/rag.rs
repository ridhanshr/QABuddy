use chrono::Utc;
use tauri::{Emitter, State};

use crate::commands::load_config;
use crate::models::rag::{RagIndexProgress, RagSearchResult, RagStats};
use crate::models::app_config::AppConfig;
use crate::services::ollama::OllamaClient;
use crate::services::rag::{
    chunk_text, ensure_local_endpoint, pick_embedding_model, EmbedTask, ScopedQuery, VectorChunk,
};
use crate::services::rag_indexer::{index_confluence_page, ConfluencePage, PageOutcome};
use crate::AppState;

/// Ollama client plus the embedding model to use: loopback endpoint only (unless an
/// Admin allowed otherwise), configured model, else the fallback if installed.
pub(crate) async fn embedding_client(
    state: &State<'_, AppState>,
    config: &AppConfig,
) -> Result<(OllamaClient, String), String> {
    ensure_local_endpoint(&config.ollama.endpoint, config.rag.allow_remote_endpoint)
        .map_err(|e| e.to_string())?;
    let ollama_service = state.ollama_service.lock().await;
    let probe = ollama_service
        .client_for(&config.ollama.endpoint, &config.rag.embedding_model)
        .await;
    let installed = probe.get_available_models().await;
    let model = pick_embedding_model(
        &config.rag.embedding_model,
        &config.rag.fallback_embedding_model,
        &installed,
    )
    .ok_or_else(|| {
        if config.rag.embedding_model.trim().is_empty() && config.rag.fallback_embedding_model.trim().is_empty() {
            return crate::models::app_config::NO_EMBEDDING_MODEL_MSG.to_string();
        }
        format!(
            "Model embedding '{}' dan cadangan '{}' tidak terpasang di Ollama. Pilih model yang terpasang di Settings.",
            config.rag.embedding_model, config.rag.fallback_embedding_model
        )
    })?;
    let client = ollama_service.client_for(&config.ollama.endpoint, &model).await;
    Ok((client, model))
}

#[tauri::command]
pub async fn rag_index_confluence(
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    space_key: String,
    project_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let config = load_config(state.clone()).await?;
    if config.confluence.base_url.is_empty() || config.confluence.token.is_empty() {
        return Err("Confluence belum dikonfigurasi.".into());
    }
    if config.ollama.endpoint.is_empty() {
        return Err("Ollama belum dikonfigurasi.".into());
    }

    // shortcut: a Confluence space is the project until QA projects exist (FR-026).
    let project_id = project_id
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| space_key.clone());
    let (client, embedding_model) = embedding_client(&state, &config).await?;
    let confluence_service = state.confluence_service.lock().await;
    let rag_service = state.rag_service.lock().await;

    let pages = confluence_service
        .list_pages(&config.confluence, &space_key)
        .await
        .map_err(|e| e.to_string())?;
    let total = pages.len() as u32;
    let mut indexed = 0u32;
    let mut skipped = 0u32;
    let mut first_error: Option<String> = None;

    let _ = app_handle.emit(
        "rag-progress",
        RagIndexProgress {
            source: "confluence".into(),
            status: "fetching".into(),
            message: "Mengambil halaman Confluence...".into(),
            current: 0,
            total,
        },
    );

    // Chunks embedded with another model (or before the model was recorded) live
    // in a different vector space and can no longer be searched; drop them so the
    // re-index below replaces them cleanly.
    let _ = rag_service.purge_not_model(&embedding_model, Some("confluence"));

    for (idx, page) in pages.iter().enumerate() {
        let page_id = page["id"].as_str().unwrap_or("").to_string();
        let title = page["title"].as_str().unwrap_or("").to_string();
        let storage_html = page["body"]["storage"]["value"].as_str().unwrap_or("");
        let version = page["version"]["number"].as_u64().map(|n| n.to_string());
        let page_url = format!(
            "{}/pages/viewpage.action?pageId={}",
            config.confluence.base_url.trim_end_matches('/'),
            page_id
        );
        let _ = app_handle.emit(
            "rag-progress",
            RagIndexProgress {
                source: "confluence".into(),
                status: "embedding".into(),
                message: format!("Memproses {} ({}/{})", title, idx + 1, total),
                current: idx as u32 + 1,
                total,
            },
        );
        let outcome = index_confluence_page(
            &rag_service,
            &client,
            &ConfluencePage {
                project_id: &project_id,
                embedding_model: &embedding_model,
                page_id: &page_id,
                title: &title,
                url: &page_url,
                space_key: &space_key,
                storage_html,
                document_type: "confluence_page",
                version: version.as_deref(),
            },
        )
        .await;
        match outcome {
            Ok(PageOutcome::Indexed { .. }) => indexed += 1,
            Ok(PageOutcome::Skipped) => skipped += 1,
            Err(e) => {
                first_error.get_or_insert(e.to_string());
                skipped += 1;
            }
        }
    }

    if indexed == 0 {
        if let Some(err) = first_error {
            return Err(err);
        }
    }

    let _ = rag_service.record_sync("confluence", &Utc::now().to_rfc3339());
    let _ = app_handle.emit(
        "rag-progress",
        RagIndexProgress {
            source: "confluence".into(),
            status: "done".into(),
            message: format!(
                "Selesai! {} halaman diindeks, {} dilewati.",
                indexed, skipped
            ),
            current: total,
            total,
        },
    );
    Ok(serde_json::json!({ "indexed": indexed, "skipped": skipped }))
}

#[tauri::command]
pub async fn rag_index_jira(
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    project_key: String,
    project_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let config = load_config(state.clone()).await?;
    if config.jira.base_url.is_empty() || config.jira.token.is_empty() {
        return Err("Jira belum dikonfigurasi.".into());
    }
    if config.ollama.endpoint.is_empty() {
        return Err("Ollama belum dikonfigurasi.".into());
    }

    let project_id = project_id
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| project_key.clone());
    let (client, embedding_model) = embedding_client(&state, &config).await?;
    let jira_service = state.jira_service.lock().await;
    let rag_service = state.rag_service.lock().await;
    let jira_client = jira_service
        .client(&config.jira)
        .map_err(|e| e.to_string())?;
    let total = 0u32;
    let _ = app_handle.emit(
        "rag-progress",
        RagIndexProgress {
            source: "jira".into(),
            status: "fetching".into(),
            message: "Mengambil issues dari Jira...".into(),
            current: 0,
            total,
        },
    );

    let mut indexed = 0u32;
    let mut skipped = 0u32;
    let mut first_error: Option<String> = None;
    let mut start_at = 0u32;
    let mut issues: Vec<serde_json::Value> = Vec::new();
    loop {
        let page: serde_json::Value = jira_client
            .api
            .get_json(
                "/search",
                &[
                    (
                        "jql",
                        format!("project = \"{}\" ORDER BY updated DESC", project_key),
                    ),
                    ("startAt", start_at.to_string()),
                    ("maxResults", "50".to_string()),
                    (
                        "fields",
                        "summary,description,status,priority,assignee,issuetype,labels,comment"
                            .to_string(),
                    ),
                ],
            )
            .await
            .map_err(|e| e.to_string())?;
        let batch = page["issues"].as_array().cloned().unwrap_or_default();
        let total_from_api = page["total"].as_u64().unwrap_or(batch.len() as u64) as usize;
        let batch_len = batch.len();
        issues.extend(batch);
        if issues.len() >= total_from_api || batch_len < 50 {
            break;
        }
        start_at += 50;
    }

    let _ = app_handle.emit(
        "rag-progress",
        RagIndexProgress {
            source: "jira".into(),
            status: "embedding".into(),
            message: "Mengindeks issue Jira...".into(),
            current: 0,
            total: issues.len() as u32,
        },
    );

    // Chunks embedded with another model (or before the model was recorded) live
    // in a different vector space and can no longer be searched; drop them so the
    // re-index below replaces them cleanly.
    let _ = rag_service.purge_not_model(&embedding_model, Some("jira"));

    for (idx, issue) in issues.iter().enumerate() {
        let key = issue["key"].as_str().unwrap_or("").to_string();
        let fields = &issue["fields"];
        let summary = fields["summary"].as_str().unwrap_or("").to_string();
        let mut text = vec![
            format!("[{}] {}", key, summary),
            format!(
                "Type: {}",
                fields["issuetype"]["name"].as_str().unwrap_or("-")
            ),
            format!(
                "Status: {}",
                fields["status"]["name"].as_str().unwrap_or("-")
            ),
            format!(
                "Priority: {}",
                fields["priority"]["name"].as_str().unwrap_or("-")
            ),
        ];
        if let Some(desc) = fields["description"].as_str() {
            text.push(format!("Description: {desc}"));
        }
        let full_text = text.join("\n");
        if full_text.trim().len() < 50 {
            skipped += 1;
            continue;
        }
        let chunks = chunk_text(&full_text);
        let issue_url = format!(
            "{}/browse/{}",
            config.jira.base_url.trim_end_matches('/'),
            key
        );
        let _ = app_handle.emit(
            "rag-progress",
            RagIndexProgress {
                source: "jira".into(),
                status: "embedding".into(),
                message: format!("Memproses {} ({}/{})", key, idx + 1, issues.len()),
                current: idx as u32 + 1,
                total: issues.len() as u32,
            },
        );
        let embeddings = match client
            .embed_batch(&chunks, &embedding_model, EmbedTask::Document)
            .await
        {
            Ok(v) => v,
            Err(e) => {
                first_error.get_or_insert(e.to_string());
                skipped += 1;
                continue;
            }
        };
        // Replace the issue's previous chunks (the count may have changed).
        let _ = rag_service.remove_namespace("jira", &key);
        for (i, (chunk, embedding)) in chunks.iter().zip(embeddings).enumerate() {
            rag_service
                .upsert_chunk(VectorChunk {
                    id: format!("jira-{}-{}", key, i),
                    source: "jira".into(),
                    source_id: key.clone(),
                    container_id: Some(project_key.clone()),
                    source_title: format!("{}: {}", key, summary),
                    source_url: issue_url.clone(),
                    content: chunk.clone(),
                    embedding,
                    indexed_at: Utc::now().to_rfc3339(),
                    code: None,
                    expires_at: None,
                    last_used_at: None,
                    embedding_model: Some(embedding_model.clone()),
                    project_id: Some(project_id.clone()),
                    document_type: Some("jira_issue".to_string()),
                    ..Default::default()
                })
                .map_err(|e| e.to_string())?;
        }
        indexed += 1;
    }

    if indexed == 0 {
        if let Some(err) = first_error {
            return Err(err);
        }
    }

    let _ = rag_service.record_sync("jira", &Utc::now().to_rfc3339());
    let _ = app_handle.emit(
        "rag-progress",
        RagIndexProgress {
            source: "jira".into(),
            status: "done".into(),
            message: format!(
                "Selesai! {} issues diindeks, {} dilewati.",
                indexed, skipped
            ),
            current: issues.len() as u32,
            total: issues.len() as u32,
        },
    );
    Ok(serde_json::json!({ "indexed": indexed, "skipped": skipped }))
}

#[tauri::command]
pub async fn rag_search(
    state: State<'_, AppState>,
    query: String,
    project_id: String,
) -> Result<Vec<RagSearchResult>, String> {
    // Reject before any embedding work: every query must carry a project (FR-007).
    if project_id.trim().is_empty() {
        return Err("project_id wajib diisi untuk pencarian.".into());
    }
    let config = load_config(state.clone()).await?;
    if config.ollama.endpoint.is_empty() {
        return Ok(vec![]);
    }
    let (client, embedding_model) = embedding_client(&state, &config).await?;
    let embedding = client
        .embed_task(&query, &embedding_model, EmbedTask::Query)
        .await
        .map_err(|e| e.to_string())?;
    let rag_service = state.rag_service.lock().await;
    let scope = ScopedQuery {
        project_id: &project_id,
        embedding_model: &embedding_model,
        min_similarity: Some(config.rag.thresholds.min_similarity),
        ..Default::default()
    };
    rag_service
        .search_project(&embedding, 5, &scope)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn rag_get_stats(state: State<'_, AppState>) -> Result<RagStats, String> {
    let config = load_config(state.clone()).await?;
    let rag_service = state.rag_service.lock().await;
    Ok(rag_service.stats_for_model(&config.rag.embedding_model))
}

#[tauri::command]
pub async fn rag_clear_index(
    state: State<'_, AppState>,
    source: Option<String>,
) -> Result<(), String> {
    let rag_service = state.rag_service.lock().await;
    rag_service
        .clear(source.as_deref())
        .map_err(|e| e.to_string())
}

/// Remove all Bitbucket PR code chunks from the RAG store (and prune expired
/// ones first). Returns `{ removed: N }`.
#[tauri::command]
pub async fn rag_clear_bitbucket(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let rag_service = state.rag_service.lock().await;
    let pruned = rag_service
        .prune_expired_bitbucket()
        .map_err(|e| e.to_string())?;
    rag_service
        .clear(Some("bitbucket"))
        .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "removed": (), "pruned": pruned }))
}
