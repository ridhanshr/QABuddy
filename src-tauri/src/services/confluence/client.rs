//! Confluence REST client. Ports `confluence-client.ts`: page fetch/update,
//! attachment upload/download, and Jira server-id detection via applinks.

use reqwest::Client;
use serde_json::{json, Value};

use crate::models::app_config::ConfluenceConfig;
use crate::services::error::{Result, ServiceError};
use crate::services::http::{auth_header, normalize_url};
use crate::services::text_utils::{parse_confluence_display_url, parse_confluence_page_id};

/// Low-level Confluence REST client.
#[derive(Clone)]
pub struct ConfluenceClient {
    pub base_url: String,
    config: ConfluenceConfig,
    http_client: Client,
}

impl ConfluenceClient {
    pub fn new(config: &ConfluenceConfig) -> Self {
        let base_url = normalize_url(&config.base_url);
        let mut builder = Client::builder().timeout(std::time::Duration::from_secs(120));
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(value) = auth_header(&config.auth_mode, &config.username, &config.token) {
            if let Ok(hv) = reqwest::header::HeaderValue::from_str(&value) {
                headers.insert(reqwest::header::AUTHORIZATION, hv);
            }
        }
        if let Ok(hv) = reqwest::header::HeaderValue::try_from("application/json") {
            headers.insert(reqwest::header::ACCEPT, hv);
        }
        builder = builder.default_headers(headers);
        let http_client = builder.build().unwrap_or_else(|_| Client::new());

        Self {
            base_url,
            config: config.clone(),
            http_client,
        }
    }

    fn url(&self, path: &str) -> String {
        // `path` is expected to be absolute from the host root (starts with /rest/...).
        format!("{}{}", self.base_url, path)
    }

