//! FR-021/022/023 Confluence publication.
//!
//! Flow: `begin_publish` (all gates, marks `Publishing`, audited) -> `run_publish` (the only
//! step that talks to Confluence) -> `finish_publish` (records Published or Failed, audited).
//! Publishing never happens as part of generate; `begin_publish` refuses unless the document is
//! `Approved for Publication` by a role that may publish, and every gate in
//! [`qa_store::blockers`] passes.

use crate::models::app_config::ConfluenceConfig;
use crate::models::qa_workflow::*;
use crate::services::http::{auth_header, normalize_url};
use crate::services::qa_approval::{Actor, Perm};
use crate::services::qa_audit::AuditEvent;
use crate::services::qa_store::{blockers, Wf, WfError, WfResult};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct RemotePage {
    pub id: String,
    pub url: String,
    pub version: u32,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PubError {
    Conflict { remote_version: u32 },
    PermissionDenied(String),
    Timeout,
    Duplicate(String),
    Api(String),
}

impl std::fmt::Display for PubError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PubError::Conflict { remote_version } => write!(
                f,
                "Version conflict: halaman Confluence sudah versi {remote_version}. Ambil versi terbaru dan tinjau perbedaannya sebelum mencoba lagi."
            ),
            PubError::PermissionDenied(m) => write!(f, "Confluence menolak akses: {m}"),
            PubError::Timeout => write!(f, "Confluence tidak merespons (timeout). Draft lokal tersimpan; coba lagi."),
            PubError::Duplicate(t) => write!(f, "Halaman dengan judul '{t}' sudah ada; tidak dibuat ulang untuk mencegah duplikat."),
            PubError::Api(m) => write!(f, "Confluence error: {m}"),
        }
    }
}

#[allow(async_fn_in_trait)]
pub trait Publisher {
    async fn get_page(&self, id: &str) -> Result<RemotePage, PubError>;
    /// Must fail with `Conflict` when the remote page is no longer at `base_version`.
    async fn update_page(&self, id: &str, title: &str, body: &str, base_version: u32) -> Result<RemotePage, PubError>;
    async fn find_by_title(&self, space: &str, title: &str) -> Result<Option<RemotePage>, PubError>;
    async fn create_page(&self, space: &str, title: &str, body: &str) -> Result<RemotePage, PubError>;
}

#[derive(Debug, Clone)]
pub struct PublishPlan {
    pub publication_id: String,
    pub document_id: String,
    pub project_id: String,
    pub version: u32,
    pub title: String,
    pub body: String,
    pub page_id: Option<String>,
    pub space_key: Option<String>,
    pub base_remote_version: Option<u32>,
}


