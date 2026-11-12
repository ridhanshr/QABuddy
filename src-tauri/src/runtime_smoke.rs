#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::Utc;
    use uuid::Uuid;

    use crate::models::app_config::AppConfig;
    use crate::models::misc::ParseConfluenceEntriesOptions;
    use crate::services::confluence::ConfluenceService;
    use crate::services::jira::JiraService;
    use crate::services::ollama::OllamaService;
    use crate::services::qa::QaService;
    use crate::services::rag::{RagService, VectorChunk};
    use crate::services::text_utils::{chunk_content, strip_html};

    fn load_runtime_config() -> AppConfig {
        let appdata = std::env::var("APPDATA").expect("APPDATA is not set");
        let path = PathBuf::from(appdata)
            .join("qa-buddy-desktop")
            .join("qa-buddy-config.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read runtime config at {}: {e}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|e| panic!("failed to parse runtime config at {}: {e}", path.display()))
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn live_runtime_smoke() {
        let config = load_runtime_config();
        let mut blockers: Vec<String> = Vec::new();

        assert!(
            !config.jira.base_url.trim().is_empty(),
            "jira base url missing from runtime config"
        );
        assert!(
            !config.confluence.base_url.trim().is_empty(),
            "confluence base url missing from runtime config"
        );
        assert!(
            !config.ollama.endpoint.trim().is_empty(),
            "ollama endpoint missing from runtime config"
        );

        let qa = QaService::new();
        let status = qa.test_connections(&config).await;
        println!(
            "connection status: jira={} confluence={} ollama={}",
            status.jira.ok, status.confluence.ok, status.ollama.ok
        );
        if !status.jira.ok {
            blockers.push(format!("jira connectivity failed: {}", status.jira.message));
        }
        if !status.confluence.ok {
            blockers.push(format!(
                "confluence connectivity failed: {}",
                status.confluence.message
            ));
        }
        assert!(
            status.ollama.ok,
            "ollama connectivity failed: {}",
            status.ollama.message
        );

        let jira = JiraService::new();
        match jira.get_projects(&config.jira).await {
            Ok(projects) => {
                println!("jira projects returned: {}", projects.len());
                if projects.is_empty() {
                    blockers.push("jira returned no projects".to_string());
                }
                if !projects
                    .iter()
                    .any(|project| project.key.eq_ignore_ascii_case(&config.jira.project_key))
                {
                    blockers.push(format!(
                        "jira project {} not found in returned project list",
                        config.jira.project_key
                    ));
                }
            }
            Err(e) => blockers.push(format!("jira project query failed: {e}")),
        }

        let jql = format!(
            "project = \"{}\" ORDER BY updated DESC",
            config.jira.project_key
        );
        match jira.find_issues_by_jql(&config.jira, &jql, 5).await {
            Ok(issues) => {
                println!("jira issues returned: {}", issues.len());
                if issues.is_empty() {
                    blockers.push("jira returned no issues for smoke query".to_string());
                }
            }
            Err(e) => blockers.push(format!("jira issue query failed: {e}")),
        }

        let confluence = ConfluenceService::new();
        let mut preview: Option<(String, String, u32)> = None;
        let mut chunk_text: Option<String> = None;
        match confluence
            .parse_confluence_entries(
                None,
                &config.confluence,
                &config.confluence.target_page_id,
                &ParseConfluenceEntriesOptions {
                    debug: false,
                    include_images: false,
                    include_jira_server_id: false,
                    update_from_confluence: false,
                },
            )
            .await
        {
            Ok(parse) => {
                println!(
                    "confluence parse: page={} title={} entries={}",
                    parse.page_id,
                    parse.page_title,
                    parse.entries.len()
                );
                if !parse.content_loaded {
                    blockers.push("confluence page content was not loaded".to_string());
                }
                if parse.page_title.trim().is_empty() {
                    blockers.push("confluence page title is empty".to_string());
                }
            }
            Err(e) => blockers.push(format!("confluence parse failed: {e}")),
        }

        match confluence
            .get_page_preview(&config.confluence, &config.confluence.target_page_id)
            .await
        {
            Ok(page) => {
                let plain = strip_html(&page.1);
                let chunks = chunk_content(&plain, 800);
                let text = chunks
                    .first()
                    .cloned()
                    .unwrap_or_else(|| plain.chars().take(800).collect());
                if text.trim().is_empty() {
                    blockers.push("confluence body produced an empty chunk".to_string());
                } else {
                    chunk_text = Some(text);
                    preview = Some(page);
                }
            }
            Err(e) => blockers.push(format!("confluence preview failed: {e}")),
        }

        let ollama = OllamaService::new();
        if let (Some(page), Some(chunk_text)) = (preview, chunk_text) {
            let embed_model = config.defect_embed_model();
            let client = ollama
                .client_for(&config.ollama.endpoint, embed_model)
                .await;
            match client.embed(&chunk_text, Some(embed_model)).await {
                Ok(embedding) => {
                    println!("ollama embedding dims: {}", embedding.len());
                    if embedding.is_empty() {
                        blockers.push("ollama returned an empty embedding".to_string());
                    } else {
                        let rag_store = RagService::open(
                            std::env::temp_dir()
                                .join(format!("qa-buddy-rag-smoke-{}", Uuid::new_v4())),
                        );
                        if let Err(e) = rag_store.upsert_chunk(VectorChunk {
                            id: format!("smoke-{}", Uuid::new_v4()),
                            source: "confluence".into(),
                            source_id: config.confluence.target_page_id.clone(),
                            container_id: Some(config.confluence.space_key.clone()),
                            source_title: page.0.clone(),
                            source_url: format!(
                                "{}/pages/viewpage.action?pageId={}",
                                config.confluence.base_url.trim_end_matches('/'),
                                config.confluence.target_page_id
                            ),
                            content: chunk_text.clone(),
                            embedding: embedding.clone(),
                            indexed_at: Utc::now().to_rfc3339(),
                            code: None,
                            expires_at: None,
                            last_used_at: None,
                            ..Default::default()
                        }) {
                            blockers.push(format!("rag upsert failed: {e}"));
                        } else {
                            let results = rag_store.search(&embedding, 1, Some("confluence"));
                            println!("rag search results: {}", results.len());
                            if results.is_empty() {
                                blockers.push(
                                    "rag search did not return the indexed chunk".to_string(),
                                );
                            } else if results[0].score <= 0.0 {
                                blockers.push("rag search score was not positive".to_string());
                            }
                        }
                    }
                }
                Err(e) => blockers.push(format!("ollama embedding failed: {e}")),
            }
        }

        if !blockers.is_empty() {
            println!("smoke blockers:");
            for blocker in blockers {
                println!(" - {blocker}");
            }
        }
    }

    fn load_app_config() -> AppConfig {
        let appdata = std::env::var("APPDATA").expect("APPDATA is not set");
        for dir in ["com.qabuddy.desktop", "qa-buddy-desktop"] {
            let path = PathBuf::from(&appdata).join(dir).join("qa-buddy-config.json");
            if path.exists() {
                let raw = std::fs::read_to_string(&path).expect("failed to read app config");
                return serde_json::from_str(&raw).expect("failed to parse app config");
            }
        }
        panic!("qa-buddy-config.json not found under %APPDATA%");
    }

    /// Minimal CSV reader (quoted fields, doubled quotes, newlines inside quotes).
    fn parse_csv(text: &str) -> Vec<Vec<String>> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut row: Vec<String> = Vec::new();
        let mut field = String::new();
        let mut quoted = false;
        let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
        while let Some(c) = chars.next() {
            if quoted {
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        field.push('"');
                        chars.next();
                    } else {
                        quoted = false;
                    }
                } else {
                    field.push(c);
                }
            } else {
                match c {
                    '"' => quoted = true,
                    ',' => row.push(std::mem::take(&mut field)),
                    '\r' => {}
                    '\n' => {
                        row.push(std::mem::take(&mut field));
                        rows.push(std::mem::take(&mut row));
                    }
                    _ => field.push(c),
                }
            }
        }
        if !field.is_empty() || !row.is_empty() {
            row.push(field);
            rows.push(row);
        }
        rows
    }

    fn alnum_lower(s: &str) -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect()
    }

    /// End-to-end check of the Confluence re-index path. Re-indexes the pages listed in
    /// `tools/embedding-eval/corpus_pages.txt` through `index_confluence_page` (the code the
    /// `rag_index_confluence` command runs) into a throw-away store, then measures retrieval
    /// with the real `embed_task` + `search_model`. Prints counts and scores only, never
    /// document text. Needs live Confluence and Ollama:
    ///
    /// `cargo test --lib live_rag_reindex_smoke -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn live_rag_reindex_smoke() {
        use crate::services::rag::EmbedTask;
        use crate::services::rag_indexer::{index_confluence_page, ConfluencePage, PageOutcome};

        let config = load_app_config();
        assert!(!config.confluence.base_url.trim().is_empty(), "confluence not configured");
        assert!(!config.ollama.endpoint.trim().is_empty(), "ollama not configured");
        let embed_model = config.rag.embedding_model.trim().to_string();
        assert!(!embed_model.is_empty(), "rag.embeddingModel not chosen in Settings");

        let tools = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("tools")
            .join("embedding-eval");
        let corpus = std::fs::read_to_string(tools.join("corpus_pages.txt"))
            .expect("tools/embedding-eval/corpus_pages.txt missing");
        let ids: Vec<String> = corpus
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect();

        let confluence = ConfluenceService::new();
        let ollama = OllamaService::new();
        let client = ollama
            .client_for(&config.ollama.endpoint, &embed_model)
            .await;
        let store = std::env::temp_dir().join(format!("qa-buddy-rag-reindex-{}", Uuid::new_v4()));
        let rag = RagService::open(store.clone());

        let (mut fetched, mut failed, mut indexed, mut skipped, mut errors, mut chunk_total) =
            (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        let started = std::time::Instant::now();
        for id in &ids {
            let page = match confluence.get_page(&config.confluence, id).await {
                Ok(p) => p,
                Err(_) => {
                    failed += 1;
                    continue;
                }
            };
            fetched += 1;
            let title = page["title"].as_str().unwrap_or("").to_string();
            let storage = page["body"]["storage"]["value"].as_str().unwrap_or("").to_string();
            let url = format!(
                "{}/pages/viewpage.action?pageId={}",
                config.confluence.base_url.trim_end_matches('/'),
                id
            );
            let outcome = index_confluence_page(
                &rag,
                &client,
                &ConfluencePage {
                    project_id: &config.confluence.space_key,
                    embedding_model: &embed_model,
                    page_id: id,
                    title: &title,
                    url: &url,
                    space_key: &config.confluence.space_key,
                    storage_html: &storage,
                    document_type: "confluence_page",
                    version: None,
                },
            )
            .await;
            match outcome {
                Ok(PageOutcome::Indexed { chunks }) => {
                    indexed += 1;
                    chunk_total += chunks;
                }
                Ok(PageOutcome::Skipped) => skipped += 1,
                Err(_) => errors += 1,
            }
        }
        let secs = started.elapsed().as_secs_f64();
        let stats = rag.stats_for_model(&embed_model);
        println!(
            "reindex: pages listed={} fetched={} fetch_failed={} indexed={} skipped={} index_errors={}",
            ids.len(), fetched, failed, indexed, skipped, errors
        );
        println!(
            "reindex: chunks={} stored={} seconds={:.1} ms_per_chunk={:.0} stale_chunks={} model={}",
            chunk_total,
            stats.total_chunks,
            secs,
            if chunk_total > 0 { secs * 1000.0 / chunk_total as f64 } else { 0.0 },
            stats.stale_chunks,
            stats.embedding_model
        );
        println!("reindex: embedding_model_counts={:?}", rag.embedding_model_counts());
        assert!(indexed > 0, "no page was indexed");
        assert_eq!(errors, 0, "some pages failed to embed");
        assert_eq!(stats.stale_chunks, 0, "freshly indexed store must have no stale chunks");

        // Retrieval through the real query path, scored at passage level (the chunk text
        // contains the start of the source passage) so it is comparable to the Python harness.
        let (mut cases, mut hit1, mut hit3, mut hit5, mut rr) = (0usize, 0usize, 0usize, 0usize, 0.0f64);
        for file in ["retrieval_labels.csv", "retrieval_labels_b.csv"] {
            let Ok(text) = std::fs::read_to_string(tools.join("labels").join(file)) else { continue };
            let rows = parse_csv(&text);
            let Some(header) = rows.first() else { continue };
            let col = |name: &str| header.iter().position(|h| h.trim() == name);
            let (Some(q), Some(g), Some(em), Some(rs)) = (
                col("query"),
                col("gold_page_id"),
                col("expect_missing"),
                col("review_source"),
            ) else { continue };
            for row in rows.iter().skip(1) {
                if row.get(em).map(|s| s.trim()) == Some("1") || row.len() <= rs.max(q).max(g) {
                    continue;
                }
                let key: String = alnum_lower(&row[rs]).chars().take(80).collect();
                if key.is_empty() {
                    continue;
                }
                let Ok(embedding) = client
                    .embed_task(&row[q], &embed_model, EmbedTask::Query)
                    .await
                else { continue };
                let results = rag.search_model(&embedding, 5, Some("confluence"), &embed_model);
                cases += 1;
                let marker = format!("pageId={}", row[g].trim());
                let rank = results
                    .iter()
                    .position(|r| r.source_url.ends_with(&marker) && alnum_lower(&r.content).contains(&key))
                    .map(|p| p + 1);
                if let Some(rank) = rank {
                    rr += 1.0 / rank as f64;
                    hit1 += (rank <= 1) as usize;
                    hit3 += (rank <= 3) as usize;
                    hit5 += (rank <= 5) as usize;
                }
            }
        }
        let n = cases.max(1) as f64;
        println!(
            "retrieval (passage-level, {} cases): R@1={:.3} R@3={:.3} R@5={:.3} MRR={:.3}",
            cases,
            hit1 as f64 / n,
            hit3 as f64 / n,
            hit5 as f64 / n,
            rr / n
        );
        assert!(cases > 0, "no retrieval labels found");
        assert!(
            hit5 as f64 / n >= 0.75,
            "passage recall@5 {:.3} fell below 0.75",
            hit5 as f64 / n
        );

        drop(rag);
        let _ = std::fs::remove_dir_all(store);
    }
}
