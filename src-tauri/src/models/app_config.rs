use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JiraConfig {
    pub base_url: String,
    pub auth_mode: AuthMode,
    pub username: String,
    pub token: String,
    pub project_key: String,
    pub ready_for_qa_jql: String,
    pub bug_issue_type: String,
    pub test_case_issue_type: String,
    /// Jira project searched for the UQA issue of a project (TMP Test Status Report). Editable in Settings.
    #[serde(default = "default_uqa_project")]
    pub uqa_project: String,
}

fn default_uqa_project() -> String {
    "UQA26".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfluenceConfig {
    pub base_url: String,
    pub auth_mode: AuthMode,
    pub username: String,
    pub token: String,
    pub space_key: String,
    pub target_page_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jira_server_id: Option<String>,
    /// Max width (px) for images uploaded to Confluence. None/0 = original.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_max_width: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BitbucketConfig {
    pub base_url: String,
    pub auth_mode: AuthMode,
    pub username: String,
    pub token: String,
    #[serde(default)]
    pub default_project_key: String,
    #[serde(default)]
    pub default_repo_slug: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaConfig {
    pub endpoint: String,
    /// Chosen in Settings; empty until the user picks one.
    #[serde(default)]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jql_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insight_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defect_embedding_model: Option<String>,
}

/// No model name is hardcoded anywhere: every Ollama call uses what the user chose in
/// Settings. An empty value means "not chosen yet" and the call is refused with these texts.
pub const NO_MODEL_MSG: &str =
    "Model Ollama belum dipilih. Buka Settings > Local AI Configuration dan pilih model yang terpasang.";
pub const NO_EMBEDDING_MODEL_MSG: &str =
    "Model embedding belum dipilih. Buka Settings dan pilih model embedding yang terpasang.";
/// Similarity thresholds (FRD FR-031). Scores are not comparable between embedding
/// models, so these must be recalibrated when the model changes.
/// shortcut: values other than `min_similarity` / `duplicate_threshold` are
/// placeholders until FR-031 calibration on human-checked labels; no Admin/QA Lead
/// gate or audit trail yet.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RagThresholds {
    pub min_similarity: f64,
    pub duplicate_threshold: f64,
    pub template_example_threshold: f64,
    pub project_data_threshold: f64,
    pub coverage_threshold: f64,
}

impl Default for RagThresholds {
    fn default() -> Self {
        Self {
            min_similarity: 0.37,
            duplicate_threshold: 0.77,
            template_example_threshold: 0.5,
            project_data_threshold: 0.5,
            coverage_threshold: 0.5,
        }
    }
}

/// Local embedding model management (FRD FR-027).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RagConfig {
    /// Default embedding model.
    pub embedding_model: String,
    /// Used when `embedding_model` is not installed in Ollama.
    pub fallback_embedding_model: String,
    /// Admin opt-in to a non-loopback Ollama endpoint (BRD BR-031).
    pub allow_remote_endpoint: bool,
    pub thresholds: RagThresholds,
    /// Admin-managed template registry: `template_id` -> baseline Confluence page ID (FR-004).
    pub template_registry: std::collections::BTreeMap<String, String>,
}

