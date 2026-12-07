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
    ("input null value", false, &["null"]),
    ("input zero value", false, &["zero", "nol"]),
    ("sql injection", false, &["sql injection", "injection", "html"]),
    ("special character", false, &["karakter khusus", "special character", "simbol"]),
    ("input masking", false, &["masking", "npwp", "nomor rekening", "no rekening", "nomor kartu", "no kartu", "nik"]),
    ("sangat tua", false, &["tahun 1900", "tanggal lahir", "backdate", "back date"]),
    ("lebih besar dari saat ini", false, &["future date", "tanggal mendatang", "tanggal lebih besar"]),
    ("separator ribuan", false, &["nominal", "desimal", "amount"]),
    ("regional setting", false, &["nominal", "desimal", "amount"]),
    ("input data negatif", false, &["negatif", "negative"]),
    ("melebihi limit", false, &["nominal", "limit", "amount"]),
    ("maintenance bisnis parameter", false, &["parameter"]),
    ("maintenance technical parameter", false, &["parameter teknis", "technical parameter", "konfigurasi"]),
    ("pengecekan sesuai dengan limit", false, &["limit"]),
    ("pengecekan dengan limit user", false, &["limit"]),
    ("platform android", false, &["android"]),
    ("platform ios", false, &["ios", "iphone"]),
    ("perangkat tablet", false, &["tablet"]),
    ("automatic testing tools", false, &["automation", "otomasi", "automatic testing"]),
    ("melewati limit", false, &["mcs", "pengawasan bertingkat", "multi level"]),
    ("trx bulk", false, &["bulk"]),
    ("upload file yang sama", false, &["upload"]),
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
