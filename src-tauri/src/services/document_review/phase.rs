//! Review checks for the User Acceptance Test (UAT) and Deployment Test (DT) page trees.
//!
//! Same shape as `validate_sit`: every check becomes one weighted finding via `add_weighted`.
//! Everything here is a pure function of the page content (no Jira/Confluence calls), so it can
//! be tested against stored fixtures.
//!
//! shortcut: fields are located by scanning the normalized page text in template order, not by
//! walking the table structure. Upgrade to a structural parser if the templates start reordering
//! rows.

use regex::Regex;

use super::{
    add_weighted, dedupe_tables, extract_jira_keys, is_test_garansi_page, normalize, parse_html_tables, strip_html,
    PageData, Score,
};
use crate::models::app_config::AppConfig;
use crate::models::document_review::ReviewSummary;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Uat,
    Dt,
}

impl Phase {
    pub(super) fn code(self) -> &'static str {
        match self {
            Phase::Uat => "UAT",
            Phase::Dt => "DT",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Phase::Uat => "uat",
            Phase::Dt => "dt",
        }
    }

    fn summary_heading(self) -> &'static str {
        match self {
            Phase::Uat => "summary of user acceptance test",
            Phase::Dt => "summary of deployment test",
        }
    }
}

const STRUCTURE_WEIGHT: u32 = 10;
const FIELDS_WEIGHT: u32 = 20;
const TABLES_WEIGHT: u32 = 10;
const TEMPLATE_DATA_WEIGHT: u32 = 10;
const JIRA_WEIGHT: u32 = 10;
const CHILD_EXISTS_WEIGHT: u32 = 5;
const CHILD_CONTENT_WEIGHT: u32 = 5;
const APPROVAL_WEIGHT: u32 = 10;

/// Example data that ships in the official templates. If it is still on a page the author did not
/// replace it. Normalized form (see `normalize`).
const TEMPLATE_MARKERS: &[&str] = &[
    "opcermsmc",
    "brilook",
    "nseasknbf",
    "kode jira",
    "isi dengan link confluence",
    "isi dengan test data",
    "data nasabah nds edm",
    "nama fungsi mmyy",
    "inquiry card",
    "tarik tunai",
    "link jira xray",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChildKind {
    Summary,
    ScreenCapture,
    Dep,
    ItControl,
    Sop,
}

impl ChildKind {
    fn label(self, phase: Phase) -> &'static str {
        match (self, phase) {
            (ChildKind::Summary, Phase::Uat) => "BAA & UAT Summary",
            (ChildKind::Summary, Phase::Dt) => "BADT & DT Summary",
            (ChildKind::ScreenCapture, Phase::Uat) => "Screen Capture UAT",
            (ChildKind::ScreenCapture, Phase::Dt) => "Screen Capture Deployment Test",
            (ChildKind::Dep, _) => "DEP",
            (ChildKind::ItControl, _) => "IT Control Checklist",
            (ChildKind::Sop, _) => "SOP Deployment, Maintenance, Monitoring and Troubleshooting",
        }
    }

    fn matches(self, phase: Phase, title: &str) -> bool {
        let t = normalize(title);
        match (self, phase) {
            (ChildKind::Summary, Phase::Uat) => t.contains("uat summary"),
            (ChildKind::Summary, Phase::Dt) => t.contains("dt summary"),
            (ChildKind::ScreenCapture, _) => t.contains("screen capture"),
            (ChildKind::Dep, _) => t.split_whitespace().any(|w| w == "dep"),
            (ChildKind::ItControl, _) => t.contains("it control checklist"),
            (ChildKind::Sop, _) => t.contains("sop deployment"),
        }
    }

    /// Children the official template has under each phase page. Pilot Test is deliberately absent.
    fn expected(phase: Phase) -> &'static [ChildKind] {
        match phase {
            Phase::Uat => &[
                ChildKind::Summary,
                ChildKind::ScreenCapture,
                ChildKind::Dep,
                ChildKind::ItControl,
            ],
            Phase::Dt => &[ChildKind::Summary, ChildKind::Sop, ChildKind::ScreenCapture],
        }
    }
}

struct Check {
    section: String,
    title: String,
    status: &'static str,
    description: String,
    recommendation: String,
    weight: u32,
    /// Overrides the severity derived from `status` (used by the weightless hidden-text note).
    severity: Option<&'static str>,
}

impl Check {
    /// Low-severity, zero-weight note: it never changes the score.
    fn note(section: impl Into<String>, title: &str, description: String, recommendation: &str) -> Self {
        Check {
            section: section.into(),
            title: title.to_string(),
            status: "WARNING",
            description,
            recommendation: recommendation.to_string(),
            weight: 0,
            severity: Some("Low"),
        }
    }

    fn new(
        section: impl Into<String>,
        title: impl Into<String>,
        problems: Vec<String>,
        ok_text: &str,
        recommendation: &str,
        weight: u32,
    ) -> Self {
        let ok = problems.is_empty();
        Check {
            section: section.into(),
            title: title.into(),
            status: if ok { "PASS" } else { "FAIL" },
            description: if ok { ok_text.to_string() } else { problems.join("; ") },
            recommendation: recommendation.to_string(),
            weight,
            severity: None,
        }
    }
}

/// True for the warranty pages ('... Garansi Perbaikan After Deployment'). They are not reviewed:
/// not matched as children, not content-checked, never reported missing. Matched by title so it
/// works across projects.
fn is_after_deployment(title: &str) -> bool {
    // Also catches 'Garansi After Perbaikan Deployment' (a real title in the CDA space).
    let norm = normalize(title);
    norm.find("after ").is_some_and(|i| norm[i..].contains("deployment"))
}