    /// Probe `/rest/api/user/current`; returns a human-readable status string.
    pub async fn validate_connection(&self) -> Result<String> {
        let resp = self
            .http_client
            .get(self.url("/rest/api/user/current"))
            .send()
            .await
            .map_err(ServiceError::from)?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(ServiceError::Api(format!("HTTP {status}")));
        }
        let name = body
            .get("displayName")
            .and_then(|v| v.as_str())
            .or_else(|| body.get("username").and_then(|v| v.as_str()))
            .unwrap_or("connected");
        Ok(format!("Connected as {name}"))
    }

    /// Fetch a page with storage+view body, version, and space.
    pub async fn get_page(&self, page_id: &str) -> Result<Value> {
        let path = format!(
            "/rest/api/content/{page_id}?expand=body.storage,body.view,version,space,ancestors,history"
        );
        let resp = self
            .http_client
            .get(self.url(&path))
            .send()
            .await
            .map_err(ServiceError::from)?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let snippet = if text.len() > 500 {
                &text[..500]
            } else {
                &text
            };
            return Err(ServiceError::Api(format!("HTTP {status}: {snippet}")));
        }
        serde_json::from_str::<Value>(&text).map_err(ServiceError::from)
    }

    /// Fetch all direct child pages for a page, including their bodies and hierarchy metadata.
    pub async fn list_child_pages(&self, page_id: &str) -> Result<Vec<Value>> {
        let mut start = 0usize;
        let limit = 50usize;
        let mut pages = Vec::new();
        loop {
            let path = format!(
                "/rest/api/content/{page_id}/child/page?start={start}&limit={limit}&expand=body.storage,body.view,version,space,ancestors,history"
            );
            let resp = self
                .http_client
                .get(self.url(&path))
                .send()
                .await
                .map_err(ServiceError::from)?;
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(ServiceError::Api(format!("HTTP {status}")));
            }
            let items = body
                .get("results")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let count = items.len();
            pages.extend(items);
            if count < limit {
                break;
            }
            start += limit;
        }
        Ok(pages)
    }

    /// Direct child pages as `(id, title)` only: no body, no expand. Used to check whether a
    /// page has children before deciding to read them.
    pub async fn list_child_titles(&self, page_id: &str) -> Result<Vec<(String, String)>> {
        let mut start = 0usize;
        let limit = 50usize;
        let mut out = Vec::new();
        loop {
            let path = format!("/rest/api/content/{page_id}/child/page?start={start}&limit={limit}");
            let resp = self.http_client.get(self.url(&path)).send().await.map_err(ServiceError::from)?;
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(ServiceError::Api(format!("HTTP {status}")));
            }
            let items = body.get("results").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let count = items.len();
            out.extend(items.iter().map(|p| {
                (p["id"].as_str().unwrap_or("").to_string(), p["title"].as_str().unwrap_or("").to_string())
            }));
            if count < limit {
                break;
            }
            start += limit;
        }
        Ok(out)
    }

    /// Look up a page by space key + title.
    pub async fn get_page_by_title(&self, space_key: &str, title: &str) -> Result<Value> {
        let title_enc = url::form_urlencoded::byte_serialize(title.as_bytes()).collect::<String>();
        let path = format!(
            "/rest/api/content?spaceKey={space_key}&title={title_enc}&expand=body.storage,body.view,version,space"
        );
        let resp = self
            .http_client
            .get(self.url(&path))
            .send()
            .await
            .map_err(ServiceError::from)?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(ServiceError::Api(format!("HTTP {status}")));
        }
        let results = body.get("results").and_then(|v| v.as_array());
        if let Some(arr) = results {
            if let Some(first) = arr.first() {
                return Ok(first.clone());
            }
        }
        Err(ServiceError::NotFound(format!(
            "Page not found with title \"{title}\" in space \"{space_key}\"."
        )))
    }

    /// Resolve a user-facing Confluence URL to the underlying page payload.
    pub async fn get_page_by_url(&self, url: &str) -> Result<Value> {
        if let Some(page_id) = parse_confluence_page_id(url) {
            return self.get_page(&page_id).await;
        }
        if let Some((space_key, title)) = parse_confluence_display_url(url) {
            return self.get_page_by_title(&space_key, &title).await;
        }
        if url::Url::parse(url)
            .ok()
            .is_some_and(|parsed| parsed.path().starts_with("/x/"))
        {
            let response = self
                .http_client
                .get(url)
                .send()
                .await
                .map_err(ServiceError::from)?;
            let resolved_url = response.url().to_string();
            if resolved_url != url {
                if let Some(page_id) = parse_confluence_page_id(&resolved_url) {
                    return self.get_page(&page_id).await;
                }
                if let Some((space_key, title)) = parse_confluence_display_url(&resolved_url) {
                    return self.get_page_by_title(&space_key, &title).await;
                }
            }
        }
        Err(ServiceError::NotFound(format!(
            "Unsupported Confluence URL: {url}"
        )))
    }

    /// List pages for a space key or ancestor/page id.
    pub async fn list_pages(&self, space_or_page_id: &str) -> Result<Vec<Value>> {
        let is_numeric = space_or_page_id.chars().all(|c| c.is_ascii_digit());
        let mut start = 0u32;
        let limit = 50u32;
        let mut out = Vec::new();
        loop {
            let path = if is_numeric {
                let cql = format!(
                    "(id={} OR ancestor={}) AND type=page",
                    space_or_page_id, space_or_page_id
                );
                format!(
                    "/rest/api/content/search?cql={}&start={start}&limit={limit}&expand=body.storage,body.view,version,space,ancestors,history",
                    url::form_urlencoded::byte_serialize(cql.as_bytes()).collect::<String>()
                )
            } else {
                format!(
                    "/rest/api/content?spaceKey={}&type=page&status=current&start={start}&limit={limit}&expand=body.storage,space",
                    url::form_urlencoded::byte_serialize(space_or_page_id.as_bytes()).collect::<String>()
                )
            };
            let resp = self
                .http_client
                .get(self.url(&path))
                .send()
                .await
                .map_err(ServiceError::from)?;
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(ServiceError::Api(format!("HTTP {status}")));
            }
            let items = body
                .get("results")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let total = body
                .get("size")
                .and_then(|v| v.as_u64())
                .unwrap_or(items.len() as u64) as usize;
            let count = items.len();
            out.extend(items);
            if out.len() >= total || count < limit as usize {
                break;
            }
            start += limit;
        }
        Ok(out)
    }

    /// Update a page's storage body, bumping the version number.
    /// On HTTP 409 (version conflict caused by concurrent edits), automatically
    /// re-fetches the latest version and retries up to 3 times.
    pub async fn update_page(
        &self,
        page_id: &str,
        title: &str,
        content: &str,
        version: u32,
    ) -> Result<Value> {
        let mut current_version = version;
        let max_retries = 3;
        for attempt in 0..=max_retries {
            let body = json!({
                "type": "page",
                "title": title,
                "version": { "number": current_version + 1 },
                "body": {
                    "storage": {
                        "value": content,
                        "representation": "storage",
                    }
                }
            });
            let path = format!("/rest/api/content/{page_id}");
            let resp = self
                .http_client
                .put(self.url(&path))
                .json(&body)
                .send()
                .await
                .map_err(ServiceError::from)?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();

            if status.is_success() {
                return serde_json::from_str::<Value>(&text).map_err(ServiceError::from);
            }

            // 409 = version conflict (someone else edited concurrently) — re-fetch and retry
            if status.as_u16() == 409 && attempt < max_retries {
                eprintln!(
                    "[update_page] 409 conflict on attempt {attempt}, re-fetching page version..."
                );
                if let Ok(page) = self.get_page(page_id).await {
                    current_version = page["version"]["number"]
                        .as_u64()
                        .unwrap_or(current_version as u64)
                        as u32;
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                continue;
            }

            // 400 = bad request, usually malformed XHTML in the existing page content
            if status.as_u16() == 400 {
                let snippet = if text.len() > 300 {
                    &text[..300]
                } else {
                    &text
                };
                eprintln!("[update_page] 400 error: {snippet}");
                // Extract column position and print context window for debugging
                let col: usize = text
                    .find("[1,")
                    .and_then(|p| text[p + 3..].split(']').next())
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                eprintln!(
                    "[update_page] content first 500: {:?}",
                    &content[..content.len().min(500)]
                );
                let context_snippet = if col > 0 && col <= content.len() {
                    let start = col.saturating_sub(120);
                    let end = (col + 80).min(content.len());
                    let ctx = &content[start..end];
                    eprintln!("[update_page] content near col {col}: {:?}", ctx);
                    format!(" | HTML at col {col}: {:?}", ctx)
                } else {
                    String::new()
                };
                return Err(ServiceError::Api(format!(
                    "Confluence menolak konten (HTTP 400).{context_snippet} | Detail: {snippet}"
                )));
            }

            let snippet = if text.len() > 500 {
                &text[..500]
            } else {
                &text
            };
            return Err(ServiceError::Api(format!("HTTP {status}: {snippet}")));
        }
        Err(ServiceError::Api("Gagal update halaman Confluence setelah beberapa percobaan — halaman sedang diedit orang lain, coba beberapa saat lagi.".into()))
    }

    /// List attachments (up to 100) for a page.
    pub async fn get_attachments(&self, page_id: &str) -> Result<Vec<Value>> {
        let mut all_results: Vec<Value> = Vec::new();
        let mut start = 0usize;
        let limit = 200usize;
        loop {
            let path = format!(
                "/rest/api/content/{page_id}/child/attachment?limit={limit}&start={start}&expand=version"
            );
            let resp = self
                .http_client
                .get(self.url(&path))
                .send()
                .await
                .map_err(ServiceError::from)?;
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let results = body
                .get("results")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let count = results.len();
            all_results.extend(results);
            // Stop if this page returned fewer items than the limit (last page)
            if count < limit {
                break;
            }
            start += limit;
        }
        Ok(all_results)
    }

    /// Download an attachment by its `/download/...` path and return raw bytes.
    pub async fn download_attachment(&self, download_path: &str) -> Result<Vec<u8>> {
        let resp = self
            .http_client
            .get(self.url(download_path))
            .send()
            .await
            .map_err(ServiceError::from)?;
        let status = resp.status();
        let bytes = resp.bytes().await.map_err(ServiceError::from)?.to_vec();
        if !status.is_success() {
            return Err(ServiceError::Api(format!("HTTP {status}")));
        }
        Ok(bytes)
    }

    /// Upload an attachment (raw bytes) to a page.
    ///
    /// Retries up to 2 times on transient 5xx responses — Confluence Server
    /// frequently answers attachment uploads with HTTP 500 under concurrent
    /// writes to the same page. The error message includes the response body
    /// snippet so server-side causes are visible in the app log.
    ///
    /// If the server rejects the upload with "Cannot add a new attachment with
    /// same file name as an existing attachment" (duplicate-handling set to
    /// "fail" instead of "replace"), the existing attachment is DELETED and
    /// the upload is retried so the new content always wins.
    pub async fn upload_attachment(
        &self,
        page_id: &str,
        filename: &str,
        data: Vec<u8>,
    ) -> Result<Value> {
        let path = format!("/rest/api/content/{page_id}/child/attachment");
        let max_attempts = 4;
        let mut last_error = String::new();

        for attempt in 1..=max_attempts {
            // multipart form, requires X-Atlassian-Token: nocheck.
            // The form (and its byte part) is rebuilt per attempt.
            let part = reqwest::multipart::Part::bytes(data.clone())
                .file_name(filename.to_string())
                .mime_str("application/octet-stream")
                .map_err(ServiceError::from)?;
            let form = reqwest::multipart::Form::new()
                .text("comment", "Uploaded via QA Buddy".to_string())
                .part("file", part);

            let resp = self
                .http_client
                .post(self.url(&path))
                .header("X-Atlassian-Token", "nocheck")
                .multipart(form)
                .send()
                .await
                .map_err(ServiceError::from)?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();

            if status.is_success() {
                let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                return Ok(body
                    .get("results")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .cloned()
                    .unwrap_or(Value::Null));
            }

            let snippet = if text.len() > 300 { &text[..300] } else { &text };
            last_error = format!("HTTP {status}: {snippet}");

            // Duplicate filename (server configured to reject duplicates):
            // delete the existing attachment, then retry the upload.
            if text.to_lowercase()
                .contains("same file name as an existing attachment")
            {
                log::info!(
                    "[upload_attachment] {filename} sudah ada di page — hapus attachment existing lalu upload ulang..."
                );
                if let Err(e) = self.delete_attachment_by_title(page_id, filename).await {
                    log::warn!(
                        "[upload_attachment] gagal menghapus attachment existing {filename}: {e}"
                    );
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                continue;
            }

            let transient = matches!(status.as_u16(), 500 | 502 | 503 | 504);
            if transient && attempt < max_attempts {
                log::warn!(
                    "[upload_attachment] {filename} → {status} (percobaan {attempt}), retry..."
                );
                tokio::time::sleep(std::time::Duration::from_millis(750 * attempt as u64)).await;
                continue;
            }
            break;
        }

        Err(ServiceError::Api(format!("API error: {last_error}")))
    }

    /// Delete the attachment on `page_id` whose title equals `title`.
    /// No-op if no attachment with that title exists.
    pub async fn delete_attachment_by_title(&self, page_id: &str, title: &str) -> Result<()> {
        let attachments = self.get_attachments(page_id).await?;
        let Some(att) = attachments
            .iter()
            .find(|a| a["title"].as_str() == Some(title))
            .cloned()
        else {
            return Ok(());
        };
        let Some(id) = att["id"].as_str().map(|s| s.to_string()) else {
            return Ok(());
        };
        let path = format!("/rest/api/content/{page_id}/child/attachment/{id}");
        let resp = self
            .http_client
            .delete(self.url(&path))
            .send()
            .await
            .map_err(ServiceError::from)?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let snippet = if text.len() > 200 { &text[..200] } else { &text };
            return Err(ServiceError::Api(format!("HTTP {status}: {snippet}")));
        }
        log::info!("[delete_attachment] attachment '{title}' (id {id}) dihapus dari page {page_id}");
        Ok(())
    }

    /// Resolve the Jira application-link server id via the applinks REST API.
    pub async fn detect_jira_server_id(&self) -> Option<String> {
        let candidates = [
            "/rest/applinks/3.0/applinks",
            "/rest/applinks/latest/listApplicationlinks",
            "/rest/applinks/1.0/listApplicationlinks",
        ];
        for path in candidates {
            let resp = self
                .http_client
                .get(self.url(path))
                .header("Accept", "application/json, application/xml, text/xml")
                .send()
                .await;
            let resp = match resp {
                Ok(r) => r,
                Err(_) => continue,
            };
            // 401/403 → try next candidate.
            let status = resp.status().as_u16();
            if status == 401 || status == 403 {
                continue;
            }
            let text = resp.text().await.unwrap_or_default();
            if let Some(id) = extract_jira_server_id(&text) {
                return Some(id);
            }
        }
        None
    }
}

