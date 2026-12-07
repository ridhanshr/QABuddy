//! Project code typed by the user, the project list built from stored data, and the document id
//! suggestion. Pure functions plus a tiny "recent projects" file. Settings keys play no part.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

pub const MIN_LEN: usize = 2;
pub const MAX_LEN: usize = 40;
const MAX_RECENT: usize = 10;

/// Trim, upper-case, then allow only A-Z, 0-9, '-' and '_' (2 to 40 chars). Blank is refused (FR-001).
pub fn normalize_project(raw: &str) -> Result<String, String> {
    let p = raw.trim().to_uppercase();
    if p.is_empty() {
        return Err("Kode project wajib diisi.".into());
    }
    let n = p.chars().count();
    if !(MIN_LEN..=MAX_LEN).contains(&n) {
        return Err(format!("Kode project harus {MIN_LEN} sampai {MAX_LEN} karakter."));
    }
    if !p.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        return Err("Kode project hanya boleh huruf A-Z, angka 0-9, '-' dan '_'.".into());
    }
    Ok(p)
}

/// Lowest `<PROJECT>-<TYPE>-NN` (NN from 01) that no document in ANY project already uses.
pub fn next_document_id<'a>(project: &str, doc_type: &str, taken: impl IntoIterator<Item = &'a str>) -> String {
    let taken: BTreeSet<String> = taken.into_iter().map(|t| t.trim().to_uppercase()).collect();
    let (p, t) = (project.trim().to_uppercase(), doc_type.trim().to_uppercase());
    (1u32..)
        .map(|n| format!("{p}-{t}-{n:02}"))
        .find(|id| !taken.contains(id))
        .unwrap_or_default()
}

/// Projects that have stored data (drafts, Isian QA, RAG chunks) plus the recent ones. Never Settings keys.
pub fn stored_projects(
    docs: &[crate::models::qa_workflow::QaDocument],
    inputs: &std::collections::BTreeMap<String, crate::services::qa_inputs::QaInputs>,
    rag_ids: Vec<String>,
    recent: &Recent,
) -> Vec<String> {
    merge_projects([
        docs.iter().map(|d| d.project_id.clone()).collect::<Vec<_>>(),
        inputs.keys().cloned().collect(),
        rag_ids,
        recent.recent.clone(),
    ])
}

/// Union of the given project lists: trimmed, no blanks, no duplicates, sorted.
pub fn merge_projects<I: IntoIterator<Item = String>>(lists: impl IntoIterator<Item = I>) -> Vec<String> {
    let set: BTreeSet<String> = lists.into_iter().flatten().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    set.into_iter().collect()
}

/// `last` is the project restored after a restart; `recent` is newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    #[serde(default)]
    pub last: Option<String>,
    #[serde(default)]
    pub recent: Vec<String>,
}

impl Recent {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn push(&mut self, project: &str) {
        self.recent.retain(|p| p != project);
        self.recent.insert(0, project.to_string());
        self.recent.truncate(MAX_RECENT);
        self.last = Some(project.to_string());
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_trims_uppercases_and_validates() {
        assert_eq!(normalize_project("  ccpiabkka ").unwrap(), "CCPIABKKA");
        assert_eq!(normalize_project("my_proj-2").unwrap(), "MY_PROJ-2");
        assert!(normalize_project("").is_err());
        assert!(normalize_project("   ").is_err());
        assert!(normalize_project("A").is_err());
        assert!(normalize_project("AB").is_ok());
        assert!(normalize_project(&"A".repeat(40)).is_ok());
        assert!(normalize_project(&"A".repeat(41)).is_err());
        for bad in ["CC PI", "CC.PI", "CC/PI", "CCÉ", "CC;DROP"] {
            assert!(normalize_project(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn next_id_is_unique_across_projects() {
        assert_eq!(next_document_id("ccpiabkka", "tmp", []), "CCPIABKKA-TMP-01");
        let taken = ["CCPIABKKA-TMP-01", "CCPIABKKA-TMP-02", "CDA-TMP-01", "ccpiabkka-tmp-04"];
        assert_eq!(next_document_id("CCPIABKKA", "TMP", taken), "CCPIABKKA-TMP-03");
        assert_eq!(next_document_id("CDA", "TMP", taken), "CDA-TMP-02");
        assert_eq!(next_document_id("CCPIABKKA", "SIT", taken), "CCPIABKKA-SIT-01");
    }

    #[test]
    fn merge_sorts_dedups_and_drops_blanks() {
        let m = merge_projects([vec!["CDA".to_string(), " ".into()], vec!["ABC".into(), "CDA".into()]]);
        assert_eq!(m, vec!["ABC", "CDA"]);
    }

    #[test]
    fn list_comes_from_stored_data() {
        use crate::services::qa_inputs::QaInputs;
        let mut inputs = std::collections::BTreeMap::new();
        inputs.insert("ZED".to_string(), QaInputs::default());
        let mut recent = Recent::default();
        recent.push("REC1");
        // Settings keys are not an argument at all: nothing else can enter the list.
        let l = stored_projects(&[], &inputs, vec!["CDA".into(), "CDA".into()], &recent);
        assert_eq!(l, vec!["CDA", "REC1", "ZED"]);
        assert!(stored_projects(&[], &Default::default(), vec![], &Recent::default()).is_empty());
    }

    #[test]
    fn recent_keeps_newest_first_and_last() {
        let mut r = Recent::default();
        for p in ["A1", "B1", "A1"] {
            r.push(p);
        }
        assert_eq!(r.recent, vec!["A1", "B1"]);
        assert_eq!(r.last.as_deref(), Some("A1"));
        let dir = std::env::temp_dir().join(format!("qa_recent_{}", std::process::id()));
        let f = dir.join("r.json");
        r.save(&f).unwrap();
        assert_eq!(Recent::load(&f), r);
        let _ = std::fs::remove_dir_all(dir);
    }
}