impl<'a> Wf<'a> {
    pub fn begin_publish(&mut self, actor: &Actor, doc_id: &str) -> WfResult<PublishPlan> {
        let doc = self.get(doc_id)?.clone();
        self.authorize(actor, Perm::Publish, "publish", &doc.project_id, doc_id)?;
        let mut why = Vec::new();
        if doc.status != DocStatus::ApprovedForPublication {
            why.push(format!("Dokumen berstatus {:?}; publish hanya setelah 'Approved for Publication'.", doc.status));
        }
        if doc.publication_status == PublicationStatus::Publishing {
            why.push("Publikasi sedang berjalan; batalkan dulu bila macet.".into());
        }
        let body = self.version_body(doc_id, doc.version).map(str::to_string);
        match &body {
            Some(b) => why.extend(blockers(&doc, b, &self.data.settings)),
            None => why.push("Snapshot versi tidak ditemukan.".into()),
        }
        if doc.confluence_page_id.is_some() && doc.base_remote_version.is_none() {
            why.push("Versi dasar halaman Confluence belum diketahui; ambil versi terbaru dulu.".into());
        }
        if doc.confluence_page_id.is_none() && doc.space_key.is_none() {
            why.push("Tujuan Confluence (page ID atau space) belum diisi.".into());
        }
        if !why.is_empty() {
            let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "publish", &doc.project_id, doc_id);
            ev.outcome = "denied".into();
            ev.error = Some(why.join("; "));
            let _ = self.audit.append(&ev);
            return Err(WfError::Blocked(why));
        }
        let attempt = self.data.publications.iter().filter(|p| p.document_id == doc_id && p.version == doc.version).count() as u32 + 1;
        let publication = Publication {
            publication_id: format!("PUB-{}", uuid::Uuid::new_v4().simple()),
            document_id: doc_id.into(),
            version: doc.version,
            status: PublicationStatus::Publishing,
            confluence_page_id: doc.confluence_page_id.clone(),
            confluence_url: None,
            published_by: actor.user.clone(),
            published_at: None,
            error: None,
            attempt,
        };
        let plan = PublishPlan {
            publication_id: publication.publication_id.clone(),
            document_id: doc_id.into(),
            project_id: doc.project_id.clone(),
            version: doc.version,
            title: doc.title.clone(),
            body: body.unwrap_or_default(),
            page_id: doc.confluence_page_id.clone(),
            space_key: doc.space_key.clone(),
            base_remote_version: doc.base_remote_version,
        };
        let mut next = doc.clone();
        next.publication_status = PublicationStatus::Publishing;
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "publish_started", &doc.project_id, doc_id);
        ev.template_version = Some(doc.template_version.clone());
        ev.publication_status = Some("Publishing".into());
        ev.confluence_page_id = doc.confluence_page_id.clone();
        ev.after = Some(json!({ "version": doc.version, "attempt": attempt }));
        self.log(&ev)?;
        self.data.publications.push(publication);
        let i = self.data.documents.iter().position(|d| d.document_id == doc_id).unwrap_or_default();
        self.data.documents[i] = next;
        Ok(plan)
    }

    pub fn finish_publish(&mut self, actor: &Actor, plan: &PublishPlan, outcome: Result<RemotePage, PubError>) -> WfResult<Publication> {
        self.authorize(actor, Perm::Publish, "publish", &plan.project_id, &plan.document_id)?;
        let pi = self
            .data
            .publications
            .iter()
            .position(|p| p.publication_id == plan.publication_id)
            .ok_or_else(|| WfError::NotFound(plan.publication_id.clone()))?;
        let mut pubn = self.data.publications[pi].clone();
        let mut doc = self.get(&plan.document_id)?.clone();
        let now = chrono::Utc::now().to_rfc3339();
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "publish", &plan.project_id, &plan.document_id);
        let mut snapshot = None;
        match &outcome {
            Ok(page) => {
                pubn.status = PublicationStatus::Published;
                pubn.confluence_page_id = Some(page.id.clone());
                pubn.confluence_url = Some(page.url.clone());
                pubn.published_at = Some(now.clone());
                doc.status = DocStatus::Published;
                doc.publication_status = PublicationStatus::Published;
                doc.confluence_page_id = Some(page.id.clone());
                doc.base_remote_version = Some(page.version);
                // FR-019: publishing creates a new version.
                doc.version += 1;
                snapshot = Some(DocumentVersion {
                    document_id: doc.document_id.clone(),
                    version: doc.version,
                    status: DocStatus::Published,
                    fields: doc.fields.clone(),
                    storage_body: plan.body.clone(),
                    created_by: actor.user.clone(),
                    created_at: now,
                    note: format!("dipublikasikan ke halaman {}", page.id),
                });
                ev.confluence_page_id = Some(page.id.clone());
                ev.confluence_url = Some(page.url.clone());
            }
            Err(e) => {
                // The local document is untouched; only the publication status changes (FR-023).
                pubn.status = PublicationStatus::PublicationFailed;
                pubn.error = Some(e.to_string());
                doc.publication_status = PublicationStatus::PublicationFailed;
                ev.outcome = "failed".into();
                ev.error = Some(e.to_string());
            }
        }
        doc.updated_by = actor.user.clone();
        doc.updated_at = chrono::Utc::now().to_rfc3339();
        ev.template_version = Some(doc.template_version.clone());
        ev.publication_status = Some(format!("{:?}", pubn.status));
        ev.after = Some(json!({ "version": plan.version, "attempt": pubn.attempt }));
        self.log(&ev)?;
        if let Some(s) = snapshot {
            self.data.versions.push(s);
        }
        let di = self.data.documents.iter().position(|d| d.document_id == doc.document_id).unwrap_or_default();
        self.data.documents[di] = doc;
        self.data.publications[pi] = pubn.clone();
        Ok(pubn)
    }

    /// FR-022 `Publication Cancelled`: for a publication that is stuck or failed and should not be retried now.
    pub fn cancel_publication(&mut self, actor: &Actor, doc_id: &str) -> WfResult<QaDocument> {
        let mut doc = self.get(doc_id)?.clone();
        self.authorize(actor, Perm::Publish, "cancel_publication", &doc.project_id, doc_id)?;
        if !matches!(doc.publication_status, PublicationStatus::Publishing | PublicationStatus::PublicationFailed) {
            return Err(WfError::Invalid("tidak ada publikasi yang dapat dibatalkan".into()));
        }
        doc.publication_status = PublicationStatus::PublicationCancelled;
        let mut ev = AuditEvent::new(&actor.user, actor.role_label(), "cancel_publication", &doc.project_id, doc_id);
        ev.publication_status = Some("PublicationCancelled".into());
        self.log(&ev)?;
        for p in self.data.publications.iter_mut().filter(|p| p.document_id == doc_id && p.status == PublicationStatus::Publishing) {
            p.status = PublicationStatus::PublicationCancelled;
        }
        let i = self.data.documents.iter().position(|d| d.document_id == doc_id).unwrap_or_default();
        self.data.documents[i] = doc.clone();
        Ok(doc)
    }
}