/// Parse a Jira server id out of an applinks response (XML or JSON).
/// Ports `ConfluenceClient.extractJiraServerIdFromAppLinksResponse`.
pub fn extract_jira_server_id(payload: &str) -> Option<String> {
    let decoded = decode_xml_entities(payload);
    // XML form: <application> ... <typeId>jira</typeId> ... <id>xxx</id> ... </application>
    let app_re = regex::Regex::new(r"(?is)<application>[\s\S]*?</application>").unwrap();
    let jira_type_re = regex::Regex::new(r"(?i)<typeId>\s*jira\s*</typeId>").unwrap();
    let id_re = regex::Regex::new(r"(?i)<id>\s*([^<]+?)\s*</id>").unwrap();
    for block in app_re.find_iter(&decoded) {
        let block = block.as_str();
        let is_jira = jira_type_re.is_match(block);
        if !is_jira {
            continue;
        }
        if let Some(c) = id_re.captures(block) {
            let id = c[1].trim().to_string();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    // JSON form: try parsing and recurse for a jira-typed entry.
    if let Ok(value) = serde_json::from_str::<Value>(payload) {
        return find_jira_id_in_json(&value);
    }
    None
}

fn find_jira_id_in_json(value: &Value) -> Option<String> {
    match value {
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_jira_id_in_json(item) {
                    return Some(found);
                }
            }
            None
        }
        Value::Object(obj) => {
            let type_str = obj
                .get("typeId")
                .or_else(|| obj.get("type"))
                .or_else(|| obj.get("application").and_then(|a| a.get("typeId")))
                .or_else(|| obj.get("application").and_then(|a| a.get("type")))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let id = obj
                .get("id")
                .or_else(|| obj.get("application").and_then(|a| a.get("id")))
                .or_else(|| obj.get("serverId"))
                .or_else(|| obj.get("applicationId"))
                .and_then(|v| v.as_str());
            if type_str.contains("jira") {
                if let Some(id) = id {
                    let id = id.trim().to_string();
                    if !id.is_empty() {
                        return Some(id);
                    }
                }
            }
            for (_, nested) in obj {
                if let Some(found) = find_jira_id_in_json(nested) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
