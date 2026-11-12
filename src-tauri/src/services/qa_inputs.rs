//! "Isian QA": values only QA knows (test data, tools, period, ...), typed once per project
//! and used by Generate as Composed, Suggested values. Stored locally per `project_id`, never in
//! Confluence. PIC, DAST and Pentest tickets are not here: the user types them in review.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// One input of the form: key, Indonesian label, hint.
pub struct InputField {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

/// Data, tools and period differ per phase in real QA documents (DT runs on production data and
/// other tools), so they have one input per phase. The rest is shared.
pub const INPUT_FIELDS: [InputField; 15] = [
    InputField { key: "test_data_sit", label: "Data uji SIT", hint: "Data yang dipakai saat SIT, mis. data nasabah dummy, data parameter" },
    InputField { key: "test_data_uat", label: "Data uji UAT", hint: "Data yang dipakai saat UAT, biasanya data seperti SIT atau data user" },
    InputField { key: "test_data_dt", label: "Data uji DT (Deployment Test)", hint: "Biasanya data production" },
    InputField { key: "test_tools_sit", label: "Aplikasi / tools uji SIT", hint: "Mis. aplikasi web, SQL client, Postman, spreadsheet" },
    InputField { key: "test_tools_uat", label: "Aplikasi / tools uji UAT", hint: "Aplikasi dan tools yang dipakai user saat UAT" },
    InputField { key: "test_tools_dt", label: "Aplikasi / tools uji DT", hint: "Tools di production, mis. browser, SQL client production" },
    InputField { key: "test_period_sit", label: "Periode / tahap uji SIT", hint: "Tahap yang membutuhkan data/environment SIT, mis. SIT, UAT, Deployment" },
    InputField { key: "test_period_uat", label: "Periode / tahap uji UAT", hint: "Mis. UAT, Deployment" },
    InputField { key: "test_period_dt", label: "Periode / tahap uji DT", hint: "Biasanya Deployment" },
    InputField { key: "resetting_needs", label: "Kebutuhan reset data", hint: "Apakah data perlu di-reset saat test, mis. Tidak Dibutuhkan" },
    InputField { key: "archiving", label: "Arsip / pemusnahan data", hint: "Perlakuan data setelah test, mis. Archived" },
    InputField { key: "data_responsibility_sit", label: "Penanggung jawab data uji SIT", hint: "Fungsi atau tim yang menyiapkan data SIT, bukan nama orang (PIC diisi manual)" },
    InputField { key: "data_responsibility_uat", label: "Penanggung jawab data uji UAT", hint: "Fungsi atau tim yang menyiapkan data UAT" },
    InputField { key: "data_responsibility_dt", label: "Penanggung jawab data uji DT", hint: "Biasanya tim bisnis pemilik data production" },
    InputField { key: "env_responsibility", label: "Penanggung jawab environment", hint: "Fungsi yang menyiapkan aplikasi/tools uji, mis. Product Tester (sama untuk semua fase)" },
];

/// Inputs that have one value per phase (`<base>_sit`, `<base>_uat`, `<base>_dt`).
pub const PHASED: [&str; 4] = ["test_data", "test_tools", "test_period", "data_responsibility"];
/// Keys saved before a split, and the inputs an old value fills. Read on load, kept on save, never shown.
pub const LEGACY: [(&str, &[&str]); 4] = [
    ("test_data", &["test_data_sit", "test_data_uat", "test_data_dt"]),
    ("test_tools", &["test_tools_sit", "test_tools_uat", "test_tools_dt"]),
    ("test_period", &["test_period_sit", "test_period_uat", "test_period_dt"]),
    ("responsibility", &["data_responsibility_sit", "data_responsibility_uat", "data_responsibility_dt", "env_responsibility"]),
];

/// Template field (column, else row name; case-insensitive, '*' ignored) -> input base key.
/// Checked in order; a field matches when its name equals or starts with the pattern.
pub const MAPPING: [(&str, &str); 7] = [
    ("test data requirement", "test_data"),
    ("test data", "test_data"),
    ("hardware / software", "test_tools"),
    ("period needed", "test_period"),
    ("resetting needs", "resetting_needs"),
    ("archiving or disposal", "archiving"),
    ("responsibility", "responsibility"),
];

/// The display name of the source in previews and audit.
pub const SOURCE_NAME: &str = "Isian QA";
pub const MAX_LEN: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QaInputs(pub BTreeMap<String, String>);

fn norm(s: &str) -> String {
    s.trim().trim_end_matches('*').trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Input key for a field label ("Row: Column" or "Column"). The column decides; a generic column
/// ("Information") falls back to the row name.
pub fn key_for(label: Option<&str>) -> Option<&'static str> {
    let label = label?;
    let (row, col) = label.rsplit_once(": ").unwrap_or(("", label));
    let find = |name: &str| {
        let n = norm(name);
        MAPPING.iter().find(|(p, _)| !n.is_empty() && (n == *p || n.starts_with(p))).map(|(_, k)| *k)
    };
    find(col).or_else(|| if matches!(norm(col).as_str(), "information" | "informasi" | "keterangan") { find(row) } else { None })
}

/// The stored key for a field of template `template_id` (tmp / sit / uat / dt): the phase comes
/// from the template the page is generated from, never from the text. TMP has no per-phase test
/// data in real documents; if a TMP field ever maps to a phased input it uses the SIT one.
pub fn phase_key(base: &'static str, template_id: &str) -> &'static str {
    let phase = match template_id.to_lowercase().as_str() {
        "uat" => "uat",
        "dt" => "dt",
        _ => "sit",
    };
    match (base, phase) {
        ("test_data", "sit") => "test_data_sit",
        ("test_data", "uat") => "test_data_uat",
        ("test_data", "dt") => "test_data_dt",
        ("test_tools", "sit") => "test_tools_sit",
        ("test_tools", "uat") => "test_tools_uat",
        ("test_tools", "dt") => "test_tools_dt",
        ("test_period", "sit") => "test_period_sit",
        ("test_period", "uat") => "test_period_uat",
        ("test_period", "dt") => "test_period_dt",
        ("data_responsibility", "sit") => "data_responsibility_sit",
        ("data_responsibility", "uat") => "data_responsibility_uat",
        ("data_responsibility", "dt") => "data_responsibility_dt",
        _ => base,
    }
}

pub fn input_label(key: &str) -> &'static str {
    INPUT_FIELDS.iter().find(|f| f.key == key).map(|f| f.label).unwrap_or("Isian QA")
}

/// Input key for a field of template `template_id` with headings `section_path`. "Responsibility"
/// means who prepares the data in the test data table (differs per phase: DT data is production)
/// and who prepares the environment in the environment table (the same in every phase).
pub fn field_key(label: Option<&str>, section_path: &[String], template_id: &str) -> Option<&'static str> {
    let base = key_for(label)?;
    let base = if base == "responsibility" {
        let sec = section_path.last().map(|s| s.to_lowercase()).unwrap_or_default();
        if sec.contains("environment") { "env_responsibility" } else { "data_responsibility" }
    } else {
        base
    };
    Some(phase_key(base, template_id))
}