/// The only place that talks to Confluence. Idempotent: a retry after a lost response finds its
/// own earlier write (same body) and reports success instead of writing or creating again.
pub async fn run_publish<P: Publisher>(p: &P, plan: &PublishPlan) -> Result<RemotePage, PubError> {
    // Screen Capture pages are filled by hand by QA: publish never writes them.
    if crate::services::draft_generator::is_screen_capture_page(&plan.title, "") {
        return Err(PubError::Api("Halaman Screen Capture diisi manual oleh QA; tidak dipublikasikan.".into()));
    }
    match (&plan.page_id, &plan.space_key) {
        (Some(id), _) => {
            let remote = p.get_page(id).await?;
            let base = plan.base_remote_version.ok_or_else(|| PubError::Api("versi dasar tidak diketahui".into()))?;
            if remote.version != base {
                if remote.body.trim() == plan.body.trim() {
                    return Ok(remote); // an earlier attempt did succeed
                }
                return Err(PubError::Conflict { remote_version: remote.version });
            }
            p.update_page(id, &plan.title, &plan.body, base).await
        }
        (None, Some(space)) => match p.find_by_title(space, &plan.title).await? {
            Some(existing) if existing.body.trim() == plan.body.trim() => Ok(existing),
            Some(_) => Err(PubError::Duplicate(plan.title.clone())),
            None => p.create_page(space, &plan.title, &plan.body).await,
        },
        (None, None) => Err(PubError::Api("tujuan Confluence kosong".into())),
    }
}

/// Real publisher. Own HTTP calls (not `ConfluenceClient::update_page`) because that method
/// silently re-fetches and retries on 409, which would overwrite someone else's edit; FR-023
/// wants the user to see the newer version first.
pub struct ConfluenceHttp {
    http: reqwest::Client,
    base: String,
}

impl ConfluenceHttp {
    pub fn new(c: &ConfluenceConfig) -> Self {
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(v) = auth_header(&c.auth_mode, &c.username, &c.token).and_then(|v| reqwest::header::HeaderValue::from_str(&v).ok()) {
            headers.insert(reqwest::header::AUTHORIZATION, v);
        }
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .default_headers(headers)
            .build()
            .unwrap_or_default();
        Self { http, base: normalize_url(&c.base_url) }
    }

    fn page(&self, v: &Value) -> Result<RemotePage, PubError> {
        let id = v["id"].as_str().ok_or_else(|| PubError::Api("respons tanpa id".into()))?.to_string();
        let url = match (v["_links"]["base"].as_str(), v["_links"]["webui"].as_str()) {
            (Some(b), Some(w)) => format!("{b}{w}"),
            _ => format!("{}/pages/viewpage.action?pageId={id}", self.base),
        };
        Ok(RemotePage {
            id,
            url,
            version: v["version"]["number"].as_u64().unwrap_or(0) as u32,
            body: v["body"]["storage"]["value"].as_str().unwrap_or_default().to_string(),
        })
    }

    async fn send(&self, rb: reqwest::RequestBuilder) -> Result<(u16, Value), PubError> {
        let resp = rb.send().await.map_err(|e| if e.is_timeout() { PubError::Timeout } else { PubError::Api(e.to_string()) })?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        let v = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
        match status {
            200..=299 => Ok((status, v)),
            401 | 403 => Err(PubError::PermissionDenied(format!("HTTP {status}"))),
            _ => Ok((status, v)),
        }
    }

