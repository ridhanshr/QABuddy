//! FR-024 audit trail: append-only, one JSON object per line.
//!
//! Workflow operations write the event BEFORE they commit a state change, and fail without
//! changing anything when the event cannot be written, so a state change never lacks an event.

use crate::models::qa_workflow::{ModelInfo, SourceReference};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub event_id: String,
    pub timestamp: String,
    pub user: String,
    pub role: String,
    pub action: String,
    /// `ok`, `denied` or `failed`.
    pub outcome: String,
    pub project_id: String,
    pub document_id: String,
    /// Set on cross-project refusals only: the document's own project (`project_id` is then
    /// the requester's session project).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_project_id: Option<String>,
    #[serde(default)]
    pub template_version: Option<String>,
    #[serde(default)]
    pub source_references: Vec<SourceReference>,
    #[serde(default)]
    pub before: Option<Value>,
    #[serde(default)]
    pub after: Option<Value>,
    #[serde(default)]
    pub approval: Option<String>,
    #[serde(default)]
    pub publication_status: Option<String>,
    #[serde(default)]
    pub confluence_page_id: Option<String>,
    #[serde(default)]
    pub confluence_url: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub models: Option<ModelInfo>,
    #[serde(default)]
    pub origins: Vec<String>,
}

impl AuditEvent {
    pub fn new(user: &str, role: &str, action: &str, project_id: &str, document_id: &str) -> Self {
        Self {
            event_id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            user: user.into(),
            role: role.into(),
            action: action.into(),
            outcome: "ok".into(),
            project_id: project_id.into(),
            document_id: document_id.into(),
            ..Default::default()
        }
    }
}

pub trait AuditSink {
    fn append(&mut self, e: &AuditEvent) -> Result<(), String>;
}

/// JSONL file sink. Each event is flushed to disk before `append` returns.
pub struct FileAudit {
    pub path: PathBuf,
}

impl AuditSink for FileAudit {
    fn append(&mut self, e: &AuditEvent) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("audit: {e}"))?;
        }
        let mut line = serde_json::to_string(e).map_err(|e| format!("audit: {e}"))?;
        line.push('\n');
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("audit: {e}"))?;
        f.write_all(line.as_bytes()).map_err(|e| format!("audit: {e}"))?;
        f.sync_all().map_err(|e| format!("audit: {e}"))
    }
}

/// In-memory sink for tests; `fail` simulates an unwritable log.
#[derive(Default)]
pub struct MemAudit {
    pub events: Vec<AuditEvent>,
    pub fail: bool,
}

impl AuditSink for MemAudit {
    fn append(&mut self, e: &AuditEvent) -> Result<(), String> {
        if self.fail {
            return Err("audit: disk full".into());
        }
        self.events.push(e.clone());
        Ok(())
    }
}

/// Read events, optionally for one document. A corrupt line is skipped, not fatal.
pub fn read_events(path: &Path, document_id: Option<&str>) -> Vec<AuditEvent> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    text.lines()
        .filter_map(|l| serde_json::from_str::<AuditEvent>(l).ok())
        .filter(|e| document_id.map_or(true, |d| e.document_id == d))
        .collect()
}
