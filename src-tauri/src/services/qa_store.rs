//! FR-015/016/019/020/024: the document workflow on top of [`WorkflowData`].
//!
//! Rules every operation follows:
//! - permission is checked first; a denial is itself written to the audit trail;
//! - the new state is built on a copy, the audit event is written, and only then is the copy
//!   committed. If the audit write fails the operation fails and nothing changes;
//! - a content change creates a new immutable version (FR-019) and clears the review mark.
//!   An approved version is never rewritten: editing an approved document makes a new version
//!   in `Draft` (FR-020).

use crate::models::qa_workflow::*;
use crate::services::qa_approval::{allowed, Actor, Perm, Transition};
use crate::services::qa_audit::{AuditEvent, AuditSink};
use crate::services::template_parser::{parse_storage, verify_structure};
use crate::services::template_values;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum WfError {
    #[error("Akses ditolak: {0}")]
    Denied(String),
    #[error("{0}")]
    Invalid(String),
    #[error("Tidak ditemukan: {0}")]
    NotFound(String),
    #[error("Diblokir: {}", .0.join("; "))]
    Blocked(Vec<String>),
    #[error("Audit trail gagal ditulis, perubahan dibatalkan: {0}")]
    Audit(String),
}

pub type WfResult<T> = Result<T, WfError>;

/// Reviewer decision on one field (FR-016).
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Decision {
    Accept,
    Edit { value: String },
    Keep,
    /// Deleting a template example needs an explicit confirmation.
    Remove { confirmed: bool },
    Reject,
    /// Suggested -> Confirmed after the reviewer validated the value.
    Confirm,
}

pub struct NewDraft {
    pub document_id: String,
    pub project_id: String,
    pub document_type: String,
    pub title: String,
    pub confluence_page_id: Option<String>,
    pub space_key: Option<String>,
    pub template_id: String,
    pub template_version: String,
    pub baseline_storage: String,
    pub page_storage: String,
    pub base_remote_version: Option<u32>,
    pub fields: Vec<FieldSuggestion>,
    pub models: ModelInfo,
}

pub struct Wf<'a> {
    pub data: &'a mut WorkflowData,
    pub audit: &'a mut dyn AuditSink,
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Storage body = template with each decided field's current text replaced by its final text.
/// shortcut: text anchoring (the current text must occur exactly once). A field that cannot be
/// placed is returned in the second list and blocks approval; upgrade to position-based
/// replacement when the parser records offsets.
pub fn render_body(baseline: &str, fields: &[FieldSuggestion]) -> (String, Vec<String>) {
    let mut body = baseline.to_string();
    let mut unplaced = Vec::new();
    for f in fields {
        let wants_change = matches!(f.review_status, ReviewStatus::Accepted | ReviewStatus::Edited | ReviewStatus::Removed)
            && f.final_value != f.current_value;
        if !wants_change {
            continue;
        }
        if let Some(t) = &f.target {
            // Jira param / link: addressed by position, the old value must still be what we saw.
            let still_there = template_values::read(&body, t).is_some_and(|v| v == f.current_value);
            match (still_there, template_values::validate(t, &f.final_value).is_ok()) {
                (true, true) => body = template_values::write(&body, t, &f.final_value).unwrap_or(body),
                _ => unplaced.push(f.field_id.clone()),
            }
            continue;
        }
        let from = xml_escape(&f.current_value);
        if from.trim().is_empty() || body.matches(&from).count() != 1 {
            unplaced.push(f.field_id.clone());
            continue;
        }
        body = body.replacen(&from, &xml_escape(&f.final_value), 1);
    }
    (body, unplaced)
}

fn summary(d: &QaDocument) -> serde_json::Value {
    json!({ "status": d.status, "version": d.version, "publicationStatus": d.publication_status })
}