    fn api_error(status: u16, v: &Value) -> PubError {
        PubError::Api(format!("HTTP {status}: {}", v["message"].as_str().unwrap_or("tanpa detail")))
    }
}

impl Publisher for ConfluenceHttp {
    async fn get_page(&self, id: &str) -> Result<RemotePage, PubError> {
        let url = format!("{}/rest/api/content/{}?expand=body.storage,version", self.base, urlencoding::encode(id));
        let (s, v) = self.send(self.http.get(url)).await?;
        if !(200..300).contains(&s) {
            return Err(Self::api_error(s, &v));
        }
        self.page(&v)
    }

    async fn update_page(&self, id: &str, title: &str, body: &str, base_version: u32) -> Result<RemotePage, PubError> {
        let url = format!("{}/rest/api/content/{}", self.base, urlencoding::encode(id));
        let payload = json!({ "type": "page", "title": title, "version": { "number": base_version + 1 },
            "body": { "storage": { "value": body, "representation": "storage" } } });
        let (s, v) = self.send(self.http.put(url).json(&payload)).await?;
        match s {
            200..=299 => self.page(&v),
            409 => Err(PubError::Conflict { remote_version: self.get_page(id).await.map(|p| p.version).unwrap_or(0) }),
            _ => Err(Self::api_error(s, &v)),
        }
    }

    async fn find_by_title(&self, space: &str, title: &str) -> Result<Option<RemotePage>, PubError> {
        let url = format!(
            "{}/rest/api/content?spaceKey={}&title={}&expand=body.storage,version",
            self.base,
            urlencoding::encode(space),
            urlencoding::encode(title)
        );
        let (s, v) = self.send(self.http.get(url)).await?;
        if !(200..300).contains(&s) {
            return Err(Self::api_error(s, &v));
        }
        v["results"].as_array().and_then(|a| a.first()).map(|p| self.page(p)).transpose()
    }

