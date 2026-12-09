//! Generate rules for the IT Control Checklist (ITCC) page (template id `itcc`).
//!
//! The page is one big table: per control row, the columns Type (Mandatory / Not Mandatory), one of
//! three check columns (Lengkap / Tidak Lengkap / Tidak Tersedia) and Keterangan. By user rule the
//! Type and the check come from the BRD and the Pengembang pages (and their children). No LLM, no
//! embedding: a control with a topic is Mandatory when the BRD/Pengembang text names that topic,
//! a control without a topic rule (environment QA, scenarios, defects, UAT, release) is always
//! Mandatory, as in the filled gold page. Every value is Suggested: the system cannot know that a
//! test was really done, so the user confirms it.

use crate::models::template::Element;
use crate::services::draft_generator::{base, is_fillable, FieldDraft, FieldInput, FieldStatus, Origin};
use std::collections::HashMap;

/// The check mark the gold pages write in the check columns (U+221A, the template's "Checklist (√)").
pub const CHECK: &str = "\u{221A}";
pub const NOT_RELATED: &str = "Pengembangan fitur tidak ada kaitannya dengan poin ini";
const SECTION: &str = "IT Control Checklist";

/// One control row of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItccRow {
    pub control: String,
    /// A heading row whose sub-points follow ("a. General Input"): filled at the sub-points.
    pub parent: bool,
}