/// Entry point: review one UAT/DT root page and the members of its tree.
pub(super) fn review_phase(
    root: &PageData,
    phase: Phase,
    members: &[&PageData],
    summary: &mut ReviewSummary,
    score: &mut Score,
    config: &AppConfig,
    jira_project_key: &str,
) {
    let mut emit = |page: &PageData, checks: Vec<Check>| {
        for c in checks {
            add_weighted(
                summary,
                score,
                phase.code(),
                &c.section,
                c.status,
                c.severity.unwrap_or(if c.status == "PASS" { "Info" } else if c.status == "WARNING" { "Medium" } else { "High" }),
                &c.title,
                c.description,
                &c.recommendation,
                c.weight,
                config,
                page,
            );
        }
    };

    let members: Vec<&PageData> = members.iter().copied().filter(|p| !is_after_deployment(&p.title) && !is_test_garansi_page(&p.title)).collect();
    emit(root, main_page_checks(root, phase, jira_project_key));

    let kinds = ChildKind::expected(phase);
    let mut missing: Vec<String> = Vec::new();
    for &kind in kinds {
        let found: Vec<&&PageData> = members.iter().filter(|p| kind.matches(phase, &p.title)).collect();
        if found.is_empty() {
            missing.push(kind.label(phase).to_string());
        }
        for page in found {
            emit(page, child_checks(page, phase, kind, jira_project_key));
        }
    }
    // One finding per expected child so a missing page shows up by name and costs its own weight.
    for &kind in kinds {
        let label = kind.label(phase);
        let absent = missing.iter().any(|m| m == label);
        let c = Check::new(
            format!("{} Child Pages", phase.code()),
            format!("{} child page: {label}", phase.code()),
            if absent {
                vec![format!("Child page '{label}' tidak ditemukan di bawah halaman {}.", phase.code())]
            } else {
                vec![]
            },
            "Child page ditemukan.",
            "Buat child page sesuai template (hierarchy Confluence harus di bawah halaman utama).",
            CHILD_EXISTS_WEIGHT,
        );
        emit(root, vec![c]);
    }
}

// ---------------------------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------------------------

/// Plain text of the page where macros that `strip_html` drops are kept as text: Jira macros
/// (including `jqlQuery`), page links, user mentions and date lozenges.
fn phase_text(page: &PageData) -> String {
    text_of(&page.content)
}

