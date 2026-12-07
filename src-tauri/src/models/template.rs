//! Types for template loading, parsing and classification (FRD FR-004/005/006/017).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// FR-004: identity of an official template.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TemplateKey {
    pub project_id: String,
    pub document_type: String,
    pub template_id: String,
    pub template_version: String,
}

/// An official template shipped in the default registry (Open Decision 17).
/// `version` is the Confluence page version the fixture under `tests/fixtures/templates` was taken from.
pub struct OfficialTemplate {
    pub template_id: &'static str,
    pub document_type: &'static str,
    pub page_id: &'static str,
    pub version: &'static str,
}

/// Real templates in Confluence space CDA, children of page 1644049317 (read 2026-11-11).
/// `document_type` matches `draft_generator::DOCUMENT_TYPES` ids.
pub const OFFICIAL_TEMPLATES: [OfficialTemplate; 5] = [
    OfficialTemplate { template_id: "tmp", document_type: "tmp", page_id: "1644049317", version: "5" },
    OfficialTemplate { template_id: "sit", document_type: "sit", page_id: "1644049321", version: "8" },
    OfficialTemplate { template_id: "uat", document_type: "uat", page_id: "1644049325", version: "3" },
    OfficialTemplate { template_id: "dt", document_type: "dt", page_id: "1644049347", version: "3" },
    // "02-04. IT Control Checklist", read 2026-12-07 (template page 1644049344).
    OfficialTemplate { template_id: "itcc", document_type: "itcc", page_id: "1644049344", version: "1" },
];

/// FR-004: the baseline that was used for a generate run. Stored as-is so the run can be audited.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateBaseline {
    pub key: TemplateKey,
    pub baseline_page_id: String,
    /// Confluence Storage Format of the baseline page.
    pub storage: String,
    pub elements: Vec<Element>,
    pub loaded_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementKind {
    // Structure: decided by the deterministic parser only.
    Heading,
    TableHeader,
    Macro,
    Link,
    Attachment,
    // Content: candidates for classification.
    Paragraph,
    ListItem,
    TableCell,
    ChecklistItem,
}

impl ElementKind {
    pub fn is_structure(self) -> bool {
        matches!(
            self,
            Self::Heading | Self::TableHeader | Self::Macro | Self::Link | Self::Attachment
        )
    }
}

/// FR-005: one parsed Confluence element, in document order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub index: usize,
    pub kind: ElementKind,
    pub text: String,
    /// Headings above this element (a heading includes itself).
    pub section_path: Vec<String>,
    /// Column header for table cells.
    pub label: Option<String>,
    /// href, macro name and parameters, attachment filename, heading level...
    pub attrs: BTreeMap<String, String>,
    /// Inline formats seen (strong, em, code...).
    pub formats: Vec<String>,
    /// Checklist state.
    pub checked: Option<bool>,
    /// Position key used to pair an element with its baseline counterpart.
    pub key: String,
}

/// FR-006 classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentClass {
    TemplateStructure,
    TemplateExample,
    ProjectData,
    EmptyField,
    RequiredEmptyField,
    ReplaceableContent,
    ReadOnly,
    RequiresConfirmation,
}

/// Why a class was chosen (priority step that decided).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    Parser,
    Metadata,
    Empty,
    BaselineIdentical,
    SimilarityHigh,
    SimilarityLowWithProjectRef,
    SimilarityBetween,
    LowSimilarityNoProjectRef,
    NoBaselineCounterpart,
    SimilarityUnavailable,
    InvalidThresholds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Classification {
    pub class: ContentClass,
    pub reason: Reason,
}

/// FR-006 metadata: the `classification` column of the template definition (Admin / QA Lead).
#[derive(Debug, Clone, Default)]
pub struct TemplateMetadata {
    /// element key -> explicit class
    pub classes: HashMap<String, ContentClass>,
    /// element keys that must be filled in; if empty they are `RequiredEmptyField`
    pub required: HashSet<String>,
}

/// FR-006 thresholds, per document type. Scores strictly above `template_example` are examples,
/// strictly below `project_data` are project data, everything else is ambiguous.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Thresholds {
    pub template_example: f32,
    pub project_data: f32,
}

impl Thresholds {
    pub fn new(template_example: f32, project_data: f32) -> Result<Self, String> {
        let ok = template_example.is_finite()
            && project_data.is_finite()
            && project_data < template_example;
        if ok {
            Ok(Self { template_example, project_data })
        } else {
            Err(format!(
                "invalid thresholds: project_data ({project_data}) must be < template_example ({template_example})"
            ))
        }
    }
}

/// FR-017 violation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StructureViolation {
    Missing { expected: String },
    Added { found: String },
    Changed { expected: String, found: String },
}