impl Default for RagConfig {
    fn default() -> Self {
        Self {
            embedding_model: String::new(),
            fallback_embedding_model: String::new(),
            allow_remote_endpoint: false,
            thresholds: RagThresholds::default(),
            template_registry: crate::models::template::OFFICIAL_TEMPLATES
                .iter()
                .map(|t| (t.template_id.to_string(), t.page_id.to_string()))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UqaConfig {
    pub enabled: bool,
    pub remind_time: String,
    pub remind_days: Vec<u8>,
    /// Jira custom field id for "Product Tester", or null when not configured.
    #[serde(default)]
    pub product_tester_field_id: Option<String>,
    /// Map of issueKey → last ISO date a reminder was fired.
    #[serde(default)]
    pub last_notified_date: std::collections::BTreeMap<String, String>,
    /// "productTester" | "assignee" | "both"
    pub search_mode: String,
    #[serde(default)]
    pub project_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preferences {
    pub theme: ThemePreference,
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardProjectConfig {
    pub project_key: String,
    pub issue_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_jql: Option<String>,
    #[serde(default)]
    pub exclude_labels: Vec<String>,
    #[serde(default)]
    pub include_labels: Vec<String>,
    #[serde(default)]
    pub exclude_statuses: Vec<String>,
    #[serde(default)]
    pub include_statuses: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub jira: JiraConfig,
    pub confluence: ConfluenceConfig,
    pub ollama: OllamaConfig,
    pub preferences: Preferences,
    pub uqa: UqaConfig,
    pub dashboard: DashboardConfig,
    #[serde(default)]
    pub bitbucket: BitbucketConfig,
    #[serde(default)]
    pub rag: RagConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DashboardConfig {
    #[serde(default)]
    pub projects: Vec<DashboardProjectConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum AuthMode {
    #[default]
    Bearer,
    Basic,
}


#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    Light,
    Dark,
    System,
}

impl std::fmt::Display for ThemePreference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThemePreference::Light => write!(f, "light"),
            ThemePreference::Dark => write!(f, "dark"),
            ThemePreference::System => write!(f, "system"),
        }
    }
}

impl AppConfig {
    /// Embedding model for the defect repo: its own Settings choice, else the RAG embedding
    /// model. Never the chat LLM. May be empty (not chosen); the Ollama client then refuses.
    pub fn defect_embed_model(&self) -> &str {
        match self.ollama.defect_embedding_model.as_deref().map(str::trim) {
            Some(m) if !m.is_empty() => m,
            _ => self.rag.embedding_model.trim(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            jira: JiraConfig {
                base_url: String::new(),
                auth_mode: AuthMode::Bearer,
                username: String::new(),
                token: String::new(),
                project_key: "QA".to_string(),
                ready_for_qa_jql: String::new(),
                bug_issue_type: "Bug".to_string(),
                test_case_issue_type: "Task".to_string(),
                uqa_project: default_uqa_project(),
            },
            confluence: ConfluenceConfig {
                base_url: String::new(),
                auth_mode: AuthMode::Bearer,
                username: String::new(),
                token: String::new(),
                space_key: "QA".to_string(),
                target_page_id: String::new(),
                jira_server_id: None,
                image_max_width: None,
            },
            ollama: OllamaConfig {
                endpoint: "http://127.0.0.1:11434".to_string(),
                model: String::new(),
                jql_model: None,
                chat_model: None,
                extraction_model: None,
                insight_model: None,
                defect_embedding_model: None,
            },
            preferences: Preferences {
                theme: ThemePreference::Light,
                language: "id-ID".to_string(),
            },
            uqa: UqaConfig {
                enabled: false,
                remind_time: "16:00".to_string(),
                remind_days: vec![1, 2, 3, 4, 5],
                product_tester_field_id: None,
                last_notified_date: std::collections::BTreeMap::new(),
                search_mode: "both".to_string(),
                project_keys: vec![],
            },
            dashboard: DashboardConfig::default(),
            bitbucket: BitbucketConfig {
                base_url: String::new(),
                auth_mode: AuthMode::Bearer,
                username: String::new(),
                token: String::new(),
                default_project_key: String::new(),
                default_repo_slug: String::new(),
            },
            rag: RagConfig::default(),
        }
    }
}

#[cfg(test)]
mod rag_config_tests {
    use super::*;

    #[test]
    fn defaults_follow_frd_fr027_fr031() {
        let c = AppConfig::default();
        assert!(!c.rag.allow_remote_endpoint);
        assert_eq!(c.rag.thresholds.min_similarity, 0.37);
        assert_eq!(c.rag.thresholds.duplicate_threshold, 0.77);
        assert!(c.ollama.endpoint.starts_with("http://127.0.0.1"));
    }

    #[test]
    fn old_config_without_rag_section_and_partial_thresholds_load() {
        let mut v = serde_json::to_value(AppConfig::default()).unwrap();
        v.as_object_mut().unwrap().remove("rag");
        assert_eq!(serde_json::from_value::<AppConfig>(v.clone()).unwrap().rag, RagConfig::default());
        v["rag"] = serde_json::json!({ "thresholds": { "minSimilarity": 0.5 } });
        let c: AppConfig = serde_json::from_value(v).unwrap();
        assert_eq!(c.rag.thresholds.min_similarity, 0.5);
        assert_eq!(c.rag.thresholds.duplicate_threshold, 0.77);
    }
    #[test]
    fn defect_embedding_never_falls_back_to_the_chat_model() {
        let mut c = AppConfig::default();
        c.ollama.model = "chat-llm:4b".into();
        assert_eq!(c.defect_embed_model(), "");
        c.rag.embedding_model = "rag-embed".into();
        assert_eq!(c.defect_embed_model(), "rag-embed");
        c.ollama.defect_embedding_model = Some("  ".into());
        assert_eq!(c.defect_embed_model(), "rag-embed");
        c.ollama.defect_embedding_model = Some("own-embed".into());
        assert_eq!(c.defect_embed_model(), "own-embed");
    }

    #[test]
    fn fresh_config_has_no_model_names() {
        let c = AppConfig::default();
        assert!(c.ollama.model.is_empty());
        assert!(c.ollama.defect_embedding_model.is_none());
        assert!(c.rag.embedding_model.is_empty() && c.rag.fallback_embedding_model.is_empty());
    }

    #[test]
    fn saved_model_is_kept_exactly_and_missing_model_loads_empty() {
        let mut v = serde_json::to_value(AppConfig::default()).unwrap();
        v["ollama"] = serde_json::json!({ "endpoint": "http://127.0.0.1:11434", "model": "user-model:7b" });
        let c: AppConfig = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(c.ollama.model, "user-model:7b");
        v["ollama"] = serde_json::json!({ "endpoint": "http://127.0.0.1:11434" });
        assert!(serde_json::from_value::<AppConfig>(v).unwrap().ollama.model.is_empty());
    }
}