/// Plain text only: control characters dropped, whitespace collapsed per line, length capped.
/// XML escaping happens when the value is written into the page (`qa_store::render_body`).
pub fn sanitize(v: &str) -> String {
    let lines: Vec<String> = v
        .lines()
        .map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n").chars().take(MAX_LEN).collect()
}

impl QaInputs {
    /// Known keys only, sanitized, empty values dropped.
    pub fn clean(raw: &BTreeMap<String, String>) -> Self {
        Self(
            raw.iter()
                .filter(|(k, _)| INPUT_FIELDS.iter().any(|f| f.key == k.as_str()))
                .map(|(k, v)| (k.clone(), sanitize(v)))
                .filter(|(_, v)| !v.is_empty())
                .collect(),
        )
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str).filter(|v| !v.trim().is_empty())
    }

    /// An old single value (saved before the per-phase split) fills every empty phase of its input.
    fn migrate(mut self) -> Self {
        for (old_key, new_keys) in LEGACY {
            let Some(old) = self.0.get(old_key).cloned().filter(|v| !v.trim().is_empty()) else { continue };
            for k in new_keys {
                if self.get(k).is_none() {
                    self.0.insert(k.to_string(), old.clone());
                }
            }
        }
        self
    }

    /// The values the form shows: current keys only.
    pub fn visible(&self) -> Self {
        Self(self.0.iter().filter(|(k, _)| INPUT_FIELDS.iter().any(|f| f.key == k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect())
    }
}

/// All projects' inputs, one JSON file. A missing or broken file reads as empty.
pub fn load_all(path: &Path) -> BTreeMap<String, QaInputs> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Inputs of one project, with old single values migrated to the per-phase inputs.
pub fn load(path: &Path, project_id: &str) -> QaInputs {
    load_all(path).remove(project_id).unwrap_or_default().migrate()
}

pub fn save(path: &Path, project_id: &str, raw: &BTreeMap<String, String>) -> Result<QaInputs, String> {
    if project_id.trim().is_empty() {
        return Err("project_id is required".into());
    }
    let mut all = load_all(path);
    let mut clean = QaInputs::clean(raw);
    // The old single values stay in the file as `_legacy_<key>` (never shown, never lost). After this
    // first save the form owns every phase, so a phase the user clears stays empty.
    if let Some(prev) = all.get(project_id) {
        for (k, _) in LEGACY {
            if let Some(v) = prev.0.get(k).or_else(|| prev.0.get(&format!("_legacy_{k}"))) {
                clean.0.insert(format!("_legacy_{k}"), v.clone());
            }
        }
    }
    all.insert(project_id.to_string(), clean.clone());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(clean.migrate().visible())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_map_to_inputs_by_column_then_generic_row() {
        assert_eq!(key_for(Some("Test Data Requirement *")), Some("test_data"));
        assert_eq!(key_for(Some("Test Data *: Information")), Some("test_data"));
        assert_eq!(key_for(Some("Hardware / Software")), Some("test_tools"));
        assert_eq!(key_for(Some("Period Needed")), Some("test_period"));
        assert_eq!(key_for(Some("Resetting Needs")), Some("resetting_needs"));
        assert_eq!(key_for(Some("Archiving or Disposal")), Some("archiving"));
        assert_eq!(key_for(Some("Responsibility *")), Some("responsibility"));
        let data = vec!["3. Test Data & Environment DT".to_string(), "3.1 Test Data Requirement & Readiness DT".to_string()];
        let env = vec!["3. Test Data & Environment DT".to_string(), "3.2 Test Environment Requirement and Readiness DT".to_string()];
        assert_eq!(field_key(Some("Responsibility *"), &data, "dt"), Some("data_responsibility_dt"));
        assert_eq!(field_key(Some("Responsibility *"), &data, "sit"), Some("data_responsibility_sit"));
        assert_eq!(field_key(Some("Responsibility *"), &env, "dt"), Some("env_responsibility"));
        assert_eq!(field_key(Some("Test Data Requirement *"), &data, "uat"), Some("test_data_uat"));
        // the column decides; a non-generic column is never re-routed by its row
        assert_eq!(key_for(Some("Test Data: Readiness Status")), None);
        assert_eq!(key_for(Some("Exit Criteria: Information")), None);
        assert_eq!(key_for(None), None);
        // every mapped key is a form input, directly or per phase
        for tpl in ["tmp", "sit", "uat", "dt"] {
            for sec in [&data, &env] {
                assert!(MAPPING.iter().all(|(p, _)| INPUT_FIELDS.iter().any(|f| Some(f.key) == field_key(Some(p), sec, tpl))), "{tpl}");
            }
        }
        assert_eq!((phase_key("test_data", "SIT"), phase_key("test_data", "uat"), phase_key("test_data", "dt")), ("test_data_sit", "test_data_uat", "test_data_dt"));
        assert_eq!(phase_key("test_data", "tmp"), "test_data_sit");
        assert_eq!(phase_key("resetting_needs", "dt"), "resetting_needs");
    }

    #[test]
    fn inputs_are_sanitized_stored_per_project_and_reloaded() {
        let p = std::env::temp_dir().join(format!("qab_inputs_{}", uuid::Uuid::new_v4())).join("qa_inputs.json");
        let raw = BTreeMap::from([
            ("test_data_sit".to_string(), "  Data   Nasabah\u{0007}\n\n Data Whitelist ".to_string()),
            ("unknown".to_string(), "dropped".to_string()),
            ("test_tools".to_string(), "   ".to_string()),
            ("archiving".to_string(), "x".repeat(MAX_LEN + 50)),
        ]);
        let saved = save(&p, "P1", &raw).unwrap();
        assert_eq!(saved.get("test_data_sit"), Some("Data Nasabah\nData Whitelist"));
        assert_eq!((saved.get("unknown"), saved.get("test_tools")), (None, None));
        assert_eq!(saved.get("archiving").unwrap().chars().count(), MAX_LEN);
        save(&p, "P2", &BTreeMap::from([("test_data_dt".to_string(), "lain".to_string())])).unwrap();
        assert_eq!(load(&p, "P1"), saved);
        assert_eq!(load(&p, "P2").get("test_data_dt"), Some("lain"));
        assert_eq!(load(&p, "P3"), QaInputs::default());
        assert!(save(&p, " ", &raw).is_err());
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn an_old_single_value_fills_every_phase_and_is_never_lost() {
        let p = std::env::temp_dir().join(format!("qab_inputs_{}", uuid::Uuid::new_v4())).join("qa_inputs.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, r#"{"P1":{"test_data":"Data Nasabah","test_tools":"Chrome","archiving":"Archived","responsibility":"Product Tester"}}"#).unwrap();
        let v = load(&p, "P1");
        for k in ["test_data_sit", "test_data_uat", "test_data_dt"] {
            assert_eq!(v.get(k), Some("Data Nasabah"), "{k}");
        }
        assert_eq!((v.get("test_tools_dt"), v.get("archiving")), (Some("Chrome"), Some("Archived")));
        for k in ["data_responsibility_sit", "data_responsibility_uat", "data_responsibility_dt", "env_responsibility"] {
            assert_eq!(v.get(k), Some("Product Tester"), "{k}");
        }
        // the user changes DT only: the other phases keep the migrated value, the old key stays in the file
        let mut form = v.visible().0;
        form.insert("test_data_dt".into(), "Data production".into());
        let saved = save(&p, "P1", &form).unwrap();
        assert_eq!((saved.get("test_data_sit"), saved.get("test_data_dt")), (Some("Data Nasabah"), Some("Data production")));
        assert!(saved.get("test_data").is_none(), "old key is not shown");
        assert_eq!(load_all(&p)["P1"].0.get("_legacy_test_data").map(String::as_str), Some("Data Nasabah"));
        // a phase the user cleared stays empty: migration ran once, on the first load
        let mut form = saved.0.clone();
        form.insert("test_data_uat".into(), String::new());
        save(&p, "P1", &form).unwrap();
        let v = load(&p, "P1");
        assert_eq!((v.get("test_data_uat"), v.get("test_data_sit")), (None, Some("Data Nasabah")));
        assert_eq!(load_all(&p)["P1"].0.get("_legacy_test_data").map(String::as_str), Some("Data Nasabah"));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
