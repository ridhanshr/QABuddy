//! Create UQA Ticket (menu "Create Documentation Template").
//!
//! Membuat tiket UQA (issue type UAT) di Jira project UAT QA Activity 2026
//! memakai PAT milik user yang login, lalu menyimpannya ke `uqa_project`.
//! Role dicek di backend (Technical Writer / Admin) berdasarkan tabel `users`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use tauri::State;

use super::load_config;
use crate::AppState;

// ── Konfigurasi (BR-04, BR-05) — ganti di sini untuk tahun berikutnya ───────
const UQA_PROJECT_KEY: &str = "UQA26";
const UQA_ISSUE_TYPE: &str = "UAT";
const UQA_DEFAULT_PRIORITY: &str = "Medium Effort - Medium Value";

const ALLOWED_ROLES: &[&str] = &["Technical Writer", "Admin"];

const FIELD_PROJECT_SIZE: &str = "Project Size";
const FIELD_QA_TEAM: &str = "QA Team";
const FIELD_DEV_TEAM: &str = "DEV Team";
const FIELD_PRODUCT_TESTER: &str = "Product Tester";

// ── DTO ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UqaFormMetadata {
    pub project_key: String,
    pub issue_type: String,
    pub project_sizes: Vec<String>,
    /// Kosong bila Dev Team bertipe label/teks bebas — form menampilkan input teks.
    pub dev_teams: Vec<String>,
    /// Field wajib di layar create UAT yang tidak ada di form (asumsi #4 BRD).
    pub unhandled_required_fields: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JiraUserOption {
    pub name: String,
    pub display_name: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UqaUserRef {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CreateUqaTicketInput {
    pub jira_key_project: String,
    pub project_title: String,
    pub project_size: String,
    pub qa_team: String,
    pub qa_sub_team: String,
    pub dev_team: String,
    pub assignee: UqaUserRef,
    pub product_testers: Vec<UqaUserRef>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExistingUqaTicket {
    pub key: String,
    pub summary: String,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CreateUqaTicketResult {
    /// "created" | "duplicate"
    pub status: String,
    pub issue_key: Option<String>,
    pub issue_url: Option<String>,
    pub summary: String,
    pub existing: Vec<ExistingUqaTicket>,
    pub db_saved: bool,
    pub db_error: Option<String>,
}

// ── Helper murni (BR-01, BR-02) ─────────────────────────────────────────────

/// `QA_QCM` → `QCM`; nilai tanpa awalan `QA_` dipakai apa adanya.
fn qa_code(qa_team: &str) -> String {
    let t = qa_team.trim();
    t.strip_prefix("QA_").unwrap_or(t).to_string()
}

fn build_summary(qa_team: &str, key: &str, title: &str) -> String {
    format!("{} - {} - {}", qa_code(qa_team), key, title)
}

fn validate(input: &CreateUqaTicketInput) -> Result<(String, String, String), String> {
    let key = input.jira_key_project.trim().to_uppercase();
    let title = input.project_title.trim().to_string();
    if key.is_empty() {
        return Err("Jira Key Project wajib diisi.".into());
    }
    if key.len() > 30 || !key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
        return Err("Jira Key Project hanya boleh berisi huruf kapital dan angka tanpa spasi (maks. 30 karakter).".into());
    }
    if title.is_empty() {
        return Err("Judul Project wajib diisi.".into());
    }
    if title.chars().count() > 200 {
        return Err("Judul Project maksimal 200 karakter.".into());
    }
    if input.project_size.trim().is_empty() {
        return Err("Project Size wajib diisi.".into());
    }
    if input.qa_team.trim().is_empty() || input.qa_sub_team.trim().is_empty() {
        return Err("QA Team (induk dan anak) wajib diisi.".into());
    }
    if input.qa_team.trim().contains(char::is_whitespace) || input.qa_sub_team.trim().contains(char::is_whitespace) {
        return Err("QA Team dan QA Sub Team tidak boleh mengandung spasi (gunakan underscore).".into());
    }
    if input.dev_team.trim().is_empty() {
        return Err("Dev Team wajib diisi.".into());
    }
    if input.assignee.name.trim().is_empty() {
        return Err("Assignee wajib diisi.".into());
    }
    if input.product_testers.is_empty() {
        return Err("Product Tester wajib diisi (minimal 1).".into());
    }
    let mut seen = std::collections::HashSet::new();
    for t in &input.product_testers {
        if !seen.insert(t.name.to_lowercase()) {
            return Err(format!("Product Tester duplikat: {}.", t.name));
        }
    }
    let summary = build_summary(&input.qa_team, &key, &title);
    let len = summary.chars().count();
    if len > 255 {
        return Err(format!("Judul terlalu panjang. Kurangi {} karakter.", len - 255));
    }
    Ok((key, title, summary))
}

/// Terjemahkan error mentah ServiceError ("API error: HTTP 400 ...: {json}") ke pesan BRD §11.
fn friendly_jira_error(raw: &str) -> String {
    if raw.contains("HTTP 401") {
        return "Token Jira tidak valid atau kedaluwarsa. Perbarui token di Pengaturan.".into();
    }
    if raw.contains("HTTP 403") {
        return "Akun Anda tidak memiliki izin membuat tiket di project UAT QA Activity 2026.".into();
    }
    if raw.contains("HTTP 400") {
        if let Some(start) = raw.find('{') {
            if let Ok(v) = serde_json::from_str::<Value>(&raw[start..]) {
                let mut parts: Vec<String> = Vec::new();
                if let Some(errs) = v["errors"].as_object() {
                    for (field, msg) in errs {
                        parts.push(format!("{}: {}", field, msg.as_str().unwrap_or("")));
                    }
                }
                if let Some(msgs) = v["errorMessages"].as_array() {
                    parts.extend(msgs.iter().filter_map(|m| m.as_str().map(String::from)));
                }
                if !parts.is_empty() {
                    return format!("Jira menolak request — {}", parts.join("; "));
                }
            }
        }
        return format!("Jira menolak request: {raw}");
    }
    if is_network_error(raw) {
        return "Tidak dapat terhubung ke Jira. Periksa koneksi lalu coba lagi.".into();
    }
    raw.to_string()
}

fn is_network_error(raw: &str) -> bool {
    let l = raw.to_lowercase();
    l.starts_with("http error") || l.contains("timed out") || l.contains("timeout") || l.contains("error sending request")
}

// ── Role check (backend) ────────────────────────────────────────────────────

async fn assert_role(state: &State<'_, AppState>, pn: &str) -> Result<(), String> {
    let pool = {
        let guard = state.db_pool.lock().await;
        match guard.as_ref() {
            Some(p) => p.clone(),
            None => return Err("Database belum terhubung. Coba beberapa saat lagi.".into()),
        }
    };
    let row = sqlx::query("SELECT role FROM users WHERE pn = ?")
        .bind(pn.trim())
        .fetch_optional(&pool)
        .await
        .map_err(|e| format!("Gagal memeriksa role: {e}"))?;
    let role: String = row
        .and_then(|r| r.try_get::<String, _>("role").ok())
        .unwrap_or_default();
    if ALLOWED_ROLES.iter().any(|r| *r == role) {
        Ok(())
    } else {
        Err("Anda tidak memiliki akses ke fitur Create UQA Ticket (khusus Technical Writer dan Admin).".into())
    }
}

// ── Metadata ────────────────────────────────────────────────────────────────

fn allowed_values(field: &Value) -> Vec<Value> {
    field["allowedValues"].as_array().cloned().unwrap_or_default()
}

fn value_of(v: &Value) -> Option<String> {
    v["value"].as_str().or_else(|| v["name"].as_str()).map(String::from)
}

/// Ambil daftar field layar create (createmeta) untuk UQA26 / UAT.
/// ID field dicocokkan dari NAMA di createmeta — bukan dari `/field` — supaya
/// field bernama ganda di Jira tidak salah pilih.
async fn fetch_create_fields(
    client: &crate::services::jira::client::JiraClient,
) -> Result<Vec<Value>, String> {
    let types: Value = client
        .api
        .get_json(&format!("/issue/createmeta/{UQA_PROJECT_KEY}/issuetypes"), &[])
        .await
        .map_err(|e| friendly_jira_error(&e.to_string()))?;
    let type_list = types["values"].as_array().or_else(|| types.as_array()).cloned().unwrap_or_default();
    let type_id = type_list
        .iter()
        .find(|t| t["name"].as_str() == Some(UQA_ISSUE_TYPE))
        .and_then(|t| t["id"].as_str())
        .ok_or_else(|| format!("Issue type {UQA_ISSUE_TYPE} tidak ditemukan di project {UQA_PROJECT_KEY}."))?
        .to_string();
    let meta: Value = client
        .api
        .get_json(
            &format!("/issue/createmeta/{UQA_PROJECT_KEY}/issuetypes/{type_id}"),
            &[("maxResults", "200".to_string())],
        )
        .await
        .map_err(|e| friendly_jira_error(&e.to_string()))?;
    Ok(meta["values"].as_array().cloned().unwrap_or_default())
}

/// Cari field di createmeta berdasarkan nama (case-insensitive). Bila ada nama
/// ganda, utamakan yang punya `allowedValues`.
fn find_field<'a>(fields: &'a [Value], name: &str) -> Result<&'a Value, String> {
    let matches: Vec<&Value> = fields
        .iter()
        .filter(|f| f["name"].as_str().map(|n| n.trim().eq_ignore_ascii_case(name)).unwrap_or(false))
        .collect();
    matches
        .iter()
        .find(|f| f["allowedValues"].as_array().map(|a| !a.is_empty()).unwrap_or(false))
        .or_else(|| matches.first())
        .copied()
        .ok_or_else(|| {
            let available: Vec<&str> = fields.iter().filter_map(|f| f["name"].as_str()).collect();
            format!(
                "Field \"{name}\" tidak ada di layar create {UQA_ISSUE_TYPE} project {UQA_PROJECT_KEY}. Field yang tersedia: {}.",
                available.join(", ")
            )
        })
}

fn is_labels(f: &Value) -> bool {
    f["schema"]["custom"].as_str().map(|c| c.ends_with(":labels")).unwrap_or(false)
        || f["schema"]["type"].as_str() == Some("array") && f["schema"]["items"].as_str() == Some("string")
}

fn describe(f: &Value) -> String {
    format!(
        "fieldId={}, tipe={}",
        f["fieldId"].as_str().unwrap_or("?"),
        f["schema"]["custom"].as_str().or_else(|| f["schema"]["type"].as_str()).unwrap_or("?")
    )
}

#[tauri::command]
pub async fn get_uqa_form_metadata(state: State<'_, AppState>, pn: String) -> Result<UqaFormMetadata, String> {
    assert_role(&state, &pn).await?;
    let config = load_config(state.clone()).await?;
    let client = state.jira_service.lock().await.client(&config.jira).map_err(|e| e.to_string())?;

    let meta_fields = fetch_create_fields(&client).await?;
    let size_f = find_field(&meta_fields, FIELD_PROJECT_SIZE)?;
    let qa_f = find_field(&meta_fields, FIELD_QA_TEAM)?;
    let dev_f = find_field(&meta_fields, FIELD_DEV_TEAM)?;
    let tester_f = find_field(&meta_fields, FIELD_PRODUCT_TESTER)?;

    let project_sizes: Vec<String> = allowed_values(size_f).iter().filter_map(value_of).collect();
    let dev_teams: Vec<String> = allowed_values(dev_f).iter().filter_map(value_of).collect();
    if project_sizes.is_empty() {
        return Err(format!(
            "Jira tidak mengirim opsi untuk field \"{FIELD_PROJECT_SIZE}\" di createmeta ({}).",
            describe(size_f)
        ));
    }

    // Field wajib lain yang tidak dicakup form
    let handled: Vec<&str> = vec![
        "project", "issuetype", "summary", "priority", "description", "assignee", "reporter",
        size_f["fieldId"].as_str().unwrap_or(""),
        qa_f["fieldId"].as_str().unwrap_or(""),
        dev_f["fieldId"].as_str().unwrap_or(""),
        tester_f["fieldId"].as_str().unwrap_or(""),
    ];
    let unhandled_required_fields = meta_fields
        .iter()
        .filter(|f| f["required"].as_bool().unwrap_or(false))
        .filter(|f| f["hasDefaultValue"].as_bool() != Some(true))
        .filter(|f| !handled.contains(&f["fieldId"].as_str().unwrap_or("")))
        .filter_map(|f| f["name"].as_str().map(String::from))
        .collect();

    Ok(UqaFormMetadata {
        project_key: UQA_PROJECT_KEY.into(),
        issue_type: UQA_ISSUE_TYPE.into(),
        project_sizes,
        dev_teams,
        unhandled_required_fields,
    })
}

#[tauri::command]
pub async fn search_jira_users(state: State<'_, AppState>, pn: String, query: String) -> Result<Vec<JiraUserOption>, String> {
    assert_role(&state, &pn).await?;
    let q = query.trim().to_string();
    if q.chars().count() < 3 {
        return Ok(vec![]);
    }
    let config = load_config(state.clone()).await?;
    let client = state.jira_service.lock().await.client(&config.jira).map_err(|e| e.to_string())?;
    let v: Value = client
        .api
        .get_json("/user/search", &[("username", q), ("maxResults", "20".to_string())])
        .await
        .map_err(|e| friendly_jira_error(&e.to_string()))?;
    Ok(v.as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|u| u["active"].as_bool().unwrap_or(true))
        .filter_map(|u| {
            let name = u["name"].as_str()?.to_string();
            let display_name = u["displayName"].as_str().unwrap_or(&name).to_string();
            Some(JiraUserOption { name, display_name })
        })
        .collect())
}