/// Everything that stops a document from being approved or published. Empty = ready.
pub fn blockers(doc: &QaDocument, body: &str, settings: &WorkflowSettings) -> Vec<String> {
    let mut b = Vec::new();
    if doc.fields.is_empty() {
        b.push("Preview belum tersedia (tidak ada field).".into());
    }
    if doc.reviewed_version != Some(doc.version) {
        b.push("Review belum dijalankan pada versi ini.".into());
    }
    for f in &doc.fields {
        let name = if f.label.is_empty() { &f.field_id } else { &f.label };
        match f.review_status {
            ReviewStatus::Pending => b.push(format!("Field '{name}' belum direview.")),
            ReviewStatus::Accepted | ReviewStatus::Edited => {
                match f.context_status {
                    // Never published as fact, whatever the settings say.
                    ContextStatus::Suggested | ContextStatus::Missing => {
                        b.push(format!("Field '{name}' masih {:?}; konfirmasi dulu.", f.context_status))
                    }
                    ContextStatus::RequiresConfirmation if settings.block_unconfirmed => {
                        b.push(format!("Field '{name}' Requires Confirmation."))
                    }
                    _ => {}
                }
                if !f.final_value.is_empty() && !body.contains(&xml_escape(&f.final_value)) {
                    b.push(format!("Field '{name}' belum tertempat di halaman."));
                }
            }
            ReviewStatus::Kept | ReviewStatus::Removed | ReviewStatus::Rejected => {}
        }
        // A suggestion the reviewer did not accept must not be in the page.
        // shortcut: short texts (< 6 chars) are skipped, they would match unrelated text.
        let sug = &f.suggested_value;
        if sug.chars().count() >= 6 && *sug != f.current_value && f.final_value != *sug && body.contains(&xml_escape(sug)) {
            b.push(format!("Field '{name}': saran yang tidak diterima muncul di halaman."));
        }
    }
    if doc.baseline_storage.trim().is_empty() {
        b.push("Template baseline tidak ditemukan.".into());
    } else {
        let v = verify_structure(&parse_storage(&doc.baseline_storage), &parse_storage(body));
        if !v.is_empty() {
            b.push(format!("Struktur template berubah ({} pelanggaran).", v.len()));
        }
    }
    b
}

/// The id belongs to another project: say which one and offer the next free id.
pub fn conflict_message(id: &str, used_by: &str, project: &str, doc_type: &str, docs: &[QaDocument]) -> String {
    let next = crate::services::qa_projects::next_document_id(project, doc_type, docs.iter().map(|d| d.document_id.as_str()));
    format!("ID dokumen {id} sudah dipakai di project {used_by}. Pakai ID lain, misalnya {next}.")
}

impl<'a> Wf<'a> {
    pub fn new(data: &'a mut WorkflowData, audit: &'a mut dyn AuditSink) -> Self {
        Self { data, audit }
    }

    pub fn log(&mut self, ev: &AuditEvent) -> WfResult<()> {
        self.audit.append(ev).map_err(WfError::Audit)
    }

