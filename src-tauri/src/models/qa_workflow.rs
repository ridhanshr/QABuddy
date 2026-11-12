//! Types for document review, versioning, approval, publication and audit
//! (FRD FR-015..FR-025, data model in section 8). Shapes follow the FRD examples;
//! the frontend reads them as camelCase JSON.

use serde::{Deserialize, Serialize};

/// FR-020 document status. The serialized text is the FRD label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocStatus {
    #[serde(rename = "Draft")]
    Draft,
    #[serde(rename = "AI Generated")]
    AiGenerated,
    #[serde(rename = "Under Review")]
    UnderReview,
    #[serde(rename = "Revision Required")]
    RevisionRequired,
    #[serde(rename = "Approved")]
    Approved,
    #[serde(rename = "Approved for Publication")]
    ApprovedForPublication,
    #[serde(rename = "Published")]
    Published,
    #[serde(rename = "Rejected")]
    Rejected,
    #[serde(rename = "Archived")]
    Archived,
}

/// FR-022 publication status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PublicationStatus {
    #[serde(rename = "Not Published")]
    NotPublished,
    #[serde(rename = "Preview Available")]
    PreviewAvailable,
    #[serde(rename = "Pending Review")]
    PendingReview,
    #[serde(rename = "Approved for Publication")]
    ApprovedForPublication,
    #[serde(rename = "Publishing")]
    Publishing,
    #[serde(rename = "Published")]
    Published,
    #[serde(rename = "Publication Failed")]
    PublicationFailed,
    #[serde(rename = "Publication Cancelled")]
    PublicationCancelled,
}

/// FR-013 context status of a suggested value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContextStatus {
    Confirmed,
    Suggested,
    Missing,
    #[serde(rename = "Requires Confirmation")]
    RequiresConfirmation,
}

/// FR-015 / FR-016 per-field review decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewStatus {
    Pending,
    Accepted,
    Edited,
    Kept,
    Removed,
    Rejected,
}

/// FR-012 / section 8 source reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceReference {
    pub source_document_id: String,
    #[serde(default)]
    pub source_section: Option<String>,
    #[serde(default)]
    pub chunk_id: Option<String>,
    #[serde(default)]
    pub similarity_score: Option<f64>,
    #[serde(default)]
    pub embedding_model: Option<String>,
}

/// Section 8 "Field Suggestion", plus the label/reason FR-015 asks the preview to show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldSuggestion {
    pub suggestion_id: String,
    pub field_id: String,
    #[serde(default)]
    pub label: String,
    pub classification: String,
    pub current_value: String,
    pub suggested_value: String,
    /// The value that goes to Confluence: set by Accept (= suggested), Edit (= user text) or Keep
    /// (= current). Empty while Pending / Rejected.
    #[serde(default)]
    pub final_value: String,
    pub context_status: ContextStatus,
    /// `Extracted`, `Composed`, `LLM` or `User` (a value typed by the reviewer).
    pub origin: String,
    #[serde(default)]
    pub reason: String,
    /// Section the field sits in (cards are grouped by it) and its type badge. Empty on old drafts.
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub element_type: String,
    #[serde(default)]
    pub source_references: Vec<SourceReference>,
    /// Model name/version/params/grounding result when `origin` is `LLM`.
    #[serde(default)]
    pub llm: Option<serde_json::Value>,
    pub review_status: ReviewStatus,
    /// Set for a Jira macro param or link href/text: where in the storage XML the value lives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<crate::services::template_values::FieldTarget>,
}

/// Models used to produce the draft (FR-024).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    #[serde(default)]
    pub embedding_model: Option<String>,
    #[serde(default)]
    pub llm_model: Option<String>,
}

/// Section 8 "Document" (the working copy).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QaDocument {
    pub document_id: String,
    pub project_id: String,
    pub document_type: String,
    pub title: String,
    #[serde(default)]
    pub confluence_page_id: Option<String>,
    /// Space for creating a new page when there is no `confluence_page_id`.
    #[serde(default)]
    pub space_key: Option<String>,
    pub template_id: String,
    pub template_version: String,
    /// Confluence storage format of the official template; used for the FR-017 structure check.
    #[serde(default)]
    pub baseline_storage: String,
    /// Storage body of the page being completed; the published body is this with the decided
    /// fields replaced. Empty = use the template baseline (a new page from the template).
    #[serde(default)]
    pub page_storage: String,
    pub version: u32,
    pub status: DocStatus,
    pub publication_status: PublicationStatus,
    pub fields: Vec<FieldSuggestion>,
    #[serde(default)]
    pub models: ModelInfo,
    /// Version a review (FR-018) last ran on; approval needs it to equal `version`.
    #[serde(default)]
    pub reviewed_version: Option<u32>,
    /// Remote page version the draft was built on (for the conflict check).
    #[serde(default)]
    pub base_remote_version: Option<u32>,
    pub updated_by: String,
    pub updated_at: String,
}

/// FR-019: an immutable snapshot. Never rewritten once created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentVersion {
    pub document_id: String,
    pub version: u32,
    pub status: DocStatus,
    pub fields: Vec<FieldSuggestion>,
    /// Confluence storage body that would be published for this version.
    pub storage_body: String,
    pub created_by: String,
    pub created_at: String,
    pub note: String,
}

/// Section 8 "Publication".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Publication {
    pub publication_id: String,
    pub document_id: String,
    pub version: u32,
    pub status: PublicationStatus,
    #[serde(default)]
    pub confluence_page_id: Option<String>,
    #[serde(default)]
    pub confluence_url: Option<String>,
    pub published_by: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    pub attempt: u32,
}

/// Admin-managed workflow settings (FRD section 4 and FR-020).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSettings {
    /// Project Manager may approve only when listed here ("sesuai workflow").
    #[serde(default)]
    pub project_manager_approvers: Vec<String>,
    /// FR-020: block approve/publish while an accepted field is still Suggested / Missing /
    /// Requires Confirmation. On by default.
    pub block_unconfirmed: bool,
}

impl Default for WorkflowSettings {
    fn default() -> Self {
        Self { project_manager_approvers: Vec::new(), block_unconfirmed: true }
    }
}

/// FR-018 output row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFinding {
    pub area: String,
    /// `High`, `Medium`, `Low`.
    pub severity: String,
    pub location: String,
    pub finding: String,
    pub risk: String,
    pub recommendation: String,
    #[serde(default)]
    pub source_reference: Option<SourceReference>,
    pub follow_up_status: String,
}

/// Result of one review run, kept so the UI can show it again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRecord {
    pub document_id: String,
    pub version: u32,
    pub findings: Vec<ReviewFinding>,
}

/// Everything persisted for the workflow in one file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowData {
    #[serde(default)]
    pub documents: Vec<QaDocument>,
    #[serde(default)]
    pub versions: Vec<DocumentVersion>,
    #[serde(default)]
    pub publications: Vec<Publication>,
    #[serde(default)]
    pub reviews: Vec<ReviewRecord>,
    #[serde(default)]
    pub settings: WorkflowSettings,
}