// ── Duplikat & DB ───────────────────────────────────────────────────────────

fn summary_has_key(summary: &str, key: &str) -> bool {
    summary.contains(&format!(" - {key} - "))
}

async fn find_existing(
    state: &State<'_, AppState>,
    client: &crate::services::jira::client::JiraClient,
    key: &str,
) -> Vec<ExistingUqaTicket> {
    let mut found: Vec<ExistingUqaTicket> = Vec::new();

    // 1) Jira (sumber kebenaran)
    let jql = format!(
        "project = {UQA_PROJECT_KEY} AND issuetype = {UQA_ISSUE_TYPE} AND summary ~ \"\\\"{key}\\\"\""
    );
    if let Ok(issues) = client.search_issues(&jql, 50, "summary").await {
        for i in issues {
            let summary = i["fields"]["summary"].as_str().unwrap_or("").to_string();
            if summary_has_key(&summary, key) {
                if let Some(k) = i["key"].as_str() {
                    found.push(ExistingUqaTicket { key: k.to_string(), summary });
                }
            }
        }
    }

    // 2) Database QA Buddy
    let pool = state.db_pool.lock().await.as_ref().cloned();
    if let Some(pool) = pool {
        let like = format!("% - {key} - %");
        if let Ok(rows) = sqlx::query("SELECT uqa_key, project_name FROM uqa_project WHERE project_name LIKE ? AND is_deleted = 0")
            .bind(like)
            .fetch_all(&pool)
            .await
        {
            for r in rows {
                let k: String = r.try_get("uqa_key").unwrap_or_default();
                let s: String = r.try_get("project_name").unwrap_or_default();
                if !k.is_empty() && !found.iter().any(|f| f.key == k) {
                    found.push(ExistingUqaTicket { key: k, summary: s });
                }
            }
        }
    }
    found
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SaveUqaTicketInput {
    pub issue_key: String,
    pub summary: String,
    pub assignee: String,
    pub product_tester: String,
    pub status: String,
}

async fn save_to_db(state: &State<'_, AppState>, t: &SaveUqaTicketInput) -> Result<(), String> {
    let pool = {
        let guard = state.db_pool.lock().await;
        match guard.as_ref() {
            Some(p) => p.clone(),
            None => return Err("Database belum terhubung.".into()),
        }
    };
    sqlx::query(
        r#"
        INSERT INTO uqa_project (uqa_key, project_name, assignee, product_tester, status, last_sync)
        VALUES (?, ?, ?, ?, ?, NOW())
        ON DUPLICATE KEY UPDATE
            project_name   = VALUES(project_name),
            assignee       = VALUES(assignee),
            product_tester = VALUES(product_tester),
            status         = VALUES(status),
            is_deleted     = 0,
            last_sync      = NOW()
        "#,
    )
    .bind(&t.issue_key)
    .bind(&t.summary)
    .bind(&t.assignee)
    .bind(&t.product_tester)
    .bind(&t.status)
    .execute(&pool)
    .await
    .map_err(|e| format!("Gagal menyimpan uqa_project {}: {e}", t.issue_key))?;
    Ok(())
}

/// Dipakai tombol "Simpan ulang" (AF-04) bila insert awal ke DB gagal.
#[tauri::command]
pub async fn save_uqa_ticket_to_db(state: State<'_, AppState>, pn: String, ticket: SaveUqaTicketInput) -> Result<(), String> {
    assert_role(&state, &pn).await?;
    save_to_db(&state, &ticket).await
}

// ── Create ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn create_uqa_ticket(
    state: State<'_, AppState>,
    pn: String,
    input: CreateUqaTicketInput,
    confirmed: bool,
) -> Result<CreateUqaTicketResult, String> {
    assert_role(&state, &pn).await?;
    let (key, _title, summary) = validate(&input)?;

    let config = load_config(state.clone()).await?;
    let client = state.jira_service.lock().await.client(&config.jira).map_err(|e| e.to_string())?;

    // BR-08: cek duplikasi
    if !confirmed {
        let existing = find_existing(&state, &client, &key).await;
        if !existing.is_empty() {
            return Ok(CreateUqaTicketResult {
                status: "duplicate".into(),
                summary,
                existing,
                ..Default::default()
            });
        }
    }

    // Lookup ID custom field dari createmeta (tidak di-hardcode)
    let meta_fields = fetch_create_fields(&client).await?;
    let fid = |name: &str| -> Result<String, String> {
        find_field(&meta_fields, name).map(|f| f["fieldId"].as_str().unwrap_or("").to_string())
    };

    let mut f = json!({
        "project": { "key": UQA_PROJECT_KEY },
        "issuetype": { "name": UQA_ISSUE_TYPE },
        "summary": summary,
        "priority": { "name": UQA_DEFAULT_PRIORITY },
        "description": "",
        "assignee": { "name": input.assignee.name.trim() },
    });
    f[fid(FIELD_PROJECT_SIZE)?] = json!({ "value": input.project_size.trim() });
    // QA Team bertipe Labels: isian bebas pengguna, dikirim sebagai array label.
    let qa_f = find_field(&meta_fields, FIELD_QA_TEAM)?;
    let qa_team = input.qa_team.trim();
    let qa_sub = input.qa_sub_team.trim();
    f[qa_f["fieldId"].as_str().unwrap_or("")] = if is_labels(qa_f) {
        json!([qa_team, qa_sub])
    } else {
        json!({ "value": qa_team, "child": { "value": qa_sub } })
    };
    let dev_f = find_field(&meta_fields, FIELD_DEV_TEAM)?;
    let dev_team = input.dev_team.trim();
    f[dev_f["fieldId"].as_str().unwrap_or("")] = if is_labels(dev_f) {
        json!([dev_team])
    } else {
        json!({ "value": dev_team })
    };
    f[fid(FIELD_PRODUCT_TESTER)?] = Value::Array(
        input.product_testers.iter().map(|u| json!({ "name": u.name.trim() })).collect(),
    );

    let issue_key = match client.api.post_json("/issue", &json!({ "fields": f })).await {
        Ok(resp) => resp["key"].as_str().unwrap_or("").to_string(),
        Err(e) => {
            let raw = e.to_string();
            // AF-06: setelah error jaringan, cek apakah tiket sempat terbentuk.
            if is_network_error(&raw) {
                let jql = format!(
                    "project = {UQA_PROJECT_KEY} AND issuetype = {UQA_ISSUE_TYPE} AND reporter = currentUser() AND created >= -10m ORDER BY created DESC"
                );
                if let Ok(issues) = client.search_issues(&jql, 10, "summary").await {
                    if let Some(hit) = issues.iter().find(|i| i["fields"]["summary"].as_str() == Some(summary.as_str())) {
                        let k = hit["key"].as_str().unwrap_or("").to_string();
                        if !k.is_empty() {
                            return finish_created(&state, &client, k, summary, &input).await;
                        }
                    }
                }
            }
            return Err(friendly_jira_error(&raw));
        }
    };
    if issue_key.is_empty() {
        return Err("Jira tidak mengembalikan issue key.".into());
    }
    finish_created(&state, &client, issue_key, summary, &input).await
}

