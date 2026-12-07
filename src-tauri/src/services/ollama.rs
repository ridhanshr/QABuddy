//! Ollama service + HTTP client. Ports `ollama-client.ts` and
//! `ollama-service.ts`. Low-level HTTP talks to the local Ollama REST API
//! (`/api/tags`, `/api/generate`, `/api/chat`, `/api/embeddings`); the
//! high-level service wraps prompts (see `prompts.rs`) for bug polishing, JQL
//! generation, test-case extraction, dashboard insight and chat.

use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;

use crate::models::app_config::OllamaConfig;
use crate::models::chat::ChatHistoryMessage;
use crate::services::error::{Result, ServiceError};
use crate::services::http::normalize_url;
use crate::services::prompts;
use crate::services::rag::{embedding_prompt, EmbedTask};
use crate::services::text_utils::{chunk_content, deduplicate_test_cases};

const DEFAULT_TIMEOUT_SECS: u64 = 5;
const GENERATE_TIMEOUT_SECS: u64 = 600;
/// Texts per `/api/embed` request.
const EMBED_BATCH_SIZE: usize = 16;

/// Error text for a non-success Ollama reply. A 404 "model not found" names the model
/// and tells the user how to fix it; nothing falls back to another model.
pub fn http_error_message(endpoint: &str, status: reqwest::StatusCode, model: &str, body: &str) -> String {
    if status == reqwest::StatusCode::NOT_FOUND && body.to_ascii_lowercase().contains("not found") {
        return format!(
            "[OllamaClient] Model '{model}' belum terpasang di Ollama. Jalankan `ollama pull {model}` atau pilih model lain di Settings. ({endpoint} HTTP {status}: {body})"
        );
    }
    format!("[OllamaClient] {endpoint} returned HTTP {status} for model={model}: {body}")
}
/// Low-level client for the local Ollama REST API.
#[derive(Clone)]
pub struct OllamaClient {
    endpoint: String,
    model: String,
}

#[derive(Debug, Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<TagsModel>,
}

#[derive(Debug, Deserialize)]
struct TagsModel {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GenerateResponse {
    #[serde(default)]
    response: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    message: Option<ChatMessage>,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    #[allow(dead_code)]
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct EmbedBatchResponse {
    #[serde(default)]
    embeddings: Vec<Vec<f64>>,
}

#[derive(Debug, Deserialize)]
struct EmbeddingsResponse {
    #[serde(default)]
    embedding: Vec<f64>,
}

impl OllamaClient {
    pub fn new(endpoint: &str, model: &str) -> Self {
        let endpoint = normalize_url(endpoint.trim_end_matches("/api/generate"));
        Self {
            endpoint,
            model: model.to_string(),
        }
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// The model for one call: the override if non-empty, else the client model. Empty means
    /// the user has not chosen one in Settings, so no request is sent.
    fn pick_model<'a>(&'a self, model_override: Option<&'a str>) -> std::result::Result<&'a str, String> {
        let m = model_override
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or(self.model.trim());
        if m.is_empty() {
            return Err(crate::models::app_config::NO_MODEL_MSG.to_string());
        }
        Ok(m)
    }

    fn short_client(&self) -> Result<Client> {
        Client::builder()
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .build()
            .map_err(ServiceError::from)
    }

    fn long_client(&self) -> Result<Client> {
        Client::builder()
            .timeout(Duration::from_secs(GENERATE_TIMEOUT_SECS))
            .build()
            .map_err(ServiceError::from)
    }

    pub async fn validate_connection(&self) -> Result<String> {
        self.validate_connection_with_timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .await
    }

    pub async fn validate_connection_with_timeout(&self, timeout: Duration) -> Result<String> {
        let client = Client::builder()
            .timeout(timeout)
            .build()
            .map_err(ServiceError::from)?;
        let resp: TagsResponse = client
            .get(format!("{}/api/tags", self.endpoint))
            .send()
            .await
            .map_err(ServiceError::from)?
            .json()
            .await
            .map_err(ServiceError::from)?;
        Ok(format!(
            "Ollama ready, {} model(s) available",
            resp.models.len()
        ))
    }

    /// Every model `/api/tags` returns, names exactly as Ollama shows them, sorted.
    /// Unlike `get_available_models`, a failure is reported instead of becoming an empty list.
    pub async fn list_models(&self) -> std::result::Result<Vec<String>, String> {
        let url = format!("{}/api/tags", self.endpoint);
        let fail = |why: String| format!("Tidak bisa membaca daftar model dari Ollama di {} ({why}). Pastikan Ollama berjalan.", self.endpoint);
        let client = self.short_client().map_err(|e| fail(e.to_string()))?;
        let resp = client.get(&url).send().await.map_err(|e| fail(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(fail(format!("HTTP {}", resp.status())));
        }
        let parsed: TagsResponse = resp.json().await.map_err(|e| fail(e.to_string()))?;
        let mut names: Vec<String> = parsed.models.into_iter().map(|m| m.name).collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    pub async fn get_available_models(&self) -> Vec<String> {
        self.list_models().await.unwrap_or_default()
    }

    pub async fn generate_text(
        &self,
        prompt: &str,
        json_format: bool,
        temperature: Option<f64>,
        model_override: Option<&str>,
    ) -> Option<String> {
        self.generate_text_with_ctx(prompt, json_format, temperature, model_override, None)
            .await
    }

    pub async fn generate_text_with_ctx(
        &self,
        prompt: &str,
        json_format: bool,
        temperature: Option<f64>,
        model_override: Option<&str>,
        num_ctx: Option<u32>,
    ) -> Option<String> {
        self.generate_text_result(prompt, json_format, temperature, model_override, num_ctx)
            .await
            .ok()
    }

    /// Like [`generate_text_with_ctx`](Self::generate_text_with_ctx) but returns the
    /// real cause on failure, e.g. the "model not installed" message of
    /// [`http_error_message`].
    pub async fn generate_text_result(
        &self,
        prompt: &str,
        json_format: bool,
        temperature: Option<f64>,
        model_override: Option<&str>,
        num_ctx: Option<u32>,
    ) -> std::result::Result<String, String> {
        let fail = |msg: String| {
            log::warn!("{msg}");
            eprintln!("{msg}");
            msg
        };
        let client = self
            .long_client()
            .map_err(|e| fail(format!("[OllamaClient] Failed to create HTTP client: {e}")))?;
        let ctx = num_ctx.unwrap_or(8192);
        let model = self.pick_model(model_override).map_err(fail)?;
        let mut body = serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "num_ctx": ctx,
            "num_predict": -1,
        });
        if json_format {
            body["format"] = serde_json::json!("json");
        }
        if let Some(t) = temperature {
            body["temperature"] = serde_json::json!(t);
        }
        let url = format!("{}/api/generate", self.endpoint);
        let resp = client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| fail(format!("[OllamaClient] HTTP request failed: {e}")))?;
        let status = resp.status();
        let body_text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(fail(http_error_message("/api/generate", status, model, &body_text)));
        }
        match serde_json::from_str::<GenerateResponse>(&body_text) {
            Ok(parsed) => {
                let text = parsed.response.trim().to_string();
                if text.is_empty() {
                    Err(fail(format!("[OllamaClient] model={model} returned an empty response")))
                } else {
                    Ok(text)
                }
            }
            Err(e) => Err(fail(format!(
                "[OllamaClient] Failed to parse /api/generate response: {e}. Body: {body_text}"
            ))),
        }
    }
    pub async fn chat(
        &self,
        system_prompt: &str,
        user_message: &str,
        history: &[ChatHistoryMessage],
        temperature: Option<f64>,
        model_override: Option<&str>,
    ) -> Option<String> {
        self.chat_inner(
            system_prompt,
            user_message,
            history,
            temperature,
            model_override,
            None,
            None,
        )
        .await
        .ok()
    }