fn clean(s: &str) -> String {
    s.replace('\u{a0}', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Control text without the "- " / "a. " list marker, lower case.
fn bare(control: &str) -> String {
    let t = clean(control).to_lowercase();
    let t = t.trim_start_matches(|c: char| c == '-' || c == '\u{2013}' || c.is_whitespace());
    let mut it = t.chars();
    match (it.next(), it.next()) {
        (Some(a), Some('.')) if a.is_ascii_alphabetic() => it.as_str().trim().to_string(),
        _ => t.to_string(),
    }
}

/// 1 = a control, 2 = "a. ..." sub-point, 3 = "- ..." item.
fn level(control: &str) -> u8 {
    let t = clean(control);
    let mut it = t.chars();
    if t.starts_with('-') || t.starts_with('\u{2013}') {
        3
    } else if matches!((it.next(), it.next()), (Some(a), Some('.')) if a.is_ascii_alphabetic()) {
        2
    } else {
        1
    }
}

fn is_control_header(label: Option<&str>) -> bool {
    label.is_some_and(|l| clean(l).eq_ignore_ascii_case("control risk"))
}

/// Element key -> its control row, for every table cell from a "Control Risk" cell up to the next one.
pub fn row_map(elements: &[Element]) -> HashMap<String, ItccRow> {
    let controls: Vec<&str> = elements
        .iter()
        .filter(|e| e.kind == crate::models::template::ElementKind::TableCell && is_control_header(e.label.as_deref()))
        .map(|e| e.text.as_str())
        .collect();
    let mut map = HashMap::new();
    let mut n = 0usize;
    let mut cur: Option<ItccRow> = None;
    for e in elements.iter().filter(|e| e.kind == crate::models::template::ElementKind::TableCell) {
        if is_control_header(e.label.as_deref()) {
            let parent = controls.get(n + 1).is_some_and(|next| level(next) > level(&e.text));
            cur = Some(ItccRow { control: clean(&e.text), parent });
            n += 1;
        }
        if let Some(r) = &cur {
            map.insert(e.key.clone(), r.clone());
        }
    }
    map
}

/// The BRD and Pengembang text, normalized for whole-word topic matching.
pub struct ItccSource {
    text: String,
}

fn norm(s: &str) -> String {
    let mut out = String::from(" ");
    for w in s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        out.push_str(w);
        out.push(' ');
    }
    out
}

impl ItccSource {
    pub fn new<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut text = String::from(" ");
        for t in texts {
            text.push_str(&norm(t));
        }
        Self { text }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Whole words, in order ("sql injection"), not a part of a longer word.
    fn has(&self, kw: &str) -> bool {
        let k = norm(kw);
        !k.trim().is_empty() && self.text.contains(&k)
    }

    fn has_any(&self, kws: &[&str]) -> bool {
        kws.iter().any(|k| self.has(k))
    }
}

/// (phrase in the control, must the control equal the phrase, topic words in the BRD/Pengembang text).
/// A control that matches no row is a core QA control: always Mandatory.
const RULES: &[(&str, bool, &[&str])] = &[
    ("reset / cabut akses", false, &["token", "otp", "akun test", "akun uji"]),
    ("hapus/anonim data sensitif", false, &["data sensitif", "pii", "anonim"]),
    ("inventaris data sensitif", false, &["data sensitif", "pii"]),
    // Generic QA words for the same idea (an empty input is "tanpa file", "tidak diisi", ...). They are matched
    // against test text (scenarios, UT, UIT) as well as requirement text.
    ("input null value", false, &["null", "kosong", "tidak diisi", "tanpa mengisi", "tanpa memilih", "tanpa file", "tanpa nomor", "tanpa alasan", "wajib diisi", "required property"]),
    ("input zero value", false, &["zero", "nol", "nilai nol"]),
    ("sql injection", false, &["sql injection", "injection", "html", "script", "tidak sesuai format", "bukan angka", "format string"]),
    ("special character", false, &["karakter khusus", "special character", "simbol", "tidak sesuai format", "bukan angka", "format string"]),
    ("input masking", false, &["masking", "termasking", "dimasking", "masked", "npwp", "nomor rekening", "no rekening", "nomor kartu", "no kartu", "nik"]),
    ("sangat tua", false, &["tahun 1900", "tanggal lahir", "backdate", "back date"]),
    ("lebih besar dari saat ini", false, &["future date", "tanggal mendatang", "tanggal lebih besar"]),
    ("separator ribuan", false, &["nominal", "desimal", "amount"]),
    ("regional setting", false, &["nominal", "desimal", "amount"]),
    ("input data negatif", false, &["negatif", "negative"]),
    ("melebihi limit", false, &["nominal", "limit", "amount"]),
    ("maintenance bisnis parameter", false, &["parameter", "maintenance", "setting"]),
    ("maintenance technical parameter", false, &["parameter teknis", "technical parameter", "konfigurasi", "maintenance", "setting"]),
    ("pengecekan sesuai dengan limit", false, &["limit"]),
    ("pengecekan dengan limit user", false, &["limit"]),
    ("platform android", false, &["android"]),
    ("platform ios", false, &["ios", "iphone"]),
    ("perangkat tablet", false, &["tablet"]),
    ("automatic testing tools", false, &["automation", "otomasi", "automatic testing"]),
    ("melewati limit", false, &["mcs", "pengawasan bertingkat", "multi level"]),
    ("trx bulk", false, &["bulk", "duplicate", "duplikat", "ganda"]),
    ("upload file yang sama", false, &["upload", "duplicate", "duplikat", "ganda", "lebih dari satu kali"]),
    ("berjalan secara otomatis", false, &["otomatis", "automation"]),
    ("rekening aktif", false, &["rekening"]),
    ("rekening close", false, &["rekening"]),
    ("rekening dormant", false, &["dormant"]),
    ("rekening write off", false, &["write off"]),
    ("hard currencies", false, &["valas", "usd", "mata uang", "currency", "kurs"]),
    ("exotic currencies", false, &["valas", "mata uang", "currency", "kurs"]),
    ("hanya diperkenankan rupiah", false, &["valas", "mata uang", "currency", "kurs"]),
    ("giro umum", false, &["giro"]),
    ("giro notional pooling", false, &["notional pooling"]),
    ("britama", false, &["britama"]),
    ("simpedes", false, &["simpedes"]),
    ("deposito", false, &["deposito"]),
    ("kredit modal kerja", false, &["modal kerja", "pinjaman"]),
    ("kredit konsumer", false, &["kredit konsumer", "pinjaman"]),
    ("ia debet", false, &["internal account"]),
    ("ia kredit", false, &["internal account"]),
    ("gl unprotect", false, &["gl", "general ledger"]),
    ("gl protect", true, &["gl", "general ledger"]),
    ("gl off b/s", false, &["gl", "general ledger"]),
    ("classic", true, &["jenis kartu", "card type", "classic", "platinum"]),
    ("platinum", true, &["jenis kartu", "card type", "classic", "platinum"]),
    ("bisnis", true, &["jenis kartu", "card type", "classic", "platinum"]),
    ("cash card", true, &["jenis kartu", "card type", "cash card"]),
    ("kolektibiltas", false, &["kolektibilitas"]),
    ("kolektibilitas", false, &["kolektibilitas"]),
    ("rekening yang dibuka di branch", false, &["branch", "cabang", "unit kerja", "uker"]),
    ("trancode", false, &["pembukuan", "trancode", "jurnal", "debet"]),
    ("remark sesuai standar", false, &["pembukuan", "remark", "jurnal"]),
    ("flagging ke briva", false, &["briva", "pihak ketiga"]),
    ("reversal atau suspense", false, &["reversal", "suspense"]),
    ("sumber data rekon", false, &["rekon", "rekonsiliasi"]),
    ("nominal normal", true, &["nominal", "amount"]),
    ("nominal sangat besar", true, &["nominal", "amount"]),
    ("nominal desimal", true, &["nominal", "desimal"]),
    ("nominal negatif", true, &["nominal", "negatif"]),
    ("normal mode", true, &["24 jam", "24hr", "eod", "reposting"]),
    ("switching mode", false, &["24 jam", "24hr", "eod", "reposting"]),
    ("24hr mode", true, &["24 jam", "24hr", "reposting"]),
    ("during reposting", true, &["reposting"]),
    ("cetakan slip", false, &["slip", "cetak"]),
    ("dashboard bukan hanya", false, &["chart", "grafik"]),
    ("salah password", true, &["password"]),
    ("salah pin", true, &["pin"]),
    ("session habis", true, &["session", "sesi"]),
    ("validasi biometrics", false, &["biometric", "biometrik"]),
    ("eod biasa", true, &["eod", "end of day"]),
    ("eod intercycle", false, &["eod", "intercycle"]),
    ("eom", true, &["eom", "end of month"]),
    ("eoy", true, &["eoy", "end of year"]),
    ("performance test", false, &["performance", "kinerja"]),
];

/// Topic words for a control; `None` = a core control (always Mandatory).
fn topic(control: &str) -> Option<&'static [&'static str]> {
    let t = bare(control);
    RULES.iter().find(|(p, exact, _)| if *exact { t == *p } else { t.contains(p) }).map(|(_, _, k)| *k)
}

/// Mandatory (`Some(true)`), Not Mandatory (`Some(false)`), or unknown (`None`: the control has a
/// topic but the BRD/Pengembang text was not read).
pub fn is_mandatory(control: &str, src: &ItccSource) -> Option<bool> {
    match topic(control) {
        None => Some(true),
        Some(_) if src.is_empty() => None,
        Some(kws) => Some(src.has_any(kws)),
    }
}