async fn finish_created(
    state: &State<'_, AppState>,
    client: &crate::services::jira::client::JiraClient,
    issue_key: String,
    summary: String,
    input: &CreateUqaTicketInput,
) -> Result<CreateUqaTicketResult, String> {
    // Status awal dari Jira (best-effort)
    let status = client
        .api
        .get_json(&format!("/issue/{issue_key}"), &[("fields", "status".to_string())])
        .await
        .ok()
        .and_then(|v| v["fields"]["status"]["name"].as_str().map(String::from))
        .unwrap_or_default();

    let name_of = |u: &UqaUserRef| if u.display_name.is_empty() { u.name.clone() } else { u.display_name.clone() };
    let record = SaveUqaTicketInput {
        issue_key: issue_key.clone(),
        summary: summary.clone(),
        assignee: name_of(&input.assignee),
        product_tester: input.product_testers.iter().map(name_of).collect::<Vec<_>>().join(", "),
        status,
    };
    // AF-04: kegagalan DB tidak boleh membuat tiket Jira dibuat ulang.
    let (db_saved, db_error) = match save_to_db(state, &record).await {
        Ok(()) => (true, None),
        Err(e) => (false, Some(e)),
    };

    Ok(CreateUqaTicketResult {
        status: "created".into(),
        issue_url: Some(client.issue_url(&issue_key)),
        issue_key: Some(issue_key),
        summary,
        existing: vec![],
        db_saved,
        db_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_follows_brd_example() {
        assert_eq!(
            build_summary("QA_QCM", "CCEICKBDPD", "Enhancement Inquiry CIF ke BRInet"),
            "QCM - CCEICKBDPD - Enhancement Inquiry CIF ke BRInet"
        );
        assert_eq!(qa_code("QCM"), "QCM");
    }

    #[test]
    fn duplicate_match_is_exact_on_key() {
        assert!(summary_has_key("QCM - ABC - Judul", "ABC"));
        assert!(!summary_has_key("QCM - ABCD - Judul", "ABC"));
    }
}