    /// Like [`chat`](Self::chat) but sends Ollama's `"format": "json"` option so
    /// the model is constrained to emit a valid JSON object, which avoids
    /// "Model response was not valid JSON" errors in structured tasks.
    /// Returns `Err` with a descriptive message on transport/HTTP/parse
    /// failures so callers can surface the real cause instead of mistaking it
    /// for an empty model response.
    pub async fn chat_json(
        &self,
        system_prompt: &str,
        user_message: &str,
        history: &[ChatHistoryMessage],
        temperature: Option<f64>,
        model_override: Option<&str>,
    ) -> std::result::Result<String, String> {
        self.chat_inner(
            system_prompt,
            user_message,
            history,
            temperature,
            model_override,
            Some(serde_json::json!("json")),
            None,
        )
        .await
    }

    /// Like [`chat_json`](Self::chat_json) but sends a full JSON Schema (instead
    /// of the generic `"json"` marker) so Ollama constrains the model to the
    /// exact object shape — e.g. a top-level `scenarios` array. This is far more
    /// reliable than `"format": "json"` for small instruction-following models.
    /// `num_ctx` (if provided) is sent under the generation `options`.
    /// Returns `Err` with a descriptive message on transport/HTTP/parse
    /// failures so callers can surface the real cause instead of mistaking it
    /// for an empty model response.
    #[allow(clippy::too_many_arguments)] // public signature kept so callers do not change
    pub async fn chat_json_schema(
        &self,
        system_prompt: &str,
        user_message: &str,
        history: &[ChatHistoryMessage],
        temperature: Option<f64>,
        model_override: Option<&str>,
        schema: &serde_json::Value,
        num_ctx: Option<u32>,
    ) -> std::result::Result<String, String> {
        self.chat_inner(
            system_prompt,
            user_message,
            history,
            temperature,
            model_override,
            Some(schema.clone()),
            num_ctx,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)] // mirrors chat_json_schema arguments
    async fn chat_inner(
        &self,
        system_prompt: &str,
        user_message: &str,
        history: &[ChatHistoryMessage],
        temperature: Option<f64>,
        model_override: Option<&str>,
        format: Option<serde_json::Value>,
        num_ctx: Option<u32>,
    ) -> std::result::Result<String, String> {
        let modeled = self.pick_model(model_override).inspect_err(|m| {
            eprintln!("{m}");
            log::warn!("{m}");
        })?;
        let url = format!("{}/api/chat", self.endpoint);
        let client = match self.long_client() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("[OllamaClient] chat: failed to create HTTP client: {e}");
                eprintln!("{msg}");
                log::warn!("{msg}");
                return Err(msg);
            }
        };
        let mut messages: Vec<serde_json::Value> = vec![serde_json::json!({
            "role": "system",
            "content": system_prompt,
        })];
        let recent = if history.len() > 10 {
            &history[history.len() - 10..]
        } else {
            history
        };
        for msg in recent {
            messages.push(serde_json::json!({ "role": msg.role, "content": msg.content }));
        }
        messages.push(serde_json::json!({ "role": "user", "content": user_message }));
        let mut body = serde_json::json!({
            "model": modeled,
            "messages": messages,
            "stream": false,
        });
        if let Some(f) = format {
            body["format"] = f;
        }
        // Generation options must live under "options" for Ollama to honour them.
        let mut options = serde_json::json!({});
        if let Some(t) = temperature {
            options["temperature"] = serde_json::json!(t);
        }
        if let Some(n) = num_ctx {
            options["num_ctx"] = serde_json::json!(n);
        }
        if options.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            body["options"] = options;
        }
        let resp = match client.post(&url).json(&body).send().await {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("[OllamaClient] chat: HTTP request failed: {e}");
                eprintln!("{msg}");
                log::warn!("{msg}");
                return Err(msg);
            }
        };
        let status = resp.status();
        let body_text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let msg = http_error_message("/api/chat", status, modeled, &body_text);
            eprintln!("{msg}");
            log::warn!("{msg}");
            return Err(msg);
        }
        match serde_json::from_str::<ChatResponse>(&body_text) {
            Ok(parsed) => match parsed.message.map(|m| m.content.trim().to_string()) {
                Some(t) if !t.is_empty() => Ok(t),
                _ => {
                    let msg = format!(
                        "[OllamaClient] chat: model={modeled} returned an empty response"
                    );
                    eprintln!("{msg}");
                    log::warn!("{msg}");
                    Err(msg)
                }
            },
            Err(e) => {
                let msg = format!("[OllamaClient] chat: failed to parse response for model={modeled}: {e}. Body: {body_text}");
                eprintln!("{msg}");
                log::warn!("{msg}");
                Err(msg)
            }
        }
    }

    pub async fn embed(&self, text: &str, model_override: Option<&str>) -> Result<Vec<f64>> {
        let model = self.pick_model(model_override).map_err(ServiceError::Api)?;
        let client = self.long_client()?;
        let body = serde_json::json!({
            "model": model,
            "prompt": text,
        });
        let resp = client
            .post(format!("{}/api/embeddings", self.endpoint))
            .json(&body)
            .send()
            .await
            .map_err(ServiceError::from)?;
        let parsed: EmbeddingsResponse = resp.json().await.map_err(ServiceError::from)?;
        Ok(parsed.embedding)
    }

    /// Embed one text with the model's task prefix applied.
    pub async fn embed_task(&self, text: &str, model: &str, task: EmbedTask) -> Result<Vec<f64>> {
        let mut vectors = self.embed_batch(&[text.to_string()], model, task).await?;
        vectors
            .pop()
            .ok_or_else(|| ServiceError::Api("Ollama tidak mengembalikan embedding.".into()))
    }

    /// Embed many texts with the model's task prefix applied, in batches via
    /// `/api/embed`. Falls back to one `/api/embeddings` request per text on
    /// Ollama versions without the batch endpoint. Fails if the model is not
    /// installed or if any returned vector is missing or empty (an empty vector
    /// would otherwise be stored and silently never match).
    pub async fn embed_batch(
        &self,
        texts: &[String],
        model: &str,
        task: EmbedTask,
    ) -> Result<Vec<Vec<f64>>> {
        let model = self.pick_model(Some(model)).map_err(ServiceError::Api)?;
        let mut out: Vec<Vec<f64>> = Vec::with_capacity(texts.len());
        for group in texts.chunks(EMBED_BATCH_SIZE) {
            let inputs: Vec<String> = group
                .iter()
                .map(|t| embedding_prompt(model, task, t))
                .collect();
            match self.post_embed(&inputs, model).await? {
                Some(vectors) => out.extend(vectors),
                None => {
                    for input in &inputs {
                        out.push(self.embed(input, Some(model)).await?);
                    }
                }
            }
        }
        if out.len() != texts.len() || out.iter().any(|v| v.is_empty()) {
            return Err(ServiceError::Api(format!(
                "Ollama mengembalikan {} embedding (valid: {}) untuk {} teks dengan model {model}.",
                out.len(),
                out.iter().filter(|v| !v.is_empty()).count(),
                texts.len()
            )));
        }
        Ok(out)
    }

    /// POST `/api/embed`. `Ok(None)` means the endpoint does not exist.
    async fn post_embed(&self, inputs: &[String], model: &str) -> Result<Option<Vec<Vec<f64>>>> {
        let client = self.long_client()?;
        let resp = client
            .post(format!("{}/api/embed", self.endpoint))
            .json(&serde_json::json!({ "model": model, "input": inputs, "keep_alive": "10m" }))
            .send()
            .await
            .map_err(ServiceError::from)?;
        let status = resp.status();
        if status.is_success() {
            let parsed: EmbedBatchResponse = resp.json().await.map_err(ServiceError::from)?;
            return Ok(Some(parsed.embeddings));
        }
        let body = resp.text().await.unwrap_or_default();
        let lower = body.to_lowercase();
        if status == reqwest::StatusCode::NOT_FOUND {
            // Ollama answers 404 both for an unknown model and for an unknown route.
            if lower.contains("model") && lower.contains("not found") {
                return Err(ServiceError::Api(format!(
                    "Model embedding '{model}' belum terpasang di Ollama. Jalankan: ollama pull {model}"
                )));
            }
            return Ok(None);
        }
        Err(ServiceError::Api(format!(
            "Ollama /api/embed gagal ({status}): {}",
            body.chars().take(200).collect::<String>()
        )))
    }
}