    /// Permission gate. A denial is audited (best effort: the denial stands even if the write fails).
    pub fn authorize(&mut self, actor: &Actor, perm: Perm, action: &str, project: &str, document: &str) -> WfResult<()> {
        if allowed(actor, perm, &self.data.settings) {
            return Ok(());
        }
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), action, project, document);
        ev.outcome = "denied".into();
        ev.error = Some(format!("{:?} tidak diizinkan untuk role {}", perm, actor.role_label()));
        let _ = self.audit.append(&ev);
        Err(WfError::Denied(format!("role {} tidak boleh melakukan {action}", actor.role_label())))
    }

    fn idx(&self, id: &str) -> WfResult<usize> {
        self.data.documents.iter().position(|d| d.document_id == id).ok_or_else(|| WfError::NotFound(format!("dokumen {id}")))
    }

    pub fn get(&self, id: &str) -> WfResult<&QaDocument> {
        Ok(&self.data.documents[self.idx(id)?])
    }

    pub fn version_body(&self, id: &str, version: u32) -> Option<&str> {
        self.data.versions.iter().find(|v| v.document_id == id && v.version == version).map(|v| v.storage_body.as_str())
    }

    /// Writes the event, then commits `doc` and its new snapshot (if any).
    fn commit(&mut self, mut ev: AuditEvent, doc: QaDocument, snapshot: Option<DocumentVersion>) -> WfResult<QaDocument> {
        ev.template_version = Some(doc.template_version.clone());
        ev.publication_status = Some(format!("{:?}", doc.publication_status));
        self.log(&ev)?;
        if let Some(s) = snapshot {
            self.data.versions.push(s);
        }
        match self.data.documents.iter().position(|d| d.document_id == doc.document_id) {
            Some(i) => self.data.documents[i] = doc.clone(),
            None => self.data.documents.push(doc.clone()),
        }
        Ok(doc)
    }

    fn snapshot(doc: &QaDocument, actor: &Actor, note: &str) -> DocumentVersion {
        let source = if doc.page_storage.trim().is_empty() { &doc.baseline_storage } else { &doc.page_storage };
        let (body, _) = render_body(source, &doc.fields);
        DocumentVersion {
            document_id: doc.document_id.clone(),
            version: doc.version,
            status: doc.status,
            fields: doc.fields.clone(),
            storage_body: body,
            created_by: actor.user.clone(),
            created_at: chrono::Utc::now().to_rfc3339(),
            note: note.into(),
        }
    }

    /// FR-015 / FR-019: store a generated draft as a new document (version 1) or, for a document
    /// still being drafted, as its next version. Never publishes.
    pub fn register_draft(&mut self, actor: &Actor, n: NewDraft) -> WfResult<QaDocument> {
        self.authorize(actor, Perm::Generate, "generate", &n.project_id, &n.document_id)?;
        if n.project_id.trim().is_empty() || n.document_id.trim().is_empty() {
            return Err(WfError::Invalid("project_id dan document_id wajib diisi".into()));
        }
        let prev = self.data.documents.iter().find(|d| d.document_id == n.document_id).cloned();
        let version = match &prev {
            None => 1,
            Some(p) if p.project_id != n.project_id => {
                return Err(WfError::Invalid(conflict_message(&n.document_id, &p.project_id, &n.project_id, &n.document_type, &self.data.documents)))
            }
            Some(p) if matches!(p.status, DocStatus::Draft | DocStatus::AiGenerated | DocStatus::RevisionRequired) => p.version + 1,
            Some(p) => return Err(WfError::Invalid(format!("dokumen berstatus {:?}; ubah lewat revisi, bukan generate ulang", p.status))),
        };
        let mut fields = n.fields;
        for f in &mut fields {
            f.review_status = ReviewStatus::Pending;
            f.final_value.clear();
            // LLM output is never a fact until a reviewer confirms it (FR-028).
            if f.origin.eq_ignore_ascii_case("llm") {
                f.origin = "LLM".into();
                if f.context_status == ContextStatus::Confirmed {
                    f.context_status = ContextStatus::Suggested;
                }
            }
        }
        let doc = QaDocument {
            document_id: n.document_id,
            project_id: n.project_id,
            document_type: n.document_type,
            title: n.title,
            confluence_page_id: n.confluence_page_id,
            space_key: n.space_key,
            template_id: n.template_id,
            template_version: n.template_version,
            baseline_storage: n.baseline_storage,
            page_storage: n.page_storage,
            version,
            status: DocStatus::AiGenerated,
            publication_status: PublicationStatus::PreviewAvailable,
            fields,
            models: n.models,
            reviewed_version: None,
            base_remote_version: n.base_remote_version,
            updated_by: actor.user.clone(),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "generate", &doc.project_id, &doc.document_id);
        ev.source_references = doc.fields.iter().flat_map(|f| f.source_references.clone()).collect();
        ev.origins = doc.fields.iter().map(|f| f.origin.clone()).collect();
        ev.models = Some(doc.models.clone());
        ev.before = prev.as_ref().map(summary);
        ev.after = Some(summary(&doc));
        let snap = Self::snapshot(&doc, actor, "draft dibuat sistem");
        self.commit(ev, doc, Some(snap))
    }

    /// FR-016: accept / edit / keep / remove / reject / confirm one field.
    pub fn decide_field(&mut self, actor: &Actor, doc_id: &str, field_id: &str, d: Decision) -> WfResult<QaDocument> {
        let i = self.idx(doc_id)?;
        let mut doc = self.data.documents[i].clone();
        self.authorize(actor, Perm::Edit, "edit_field", &doc.project_id, doc_id)?;
        match doc.status {
            DocStatus::Draft | DocStatus::AiGenerated | DocStatus::RevisionRequired => {}
            // Revising an approved/published document: new version, back to Draft (FR-019/020).
            DocStatus::Approved | DocStatus::ApprovedForPublication | DocStatus::Published => doc.status = DocStatus::Draft,
            s => return Err(WfError::Invalid(format!("dokumen berstatus {s:?} tidak dapat diubah"))),
        }
        let fi = doc.fields.iter().position(|f| f.field_id == field_id).ok_or_else(|| WfError::NotFound(format!("field {field_id}")))?;
        let before = json!({ "reviewStatus": doc.fields[fi].review_status, "finalValue": doc.fields[fi].final_value, "contextStatus": doc.fields[fi].context_status });
        let f = &mut doc.fields[fi];
        match d {
            Decision::Accept => {
                if f.context_status == ContextStatus::Missing || f.suggested_value.trim().is_empty() {
                    return Err(WfError::Invalid("tidak ada nilai yang diusulkan untuk diterima (Missing)".into()));
                }
                if let Some(t) = &f.target {
                    template_values::validate(t, &f.suggested_value).map_err(|e| WfError::Invalid(format!("saran tidak valid: {e}")))?;
                }
                f.final_value = f.suggested_value.clone();
                f.review_status = ReviewStatus::Accepted;
            }
            Decision::Edit { value } => {
                if value.trim().is_empty() {
                    return Err(WfError::Invalid("nilai hasil edit tidak boleh kosong; gunakan Remove".into()));
                }
                if let Some(t) = &f.target {
                    template_values::validate(t, &value).map_err(|e| WfError::Invalid(format!("nilai edit ditolak: {e}")))?;
                }
                f.final_value = if f.target.is_some() { value.trim().to_string() } else { value };
                f.review_status = ReviewStatus::Edited;
                f.origin = "User".into();
                // An edit is not yet validated: it needs a Confirm.
                if f.context_status == ContextStatus::Confirmed {
                    f.context_status = ContextStatus::Suggested;
                }
            }
            Decision::Keep => {
                f.final_value = f.current_value.clone();
                f.review_status = ReviewStatus::Kept;
            }
            Decision::Remove { confirmed } => {
                if !confirmed {
                    return Err(WfError::Invalid("menghapus contoh template perlu konfirmasi".into()));
                }
                f.final_value.clear();
                f.review_status = ReviewStatus::Removed;
            }
            Decision::Reject => {
                f.final_value = f.current_value.clone();
                f.review_status = ReviewStatus::Rejected;
            }
            Decision::Confirm => {
                if !matches!(f.review_status, ReviewStatus::Accepted | ReviewStatus::Edited) || f.final_value.trim().is_empty() {
                    return Err(WfError::Invalid("hanya field yang sudah diterima atau diedit yang dapat dikonfirmasi".into()));
                }
                f.context_status = ContextStatus::Confirmed;
            }
        }
        let after = json!({ "reviewStatus": f.review_status, "finalValue": f.final_value, "contextStatus": f.context_status });
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "edit_field", &doc.project_id, doc_id);
        ev.source_references = f.source_references.clone();
        ev.origins = vec![f.origin.clone()];
        ev.before = Some(json!({ "field": field_id, "state": before, "document": summary(&self.data.documents[i]) }));
        doc.version += 1;
        doc.reviewed_version = None;
        doc.publication_status = PublicationStatus::PreviewAvailable;
        doc.updated_by = actor.user.clone();
        doc.updated_at = chrono::Utc::now().to_rfc3339();
        ev.after = Some(json!({ "field": field_id, "state": after, "document": summary(&doc) }));
        let snap = Self::snapshot(&doc, actor, &format!("{field_id}: {:?}", doc.fields[fi].review_status));
        self.commit(ev, doc, Some(snap))
    }

    /// FR-016 "review ulang" / FR-018: record a review run on the current version.
    pub fn record_review(&mut self, actor: &Actor, doc_id: &str, findings: Vec<ReviewFinding>) -> WfResult<QaDocument> {
        let i = self.idx(doc_id)?;
        let mut doc = self.data.documents[i].clone();
        self.authorize(actor, Perm::Review, "review", &doc.project_id, doc_id)?;
        if doc.status == DocStatus::Archived {
            return Err(WfError::Invalid("dokumen diarsipkan".into()));
        }
        doc.reviewed_version = Some(doc.version);
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "review", &doc.project_id, doc_id);
        ev.after = Some(json!({ "version": doc.version, "findings": findings.len(),
            "high": findings.iter().filter(|f| f.severity == "High").count() }));
        self.log(&ev)?;
        self.data.reviews.retain(|r| !(r.document_id == doc_id && r.version == doc.version));
        self.data.reviews.push(ReviewRecord { document_id: doc_id.into(), version: doc.version, findings });
        self.data.documents[i] = doc.clone();
        Ok(doc)
    }

    /// FR-020 transitions. Approve and publish-confirmation re-check every gate.
    pub fn transition(&mut self, actor: &Actor, doc_id: &str, t: Transition, comment: &str) -> WfResult<QaDocument> {
        let i = self.idx(doc_id)?;
        let mut doc = self.data.documents[i].clone();
        self.authorize(actor, t.perm(), t.name(), &doc.project_id, doc_id)?;
        let next = t.next(doc.status).ok_or_else(|| WfError::Invalid(format!("{:?} tidak dapat diubah dengan '{}'", doc.status, t.name())))?;
        if matches!(t, Transition::RequestRevision | Transition::Reject) && comment.trim().is_empty() {
            return Err(WfError::Invalid("alasan wajib diisi".into()));
        }
        if matches!(t, Transition::Approve | Transition::ConfirmForPublication) {
            let body = self.version_body(doc_id, doc.version).ok_or_else(|| WfError::Invalid("snapshot versi tidak ditemukan".into()))?;
            let mut why = blockers(&doc, body, &self.data.settings);
            if t == Transition::ConfirmForPublication && doc.confluence_page_id.is_none() && doc.space_key.is_none() {
                why.push("Tujuan Confluence (page ID atau space) belum diisi.".into());
            }
            if !why.is_empty() {
                let mut ev = AuditEvent::new(&actor.user, actor.role_label(), t.name(), &doc.project_id, doc_id);
                ev.outcome = "denied".into();
                ev.error = Some(why.join("; "));
                let _ = self.audit.append(&ev);
                return Err(WfError::Blocked(why));
            }
        }
        let before = summary(&doc);
        doc.status = next;
        doc.publication_status = match next {
            DocStatus::UnderReview | DocStatus::Approved => PublicationStatus::PendingReview,
            DocStatus::ApprovedForPublication => PublicationStatus::ApprovedForPublication,
            DocStatus::Published => PublicationStatus::Published,
            DocStatus::RevisionRequired => PublicationStatus::PreviewAvailable,
            _ => PublicationStatus::NotPublished,
        };
        doc.updated_by = actor.user.clone();
        doc.updated_at = chrono::Utc::now().to_rfc3339();
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), t.name(), &doc.project_id, doc_id);
        ev.before = Some(before);
        ev.after = Some(json!({ "document": summary(&doc), "comment": comment }));
        if matches!(t, Transition::Approve | Transition::ConfirmForPublication) {
            ev.approval = Some(format!("{} oleh {} ({})", t.name(), actor.user, actor.role_label()));
        }
        self.commit(ev, doc, None)
    }

    /// Admin: workflow settings (FRD section 4).
    pub fn update_settings(&mut self, actor: &Actor, s: WorkflowSettings) -> WfResult<()> {
        self.authorize(actor, Perm::ManageSettings, "update_settings", "-", "-")?;
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "update_settings", "-", "-");
        ev.before = serde_json::to_value(&self.data.settings).ok();
        ev.after = serde_json::to_value(&s).ok();
        self.log(&ev)?;
        self.data.settings = s;
        Ok(())
    }

    /// Choose where the document is published: an existing page, or a space for a new page.
    /// A change of target is a content change: new version, back to Draft, review again.
    pub fn set_target(&mut self, actor: &Actor, doc_id: &str, page_id: Option<String>, space_key: Option<String>) -> WfResult<QaDocument> {
        let i = self.idx(doc_id)?;
        let mut doc = self.data.documents[i].clone();
        self.authorize(actor, Perm::Edit, "set_target", &doc.project_id, doc_id)?;
        let clean = |s: Option<String>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let (page_id, space_key) = (clean(page_id), clean(space_key));
        if page_id.is_none() && space_key.is_none() {
            return Err(WfError::Invalid("isi page ID atau space key".into()));
        }
        if matches!(doc.status, DocStatus::UnderReview | DocStatus::Rejected | DocStatus::Archived) {
            return Err(WfError::Invalid(format!("dokumen berstatus {:?} tidak dapat diubah", doc.status)));
        }
        let before = json!({ "pageId": doc.confluence_page_id, "spaceKey": doc.space_key });
        if doc.confluence_page_id != page_id {
            doc.base_remote_version = None; // the old base belonged to another page
        }
        doc.confluence_page_id = page_id;
        doc.space_key = space_key;
        doc.status = DocStatus::Draft;
        doc.publication_status = PublicationStatus::PreviewAvailable;
        doc.reviewed_version = None;
        doc.version += 1;
        doc.updated_by = actor.user.clone();
        doc.updated_at = chrono::Utc::now().to_rfc3339();
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "set_target", &doc.project_id, doc_id);
        ev.before = Some(before);
        ev.after = Some(json!({ "pageId": doc.confluence_page_id, "spaceKey": doc.space_key }));
        ev.confluence_page_id = doc.confluence_page_id.clone();
        let snap = Self::snapshot(&doc, actor, "tujuan Confluence diubah");
        self.commit(ev, doc, Some(snap))
    }

    /// After a version conflict the user has read the remote page and its diff: adopt the remote
    /// version as the new base. The document goes back to Draft, so it must be reviewed and
    /// approved again before the retry (FR-023).
    pub fn rebase_on_remote(&mut self, actor: &Actor, doc_id: &str, remote_version: u32) -> WfResult<QaDocument> {
        let i = self.idx(doc_id)?;
        let mut doc = self.data.documents[i].clone();
        self.authorize(actor, Perm::Edit, "rebase_remote", &doc.project_id, doc_id)?;
        if matches!(doc.status, DocStatus::Rejected | DocStatus::Archived | DocStatus::UnderReview) {
            return Err(WfError::Invalid(format!("dokumen berstatus {:?}", doc.status)));
        }
        let before = summary(&doc);
        doc.base_remote_version = Some(remote_version);
        doc.status = DocStatus::Draft;
        doc.publication_status = PublicationStatus::PreviewAvailable;
        doc.reviewed_version = None;
        doc.version += 1;
        doc.updated_by = actor.user.clone();
        doc.updated_at = chrono::Utc::now().to_rfc3339();
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "rebase_remote", &doc.project_id, doc_id);
        ev.before = Some(before);
        ev.after = Some(json!({ "document": summary(&doc), "remoteVersion": remote_version }));
        let snap = Self::snapshot(&doc, actor, &format!("basis diperbarui ke versi Confluence {remote_version}"));
        self.commit(ev, doc, Some(snap))
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::services::qa_approval::Role;

    pub const BASELINE: &str = "<h1>Risk</h1><table><tbody><tr><th>Risk</th></tr><tr><td>Contoh risiko template</td></tr></tbody></table>";

    pub fn actor(user: &str, role: Role) -> Actor {
        Actor { user: user.into(), role: Some(role) }
    }

    pub fn field(id: &str, current: &str, suggested: &str, status: ContextStatus) -> FieldSuggestion {
        FieldSuggestion {
            suggestion_id: format!("SUG-{id}"),
            field_id: id.into(),
            label: id.into(),
            classification: "Replaceable Content".into(),
            current_value: current.into(),
            suggested_value: suggested.into(),
            final_value: String::new(),
            context_status: status,
            origin: "Extracted".into(),
            reason: String::new(),
            group: String::new(),
            element_type: String::new(),
            source_references: vec![SourceReference {
                source_document_id: "BRD-1".into(),
                source_section: Some("Risk".into()),
                chunk_id: Some("CHK-1".into()),
                similarity_score: Some(0.78),
                embedding_model: Some("embeddinggemma".into()),
            }],
            llm: None,
            review_status: ReviewStatus::Pending,
            target: None,
        }
    }

    pub fn draft(id: &str) -> NewDraft {
        NewDraft {
            document_id: id.into(),
            project_id: "CCEDUR".into(),
            document_type: "TMP".into(),
            title: "TMP CCEDUR".into(),
            confluence_page_id: Some("100".into()),
            space_key: None,
            template_id: "TMP-CONFLUENCE".into(),
            template_version: "1.0".into(),
            baseline_storage: BASELINE.into(),
            page_storage: String::new(),
            base_remote_version: Some(5),
            fields: vec![field("risk-1", "Contoh risiko template", "Risiko dari BRD: data referral ganda", ContextStatus::Suggested)],
            models: ModelInfo { embedding_model: Some("embeddinggemma".into()), llm_model: None },
        }
    }

    /// Document taken all the way to `Approved`.
    pub fn approved(wf: &mut Wf, id: &str) {
        let eng = actor("eng", Role::QaEngineer);
        let lead = actor("lead", Role::QaLead);
        wf.register_draft(&eng, draft(id)).unwrap();
        wf.decide_field(&eng, id, "risk-1", Decision::Accept).unwrap();
        wf.decide_field(&eng, id, "risk-1", Decision::Confirm).unwrap();
        wf.record_review(&eng, id, vec![]).unwrap();
        wf.transition(&eng, id, Transition::SubmitForReview, "").unwrap();
        wf.transition(&lead, id, Transition::Approve, "ok").unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::services::qa_approval::Role;
    use crate::services::qa_audit::MemAudit;

    #[test]
    fn id_used_by_another_project_names_it_and_suggests_a_free_id() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let eng = actor("eng", Role::QaEngineer);
        wf.register_draft(&eng, draft("CDA-TMP-01")).unwrap(); // fixture project is CCEDUR
        let mut other = draft("CDA-TMP-01");
        other.project_id = "CCPIABKKA".into();
        let err = wf.register_draft(&eng, other).unwrap_err().to_string();
        assert_eq!(err, "ID dokumen CDA-TMP-01 sudah dipakai di project CCEDUR. Pakai ID lain, misalnya CCPIABKKA-TMP-01.");
    }

    /// A value typed in Isian QA reaches the page escaped: no tag or macro can be injected.
    #[test]
    fn typed_values_are_escaped_into_the_storage_xml() {
        let mut f = field("data", "Contoh data", "x", ContextStatus::Suggested);
        f.review_status = ReviewStatus::Accepted;
        f.final_value = "<script>alert(1)</script> & <ac:structured-macro ac:name=\"html\"/>".into();
        let (body, unplaced) = render_body("<table><tr><td>Contoh data</td></tr></table>", &[f]);
        assert!(unplaced.is_empty());
        assert!(!body.contains("<script>") && !body.contains("<ac:structured-macro"), "{body}");
        assert!(body.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &lt;ac:structured-macro"));
    }

    #[test]
    fn happy_path_reaches_approved_and_every_change_is_audited() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        approved(&mut wf, "D1");
        let d = wf.get("D1").unwrap();
        assert_eq!(d.status, DocStatus::Approved);
        let body = wf.version_body("D1", d.version).unwrap();
        assert!(body.contains("Risiko dari BRD") && !body.contains("Contoh risiko"));
        let actions: Vec<_> = audit.events.iter().map(|e| e.action.as_str()).collect();
        assert_eq!(actions, ["generate", "edit_field", "edit_field", "review", "submit_for_review", "approve"]);
        let approve = audit.events.last().unwrap();
        assert!(approve.approval.as_deref().unwrap().contains("lead"));
        assert_eq!(audit.events[0].models.as_ref().unwrap().embedding_model.as_deref(), Some("embeddinggemma"));
        assert_eq!(audit.events[0].origins, ["Extracted"]);
    }

    #[test]
    fn engineer_ai_and_unknown_role_cannot_approve_and_denials_are_audited() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let eng = actor("eng", Role::QaEngineer);
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        for who in [eng.clone(), Actor { user: "ai".into(), role: None }, actor("biz", Role::BusinessOwner)] {
            assert!(matches!(wf.transition(&who, "D1", Transition::Approve, ""), Err(WfError::Denied(_))));
        }
        assert_eq!(wf.get("D1").unwrap().status, DocStatus::UnderReview);
        let denied = audit.events.iter().filter(|e| e.outcome == "denied" && e.action == "approve").count();
        assert_eq!(denied, 3);
    }

    #[test]
    fn approve_is_blocked_until_reviewed_decided_and_confirmed() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        let Err(WfError::Blocked(w)) = wf.transition(&lead, "D1", Transition::Approve, "") else { panic!("must block") };
        assert!(w.iter().any(|m| m.contains("belum direview")) && w.iter().any(|m| m.contains("Review belum")), "{w:?}");
    }

    #[test]
    fn suggested_value_cannot_be_approved_as_fact_until_confirmed() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.decide_field(&eng, "D1", "risk-1", Decision::Accept).unwrap();
        wf.record_review(&eng, "D1", vec![]).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        let Err(WfError::Blocked(w)) = wf.transition(&lead, "D1", Transition::Approve, "") else { panic!("must block") };
        assert!(w.iter().any(|m| m.contains("Suggested")), "{w:?}");
        // Disabling block_unconfirmed must not let Suggested through.
        wf.data.settings.block_unconfirmed = false;
        assert!(matches!(wf.transition(&lead, "D1", Transition::Approve, ""), Err(WfError::Blocked(_))));
    }

    #[test]
    fn rejected_suggestion_must_not_appear_in_the_page() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let eng = actor("eng", Role::QaEngineer);
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.decide_field(&eng, "D1", "risk-1", Decision::Reject).unwrap();
        let d = wf.get("D1").unwrap().clone();
        let body = wf.version_body("D1", d.version).unwrap();
        assert!(body.contains("Contoh risiko template") && !body.contains("data referral ganda"));
        // Tampered body (rejected text present) is reported.
        let bad = body.replace("Contoh risiko template", "Risiko dari BRD: data referral ganda");
        assert!(blockers(&d, &bad, &WorkflowSettings::default()).iter().any(|m| m.contains("tidak diterima")));
    }

    #[test]
    fn editing_an_approved_document_keeps_the_approved_version() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        approved(&mut wf, "D1");
        let approved_version = wf.get("D1").unwrap().version;
        let before = wf.version_body("D1", approved_version).unwrap().to_string();
        let eng = actor("eng", Role::QaEngineer);
        let d = wf.decide_field(&eng, "D1", "risk-1", Decision::Edit { value: "Risiko baru dari reviewer".into() }).unwrap();
        assert_eq!((d.status, d.version), (DocStatus::Draft, approved_version + 1));
        assert_eq!(wf.version_body("D1", approved_version).unwrap(), before);
        assert!(wf.version_body("D1", d.version).unwrap().contains("Risiko baru"));
        // The edit is not Confirmed yet and the review mark is gone.
        assert_eq!(d.fields[0].context_status, ContextStatus::Suggested);
        assert_eq!(d.reviewed_version, None);
    }

    #[test]
    fn audit_failure_aborts_the_change() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let eng = actor("eng", Role::QaEngineer);
        Wf::new(&mut data, &mut audit).register_draft(&eng, draft("D1")).unwrap();
        let mut broken = MemAudit { events: vec![], fail: true };
        let mut wf = Wf::new(&mut data, &mut broken);
        let r = wf.decide_field(&eng, "D1", "risk-1", Decision::Accept);
        assert!(matches!(r, Err(WfError::Audit(_))));
        let d = wf.get("D1").unwrap();
        assert_eq!((d.version, d.fields[0].review_status), (1, ReviewStatus::Pending));
        assert_eq!(wf.data.versions.len(), 1);
    }

    #[test]
    fn field_decisions_validate_input() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let eng = actor("eng", Role::QaEngineer);
        let mut n = draft("D1");
        n.fields.push(field("risk-2", "x", "", ContextStatus::Missing));
        wf.register_draft(&eng, n).unwrap();
        assert!(wf.decide_field(&eng, "D1", "risk-2", Decision::Accept).is_err());
        // no proposal and "needs confirmation" (not Missing) is refused too; Edit stays possible
        let mut n = draft("D2");
        n.fields = vec![field("f-1", "isi lama", "", ContextStatus::RequiresConfirmation)];
        wf.register_draft(&eng, n).unwrap();
        assert!(wf.decide_field(&eng, "D2", "f-1", Decision::Accept).is_err());
        assert!(wf.decide_field(&eng, "D2", "f-1", Decision::Edit { value: "isi baru".into() }).is_ok());
        assert!(wf.decide_field(&eng, "D1", "risk-1", Decision::Edit { value: "  ".into() }).is_err());
        assert!(wf.decide_field(&eng, "D1", "risk-1", Decision::Remove { confirmed: false }).is_err());
        assert!(wf.decide_field(&eng, "D1", "risk-1", Decision::Confirm).is_err());
        assert!(matches!(wf.decide_field(&eng, "D1", "nope", Decision::Keep), Err(WfError::NotFound(_))));
        assert!(matches!(wf.decide_field(&eng, "NOPE", "risk-1", Decision::Keep), Err(WfError::NotFound(_))));
        assert_eq!(wf.get("D1").unwrap().version, 1);
    }

    #[test]
    fn markup_characters_are_escaped_and_ambiguous_anchors_block_approval() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        let mut n = draft("D1");
        n.baseline_storage = "<h1>Risk</h1><table><tbody><tr><th>Risk</th></tr><tr><td>A &amp; B</td></tr><tr><td>sama</td></tr><tr><td>sama</td></tr></tbody></table>".into();
        n.fields = vec![
            field("f1", "A & B", "Risiko <baru> & lengkap", ContextStatus::Confirmed),
            field("f2", "sama", "Isi lain untuk sama", ContextStatus::Confirmed),
        ];
        wf.register_draft(&eng, n).unwrap();
        let d = wf.decide_field(&eng, "D1", "f1", Decision::Accept).unwrap();
        assert!(wf.version_body("D1", d.version).unwrap().contains("Risiko &lt;baru&gt; &amp; lengkap"));
        // "sama" occurs twice: the field cannot be placed, so the document cannot be approved.
        wf.decide_field(&eng, "D1", "f2", Decision::Accept).unwrap();
        wf.record_review(&eng, "D1", vec![]).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        let Err(WfError::Blocked(w)) = wf.transition(&lead, "D1", Transition::Approve, "") else { panic!("must block") };
        assert!(w.iter().any(|m| m.contains("belum tertempat")), "{w:?}");
    }

    #[test]
    fn template_structure_change_blocks_approval() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.decide_field(&eng, "D1", "risk-1", Decision::Accept).unwrap();
        wf.decide_field(&eng, "D1", "risk-1", Decision::Confirm).unwrap();
        wf.record_review(&eng, "D1", vec![]).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        // Page loses its heading after the snapshot was taken: the official structure is gone.
        let v = wf.data.versions.iter_mut().find(|v| v.version == 3).unwrap();
        v.storage_body = v.storage_body.replace("<h1>Risk</h1>", "");
        let Err(WfError::Blocked(w)) = wf.transition(&lead, "D1", Transition::Approve, "") else { panic!("must block") };
        assert!(w.iter().any(|m| m.contains("Struktur template")), "{w:?}");
    }

    #[test]
    fn request_revision_and_reject_need_a_reason_and_revision_reopens_editing() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        // Cannot edit while under review.
        assert!(wf.decide_field(&eng, "D1", "risk-1", Decision::Keep).is_err());
        assert!(wf.transition(&lead, "D1", Transition::RequestRevision, "  ").is_err());
        wf.transition(&lead, "D1", Transition::RequestRevision, "perjelas risiko").unwrap();
        assert!(wf.decide_field(&eng, "D1", "risk-1", Decision::Keep).is_ok());
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        assert!(wf.transition(&lead, "D1", Transition::Reject, "").is_err());
        assert_eq!(wf.transition(&lead, "D1", Transition::Reject, "di luar scope").unwrap().status, DocStatus::Rejected);
        assert!(wf.decide_field(&eng, "D1", "risk-1", Decision::Keep).is_err());
    }

    #[test]
    fn register_rejects_blank_project_and_foreign_overwrite() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let eng = actor("eng", Role::QaEngineer);
        let mut n = draft("D1");
        n.project_id = " ".into();
        assert!(matches!(wf.register_draft(&eng, n), Err(WfError::Invalid(_))));
        wf.register_draft(&eng, draft("D1")).unwrap();
        let mut other = draft("D1");
        other.project_id = "OTHER".into();
        assert!(wf.register_draft(&eng, other).is_err());
        // Regenerating a draft gives the next version.
        assert_eq!(wf.register_draft(&eng, draft("D1")).unwrap().version, 2);
    }
}