/// The evidence page the gold page names for a Mandatory control.
fn evidence(control: &str) -> &'static str {
    let t = bare(control);
    if t.contains("skenario deployment test") {
        "BADT & DT Summary"
    } else if t.contains("approval ba uat") {
        "BAA & UAT Summary"
    } else if t.contains("environment qa") || t.contains("deployment/migration") || t.contains("kontrol versi") {
        "SOP Verification"
    } else {
        "Scenario Detail & Screen Capture SIT dan UAT"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Col {
    Type,
    Done,
    NotDone,
    NotAvailable,
    Note,
}

fn column(f: &FieldInput) -> Option<Col> {
    let l = f.label.as_deref().unwrap_or("");
    let col = clean(l.rsplit_once(": ").map_or(l, |(_, c)| c)).trim_end_matches('*').trim().to_lowercase();
    match col.as_str() {
        "type" => Some(Col::Type),
        "keterangan" => Some(Col::Note),
        c if c.starts_with("tidak lengkap") => Some(Col::NotDone),
        c if c.starts_with("tidak tersedia") => Some(Col::NotAvailable),
        c if c.starts_with("lengkap") => Some(Col::Done),
        _ => None,
    }
}

fn suggest(mut d: FieldDraft, value: String, reason: String, sources: &[crate::services::context_retrieval::SourceRef]) -> FieldDraft {
    d.status = FieldStatus::Suggested;
    d.origin = Some(Origin::Composed);
    d.proposed = Some(value);
    d.reason = reason;
    d.sources = sources.to_vec();
    d
}

/// Draft one ITCC field. `row` = the control row the field sits in (`None` = outside the control table).
/// `sources` = the BRD and Pengembang page references the decision rests on.
pub fn draft_itcc(f: &FieldInput, row: Option<&ItccRow>, src: &ItccSource, sources: &[crate::services::context_retrieval::SourceRef]) -> FieldDraft {
    let skip = |why: &str| base(f, Some(SECTION), FieldStatus::Skipped, why.to_string());
    let Some(row) = row else { return skip("bagian tetap dari template, tidak diubah") };
    let Some(col) = column(f) else { return skip("teks tetap template (nomor, jenis, aktivitas, control risk); tidak diubah") };
    if !is_fillable(f.class) {
        return skip("bagian tetap dari template, tidak diubah");
    }
    if row.parent {
        return skip("baris judul; diisi pada sub-poinnya");
    }
    if col == Col::NotDone {
        return skip("diisi manual jika ada poin yang belum lengkap");
    }
    let d = base(f, Some(SECTION), FieldStatus::Missing, String::new());
    let Some(mandatory) = is_mandatory(&row.control, src) else {
        let mut d = d;
        d.reason = "page BRD/Pengembang tidak terbaca, Type tidak bisa ditentukan".into();
        return d;
    };
    let why = if topic(&row.control).is_none() {
        "kontrol inti QA: selalu Mandatory".to_string()
    } else if mandatory {
        "BRD/Pengembang menyebut topik poin ini".to_string()
    } else {
        "BRD/Pengembang tidak menyebut topik poin ini".to_string()
    };
    let why = format!("{why}; perlu konfirmasi user");
    match col {
        Col::Type => suggest(d, if mandatory { "Mandatory" } else { "Not Mandatory" }.into(), why, sources),
        Col::Done if mandatory => suggest(d, CHECK.into(), why, sources),
        Col::NotAvailable if !mandatory => suggest(d, CHECK.into(), why, sources),
        Col::Done | Col::NotAvailable => skip("kolom ini kosong untuk Type ini"),
        Col::Note if mandatory => suggest(d, format!("Evidence: {} (tautkan page-nya)", evidence(&row.control)), why, sources),
        Col::Note => suggest(d, NOT_RELATED.into(), why, sources),
        Col::NotDone => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::template::ContentClass;

    fn field(label: &str, class: ContentClass) -> FieldInput {
        FieldInput { key: "k".into(), section_path: vec![], label: Some(label.into()), class, existing: String::new() }
    }
    fn row(control: &str) -> ItccRow {
        ItccRow { control: control.into(), parent: false }
    }
    fn src(t: &str) -> ItccSource {
        ItccSource::new([t])
    }

    #[test]
    fn core_controls_are_always_mandatory() {
        let s = src("menu destroy kartu");
        for c in ["Terdapat environment QA yang tersedia selama durasi aktivitas SIT dan UAT", "Sudah dibuat skenario testing sesuai dengan proses bisnis", "Semua defect / bugs pada daftar defect / bugs yang ditemukan telah diatasi"] {
            assert_eq!(is_mandatory(c, &s), Some(true), "{c}");
        }
    }

    #[test]
    fn topic_controls_follow_the_source_text() {
        let yes = src("Fitur memakai input masking nomor kartu dan tablet tidak dipakai");
        let no = src("Menu laporan harian");
        assert_eq!(is_mandatory("\u{a0}\u{a0}- Input masking, a.l untuk no rekening, NPWP, dll", &yes), Some(true));
        assert_eq!(is_mandatory("\u{a0}\u{a0}- Input masking, a.l untuk no rekening, NPWP, dll", &no), Some(false));
        assert_eq!(is_mandatory("c. Test di perangkat tablet", &yes), Some(true));
        assert_eq!(is_mandatory("a. Test di platform Android", &yes), Some(false));
    }

    #[test]
    fn words_must_match_whole() {
        // "pin" must not match "pinjaman", "gl" must not match "global"
        let s = src("pinjaman global");
        assert_eq!(is_mandatory("b. Salah PIN", &s), Some(false));
        assert_eq!(is_mandatory("\u{a0}\u{a0}- GL Protect", &s), Some(false));
    }

    #[test]
    fn exact_rules_do_not_hit_longer_controls() {
        // "bisnis" is a card type only as a whole item, never inside "proses bisnis"
        let s = src("proses bisnis");
        assert_eq!(topic("- Bisnis"), topic("- Classic"));
        assert!(topic("Sudah dibuat skenario testing sesuai dengan proses bisnis").is_none());
        assert_eq!(is_mandatory("- Bisnis", &s), Some(false));
    }

    #[test]
    fn unknown_when_sources_empty() {
        assert_eq!(is_mandatory("c. Test di perangkat tablet", &src("")), None);
        assert_eq!(is_mandatory("Sudah dibuat skenario testing sesuai dengan proses bisnis", &src("")), Some(true));
    }

    #[test]
    fn mandatory_row_gets_type_check_and_evidence() {
        let s = src("x");
        let r = row("Terdapat environment QA yang tersedia selama durasi aktivitas SIT dan UAT");
        let t = draft_itcc(&field("Type", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert_eq!((t.status, t.proposed.as_deref()), (FieldStatus::Suggested, Some("Mandatory")));
        let ok = draft_itcc(&field("Lengkap / dilakukan", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert_eq!(ok.proposed.as_deref(), Some(CHECK));
        let na = draft_itcc(&field("Tidak Tersedia", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert_eq!((na.status, na.proposed), (FieldStatus::Skipped, None));
        let no = draft_itcc(&field("Tidak Lengkap / tidak dilakukan", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert_eq!(no.status, FieldStatus::Skipped);
        let n = draft_itcc(&field("Keterangan", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert!(n.proposed.unwrap().contains("SOP Verification"));
    }

    #[test]
    fn not_mandatory_row_gets_not_available_and_reason() {
        let s = src("menu laporan");
        let r = row("a. Test di platform Android");
        let t = draft_itcc(&field("Type", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert_eq!(t.proposed.as_deref(), Some("Not Mandatory"));
        assert_eq!(draft_itcc(&field("Lengkap / dilakukan", ContentClass::EmptyField), Some(&r), &s, &[]).status, FieldStatus::Skipped);
        assert_eq!(draft_itcc(&field("Tidak Tersedia", ContentClass::EmptyField), Some(&r), &s, &[]).proposed.as_deref(), Some(CHECK));
        assert_eq!(draft_itcc(&field("Keterangan", ContentClass::EmptyField), Some(&r), &s, &[]).proposed.as_deref(), Some(NOT_RELATED));
    }

    #[test]
    fn parent_rows_fixed_columns_and_protected_cells_are_skipped() {
        let s = src("x");
        let parent = ItccRow { control: "a. General Input".into(), parent: true };
        assert_eq!(draft_itcc(&field("Type", ContentClass::EmptyField), Some(&parent), &s, &[]).status, FieldStatus::Skipped);
        let r = row("Sudah dibuat skenario testing sesuai dengan proses bisnis");
        for label in ["No.", "Type Control Risk", "Aktivitas", "Sub Aktivitas", "Control Risk"] {
            let d = draft_itcc(&field(label, ContentClass::TemplateExample), Some(&r), &s, &[]);
            assert_eq!((d.status, d.proposed), (FieldStatus::Skipped, None), "{label}");
        }
        assert_eq!(draft_itcc(&field("Type", ContentClass::ReadOnly), Some(&r), &s, &[]).status, FieldStatus::Skipped);
        assert_eq!(draft_itcc(&field("Type", ContentClass::EmptyField), None, &s, &[]).status, FieldStatus::Skipped);
    }

    #[test]
    fn row_label_prefix_is_ignored() {
        let s = src("x");
        let r = row("Sudah dibuat skenario testing sesuai dengan proses bisnis");
        let d = draft_itcc(&field("12: Type", ContentClass::EmptyField), Some(&r), &s, &[]);
        assert_eq!(d.proposed.as_deref(), Some("Mandatory"));
    }

    #[test]
    fn the_real_template_rows_are_found() {
        use crate::models::template::ElementKind;
        let storage = std::fs::read_to_string(format!("{}/tests/fixtures/templates/itcc.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let els = crate::services::template_parser::parse_storage(&storage);
        let map = row_map(&els);
        let cells = || els.iter().filter(|e| e.kind == ElementKind::TableCell);
        let controls: Vec<&Element> = cells().filter(|e| is_control_header(e.label.as_deref())).collect();
        assert!(controls.len() >= 140, "control rows: {}", controls.len());
        let find = |t: &str| controls.iter().find(|e| clean(&e.text).contains(t)).map(|e| map[&e.key].clone()).unwrap_or_else(|| panic!("no row {t}"));
        assert!(find("Sudah terdapat daftar scenario testing").parent);
        assert!(find("General Input").parent);
        assert!(!find("Input NULL value").parent);
        assert!(!find("Terdapat environment QA").parent);
        // every Type cell sits in a control row and is a field the rules fill
        let types: Vec<&Element> = cells().filter(|e| e.label.as_deref() == Some("Type")).collect();
        assert_eq!(types.len(), controls.len());
        assert!(types.iter().all(|e| map.contains_key(&e.key)));
        let s = src("menu destroy kartu");
        let filled = types
            .iter()
            .filter(|e| {
                let r = &map[&e.key];
                let f = FieldInput { key: e.key.clone(), section_path: e.section_path.clone(), label: e.label.clone(), class: ContentClass::EmptyField, existing: e.text.clone() };
                draft_itcc(&f, Some(r), &s, &[]).status == FieldStatus::Suggested
            })
            .count();
        assert!(filled >= 100, "Type suggested for {filled} rows");
    }

    #[test]
    fn levels_mark_parent_rows() {
        use crate::models::template::ElementKind;
        use std::collections::BTreeMap;
        let el = |i: usize, label: &str, text: &str| Element {
            index: i,
            kind: ElementKind::TableCell,
            text: text.into(),
            section_path: vec![],
            label: Some(label.into()),
            attrs: BTreeMap::new(),
            formats: vec![],
            checked: None,
            key: format!("k{i}"),
        };
        let els = vec![
            el(0, "Control Risk", "Sudah terdapat daftar scenario testing"),
            el(1, "Type", ""),
            el(2, "Control Risk", "a. General Input"),
            el(3, "Type", ""),
            el(4, "Control Risk", "\u{a0}\u{a0}- Input NULL value"),
            el(5, "Type", ""),
            el(6, "Control Risk", "Sudah dilakukan tes tanpa koneksi"),
            el(7, "Type", ""),
        ];
        let m = row_map(&els);
        assert!(m["k1"].parent && m["k3"].parent);
        assert!(!m["k5"].parent && !m["k7"].parent);
        assert_eq!(m["k5"].control, "- Input NULL value");
        assert_eq!(m["k7"].control, "Sudah dilakukan tes tanpa koneksi");
    }
}

/// Opt-in measurement of how well the Type column can be decided, against real filled ITCC pages
/// (`tests/fixtures/gold/<project>/itcc`) with the real BRD and Pengembang pages of the same project.
/// ODPMDKCPD also has the SIT scenario titles (`jira_sit`), measured as an extra source.
/// Note: the topic rules (RULES) were first written while reading the CCPIABKKA page, so that project
/// is not an independent test of them; ODPMDKCPD is.
///
/// Run (needs the local Ollama; the model comes only from GEN_EVAL_MODEL, there is no default):
///   $env:GEN_EVAL_MODEL="embeddinggemma:latest"
///   cargo test --lib itcc_type_eval -j 1 -- --ignored --nocapture
#[cfg(test)]
mod eval_tests {
    use super::*;
    use crate::models::template::ElementKind;
    use serde_json::{json, Value};
    use std::collections::{HashMap, HashSet};

    fn gold_pages(project: &str, kind: &str) -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gold").join(project).join(kind);
        let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .map(|e| {
                let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
                (v["title"].as_str().unwrap().to_string(), v["body"].as_str().unwrap().to_string())
            })
            .collect();
        out.sort();
        out
    }

    /// Visible text of a storage page, one block (paragraph, list item, cell) per line.
    fn segments(html: &str, min_words: usize) -> Vec<String> {
        let re = |p: &str| regex::Regex::new(p).unwrap();
        let t = re(r"(?s)<ac:parameter[^>]*>.*?</ac:parameter>").replace_all(html, " ").to_string();
        let t = re(r"(?i)</(p|li|td|th|tr|h[1-6]|div|ac:task-body)>|<br\s*/?>").replace_all(&t, "\n").to_string();
        let t = re(r"<[^>]*>").replace_all(&t, " ").to_string();
        let t = t.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for line in t.lines() {
            let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if l.split_whitespace().count() >= min_words && seen.insert(l.clone()) {
                out.push(l.chars().take(600).collect());
            }
        }
        out
    }

    fn ollama_embed(model: &str, inputs: &[String]) -> Result<Vec<Vec<f64>>, String> {
        use std::io::{Read, Write};
        let body = json!({ "model": model, "input": inputs, "keep_alive": "10m" }).to_string();
        let mut s = std::net::TcpStream::connect("127.0.0.1:11434").map_err(|e| format!("Ollama: {e}"))?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(600))).ok();
        write!(s, "POST /api/embed HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        let pos = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no HTTP header")?;
        if !String::from_utf8_lossy(&buf[..pos]).lines().next().unwrap_or("").contains(" 200") {
            return Err(String::from_utf8_lossy(&buf[pos + 4..]).chars().take(200).collect());
        }
        let v: Value = serde_json::from_slice(&buf[pos + 4..]).map_err(|e| e.to_string())?;
        Ok(v["embeddings"].as_array().ok_or("no embeddings")?.iter().map(|e| e.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default()).collect())
    }

    /// Embeddings through a file cache in the temp dir, 32 texts per call.
    fn embed_all(model: &str, texts: &[String]) -> Vec<Vec<f64>> {
        let safe: String = model.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let path = std::env::temp_dir().join(format!("qab_itcc_eval_cache_{safe}.json"));
        let mut cache: HashMap<String, Vec<f64>> = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let missing: Vec<String> = texts.iter().filter(|t| !cache.contains_key(*t)).cloned().collect::<HashSet<_>>().into_iter().collect();
        for chunk in missing.chunks(32) {
            let vs = ollama_embed(model, chunk).unwrap_or_else(|e| panic!("embed: {e}"));
            assert_eq!(vs.len(), chunk.len());
            for (t, v) in chunk.iter().zip(vs) {
                cache.insert(t.clone(), v);
            }
        }
        if !missing.is_empty() {
            let _ = std::fs::write(&path, serde_json::to_string(&cache).unwrap());
        }
        texts.iter().map(|t| cache[t].clone()).collect()
    }

    fn cos(a: &[f64], b: &[f64]) -> f64 {
        let (mut d, mut x, mut y) = (0.0, 0.0, 0.0);
        for (p, q) in a.iter().zip(b) {
            d += p * q;
            x += p * p;
            y += q * q;
        }
        if x == 0.0 || y == 0.0 { 0.0 } else { d / (x.sqrt() * y.sqrt()) }
    }

    struct GoldRow {
        control: String,
        context: String,
        gold: bool,
    }

    /// Control rows of the real filled page with their Type ("Mandatory" = true). Heading rows are left out.
    fn gold_rows(project: &str) -> Vec<GoldRow> {
        let page = gold_pages(project, "itcc").remove(0);
        let els = crate::services::template_parser::parse_storage(&page.1);
        let map = row_map(&els);
        let mut rows: Vec<GoldRow> = Vec::new();
        let mut keep: Vec<bool> = Vec::new();
        let (mut l1, mut l2) = (String::new(), String::new());
        let mut parent = false;
        for e in els.iter().filter(|e| e.kind == ElementKind::TableCell) {
            if is_control_header(e.label.as_deref()) {
                let c = clean(&e.text);
                let ctx = match level(&c) {
                    1 => { l1 = c.clone(); l2.clear(); String::new() }
                    2 => { l2 = c.clone(); l1.clone() }
                    _ => format!("{l1} {l2}"),
                };
                parent = map.get(&e.key).is_some_and(|r| r.parent);
                rows.push(GoldRow { control: c, context: ctx, gold: false });
                keep.push(false);
            } else if e.label.as_deref() == Some("Type") && !parent {
                let t = clean(&e.text).to_lowercase();
                if let (Some(r), Some(k)) = (rows.last_mut(), keep.last_mut()) {
                    if t == "mandatory" || t == "not mandatory" {
                        r.gold = t == "mandatory";
                        *k = true;
                    }
                }
            }
        }
        rows.into_iter().zip(keep).filter(|(_, k)| *k).map(|(r, _)| r).collect()
    }

    type Variant = (&'static str, Box<dyn Fn(&GoldRow) -> String>);

    fn variants() -> [Variant; 2] {
        [
            ("A: teks poin saja", Box::new(|r: &GoldRow| bare(&r.control))),
            ("B: poin dan induknya", Box::new(|r: &GoldRow| format!("{} {}", clean(&r.context).to_lowercase(), bare(&r.control)).trim().to_string())),
        ]
    }

    /// One source set against one project's gold page. Returns the report text.
    fn measure(project: &str, label: &str, kinds: &[&str], model: &str, rows: &[GoldRow]) -> String {
        let segs: Vec<String> = kinds
            .iter()
            .flat_map(|k| gold_pages(project, k))
            .flat_map(|(_, b)| segments(&b, if *kinds.last().unwrap() == "jira_sit" && b.matches("<p>").count() > 20 && b.len() < 6000 { 2 } else { 4 }))
            .collect();
        let src = ItccSource::new(segs.iter().map(String::as_str));
        let (topic_rows, core_rows): (Vec<&GoldRow>, Vec<&GoldRow>) = rows.iter().partition(|r| topic(&r.control).is_some());
        let mut md = String::new();
        let mut say = |s: String| {
            println!("{s}");
            md.push_str(&s);
            md.push('\n');
        };
        say(format!("## {project}: {label}\n"));
        say(format!("Sumber: {} potongan teks. Baris dinilai: {} ({} berpokok topik, {} inti).\n", segs.len(), rows.len(), topic_rows.len(), core_rows.len()));
        let core_m = core_rows.iter().filter(|r| r.gold).count();
        say(format!("Baris inti (aturan: selalu Mandatory): di referensi Mandatory {core_m}, Not Mandatory {}. Benar {:.0}%.", core_rows.len() - core_m, 100.0 * core_m as f64 / core_rows.len().max(1) as f64));
        let gm = topic_rows.iter().filter(|r| r.gold).count();
        say(format!("Baris berpokok topik: Mandatory {gm}, Not Mandatory {}. Selalu Not Mandatory benar {:.0}%, selalu Mandatory benar {:.0}%.\n", topic_rows.len() - gm, 100.0 * (topic_rows.len() - gm) as f64 / topic_rows.len().max(1) as f64, 100.0 * gm as f64 / topic_rows.len().max(1) as f64));

        let n = topic_rows.len().max(1) as f64;
        let stat = |pred: &[bool]| {
            let tp = pred.iter().zip(&topic_rows).filter(|(p, r)| **p && r.gold).count();
            let fp = pred.iter().zip(&topic_rows).filter(|(p, r)| **p && !r.gold).count();
            let fn_ = pred.iter().zip(&topic_rows).filter(|(p, r)| !**p && r.gold).count();
            (pred.len() - fp - fn_, tp, fp, fn_)
        };
        let kw: Vec<bool> = topic_rows.iter().map(|r| is_mandatory(&r.control, &src).unwrap_or(false)).collect();
        let (a, tp, fp, f) = stat(&kw);
        say(format!("Cara 1, kata kunci: benar {a} dari {} ({:.0}%); tepat Mandatory {tp}, salah Mandatory {fp}, terlewat Mandatory {f}.\n", topic_rows.len(), 100.0 * a as f64 / n));

        let seg_in: Vec<String> = segs.iter().map(|s| format!("title: none | text: {s}")).collect();
        let sv = embed_all(model, &seg_in);
        say(format!("Cara 2, embedding ({model}). Tiap sel: benar (tepat Mandatory / salah Mandatory / terlewat Mandatory).\n"));
        say("| Batas | A: teks poin saja | B: poin dan induknya |\n|---|---|---|".into());
        let mut scored: Vec<(&str, Vec<(f64, usize)>)> = Vec::new();
        for (name, f) in variants().iter() {
            let q: Vec<String> = topic_rows.iter().map(|r| format!("task: search result | query: {}", f(r))).collect();
            let qv = embed_all(model, &q);
            scored.push((name, qv.iter().map(|v| sv.iter().enumerate().map(|(i, x)| (cos(v, x), i)).fold((-1.0, 0), |a, b| if b.0 > a.0 { b } else { a })).collect()));
        }
        let mut best: (usize, f64, usize) = (0, 0.3, 0);
        let mut thr = 0.30;
        while thr <= 0.851 {
            let mut cells = Vec::new();
            for (vi, (_, s)) in scored.iter().enumerate() {
                let pred: Vec<bool> = s.iter().map(|(sc, _)| *sc >= thr).collect();
                let (a, tp, fp, f) = stat(&pred);
                cells.push(format!("{a} ({:.0}%) ({tp}/{fp}/{f})", 100.0 * a as f64 / n));
                if a > best.0 {
                    best = (a, thr, vi);
                }
            }
            say(format!("| {thr:.2} | {} | {} |", cells[0], cells[1]));
            thr += 0.05;
        }
        say(format!("\nTerbaik: varian {} pada batas {:.2}: {} benar dari {}. Batas dipilih dari data yang sama dengan penilaian, jadi agak optimistis.\n", scored[best.2].0, best.1, best.0, topic_rows.len()));
        say("Baris yang salah pada hasil terbaik:\n\n| Poin | Referensi | Skor | Potongan sumber terdekat |\n|---|---|---|---|".into());
        let mut shown = 0;
        for (r, (sc, i)) in topic_rows.iter().zip(&scored[best.2].1) {
            if (*sc >= best.1) != r.gold && shown < 25 {
                shown += 1;
                say(format!("| {} | {} | {:.2} | {} |", bare(&r.control).chars().take(60).collect::<String>(), if r.gold { "Mandatory" } else { "Not Mandatory" }, sc, segs[*i].chars().take(90).collect::<String>().replace('|', "/")));
            }
        }
        say(String::new());
        md
    }

    /// One blocking generate call to the local Ollama (JSON answer, temperature 0, small context).
    fn ollama_generate(model: &str, prompt: &str) -> Result<String, String> {
        use std::io::{Read, Write};
        let body = json!({ "model": model, "prompt": prompt, "stream": false, "format": "json", "keep_alive": "10m",
            "options": { "temperature": 0, "num_predict": 60, "num_ctx": 2048 } })
        .to_string();
        let mut s = std::net::TcpStream::connect("127.0.0.1:11434").map_err(|e| format!("Ollama: {e}"))?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(600))).ok();
        write!(s, "POST /api/generate HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        let pos = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no HTTP header")?;
        if !String::from_utf8_lossy(&buf[..pos]).lines().next().unwrap_or("").contains(" 200") {
            return Err(String::from_utf8_lossy(&buf[pos + 4..]).chars().take(200).collect());
        }
        let v: Value = serde_json::from_slice(&buf[pos + 4..]).map_err(|e| e.to_string())?;
        Ok(v["response"].as_str().unwrap_or("").to_string())
    }

    /// Cara 3: for each topic row the best source blocks (by embedding) go to a local LLM that says whether
    /// one of them shows the point was tested or built. The answer counts only if it names one of the blocks
    /// it was given. Answers are cached in the temp dir, so a stopped run continues where it ended.
    ///
    ///   $env:GEN_EVAL_MODEL="embeddinggemma:latest"; $env:GEN_EVAL_LLM_MODEL="<LLM installed in Ollama>"
    ///   cargo test --lib itcc_type_eval_llm -j 1 -- --ignored --nocapture
    #[test]
    #[ignore]
    fn itcc_type_eval_llm() {
        let model = std::env::var("GEN_EVAL_MODEL").ok().filter(|m| !m.trim().is_empty()).expect("set GEN_EVAL_MODEL");
        let llm = std::env::var("GEN_EVAL_LLM_MODEL").ok().filter(|m| !m.trim().is_empty()).expect("set GEN_EVAL_LLM_MODEL (no default)");
        let project = std::env::var("GEN_EVAL_PROJECT").unwrap_or_else(|_| "odpmdkcpd".into());
        let kinds: Vec<&str> = if project == "odpmdkcpd" { vec!["brd", "pengembang", "jira_sit"] } else { vec!["brd", "pengembang"] };
        let segs: Vec<String> = kinds.iter().flat_map(|k| gold_pages(&project, k)).flat_map(|(_, b)| segments(&b, 4)).collect();
        let rows = gold_rows(&project);
        let topic_rows: Vec<&GoldRow> = rows.iter().filter(|r| topic(&r.control).is_some()).collect();
        let seg_in: Vec<String> = segs.iter().map(|s| format!("title: none | text: {s}")).collect();
        let sv = embed_all(&model, &seg_in);
        let q: Vec<String> = topic_rows.iter().map(|r| format!("task: search result | query: {}", bare(&r.control))).collect();
        let qv = embed_all(&model, &q);

        let safe: String = llm.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let cache_path = std::env::temp_dir().join(format!("qab_itcc_llm_cache_{safe}.json"));
        let mut cache: HashMap<String, String> = std::fs::read_to_string(&cache_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let started = std::time::Instant::now();
        let mut calls = 0usize;
        let mut preds: Vec<(bool, usize, Vec<usize>)> = Vec::new(); // (mandatory, named block, offered blocks)
        for (r, v) in topic_rows.iter().zip(&qv) {
            let mut order: Vec<(f64, usize)> = sv.iter().enumerate().map(|(i, x)| (cos(v, x), i)).collect();
            order.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
            let offered: Vec<usize> = order.iter().take(8).map(|(_, i)| *i).collect();
            let blocks: String = offered.iter().enumerate().map(|(n, i)| format!("[{}] {}\n", n + 1, segs[*i].chars().take(220).collect::<String>())).collect();
            let prompt = format!(
                "Kamu QA. Poin checklist: \"{}\"\n\nTeks dari dokumen proyek ini:\n{blocks}\nApakah salah satu teks di atas menunjukkan bahwa hal pada poin checklist ini diuji atau dikerjakan di proyek ini? Skenario test yang menguji hal yang sama maknanya juga dihitung. Jawab hanya JSON: {{\"mandatory\": true atau false, \"nomor\": nomor teks bukti, atau 0}}",
                clean(&r.control)
            );
            let answer = match cache.get(&prompt) {
                Some(a) => a.clone(),
                None => {
                    let a = ollama_generate(&llm, &prompt).unwrap_or_else(|e| panic!("generate: {e}"));
                    cache.insert(prompt.clone(), a.clone());
                    let _ = std::fs::write(&cache_path, serde_json::to_string(&cache).unwrap());
                    calls += 1;
                    println!("[{}/{}] {:.0}s {}", calls, topic_rows.len(), started.elapsed().as_secs_f64(), a.replace('\n', " "));
                    a
                }
            };
            let j: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
            let yes = j["mandatory"].as_bool().unwrap_or(false);
            let nomor = j["nomor"].as_u64().unwrap_or(0) as usize;
            let grounded = yes && (1..=offered.len()).contains(&nomor);
            preds.push((grounded, if grounded { offered[nomor - 1] } else { 0 }, offered));
        }
        let n = topic_rows.len();
        let tp = preds.iter().zip(&topic_rows).filter(|(p, r)| p.0 && r.gold).count();
        let fp = preds.iter().zip(&topic_rows).filter(|(p, r)| p.0 && !r.gold).count();
        let fn_ = preds.iter().zip(&topic_rows).filter(|(p, r)| !p.0 && r.gold).count();
        let gm = topic_rows.iter().filter(|r| r.gold).count();
        let mut md = format!("## Cara 3, LLM ({llm}), {project}\n\nBaris berpokok topik: {n} (Mandatory {gm}). Benar {} ({:.0}%); tepat Mandatory {tp}, salah Mandatory {fp}, terlewat Mandatory {fn_}. Selalu Not Mandatory benar {:.0}%. Jawaban tanpa nomor teks yang sah dihitung Not Mandatory.\n\n| Poin | Referensi | LLM | Teks yang disebut |\n|---|---|---|---|\n", n - fp - fn_, 100.0 * (n - fp - fn_) as f64 / n as f64, 100.0 * (n - gm) as f64 / n as f64);
        for (r, p) in topic_rows.iter().zip(&preds) {
            if p.0 != r.gold {
                md.push_str(&format!("| {} | {} | {} | {} |\n", bare(&r.control).chars().take(60).collect::<String>(), if r.gold { "Mandatory" } else { "Not Mandatory" }, if p.0 { "Mandatory" } else { "Not Mandatory" }, if p.0 { segs[p.1].chars().take(90).collect::<String>().replace('|', "/") } else { String::new() }));
            }
        }
        println!("{md}");
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../tools/generate-eval/report_ITCC_type_llm_{project}.md"));
        std::fs::write(&out, md).unwrap();
    }

    /// Cara 1 only (no Ollama): the keyword rules against the gold pages, with the BRD left in or out of the source.
    ///   cargo test --lib itcc_keyword_eval -j 1 -- --ignored --nocapture
    #[test]
    #[ignore]
    fn itcc_keyword_eval() {
        for (project, sets) in [
            ("ccpiabkka", vec![("BRD + Pengembang", vec!["brd", "pengembang"]), ("Pengembang saja (tanpa BRD)", vec!["pengembang"])]),
            ("odpmdkcpd", vec![
                ("BRD + Pengembang", vec!["brd", "pengembang"]),
                ("BRD + Pengembang + skenario SIT", vec!["brd", "pengembang", "jira_sit"]),
                ("Pengembang + skenario SIT (tanpa BRD)", vec!["pengembang", "jira_sit"]),
            ]),
        ] {
            let rows = gold_rows(project);
            let topic_rows: Vec<&GoldRow> = rows.iter().filter(|r| topic(&r.control).is_some()).collect();
            for (label, kinds) in sets {
                let segs: Vec<String> = kinds.iter().flat_map(|k| gold_pages(project, k)).flat_map(|(_, b)| segments(&b, 2)).collect();
                let src = ItccSource::new(segs.iter().map(String::as_str));
                let pred: Vec<bool> = topic_rows.iter().map(|r| is_mandatory(&r.control, &src).unwrap_or(false)).collect();
                let tp = pred.iter().zip(&topic_rows).filter(|(p, r)| **p && r.gold).count();
                let fp = pred.iter().zip(&topic_rows).filter(|(p, r)| **p && !r.gold).count();
                let fn_ = pred.iter().zip(&topic_rows).filter(|(p, r)| !**p && r.gold).count();
                let n = topic_rows.len();
                println!("{project} | {label}: benar {} dari {n} ({:.0}%); tepat Mandatory {tp}, salah Mandatory {fp}, terlewat Mandatory {fn_}", n - fp - fn_, 100.0 * (n - fp - fn_) as f64 / n as f64);
                for (p, r) in pred.iter().zip(&topic_rows) {
                    if *p != r.gold {
                        println!("    {} -> {}: {}", if r.gold { "Mandatory" } else { "Not Mandatory" }, if *p { "Mandatory" } else { "Not Mandatory" }, bare(&r.control).chars().take(70).collect::<String>());
                    }
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn itcc_type_eval() {
        let model = std::env::var("GEN_EVAL_MODEL").ok().filter(|m| !m.trim().is_empty()).expect("set GEN_EVAL_MODEL (embedding model installed in Ollama)");
        let mut md = String::from("# Evaluasi Type ITCC\n\nPembanding: halaman ITCC yang sudah terisi benar. Cara 3 (LLM) belum diukur.\n\n");
        for (project, sets) in [
            ("ccpiabkka", vec![("BRD + Pengembang", vec!["brd", "pengembang"])]),
            ("odpmdkcpd", vec![("BRD + Pengembang", vec!["brd", "pengembang"]), ("BRD + Pengembang + judul skenario SIT", vec!["brd", "pengembang", "jira_sit"])]),
        ] {
            let rows = gold_rows(project);
            for (label, kinds) in sets {
                md.push_str(&measure(project, label, &kinds, &model, &rows));
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/generate-eval/report_ITCC_type.md");
        std::fs::write(&out, md).unwrap();
    }
}