/// High-level Ollama service held in app state.
pub struct OllamaService {
    state: tokio::sync::Mutex<Option<OllamaClient>>,
}

impl OllamaService {
    pub fn new() -> Self {
        Self {
            state: tokio::sync::Mutex::new(None),
        }
    }

    pub async fn configure(&self, endpoint: &str, model: &str) {
        let mut guard = self.state.lock().await;
        *guard = Some(OllamaClient::new(endpoint, model));
    }

    pub async fn test_connection(&self, endpoint: &str) -> Result<String> {
        let client = OllamaClient::new(endpoint, "");
        client.validate_connection().await
    }

    pub async fn get_models(&self, endpoint: &str) -> std::result::Result<Vec<String>, String> {
        OllamaClient::new(endpoint, "").list_models().await
    }

    pub async fn client_for(&self, endpoint: &str, model: &str) -> OllamaClient {
        let fresh = OllamaClient::new(endpoint, model);
        let mut guard = self.state.lock().await;
        if let Some(c) = guard.as_ref() {
            if c.endpoint() == fresh.endpoint() && c.model() == fresh.model() {
                return c.clone();
            }
        }
        *guard = Some(fresh.clone());
        fresh
    }

    fn model_or(config: &OllamaConfig, override_name: Option<&str>, fallback: &str) -> String {
        override_name
            .map(String::from)
            .or_else(|| {
                let field = match fallback {
                    "jql" => config.jql_model.clone(),
                    "chat" => config.chat_model.clone(),
                    "extraction" => config.extraction_model.clone(),
                    "insight" => config.insight_model.clone(),
                    _ => None,
                };
                field.filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| config.model.trim().to_string())
    }

    pub async fn polish_bug_report(
        &self,
        config: &OllamaConfig,
        draft: &crate::models::jira::BugFormDraft,
    ) -> Result<crate::models::jira::BugPreview> {
        let client = self.client_for(&config.endpoint, &config.model).await;
        let prompt = prompts::bug_polish_prompt(draft);
        let model = Self::model_or(config, None, "");
        let raw = client
            .generate_text(&prompt, true, None, Some(&model))
            .await
            .ok_or_else(|| ServiceError::Api("Ollama failed to polish bug report".into()))?;
        let value = crate::services::text_utils::extract_json_block(&raw)
            .ok_or_else(|| ServiceError::Api("Polished bug report was not valid JSON".into()))?;
        Ok(crate::models::jira::BugPreview {
            summary: value["summary"].as_str().unwrap_or("").to_string(),
            description: value["description"].as_str().unwrap_or("").to_string(),
            priority: value["priority"].as_str().unwrap_or("Medium").to_string(),
            labels: value["labels"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    pub async fn generate_jql(
        &self,
        config: &OllamaConfig,
        prompt: &str,
        project_key: &str,
    ) -> Result<Option<String>> {
        let client = self.client_for(&config.endpoint, &config.model).await;
        let model = Self::model_or(config, None, "jql");
        let full_prompt = prompts::jql_prompt(prompt, project_key);
        let raw = client
            .generate_text(&full_prompt, true, None, Some(&model))
            .await;
        let raw = match raw {
            Some(r) => r,
            None => return Ok(None),
        };
        let value = crate::services::text_utils::extract_json_block(&raw);
        Ok(value.and_then(|v| v["jql"].as_str().map(String::from)))
    }

    pub async fn summarize_confluence(
        &self,
        config: &OllamaConfig,
        query: &str,
        content: &str,
    ) -> Result<String> {
        let client = self.client_for(&config.endpoint, &config.model).await;
        let model = Self::model_or(config, None, "");
        let prompt = prompts::confluence_summary_prompt(query, content);
        client
            .generate_text(&prompt, false, None, Some(&model))
            .await
            .ok_or_else(|| ServiceError::Api("Ollama summarisation failed".into()))
    }

    pub async fn build_dashboard_insight(
        &self,
        config: &OllamaConfig,
        serialized_data: &str,
    ) -> Result<String> {
        let client = self.client_for(&config.endpoint, &config.model).await;
        let model = Self::model_or(config, None, "insight");
        let prompt = prompts::dashboard_insight_prompt(serialized_data);
        client
            .generate_text(&prompt, false, None, Some(&model))
            .await
            .ok_or_else(|| ServiceError::Api("Ollama insight generation failed".into()))
    }

    pub async fn chat(
        &self,
        config: &OllamaConfig,
        system_prompt: &str,
        user_message: &str,
        history: &[ChatHistoryMessage],
        temperature: Option<f64>,
    ) -> Option<String> {
        let client = self.client_for(&config.endpoint, &config.model).await;
        let model = Self::model_or(config, None, "chat");
        client
            .chat(
                system_prompt,
                user_message,
                history,
                temperature,
                Some(&model),
            )
            .await
    }

    pub async fn extract_test_cases(
        &self,
        config: &OllamaConfig,
        body_text: &str,
        depth: &str,
        rag_context: Option<&str>,
        ocr_text: Option<&str>,
    ) -> crate::models::test_case::TestCaseExtractionRun {
        let client = self.client_for(&config.endpoint, &config.model).await;
        let model = Self::model_or(config, None, "extraction");
        let mut cases: Vec<crate::models::test_case::ExtractedTestCase> = Vec::new();
        let used_fallback = false;
        let mut saw_valid_empty_response = false;

        let temperature_schedule = [0.15, 0.05, 0.02];
        let retry_reminders = [
            "",
            "\n\n[IMPORTANT] Output only a JSON object with exactly one top-level key: \"testCases\". Every test case must include sourceEvidence copied exactly from REQUIREMENT TEXT or OCR TEXT.",
            "\n\n[CRITICAL RETRY] The previous response was not in the required format. Return only {\"testCases\":[...]} and nothing else. If you cannot cite exact sourceEvidence, return {\"testCases\":[]}.",
        ];
        let source_corpus = build_source_corpus(body_text, ocr_text);

        for chunk in chunk_content(body_text, 0) {
            let mut chunk_cases: Vec<crate::models::test_case::ExtractedTestCase> = Vec::new();
            for attempt in 0..retry_reminders.len() {
                let prompt = format!(
                    "{}{}",
                    prompts::test_case_extraction_prompt(&chunk, depth, rag_context, ocr_text),
                    retry_reminders[attempt]
                );
                let temperature = temperature_schedule[attempt];
                if let Some(raw) = client
                    .generate_text(&prompt, true, Some(temperature), Some(&model))
                    .await
                {
                    if let Some(parsed) = parse_extracted_test_cases(&raw) {
                        if parsed.is_empty() {
                            saw_valid_empty_response = true;
                            break;
                        }

                        let supported = filter_supported_test_cases(parsed, &source_corpus);
                        if !supported.is_empty() {
                            chunk_cases.extend(supported);
                            break;
                        }
                    }
                }
            }

            if !chunk_cases.is_empty() {
                cases.extend(chunk_cases);
            }
        }

        if !cases.is_empty() {
            return crate::models::test_case::TestCaseExtractionRun {
                test_cases: deduplicate_test_cases(cases),
                used_fallback,
            };
        }

        if saw_valid_empty_response {
            return crate::models::test_case::TestCaseExtractionRun {
                test_cases: Vec::new(),
                used_fallback,
            };
        }

        crate::models::test_case::TestCaseExtractionRun {
            test_cases: fallback_test_cases(body_text, depth),
            used_fallback: true,
        }
    }
}

fn parse_extracted_test_cases(
    raw: &str,
) -> Option<Vec<crate::models::test_case::ExtractedTestCase>> {
    let value = crate::services::text_utils::extract_json_block(raw)?;
    Some(parse_extracted_test_cases_value(&value))
}

fn parse_extracted_test_cases_value(
    value: &serde_json::Value,
) -> Vec<crate::models::test_case::ExtractedTestCase> {
    const TEST_CASE_KEYS: &[&str] = &[
        "testCases",
        "test_cases",
        "TestCases",
        "testcase",
        "testCasesList",
    ];

    if let Some(arr) = value.as_array() {
        return arr
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| normalize_test_case(item, idx))
            .collect();
    }

    if let Some(obj) = value.as_object() {
        for key in TEST_CASE_KEYS {
            if let Some(arr) = obj.get(*key).and_then(|v| v.as_array()) {
                let parsed: Vec<_> = arr
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, item)| normalize_test_case(item, idx))
                    .collect();
                if !parsed.is_empty() {
                    return parsed;
                }
            }
        }

        if let Some((_, arr)) = obj.iter().find(|(_, v)| {
            v.as_array()
                .map(|items| {
                    items
                        .first()
                        .map(|first| {
                            first.get("title").is_some()
                                || first.get("objective").is_some()
                                || first.get("test_case_name").is_some()
                        })
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        }) {
            if let Some(items) = arr.as_array() {
                let parsed: Vec<_> = items
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, item)| normalize_test_case(item, idx))
                    .collect();
                if !parsed.is_empty() {
                    return parsed;
                }
            }
        }
    }

    Vec::new()
}

fn normalize_test_case(
    value: &serde_json::Value,
    index: usize,
) -> Option<crate::models::test_case::ExtractedTestCase> {
    let id = value
        .get("id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("TC-{:03}", index + 1));

    let title = value
        .get("title")
        .or_else(|| value.get("test_case_name"))
        .or_else(|| value.get("testCaseName"))
        .or_else(|| value.get("name"))
        .or_else(|| value.get("summary"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let objective = value
        .get("objective")
        .or_else(|| value.get("expected_result"))
        .or_else(|| value.get("expectedResult"))
        .or_else(|| value.get("description"))
        .or_else(|| value.get("steps"))
        .and_then(|v| {
            if let Some(s) = v.as_str() {
                Some(s.to_string())
            } else if let Some(arr) = v.as_array() {
                Some(
                    arr.iter()
                        .filter_map(|item| item.as_str())
                        .collect::<Vec<_>>()
                        .join("; "),
                )
            } else {
                None
            }
        })
        .unwrap_or_default()
        .trim()
        .to_string();

    if title.is_empty() || objective.is_empty() {
        return None;
    }

    let priority = value
        .get("priority")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|p| matches!(*p, "P1" | "P2" | "P3"))
        .unwrap_or("P2")
        .to_string();
    let category = value
        .get("category")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or("Functional")
        .to_string();

    Some(crate::models::test_case::ExtractedTestCase {
        id,
        title,
        objective,
        priority,
        category,
        selected: value
            .get("selected")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        source_evidence: value
            .get("sourceEvidence")
            .or_else(|| value.get("source_evidence"))
            .or_else(|| value.get("evidence"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        confidence: value.get("confidence").and_then(|v| v.as_f64()),
    })
}

fn build_source_corpus(body_text: &str, ocr_text: Option<&str>) -> String {
    match ocr_text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ocr) => format!("{body_text}\n\n{ocr}"),
        None => body_text.to_string(),
    }
}

fn normalize_for_evidence(value: &str) -> String {
    value
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn filter_supported_test_cases(
    cases: Vec<crate::models::test_case::ExtractedTestCase>,
    source_corpus: &str,
) -> Vec<crate::models::test_case::ExtractedTestCase> {
    let normalized_source = normalize_for_evidence(source_corpus);
    cases
        .into_iter()
        .filter(|case| {
            case.source_evidence
                .as_deref()
                .map(normalize_for_evidence)
                .map(|evidence| evidence.len() >= 12 && normalized_source.contains(&evidence))
                .unwrap_or(false)
        })
        .collect()
}

fn fallback_test_cases(
    body_text: &str,
    depth: &str,
) -> Vec<crate::models::test_case::ExtractedTestCase> {
    let high = [
        "harus",
        "dapat",
        "validasi",
        "error",
        "gagal",
        "berhasil",
        "must",
        "should",
        "validate",
        "fail",
        "invalid",
        "verify",
        "successful",
    ];
    let low = [
        "klik",
        "sistem",
        "menampilkan",
        "bisa",
        "tekan",
        "masukkan",
        "pengguna",
        "admin",
        "salah",
        "click",
        "system",
        "display",
        "user",
        "input",
        "enter",
        "select",
        "allow",
    ];

    let mut scored: Vec<(String, f64)> = Vec::new();
    for (i, sentence) in body_text
        .split(['.', '?', '!'])
        .map(|s| s.trim())
        .filter(|s| s.len() > 20)
        .enumerate()
    {
        let lower = sentence.to_lowercase();
        let mut score = 0.0;
        for kw in high {
            if lower.contains(kw) {
                score += 3.0;
            }
        }
        for kw in low {
            if lower.contains(kw) {
                score += 1.0;
            }
        }
        score += std::cmp::max(0, 10 - i) as f64 * 0.5;
        score += (sentence.len() as f64 / 200.0).min(3.0);
        if score > 0.0 {
            scored.push((sentence.to_string(), score));
        }
    }
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let threshold = if depth == "happy-path" { 4 } else { 8 };
    let selected: Vec<&(String, f64)> = scored.iter().take(threshold).collect();

    if selected.is_empty() {
        return vec![crate::models::test_case::ExtractedTestCase {
            id: "TC-001".into(),
            title: "Review requirement manually".into(),
            objective:
                "No structured requirement text was found. Review the linked Confluence page."
                    .into(),
            priority: "P2".into(),
            category: "Manual Review".into(),
            selected: true,
            source_evidence: None,
            confidence: None,
        }];
    }

    selected
        .iter()
        .enumerate()
        .map(|(i, (sentence, _))| {
            let title = if sentence.len() > 72 {
                format!("{}...", &sentence[..69])
            } else {
                sentence.clone()
            };
            crate::models::test_case::ExtractedTestCase {
                id: format!("TC-{:03}", i + 1),
                title,
                objective: sentence.clone(),
                priority: if i < 2 { "P1" } else { "P2" }.into(),
                category: if depth == "edge-case" {
                    "Edge Case".into()
                } else {
                    "Functional".into()
                },
                selected: true,
                source_evidence: Some(sentence.clone()),
                confidence: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_direct_test_cases_array() {
        let raw = r#"{"testCases":[{"id":"TC-001","title":"Login valid","objective":"User logs in","priority":"P1","category":"Functional","selected":true}]}"#;
        let parsed = parse_extracted_test_cases(raw).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "TC-001");
        assert_eq!(parsed[0].title, "Login valid");
    }

    #[test]
    fn parses_snake_case_and_partial_fields() {
        let raw = r#"{"test_cases":[{"title":"Verify search","expected_result":"Result appears","priority":"P4","selected":false}]}"#;
        let parsed = parse_extracted_test_cases(raw).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "TC-001");
        assert_eq!(parsed[0].objective, "Result appears");
        assert_eq!(parsed[0].priority, "P2");
        assert!(!parsed[0].selected);
    }

    #[test]
    fn parses_plain_array_output() {
        let raw = r#"[{"test_case_name":"Verify checkout","description":"User can checkout"}]"#;
        let parsed = parse_extracted_test_cases(raw).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Verify checkout");
        assert_eq!(parsed[0].objective, "User can checkout");
    }

    #[test]
    fn filters_cases_without_matching_source_evidence() {
        let raw = r#"{"testCases":[
            {"title":"Verify login","objective":"User can login","sourceEvidence":"User can login with a valid password"},
            {"title":"Verify export","objective":"User can export reports","sourceEvidence":"User can export reports"}
        ]}"#;
        let parsed = parse_extracted_test_cases(raw).unwrap();
        let supported = filter_supported_test_cases(
            parsed,
            "The requirement says: User can login with a valid password.",
        );
        assert_eq!(supported.len(), 1);
        assert_eq!(supported[0].title, "Verify login");
    }

    #[test]
    fn filters_cases_without_source_evidence() {
        let raw = r#"{"testCases":[{"title":"Verify login","objective":"User can login"}]}"#;
        let parsed = parse_extracted_test_cases(raw).unwrap();
        let supported =
            filter_supported_test_cases(parsed, "User can login with a valid password.");
        assert!(supported.is_empty());
    }
}

#[cfg(test)]
pub(crate) mod embed_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    pub(crate) type Handler = Arc<dyn Fn(&str, &serde_json::Value) -> (u16, String) + Send + Sync>;
    pub(crate) type Seen = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

    /// Minimal local HTTP server standing in for Ollama. Returns its base URL and
    /// the list of (path, JSON body) requests it received, in order.
    pub(crate) async fn mock_ollama(handler: Handler) -> (String, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let seen_task = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let handler = handler.clone();
                let seen = seen_task.clone();
                tokio::spawn(async move {
                    let mut buf: Vec<u8> = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let (path, body) = loop {
                        let n = match sock.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => n,
                        };
                        buf.extend_from_slice(&tmp[..n]);
                        let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                        let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                        let len = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        let start = pos + 4;
                        while buf.len() < start + len {
                            let n = match sock.read(&mut tmp).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => n,
                            };
                            buf.extend_from_slice(&tmp[..n]);
                        }
                        let path = head
                            .lines()
                            .next()
                            .unwrap_or("")
                            .split_whitespace()
                            .nth(1)
                            .unwrap_or("")
                            .to_string();
                        let json = serde_json::from_slice(&buf[start..start + len])
                            .unwrap_or(serde_json::Value::Null);
                        break (path, json);
                    };
                    let (status, payload) = handler(&path, &body);
                    seen.lock().unwrap().push((path, body));
                    let resp = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    pub(crate) fn batch_handler() -> Handler {
        Arc::new(|path, body| {
            if path == "/api/embed" {
                let n = body["input"].as_array().map(|a| a.len()).unwrap_or(0);
                let vectors: Vec<Vec<f64>> = (0..n).map(|_| vec![0.1, 0.2]).collect();
                (200, serde_json::json!({ "embeddings": vectors }).to_string())
            } else {
                (404, "404 page not found".to_string())
            }
        })
    }

    #[tokio::test]
    async fn list_models_returns_every_tag_sorted() {
        let h: Handler = Arc::new(|_, _| {
            let names = ["nomic-embed-text:latest", "bge-m3:latest", "embeddinggemma:latest", "gemma3:4b-it-qat"];
            let models: Vec<_> = names.iter().map(|n| serde_json::json!({ "name": n, "model": n })).collect();
            (200, serde_json::json!({ "models": models }).to_string())
        });
        let (url, _) = mock_ollama(h).await;
        let got = OllamaClient::new(&url, "").list_models().await.unwrap();
        assert_eq!(got, vec!["bge-m3:latest", "embeddinggemma:latest", "gemma3:4b-it-qat", "nomic-embed-text:latest"]);
    }

    #[tokio::test]
    async fn list_models_reports_unreachable_and_http_errors() {
        let err = OllamaClient::new("http://127.0.0.1:1", "").list_models().await.unwrap_err();
        assert!(err.contains("Pastikan Ollama berjalan"), "{err}");
        let h: Handler = Arc::new(|_, _| (500, "boom".to_string()));
        let (url, _) = mock_ollama(h).await;
        let err = OllamaClient::new(&url, "").list_models().await.unwrap_err();
        assert!(err.contains("HTTP 500"), "{err}");
    }

    #[tokio::test]
    async fn embed_batch_applies_prefix_and_splits_into_batches() {
        let (endpoint, seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, "embeddinggemma");
        let texts: Vec<String> = (0..20).map(|i| format!("chunk {i}")).collect();

        let out = client
            .embed_batch(&texts, "embeddinggemma", EmbedTask::Document)
            .await
            .unwrap();

        assert_eq!(out.len(), 20);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "20 texts must be sent as 16 + 4");
        assert_eq!(seen[0].0, "/api/embed");
        assert_eq!(seen[0].1["input"].as_array().unwrap().len(), 16);
        assert_eq!(seen[0].1["input"][0], "title: none | text: chunk 0");
        assert_eq!(seen[1].1["input"].as_array().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn embed_task_uses_query_prefix() {
        let (endpoint, seen) = mock_ollama(batch_handler()).await;
        let client = OllamaClient::new(&endpoint, "embeddinggemma");
        let v = client
            .embed_task("risiko produk", "embeddinggemma", EmbedTask::Query)
            .await
            .unwrap();
        assert_eq!(v, vec![0.1, 0.2]);
        assert_eq!(
            seen.lock().unwrap()[0].1["input"][0],
            "task: search result | query: risiko produk"
        );
    }

    #[tokio::test]
    async fn embed_batch_falls_back_when_batch_endpoint_is_missing() {
        let handler: Handler = Arc::new(|path, _| {
            if path == "/api/embeddings" {
                (200, r#"{"embedding":[1.0,2.0]}"#.to_string())
            } else {
                (404, "404 page not found".to_string())
            }
        });
        let (endpoint, seen) = mock_ollama(handler).await;
        let client = OllamaClient::new(&endpoint, "embeddinggemma");
        let texts = vec!["a".to_string(), "b".to_string()];

        let out = client
            .embed_batch(&texts, "embeddinggemma", EmbedTask::Document)
            .await
            .unwrap();

        assert_eq!(out, vec![vec![1.0, 2.0], vec![1.0, 2.0]]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, "/api/embed");
        assert_eq!(seen[1].0, "/api/embeddings");
        assert_eq!(seen[1].1["prompt"], "title: none | text: a");
    }

    #[tokio::test]
    async fn embed_batch_explains_missing_model() {
        let handler: Handler = Arc::new(|_, _| {
            (
                404,
                r#"{"error":"model \"embeddinggemma\" not found, try pulling it first"}"#.to_string(),
            )
        });
        let (endpoint, _seen) = mock_ollama(handler).await;
        let client = OllamaClient::new(&endpoint, "embeddinggemma");
        let err = client
            .embed_batch(&["x".to_string()], "embeddinggemma", EmbedTask::Document)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("ollama pull embeddinggemma"), "{err}");
    }

    #[tokio::test]
    async fn embed_batch_rejects_missing_or_empty_vectors() {
        let handler: Handler = Arc::new(|_, _| (200, r#"{"embeddings":[]}"#.to_string()));
        let (endpoint, _seen) = mock_ollama(handler).await;
        let client = OllamaClient::new(&endpoint, "embeddinggemma");
        let result = client
            .embed_batch(&["x".to_string()], "embeddinggemma", EmbedTask::Document)
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn missing_model_404_gives_clear_error_and_does_not_retry_another_model() {
        let handler: Handler = Arc::new(|_, body| {
            let m = body["model"].as_str().unwrap_or("");
            (404, format!(r#"{{"error":"model '{m}' not found"}}"#))
        });
        let (endpoint, seen) = mock_ollama(handler).await;
        let client = OllamaClient::new(&endpoint, "gemma3:4b-it-qat");
        let err = client.generate_text_result("hi", false, None, None, None).await.unwrap_err();
        assert!(err.contains("'gemma3:4b-it-qat'") && err.contains("ollama pull") && err.contains("Settings"), "{err}");
        let err = client.chat_json("s", "u", &[], None, None).await.unwrap_err();
        assert!(err.contains("ollama pull gemma3:4b-it-qat"), "{err}");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen.iter().all(|(_, b)| b["model"] == "gemma3:4b-it-qat"));
    }

    #[tokio::test]
    async fn empty_model_sends_no_request_and_points_to_settings() {
        let (endpoint, seen) = mock_ollama(batch_handler()).await;
        for model in ["", "   "] {
            let client = OllamaClient::new(&endpoint, model);
            let e1 = client.generate_text_result("hi", false, None, None, None).await.unwrap_err();
            let e2 = client.chat_json("s", "u", &[], None, None).await.unwrap_err();
            let e3 = client.embed("x", None).await.unwrap_err().to_string();
            let e4 = client.embed_batch(&["x".to_string()], model, EmbedTask::Query).await.unwrap_err().to_string();
            for e in [e1, e2, e3, e4] {
                assert!(e.contains("Settings"), "{e}");
            }
        }
        assert!(seen.lock().unwrap().is_empty(), "no request may be sent");
    }

    #[tokio::test]
    async fn service_calls_send_only_the_configured_model() {
        let handler: Handler = Arc::new(|path, _| {
            if path == "/api/chat" {
                (200, r#"{"message":{"role":"assistant","content":"ok"}}"#.to_string())
            } else {
                (200, r#"{"response":"{\"jql\":\"project = QA\"}"}"#.to_string())
            }
        });
        let (endpoint, seen) = mock_ollama(handler).await;
        let mut cfg = crate::models::app_config::AppConfig::default().ollama;
        cfg.endpoint = endpoint;
        cfg.model = "my-model:1b".into();
        let svc = OllamaService::new();
        svc.generate_jql(&cfg, "bugs", "QA").await.unwrap();
        svc.chat(&cfg, "sys", "hi", &[], None).await;
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen.iter().all(|(_, b)| b["model"] == "my-model:1b"), "{seen:?}");
    }
}