    async fn create_page(&self, space: &str, title: &str, body: &str) -> Result<RemotePage, PubError> {
        let payload = json!({ "type": "page", "title": title, "space": { "key": space },
            "body": { "storage": { "value": body, "representation": "storage" } } });
        let (s, v) = self.send(self.http.post(format!("{}/rest/api/content", self.base)).json(&payload)).await?;
        if !(200..300).contains(&s) {
            return Err(Self::api_error(s, &v));
        }
        self.page(&v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::qa_approval::{Role, Transition};
    use crate::services::qa_audit::MemAudit;
    use crate::services::qa_store::fixtures::*;
    use crate::services::qa_store::Decision;
    use std::cell::RefCell;

    /// In-memory Confluence. Never touches a network or a real page.
    struct Mock {
        page: RefCell<Option<RemotePage>>,
        fail_next_update: RefCell<Option<PubError>>,
        writes: RefCell<u32>,
    }

    impl Mock {
        fn with_page(version: u32, body: &str) -> Self {
            let page = RemotePage { id: "100".into(), url: "https://c.example/100".into(), version, body: body.into() };
            Self { page: RefCell::new(Some(page)), fail_next_update: RefCell::new(None), writes: RefCell::new(0) }
        }
    }

    impl Publisher for Mock {
        async fn get_page(&self, _id: &str) -> Result<RemotePage, PubError> {
            self.page.borrow().clone().ok_or(PubError::Api("404".into()))
        }
        async fn update_page(&self, _id: &str, _t: &str, body: &str, base: u32) -> Result<RemotePage, PubError> {
            if let Some(e) = self.fail_next_update.borrow_mut().take() {
                return Err(e);
            }
            let mut g = self.page.borrow_mut();
            let p = g.as_mut().unwrap();
            if p.version != base {
                return Err(PubError::Conflict { remote_version: p.version });
            }
            p.version += 1;
            p.body = body.into();
            *self.writes.borrow_mut() += 1;
            Ok(p.clone())
        }
        async fn find_by_title(&self, _s: &str, _t: &str) -> Result<Option<RemotePage>, PubError> {
            Ok(self.page.borrow().clone())
        }
        async fn create_page(&self, _s: &str, _t: &str, body: &str) -> Result<RemotePage, PubError> {
            *self.writes.borrow_mut() += 1;
            let p = RemotePage { id: "200".into(), url: "https://c.example/200".into(), version: 1, body: body.into() };
            *self.page.borrow_mut() = Some(p.clone());
            Ok(p)
        }
    }

    fn ready(wf: &mut Wf, id: &str) {
        approved(wf, id);
        wf.transition(&actor("lead", Role::QaLead), id, Transition::ConfirmForPublication, "").unwrap();
    }

    fn start(wf: &mut Wf, id: &str) -> PublishPlan {
        wf.begin_publish(&actor("lead", Role::QaLead), id).unwrap()

    }

    #[tokio::test]
    async fn a_screen_capture_page_is_never_written_and_stays_byte_identical() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        ready(&mut wf, "D1");
        let mut plan = start(&mut wf, "D1");
        let original = "<p>Screen capture evidence</p><ac:image><ri:attachment ri:filename=\"a.png\" /></ac:image>";
        for title in ["02-02. CCPIABKKA Screen Capture UAT", "01-01. X - Scenario Detail & Screen Capture SIT", "03-03. X - SCREEN CAPTURE Deployment Test"] {
            plan.title = title.into();
            let mock = Mock::with_page(4, original);
            assert!(run_publish(&mock, &plan).await.is_err(), "{title}");
            let page = mock.page.borrow().clone().unwrap();
            assert_eq!((*mock.writes.borrow(), page.version, page.body.as_str()), (0, 4, original), "{title}");
        }
    }

    #[tokio::test]
    async fn publishes_only_after_approval_and_records_page_id_and_url() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, draft("D1")).unwrap();
        // Nothing is published by generate, and an unapproved document is refused (even for a lead).
        assert!(matches!(wf.begin_publish(&lead, "D1"), Err(WfError::Blocked(_))));
        assert!(matches!(wf.begin_publish(&eng, "D1"), Err(WfError::Denied(_))));
        ready(&mut wf, "D2");
        let plan = start(&mut wf, "D2");
        let mock = Mock::with_page(5, "<old/>");
        let page = run_publish(&mock, &plan).await.unwrap();
        let p = wf.finish_publish(&lead, &plan, Ok(page)).unwrap();
        assert_eq!((p.status, p.confluence_page_id.as_deref(), p.confluence_url.as_deref()), (PublicationStatus::Published, Some("100"), Some("https://c.example/100")));
        let d = wf.get("D2").unwrap();
        assert_eq!((d.status, d.publication_status, d.base_remote_version), (DocStatus::Published, PublicationStatus::Published, Some(6)));
        assert!(mock.page.borrow().as_ref().unwrap().body.contains("Risiko dari BRD"));
        // Publishing again is refused (already Published); nothing more is sent.
        assert!(matches!(wf.begin_publish(&lead, "D2"), Err(WfError::Blocked(_))));
    }

    #[tokio::test]
    async fn unapproved_or_unconfirmed_content_never_reaches_confluence() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let (eng, lead) = (actor("eng", Role::QaEngineer), actor("lead", Role::QaLead));
        wf.register_draft(&eng, draft("D1")).unwrap();
        wf.decide_field(&eng, "D1", "risk-1", Decision::Accept).unwrap(); // still Suggested
        wf.record_review(&eng, "D1", vec![]).unwrap();
        wf.transition(&eng, "D1", Transition::SubmitForReview, "").unwrap();
        assert!(wf.transition(&lead, "D1", Transition::Approve, "").is_err());
        // Force the status the way a tampered file could; publish still refuses.
        wf.data.documents[0].status = DocStatus::ApprovedForPublication;
        let Err(WfError::Blocked(w)) = wf.begin_publish(&lead, "D1") else { panic!("must block") };
        assert!(w.iter().any(|m| m.contains("Suggested")), "{w:?}");
        assert!(wf.data.publications.is_empty());
    }

    #[tokio::test]
    async fn failure_keeps_draft_reports_error_and_retry_succeeds_without_duplicate() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let lead = actor("lead", Role::QaLead);
        ready(&mut wf, "D1");
        let mock = Mock::with_page(5, "<old/>");
        *mock.fail_next_update.borrow_mut() = Some(PubError::Timeout);
        let plan = start(&mut wf, "D1");
        let err = run_publish(&mock, &plan).await.unwrap_err();
        let p = wf.finish_publish(&lead, &plan, Err(err)).unwrap();
        assert_eq!(p.status, PublicationStatus::PublicationFailed);
        assert!(p.error.as_deref().unwrap().contains("timeout"));
        let d = wf.get("D1").unwrap().clone();
        assert_eq!((d.status, d.publication_status), (DocStatus::ApprovedForPublication, PublicationStatus::PublicationFailed));
        assert!(!d.fields.is_empty() && wf.version_body("D1", d.version).is_some());
        // Retry.
        let plan2 = start(&mut wf, "D1");
        let page = run_publish(&mock, &plan2).await.unwrap();
        let p2 = wf.finish_publish(&lead, &plan2, Ok(page)).unwrap();
        assert_eq!((p2.status, p2.attempt), (PublicationStatus::Published, 2));
        assert_eq!(*mock.writes.borrow(), 1);
        // Publishing the same version again changes nothing.
        let again = wf.get("D1").unwrap().status;
        assert_eq!(again, DocStatus::Published);
        let failed_ev = audit.events.iter().find(|e| e.action == "publish" && e.outcome == "failed").unwrap();
        assert!(failed_ev.error.as_deref().unwrap().contains("timeout"));
    }

    #[tokio::test]
    async fn lost_response_retry_is_idempotent_and_conflict_asks_for_review() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        let lead = actor("lead", Role::QaLead);
        ready(&mut wf, "D1");
        let plan = start(&mut wf, "D1");
        // The write went through but the response was lost.
        let mock = Mock::with_page(5, "<old/>");
        mock.update_page("100", "t", &plan.body, 5).await.unwrap();
        wf.finish_publish(&lead, &plan, Err(PubError::Timeout)).unwrap();
        let plan2 = start(&mut wf, "D1");
        let page = run_publish(&mock, &plan2).await.unwrap();
        assert_eq!(*mock.writes.borrow(), 1, "no second write");
        wf.finish_publish(&lead, &plan2, Ok(page)).unwrap();

        // Someone else edited the page: conflict, no write, document goes back for review.
        ready(&mut wf, "D3");
        let plan3 = start(&mut wf, "D3");
        let other = Mock::with_page(9, "<edited by someone else/>");
        let e = run_publish(&other, &plan3).await.unwrap_err();
        assert_eq!(e, PubError::Conflict { remote_version: 9 });
        assert_eq!(*other.writes.borrow(), 0);
        let p = wf.finish_publish(&lead, &plan3, Err(e)).unwrap();
        assert!(p.error.as_deref().unwrap().contains("versi 9"));
        let d = wf.rebase_on_remote(&actor("eng", Role::QaEngineer), "D3", 9).unwrap();
        assert_eq!((d.status, d.base_remote_version), (DocStatus::Draft, Some(9)));
        assert!(matches!(wf.begin_publish(&lead, "D3"), Err(WfError::Blocked(_))));
    }

    #[tokio::test]
    async fn create_mode_refuses_a_duplicate_title_but_accepts_its_own_earlier_page() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        ready(&mut wf, "D1");
        let mut plan = start(&mut wf, "D1");
        plan.page_id = None;
        plan.space_key = Some("CDA".into());
        let stranger = Mock::with_page(1, "<someone elses page/>");
        assert!(matches!(run_publish(&stranger, &plan).await, Err(PubError::Duplicate(_))));
        assert_eq!(*stranger.writes.borrow(), 0);
        let empty = Mock { page: RefCell::new(None), fail_next_update: RefCell::new(None), writes: RefCell::new(0) };
        let first = run_publish(&empty, &plan).await.unwrap();
        let second = run_publish(&empty, &plan).await.unwrap();
        assert_eq!((first.id, second.id, *empty.writes.borrow()), ("200".into(), "200".into(), 1));
    }

    #[test]
    fn cancel_marks_publication_cancelled() {
        let (mut data, mut audit) = (WorkflowData::default(), MemAudit::default());
        let mut wf = Wf::new(&mut data, &mut audit);
        ready(&mut wf, "D1");
        let lead = actor("lead", Role::QaLead);
        assert!(wf.cancel_publication(&lead, "D1").is_err());
        start(&mut wf, "D1");
        let d = wf.cancel_publication(&lead, "D1").unwrap();
        assert_eq!(d.publication_status, PublicationStatus::PublicationCancelled);
        assert!(audit.events.iter().any(|e| e.action == "cancel_publication"));
    }
}