fn text_of(content: &str) -> String {
    let jira = Regex::new(
        r#"(?is)<ac:structured-macro\b[^>]*\bac:name\s*=\s*["']jira["'][^>]*>(.*?)</ac:structured-macro>"#,
    )
    .unwrap();
    let anchor = Regex::new(r"(?is)<a\b[^>]*>(.*?)</a>").unwrap();
    let page_link = Regex::new(r#"(?is)<ri:page\b[^>]*ri:content-title="([^"]*)"[^>]*/?>"#).unwrap();
    let time = Regex::new(r#"(?is)<time\b[^>]*datetime="([^"]*)"[^>]*/?>"#).unwrap();
    let user = Regex::new(r"(?is)<ri:user\b[^>]*/?>").unwrap();
    let html = jira.replace_all(content, |caps: &regex::Captures| {
        let keys = macro_keys(&caps[1]);
        if keys.is_empty() {
            " [Jira macro] ".to_string()
        } else {
            format!(" [Jira: {}] ", keys.join(", "))
        }
    });
    // Keep only what a reader sees of a link: its text. The href is hidden (see `hidden_notes`).
    let html = anchor.replace_all(&html, |caps: &regex::Captures| {
        if strip_html(&caps[1]).is_empty() { " [link] ".to_string() } else { format!(" {} ", &caps[1]) }
    });
    let html = page_link.replace_all(&html, " $1 ");
    let html = time.replace_all(&html, " $1 ");
    let html = user.replace_all(&html, " @user ");
    strip_html(&html)
}

/// Jira keys that appear in `key` / `jqlQuery` / `jql` parameters of a macro body.
fn macro_keys(macro_body: &str) -> Vec<String> {
    let param = Regex::new(r#"(?is)<ac:parameter\b[^>]*ac:name\s*=\s*["'](?:key|jqlQuery|jql)["'][^>]*>(.*?)</ac:parameter>"#).unwrap();
    let mut keys = Vec::new();
    for c in param.captures_iter(macro_body) {
        for k in extract_jira_keys(&c[1]) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

/// All Jira keys referenced by Jira macros on the page.
fn page_jira_keys(page: &PageData) -> Vec<String> {
    let jira = Regex::new(
        r#"(?is)<ac:structured-macro\b[^>]*\bac:name\s*=\s*["']jira["'][^>]*>(.*?)</ac:structured-macro>"#,
    )
    .unwrap();
    let mut keys = Vec::new();
    for c in jira.captures_iter(&page.content) {
        for k in macro_keys(&c[1]) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

fn find_word(haystack: &str, needle: &str, from: usize) -> Option<(usize, usize)> {
    let mut start = from;
    while let Some(rel) = haystack.get(start..)?.find(needle) {
        let s = start + rel;
        let e = s + needle.len();
        let before_ok = s == 0 || haystack.as_bytes()[s - 1] == b' ';
        let after_ok = e == haystack.len() || haystack.as_bytes()[e] == b' ';
        if before_ok && after_ok {
            return Some((s, e));
        }
        start = s + 1;
    }
    None
}

/// Scan `labels` in order through `norm`. Returns, per label, the text between it and the next
/// label that was found (`None` when the label was not found). `end` bounds the last value.
fn scan_values(norm: &str, labels: &[&str], end: usize) -> Vec<Option<String>> {
    let mut pos = 0usize;
    let mut spans: Vec<Option<(usize, usize)>> = Vec::with_capacity(labels.len());
    for label in labels {
        match find_word(norm, label, pos) {
            Some((s, e)) => {
                pos = e;
                spans.push(Some((s, e)));
            }
            None => spans.push(None),
        }
    }
    (0..labels.len())
        .map(|i| {
            let (_, e) = spans[i]?;
            let next = spans[i + 1..].iter().flatten().next().map(|(s, _)| *s).unwrap_or(end.max(e));
            Some(norm[e..next.max(e)].trim().to_string())
        })
        .collect()
}

fn template_markers_in(norm: &str) -> Vec<&'static str> {
    TEMPLATE_MARKERS
        .iter()
        .copied()
        .filter(|m| find_word(norm, m, 0).is_some())
        .collect()
}

/// Section or field a normalized-text position belongs to: the last label that starts before it.
fn nearest_label(norm: &str, pos: usize, labels: &[(String, String)]) -> Option<String> {
    labels
        .iter()
        .filter_map(|(key, shown)| {
            let mut best = None;
            let mut from = 0;
            while let Some((s, e)) = find_word(norm, key, from) {
                if s >= pos {
                    break;
                }
                best = Some((s, key.len(), shown.clone()));
                from = e;
            }
            best
        })
        .max_by_key(|(s, len, _)| (*s, *len))
        .map(|(_, _, shown)| shown)
}

/// Sections and required fields of the main page, used to say where a leftover was found.
fn location_labels(phase: Phase) -> Vec<(String, String)> {
    let s = phase.suffix();
    let mut v: Vec<(String, String)> = [
        ("test level test types", "Test Level / Test Types"),
        ("test data", "Test Data"),
        ("test environment", "Test Environment"),
        ("metrics to be collected", "Metrics to be collected"),
        ("testing schedule", "Testing Schedule"),
        ("test model", "Test Model"),
        ("traceability between test execution and test", "Traceability"),
        ("test execution log", "Test Execution Log"),
    ]
    .iter()
    .map(|(k, d)| (k.to_string(), format!("field {d}")))
    .collect();
    for h in [
        format!("test management process {s}"),
        format!("test plan {s}"),
        format!("test strategy {s}"),
        format!("test model specification {s}"),
        format!("test data requirement and readiness {s}"),
        format!("test environment requirement and readiness {s}"),
    ] {
        v.push((h.clone(), format!("section {}", h.to_uppercase())));
    }
    v
}

/// Visible leftover template markers, each with where it sits: "'x' (field Testing Schedule)".
fn visible_leftovers(norm: &str, labels: &[(String, String)], fallback: &str) -> Vec<String> {
    template_markers_in(norm)
        .iter()
        .map(|m| {
            let pos = find_word(norm, m, 0).map(|(s, _)| s).unwrap_or(0);
            let place = nearest_label(norm, pos, labels).unwrap_or_else(|| fallback.to_string());
            format!("'{m}' ({place})")
        })
        .collect()
}

/// Template markers that only occur where a reader cannot see them: a link's href, a macro
/// parameter or an attachment/url reference. Returns one line per place, for a low-severity note.
/// Markers that are also visible are left to the FAIL check.
fn hidden_notes(page: &PageData, visible_norm: &str, labels: &[(String, String)], fallback: &str) -> Vec<String> {
    let sources = [
        (Regex::new(r#"(?is)<a\b[^>]*?\bhref\s*=\s*["']([^"']*)["']"#).unwrap(), "href link"),
        (Regex::new(r#"(?is)<ri:(?:attachment|url|space)\b([^>]*)>"#).unwrap(), "referensi attachment/url"),
        (Regex::new(r#"(?is)<ac:parameter\b[^>]*>(.*?)</ac:parameter>"#).unwrap(), "parameter macro"),
    ];
    let visible = template_markers_in(visible_norm);
    let mut notes: Vec<String> = Vec::new();
    for (re, kind) in &sources {
        for c in re.captures_iter(&page.content) {
            let whole = c.get(0).unwrap();
            let value = normalize(&c[1]);
            for m in TEMPLATE_MARKERS.iter().filter(|m| !visible.contains(m) && find_word(&value, m, 0).is_some()) {
                let prefix = normalize(&text_of(&page.content[..whole.start()]));
                let place = nearest_label(&prefix, prefix.len(), labels).unwrap_or_else(|| fallback.to_string());
                let note = format!("'{m}' hanya ada di {kind} yang tidak terlihat di halaman ({place})");
                if !notes.contains(&note) {
                    notes.push(note);
                }
            }
        }
    }
    notes
}

fn hidden_check(section: String, notes: Vec<String>) -> Option<Check> {
    (!notes.is_empty()).then(|| {
        Check::note(
            section,
            "Template text in hidden location",
            format!("Bukan data contoh yang terlihat, hanya info lokasi tersembunyi: {}.", notes.join("; ")),
            "Opsional: buka Edit halaman (link / macro) untuk mengganti URL atau parameter lama.",
        )
    })
}

fn wrong_project_keys(keys: &[String], jira_project_key: &str) -> Vec<String> {
    keys.iter()
        .filter(|k| {
            k.split('-')
                .next()
                .map(|p| !p.eq_ignore_ascii_case(jira_project_key.trim()))
                .unwrap_or(true)
        })
        .cloned()
        .collect()
}

fn jira_check(section: String, page: &PageData, jira_project_key: &str, require_macro: bool, weight: u32) -> Option<Check> {
    let keys = page_jira_keys(page);
    if keys.is_empty() {
        if !require_macro {
            return None;
        }
        return Some(Check::new(
            section,
            "Jira macro project key",
            vec!["Tidak ada Jira macro (key / JQL) di halaman.".to_string()],
            "",
            "Tambahkan Jira macro yang mengarah ke issue project yang direview.",
            weight,
        ));
    }
    let wrong = wrong_project_keys(&keys, jira_project_key);
    Some(Check::new(
        section,
        "Jira macro project key",
        if wrong.is_empty() {
            vec![]
        } else {
            vec![format!(
                "Jira macro mengarah ke project lain (bukan {}): {}.",
                jira_project_key.trim().to_uppercase(),
                wrong.join(", ")
            )]
        },
        &format!("Semua Jira macro ({}) mengarah ke project {}.", keys.join(", "), jira_project_key.trim().to_uppercase()),
        "Ganti key/JQL Jira macro dengan issue project yang direview.",
        weight,
    ))
}

// ---------------------------------------------------------------------------------------------
// Main UAT / DT page
// ---------------------------------------------------------------------------------------------

fn main_page_checks(page: &PageData, phase: Phase, jira_project_key: &str) -> Vec<Check> {
    let code = phase.code();
    let s = phase.suffix();
    let norm = normalize(&phase_text(page));
    let mut out = Vec::new();

    // 1. Structure: headings of every section. Test Completion Report, Residual Risk, Lesson
    // Learned and Incident Report stay as is per the template, so presence is all we check.
    let headings = [
        format!("test management process {s}"),
        format!("test plan {s}"),
        format!("test strategy {s}"),
        format!("test model specification {s}"),
        format!("test model and traceability {s}"),
        format!("test data requirement and readiness {s}"),
        format!("test environment requirement and readiness {s}"),
        "test execution log".to_string(),
        "test incident report".to_string(),
        format!("test completion report {s}"),
        phase.summary_heading().to_string(),
        "residual risk".to_string(),
        "lesson learned".to_string(),
    ];
    let missing: Vec<&str> = headings
        .iter()
        .filter(|h| find_word(&norm, h, 0).is_none())
        .map(String::as_str)
        .collect();
    out.push(Check::new(
        format!("{code} Structure"),
        format!("{code} structure is complete"),
        if missing.is_empty() { vec![] } else { vec![format!("Section belum ditemukan: {}.", missing.join(", "))] },
        "Seluruh section wajib ditemukan.",
        "Lengkapi section sesuai template.",
        STRUCTURE_WEIGHT,
    ));

    // 2. Required fields (marked * in the template), scanned in template order.
    let seq: Vec<(String, Option<&str>)> = vec![
        ("test level test types".into(), Some("Test Level / Test Types")),
        ("entry criteria".into(), None),
        ("exit criteria test completion criteria".into(), None),
        ("degree of independence".into(), None),
        ("test design techniques".into(), None),
        ("test data".into(), Some("Test Data")),
        ("test environment".into(), Some("Test Environment")),
        ("metrics to be collected".into(), Some("Metrics to be collected")),
        ("retesting".into(), None),
        ("regression".into(), None),
        ("suspension criteria".into(), None),
        ("resumption criteria".into(), None),
        ("testing schedule".into(), Some("Testing Schedule")),
        (format!("test model and traceability {s}"), None),
        ("test model".into(), Some("Test Model")),
        ("traceability between test execution and test".into(), Some("Traceability")),
        (format!("test data and environment {s}"), None),
        ("test execution log result and incident report".into(), None),
        ("test execution log".into(), Some("Test Execution Log")),
        ("test incident report".into(), None),
    ];
    let labels: Vec<&str> = seq.iter().map(|(l, _)| l.as_str()).collect();
    let region_end = find_word(&norm, "test incident report", 0).map(|(s, _)| s).unwrap_or(norm.len());
    let values = scan_values(&norm, &labels, region_end);
    let mut problems = Vec::new();
    for ((label, display), value) in seq.iter().zip(values.iter()) {
        let Some(display) = display else { continue };
        match value {
            None => problems.push(format!("{display}: label tidak ditemukan")),
            Some(v) if v.is_empty() => problems.push(format!("{display}: kosong")),
            Some(v) => match label.as_str() {
                "test environment" if !v.split_whitespace().any(|w| w == "complete") => {
                    problems.push(format!("{display}: tidak ada environment yang dicentang"));
                }
                "test model" if v.replace("scenario based requirement based sesuai dengan", "").trim().is_empty() => {
                    problems.push(format!("{display}: referensi scenario/screen capture kosong"));
                }
                _ => {}
            },
        }
    }
    out.push(Check::new(
        format!("{code} Required Fields"),
        format!("{code} required fields (*) are filled"),
        problems,
        "Field wajib (*) terisi.",
        "Isi field bertanda * pada Test Strategy, Test Model & Traceability dan Test Execution Log.",
        FIELDS_WEIGHT,
    ));

    // 3. Test data / environment tables: required columns filled in every used row.
    out.push(table_check(page, phase));

    // 4. Template example data that was not replaced (only sections 1-4; completion report,
    // residual risk and lesson learned stay as is).
    let region = &norm[..region_end.min(norm.len())];
    let labels = location_labels(phase);
    let mut leftovers = visible_leftovers(region, &labels, &format!("halaman {code}"));
    let lower_plain = phase_text(page).to_lowercase();
    if lower_plain.contains("ab!!") {
        leftovers.push("'ab!!' (link ke halaman template)".to_string());
    }
    out.push(Check::new(
        format!("{code} Template Data"),
        "Old template data is replaced",
        if leftovers.is_empty() { vec![] } else { vec![format!("Data contoh template belum diganti: {}.", leftovers.join(", "))] },
        "Tidak ada data contoh template yang tersisa.",
        "Ganti data contoh template (key Jira lama, nama proyek lama, teks petunjuk) dengan data project ini.",
        TEMPLATE_DATA_WEIGHT,
    ));
    out.extend(hidden_check(format!("{code} Template Data"), hidden_notes(page, region, &labels, &format!("halaman {code}"))));

    // 5. Jira macros point to the reviewed project.
    out.extend(jira_check(format!("{code} Jira Links"), page, jira_project_key, true, JIRA_WEIGHT));
    out
}

fn table_check(page: &PageData, phase: Phase) -> Check {
    const DATA_COLS: &[&str] = &["test data requirement", "responsibility", "period needed", "readiness status"];
    const ENV_COLS: &[&str] = &["hardware software", "specification", "purpose", "responsibility", "period needed", "readiness status"];
    let tables = dedupe_tables(parse_html_tables(&page.content));
    let mut problems = Vec::new();
    for (name, cols) in [("Test Data Requirement", DATA_COLS), ("Test Environment Requirement", ENV_COLS)] {
        let table = tables.iter().find(|t| {
            t.first()
                .is_some_and(|h| cols.iter().all(|c| h.iter().any(|cell| cell.normalized.starts_with(c))))
        });
        let Some(table) = table else {
            problems.push(format!("{name}: tabel tidak ditemukan"));
            continue;
        };
        let heads: Vec<String> = table[0].iter().map(|c| c.normalized.clone()).collect();
        let used: Vec<&Vec<_>> = table[1..].iter().filter(|r| r.iter().any(|c| !c.text.is_empty())).collect();
        if used.is_empty() {
            problems.push(format!("{name}: belum ada baris data"));
            continue;
        }
        for (n, row) in used.iter().enumerate() {
            if row.len() != heads.len() {
                continue;
            }
            for col in cols {
                if let Some(idx) = heads.iter().position(|h| h.starts_with(col)) {
                    if row[idx].text.is_empty() {
                        problems.push(format!("{name} baris {}: kolom '{col}' kosong", n + 1));
                    }
                }
            }
        }
    }
    Check::new(
        format!("{} Data & Environment", phase.code()),
        "Test data and environment tables are filled",
        problems,
        "Tabel Test Data dan Test Environment terisi pada kolom wajib.",
        "Isi kolom bertanda * pada tabel Test Data Requirement dan Test Environment Requirement.",
        TABLES_WEIGHT,
    )
}

// ---------------------------------------------------------------------------------------------
// Child pages
// ---------------------------------------------------------------------------------------------

fn child_checks(page: &PageData, phase: Phase, kind: ChildKind, jira_project_key: &str) -> Vec<Check> {
    let code = phase.code();
    let section = format!("{code} {}", kind.label(phase));
    let text = phase_text(page);
    let norm = normalize(&text);
    let mut problems: Vec<String> = Vec::new();
    let mut out = Vec::new();

    if text.trim().len() < 20 && !page.content.contains("ac:name=\"include\"") {
        problems.push("Halaman kosong".to_string());
    }
    let place = format!("halaman '{}'", page.title);
    let mut leftovers = visible_leftovers(&norm, &[], &place);
    if text.to_lowercase().contains("ab!!") {
        leftovers.push(format!("'ab!!' ({place})"));
    }
    if !leftovers.is_empty() {
        problems.push(format!("Data contoh template belum diganti: {}", leftovers.join(", ")));
    }
    let hidden = hidden_check(section.clone(), hidden_notes(page, &norm, &[], &place));

    match kind {
        ChildKind::Summary => {
            let labels = ["nama proyek", "aplikasi dan modul", "fungsi program", "deskripsi", "versi dokumen", "skenario tes dan hasil tes"];
            let vals = scan_values(&norm, &labels, norm.len());
            for (l, v) in labels[..5].iter().zip(vals.iter()) {
                if v.as_deref().map(str::is_empty).unwrap_or(true) {
                    problems.push(format!("'{l}' kosong"));
                }
            }
            if text.contains("......") {
                problems.push("Masih ada isian '......' (tanggal/catatan) yang belum diisi".to_string());
            }
            if norm.contains("lulus tidak lulus") && !Regex::new(r"(?i)<(s|del|strike)\b|line-through").unwrap().is_match(&page.content) {
                problems.push("Hasil 'LULUS / TIDAK LULUS' belum dipilih (salah satu harus dicoret)".to_string());
            }
        }
        ChildKind::Dep => {
            let labels = ["no dep", "tanggal dep", "nama proyek", "no mig", "tanggal mig", "versi dokumen", "aplikasi dan modul"];
            let end = ["manual repository", "firewall", "repository"]
                .iter()
                .filter_map(|m| find_word(&norm, m, 0).map(|(s, _)| s))
                .min()
                .unwrap_or(norm.len());
            let vals = scan_values(&norm, &labels, end);
            for (l, v) in labels.iter().zip(vals.iter()) {
                match v {
                    None => problems.push(format!("'{l}' tidak ditemukan")),
                    Some(v) if v.is_empty() || v.contains("mmyy") || v.contains("yyyy mm dd") => {
                        problems.push(format!("'{l}' kosong / masih format template"));
                    }
                    _ => {}
                }
            }
        }
        ChildKind::Sop => {
            let tables = dedupe_tables(parse_html_tables(&page.content));
            let sop: Vec<_> = tables
                .iter()
                .filter(|t| t.first().is_some_and(|h| h.iter().any(|c| c.normalized.starts_with("link sop"))))
                .collect();
            let filled = sop
                .iter()
                .filter(|t| t[1..].iter().any(|r| r.get(1).is_some_and(|c| !c.text.is_empty() && c.text != "-")))
                .count();
            if filled < 4 {
                problems.push(format!("Link SOP terisi {filled}/4 (Deployment, Maintenance, Monitoring, Troubleshooting)"));
            }
        }
        ChildKind::ScreenCapture => {
            let has_include = page.content.contains("ac:name=\"include\"") || page.content.contains("ac:name=\"excerpt-include\"");
            let has_rows = norm.contains("no test case") || norm.contains("expected results") || norm.contains("expected result");
            if !has_include && !has_rows {
                problems.push("Tidak ada skenario test / screen capture".to_string());
            }
        }
        ChildKind::ItControl => {}
    }

    out.push(Check::new(
        section.clone(),
        format!("{} page is filled", kind.label(phase)),
        problems,
        "Halaman terisi dan tidak berisi data contoh template.",
        "Lengkapi halaman sesuai template dan ganti data contoh.",
        CHILD_CONTENT_WEIGHT,
    ));

    out.extend(hidden);
    if kind == ChildKind::Summary {
        let approval = approval_problems(&page.content);
        out.push(Check::new(
            format!("{code} Approval"),
            "Approval (Maker / Checker / Signer) is filled",
            approval,
            "Maker, Checker dan Signer terisi.",
            "Isi Maker, Checker dan Signer pada tabel approval.",
            APPROVAL_WEIGHT,
        ));
    }
    // Only the summary page links plan/execution issues of the reviewed project. Scenario pages
    // link test cases, which may live in a separate Xray project, so they are not key-checked.
    if kind == ChildKind::Summary {
        out.extend(jira_check(section, page, jira_project_key, false, CHILD_CONTENT_WEIGHT));
    }
    out
}

/// Maker / Checker / Signer table: header row, then the row below it. A user mention counts as a value.
fn approval_problems(content: &str) -> Vec<String> {
    let row_re = Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").unwrap();
    let cell_re = Regex::new(r"(?is)<t[hd]\b[^>]*>(.*?)</t[hd]>").unwrap();
    let rows: Vec<Vec<String>> = row_re
        .captures_iter(content)
        .map(|r| cell_re.captures_iter(&r[1]).map(|c| c[1].to_string()).collect())
        .collect();
    let Some(h) = rows.iter().position(|r| {
        r.len() == 3 && ["maker", "checker", "signer"].iter().zip(r).all(|(w, c)| normalize(&strip_html(c)) == *w)
    }) else {
        return vec!["Tabel Maker / Checker / Signer tidak ditemukan".to_string()];
    };
    let Some(values) = rows.get(h + 1) else {
        return vec!["Baris nama Maker / Checker / Signer tidak ada".to_string()];
    };
    ["Maker", "Checker", "Signer"]
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            values.get(*i).map(|c| c.contains("<ri:user") || !strip_html(c).trim().is_empty()).map(|filled| !filled).unwrap_or(true)
        })
        .map(|(_, role)| format!("{role} kosong"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::document_review::page_data;

    fn page(id: &str, title: &str, parent: Option<&str>, xml: &str) -> PageData {
        let ancestors = parent.map(|p| serde_json::json!([{ "id": p }])).unwrap_or(serde_json::json!([]));
        page_data(serde_json::json!({
            "id": id, "title": title, "ancestors": ancestors,
            "body": { "storage": { "value": xml } }
        }))
        .unwrap()
    }

    fn fixture(dir: &str, name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(dir).join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn run(root: &PageData, phase: Phase, members: &[&PageData], key: &str) -> ReviewSummary {
        let mut summary = ReviewSummary::default();
        let mut score = Score::default();
        review_phase(root, phase, members, &mut summary, &mut score, &AppConfig::default(), key);
        summary.score = super::super::score_to_percent(score);
        summary
    }

    fn names(summary: &ReviewSummary, status: &str) -> Vec<String> {
        summary.findings.iter().filter(|f| f.status == status).map(|f| format!("{} | {}", f.section, f.title)).collect()
    }

    fn uat_tree() -> (PageData, Vec<PageData>) {
        let root = page("1", "02. User Acceptance Test - CCEDUR", None, &fixture("review", "uat_page.xml"));
        let kids = vec![
            page("2", "02-01. CCEDUR BAA & UAT Summary", Some("1"), &fixture("review", "uat_summary.xml")),
            page("3", "02-02. CCEDUR Screen Capture UAT", Some("1"), &fixture("review", "uat_screen_capture.xml")),
            page("4", "02-03. CCEDUR DEP", Some("1"), &fixture("review", "uat_dep.xml")),
            page("5", "02-04. CCEDUR IT Control Checklist", Some("1"), &fixture("review", "uat_it_control.xml")),
        ];
        (root, kids)
    }

    fn dt_tree() -> (PageData, Vec<PageData>) {
        let root = page("11", "03. Deployment Test For CCEDUR", None, &fixture("review", "dt_page.xml"));
        let kids = vec![
            page("12", "03-01. CCEDUR BADT & DT Summary", Some("11"), &fixture("review", "dt_summary.xml")),
            page("13", "03-02. CCEDUR SOP Deployment, Maintenance, Monitoring and Troubleshooting", Some("11"), &fixture("review", "dt_sop.xml")),
            page("14", "03-03. CCEDUR - Screen Capture Deployment Test", Some("11"), &fixture("review", "dt_screen_capture.xml")),
        ];
        (root, kids)
    }

    #[test]
    fn filled_uat_example_scores_high_and_only_reports_the_old_project_link() {
        let (root, kids) = uat_tree();
        let refs: Vec<&PageData> = kids.iter().collect();
        let s = run(&root, Phase::Uat, &refs, "CCEDUR");
        assert!(s.score >= 85, "score {}", s.score);
        // The live page 1814292051 only has NSEASKNBF in the href of a link around the Jira macro
        // (field Testing Schedule). Nobody sees it, so it is a low-severity note, not a FAIL.
        assert!(names(&s, "FAIL").is_empty(), "{:?}", names(&s, "FAIL"));
        let note = s.findings.iter().find(|f| f.title == "Template text in hidden location").expect("hidden note");
        assert_eq!(note.severity, "Low");
        assert!(note.description.contains("nseasknbf") && note.description.contains("href link"));
        assert!(note.description.contains("Testing Schedule"), "{}", note.description);
    }

    fn uat_with(edit: impl Fn(&str) -> String) -> ReviewSummary {
        let (_, kids) = uat_tree();
        let root = page("1", "02. User Acceptance Test - CCEDUR", None, &edit(&fixture("review", "uat_page.xml")));
        let refs: Vec<&PageData> = kids.iter().collect();
        run(&root, Phase::Uat, &refs, "CCEDUR")
    }

    #[test]
    fn visible_old_project_text_still_fails_and_says_where() {
        let s = uat_with(|x| x.replace("Retesting akan dilakukan jika", "Project NSEASKNBF. Retesting akan dilakukan jika"));
        assert_eq!(names(&s, "FAIL"), vec!["UAT Template Data | Old template data is replaced"]);
        let f = s.findings.iter().find(|f| f.status == "FAIL").unwrap();
        assert!(f.description.contains("'nseasknbf' (field "), "{}", f.description);
    }

    #[test]
    fn marker_inside_a_longer_word_or_url_id_is_not_a_match() {
        let s = uat_with(|x| {
            x.replace("Retesting akan dilakukan jika", "Kode NSEASKNBFX1 Retesting akan dilakukan jika")
                .replace("/projects/NSEASKNBF", "/projects/XNSEASKNBF9")
        });
        assert!(names(&s, "FAIL").is_empty(), "{:?}", names(&s, "FAIL"));
        assert!(!s.findings.iter().any(|f| f.title == "Template text in hidden location"));
    }

    #[test]
    fn test_garansi_screen_capture_is_skipped_normal_one_checked_absent_not_flagged() {
        let (root, kids) = dt_tree();
        let refs: Vec<&PageData> = kids.iter().collect();
        let base = run(&root, Phase::Dt, &refs, "CCEDUR");
        // Skipped: empty content would otherwise add findings; it must change nothing.
        let garansi = page("31", "03-04. CCEDUR Scenario Detail & Screen Capture TEST  Garansi", Some("11"), "<p>x</p>");
        let mut with: Vec<&PageData> = refs.clone();
        with.push(&garansi);
        let s = run(&root, Phase::Dt, &with, "CCEDUR");
        assert_eq!(s.findings.len(), base.findings.len());
        assert_eq!(s.score, base.score);
        // Absent Garansi page: nothing in the findings mentions it.
        assert!(!base.findings.iter().any(|f| f.title.to_lowercase().contains("garansi")));
        // A normal (empty) Screen Capture page is still checked and reported.
        let normal = page("32", "03-05. CCEDUR Scenario Detail & Screen Capture", Some("11"), "<p>x</p>");
        let kids2 = [kids[0].clone(), kids[1].clone(), normal];
        let r2: Vec<&PageData> = kids2.iter().collect();
        let s2 = run(&root, Phase::Dt, &r2, "CCEDUR");
        assert_ne!(names(&s2, "FAIL"), names(&base, "FAIL"));
    }

    #[test]
    fn after_deployment_pages_are_ignored_and_never_reported_missing() {
        let (root, kids) = dt_tree();
        let refs: Vec<&PageData> = kids.iter().collect();
        let base = run(&root, Phase::Dt, &refs, "CCEDUR");
        // Warranty pages whose titles also look like Summary / Screen Capture / SOP children.
        let extra = [
            page("21", "03-04. CCEDUR BADT & DT Summary Garansi Perbaikan After Deployment", Some("11"), "<p>OPCERMSMC</p>"),
            page("22", "03-05. CCEDUR - Screen Capture Deployment Test Garansi After Perbaikan Deployment", Some("11"), "<p>x</p>"),
            page("23", "03-06. CCEDUR SOP Deployment After Deployment", Some("11"), "<p>x</p>"),
        ];
        let mut with: Vec<&PageData> = refs.clone();
        with.extend(extra.iter());
        let s = run(&root, Phase::Dt, &with, "CCEDUR");
        assert_eq!(s.findings.len(), base.findings.len());
        assert_eq!(names(&s, "FAIL"), names(&base, "FAIL"));
        assert!(!s.findings.iter().any(|f| f.description.to_lowercase().contains("opcermsmc")));
        // Only After Deployment pages present: still no child is reported for them.
        let only: Vec<&PageData> = extra.iter().collect();
        let s = run(&root, Phase::Dt, &only, "CCEDUR");
        assert!(!s.findings.iter().any(|f| f.section.to_lowercase().contains("after deployment")));
    }

    #[test]
    fn filled_dt_example_scores_high_and_reports_leftover_test_data_row() {
        let (root, kids) = dt_tree();
        let refs: Vec<&PageData> = kids.iter().collect();
        let s = run(&root, Phase::Dt, &refs, "CCEDUR");
        assert!(s.score >= 80, "score {}", s.score);
        assert_eq!(names(&s, "FAIL"), vec!["DT Template Data | Old template data is replaced"]);
        assert!(s.findings.iter().any(|f| f.description.contains("data nasabah nds edm")));
        // Scenario pages are not key-checked: their test cases live in a separate Xray project.
        assert!(!s.findings.iter().any(|f| f.section.contains("Screen Capture") && f.title.contains("Jira")));
    }

    #[test]
    fn bare_templates_score_low_with_the_right_findings() {
        for (phase, file, title, expect) in [
            (Phase::Uat, "uat.xml", "ab!!02. User Acceptance Test - <Kode-Jira>", "OPCERMSMC-33"),
            (Phase::Dt, "dt.xml", "ab!!03. Deployment Test For <Kode-Jira>", "OPCERMSMC-89"),
        ] {
            let root = page("9", title, None, &fixture("templates", file));
            let s = run(&root, phase, &[], "CCEDUR");
            assert!(s.score <= 40, "{file} score {}", s.score);
            let fails = names(&s, "FAIL");
            let code = phase.code();
            for section in ["Required Fields", "Template Data", "Jira Links"] {
                assert!(fails.iter().any(|f| f.starts_with(&format!("{code} {section}"))), "{file}: {fails:?}");
            }
            assert!(s.findings.iter().any(|f| f.section.ends_with("Jira Links") && f.description.contains(expect)));
            assert!(s.findings.iter().any(|f| f.description.contains("opcermsmc")));
        }
    }

    #[test]
    fn missing_child_page_is_reported_by_name_and_pilot_test_is_never_flagged() {
        let (root, kids) = uat_tree();
        let pilot = page("6", "02-05. CCEDUR Pilot Test", Some("1"), "<p>Pilot</p>");
        let mut refs: Vec<&PageData> = kids.iter().filter(|p| p.id != "4").collect();
        refs.push(&pilot);
        let s = run(&root, Phase::Uat, &refs, "CCEDUR");
        assert!(names(&s, "FAIL").contains(&"UAT Child Pages | UAT child page: DEP".to_string()));
        assert!(names(&s, "PASS").contains(&"UAT Child Pages | UAT child page: IT Control Checklist".to_string()));
        assert!(!s.findings.iter().any(|f| format!("{}{}{}", f.section, f.title, f.description).to_lowercase().contains("pilot")));
    }

    #[test]
    fn jira_key_comparison_ignores_case_and_flags_other_projects() {
        let (root, kids) = uat_tree();
        let refs: Vec<&PageData> = kids.iter().collect();
        assert!(!names(&run(&root, Phase::Uat, &refs, " ccedur "), "FAIL").iter().any(|f| f.contains("Jira")));
        let s = run(&root, Phase::Uat, &refs, "OTHER");
        assert!(names(&s, "FAIL").iter().any(|f| f.starts_with("UAT Jira Links")));
    }

    #[test]
    fn summary_without_signers_fails_approval_and_unfilled_dates_fail_content() {
        let xml = "<table><tbody><tr><td>Nama Proyek :</td><td></td></tr></tbody></table><p>Pada hari ini ............. , tanggal ............</p>\
            <table><tbody><tr><th>Maker</th><th>Checker</th><th>Signer</th></tr><tr><td><br /></td><td><ac:link><ri:user ri:userkey=\"u\" /></ac:link></td><td><br /></td></tr></tbody></table>";
        let root = page("1", "03. Deployment Test For CCEDUR", None, "<p>x</p>");
        let summary_page = page("2", "03-01. CCEDUR BADT & DT Summary", Some("1"), xml);
        let s = run(&root, Phase::Dt, &[&summary_page], "CCEDUR");
        let approval = s.findings.iter().find(|f| f.section == "DT Approval").unwrap();
        assert_eq!(approval.status, "FAIL");
        assert!(approval.description.contains("Maker kosong") && approval.description.contains("Signer kosong"));
        assert!(!approval.description.contains("Checker"), "a user mention counts as filled");
        assert!(s.findings.iter().any(|f| f.section.contains("Summary") && f.status == "FAIL" && f.description.contains("......")));
    }

    #[test]
    fn descends_from_follows_parents_and_stops_on_cycles() {
        let a = page("a", "A", None, "<p/>");
        let b = page("b", "B", Some("a"), "<p/>");
        let c = page("c", "C", Some("b"), "<p/>");
        let x = page("x", "X", Some("y"), "<p/>");
        let y = page("y", "Y", Some("x"), "<p/>");
        let all = vec![a, b, c, x, y];
        assert!(super::super::descends_from(&all[2], "a", &all));
        assert!(!super::super::descends_from(&all[0], "a", &all));
        assert!(!super::super::descends_from(&all[3], "a", &all));
    }
}