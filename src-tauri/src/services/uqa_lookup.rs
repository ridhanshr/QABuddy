//! TMP "6. Test Status Report": the UQA Jira issue of the project, found by the project TITLE
//! (not the project code) with one read-only JQL search in the configured UQA Jira project.
//!
//! A value is proposed only when one issue clearly wins: its summary holds (nearly) all title
//! words and it beats the runner-up by a margin. Otherwise the user gets the top candidates.
//! Jira off or unreachable is a reason, never an error: Generate goes on.

use crate::services::template_values::is_project_key;
use std::collections::HashSet;

/// Share of the title words the winning summary must contain.
pub const MIN_SCORE: f64 = 0.8;
/// The winner must lead the runner-up by this much.
pub const MIN_MARGIN: f64 = 0.2;
/// Candidates shown to the user.
pub const SHOWN: usize = 3;
/// Most issues read per search.
pub const FETCH: u32 = 20;

/// Words of a project title that say nothing about the project (document kind, year, numbering).
const GENERIC: [&str; 33] = [
    "brd", "frd", "tmp", "rtm", "cons", "cdd", "enhancement", "pengembangan", "pengembang", "development", "cr", "project", "proyek", "qa", "test", "plan", "dokumen", "document", "page", "halaman",
    "dan", "untuk", "yang", "dengan", "pada", "the", "and", "for", "of", "to", "in", "di", "new",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub key: String,
    pub summary: String,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    /// One clear winner.
    Match { best: Candidate, jql: String, others: Vec<Candidate> },
    /// Candidates, none clear enough: the user chooses.
    Ambiguous { candidates: Vec<Candidate>, jql: String },
    NoMatch { jql: String },
    /// Jira not configured, unreachable, or no usable title: nothing was decided.
    Unavailable(String),
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Key words of the first title that has any, in order, without repeats. Dropped: generic words,
/// anything with a digit (year, numbers, "CR261003"), single letters and the project code.
pub fn keywords(titles: &[&str], project_code: &str) -> Vec<String> {
    let code = project_code.trim().to_lowercase();
    for t in titles {
        let mut seen = HashSet::new();
        let k: Vec<String> = words(t)
            .into_iter()
            .filter(|w| w.chars().count() >= 2 && !w.chars().any(|c| c.is_ascii_digit()) && !GENERIC.contains(&w.as_str()) && *w != code)
            .filter(|w| seen.insert(w.clone()))
            .collect();
        if !k.is_empty() {
            return k;
        }
    }
    vec![]
}

/// `project = <uqa> AND summary ~ "<words>"`; `None` when the project key is not a Jira key or there is no word.
pub fn jql(uqa_project: &str, words: &[String]) -> Option<String> {
    let p = uqa_project.trim();
    (is_project_key(p) && !words.is_empty()).then(|| format!("project = {p} AND summary ~ \"{}\"", words.join(" ")))
}

/// Share of the title words found in the summary.
pub fn score(title_words: &[String], summary: &str) -> f64 {
    if title_words.is_empty() {
        return 0.0;
    }
    let s: HashSet<String> = words(summary).into_iter().collect();
    title_words.iter().filter(|w| s.contains(*w)).count() as f64 / title_words.len() as f64
}

/// Rank the found issues `(key, summary)` and decide.
pub fn decide(title_words: &[String], found: &[(String, String)], jql: String) -> Lookup {
    let mut c: Vec<Candidate> = found.iter().map(|(k, s)| Candidate { key: k.clone(), summary: s.clone(), score: score(title_words, s) }).collect();
    c.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(a.key.cmp(&b.key)));
    let Some(first) = c.first().cloned() else { return Lookup::NoMatch { jql } };
    let lead = first.score - c.get(1).map_or(0.0, |r| r.score);
    if first.score >= MIN_SCORE && lead >= MIN_MARGIN {
        return Lookup::Match { best: first, jql, others: c.into_iter().skip(1).take(SHOWN - 1).collect() };
    }
    Lookup::Ambiguous { candidates: c.into_iter().take(SHOWN).collect(), jql }
}

/// Read-only issue search. The live one wraps the app's Jira client; tests mock it.
#[allow(async_fn_in_trait)] // only used with concrete types inside this crate
pub trait IssueSearch {
    /// `(key, summary)` of the issues matching `jql`.
    async fn search(&self, jql: &str) -> Result<Vec<(String, String)>, String>;
}

pub async fn lookup<S: IssueSearch>(src: &S, uqa_project: &str, titles: &[&str], project_code: &str) -> Lookup {
    let w = keywords(titles, project_code);
    if w.is_empty() {
        return Lookup::Unavailable("judul project tidak punya kata kunci setelah kata umum dibuang".into());
    }
    let Some(q) = jql(uqa_project, &w) else {
        return Lookup::Unavailable(format!("project Jira UQA '{}' tidak valid; periksa di Settings", uqa_project.trim()));
    };
    match src.search(&q).await {
        Ok(found) => decide(&w, &found, q),
        Err(e) => Lookup::Unavailable(format!("Jira tidak terjangkau ({e}); query: {q}")),
    }
}

fn line(c: &Candidate) -> String {
    format!("{} (skor {:.0}%): {}", c.key, c.score * 100.0, c.summary.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Why, for the preview and the audit: the query and the candidates.
pub fn describe(l: &Lookup) -> String {
    match l {
        Lookup::Match { best, jql, others } => format!("Cocok dengan judul project: {}. Query: {jql}. Kandidat lain: {}", line(best), if others.is_empty() { "-".into() } else { others.iter().map(line).collect::<Vec<_>>().join("; ") }),
        Lookup::Ambiguous { candidates, jql } => format!("Belum ada satu issue yang jelas cocok. Pilih salah satu atau isi manual. Query: {jql}. Kandidat: {}", candidates.iter().map(line).collect::<Vec<_>>().join("; ")),
        Lookup::NoMatch { jql } => format!("Tidak ada issue UQA yang cocok dengan judul project. Query: {jql}"),
        Lookup::Unavailable(r) => format!("Tidak bisa mencari issue UQA: {r}"),
    }
}

/// Preview hint for the manual UQA cells: the top candidates as text. Never a draft value.
/// Jira down, not configured or nothing found gives no hint.
pub fn hints(l: &Lookup) -> Vec<String> {
    let all: Vec<&Candidate> = match l {
        Lookup::Match { best, others, .. } => std::iter::once(best).chain(others).collect(),
        Lookup::Ambiguous { candidates, .. } => candidates.iter().collect(),
        Lookup::NoMatch { .. } | Lookup::Unavailable(_) => vec![],
    };
    all.into_iter().take(SHOWN).map(|c| format!("Kandidat UQA dari Jira: {} - {}", c.key, c.summary.split_whitespace().collect::<Vec<_>>().join(" "))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mock(Result<Vec<(String, String)>, String>);
    impl IssueSearch for Mock {
        async fn search(&self, jql: &str) -> Result<Vec<(String, String)>, String> {
            assert!(jql.starts_with("project = UQA26 AND summary ~ \""), "{jql}");
            self.0.clone()
        }
    }
    fn found(v: &[(&str, &str)]) -> Mock {
        Mock(Ok(v.iter().map(|(k, s)| (k.to_string(), s.to_string())).collect()))
    }
    const TITLES: [&str; 2] = ["[20260620] - CCEDUR - Enhancement Dashboard URL Referral", "BRD 2026 007 CONS CDD Enhancement Dashboard URL Referral"];

    #[test]
    fn keywords_drop_generic_words_numbers_and_the_project_code() {
        assert_eq!(keywords(&TITLES, "CCEDUR"), ["dashboard", "url", "referral"]);
        assert_eq!(keywords(&["BRD 2026 007 CONS CDD Pengembangan Instant Approval"], "X"), ["instant", "approval"]);
        // first title without any key word: the next one is used
        assert_eq!(keywords(&["BRD 2026 007", "Dashboard Referral"], "X"), ["dashboard", "referral"]);
        assert!(keywords(&["BRD 2026"], "X").is_empty());
        // the project code is matched whatever the case, and words are not repeated
        assert_eq!(keywords(&["ccedur Referral referral"], "CCEDUR"), ["referral"]);
    }

    #[test]
    fn jql_is_built_only_from_a_valid_project_key_and_plain_words() {
        let w = vec!["dashboard".to_string(), "referral".to_string()];
        assert_eq!(jql("UQA26", &w).as_deref(), Some("project = UQA26 AND summary ~ \"dashboard referral\""));
        for bad in ["", "uqa26", "UQA26 OR 1=1", "UQA\"26"] {
            assert_eq!(jql(bad, &w), None, "{bad}");
        }
        assert_eq!(jql("UQA26", &[]), None);
        // words never carry quotes or operators: they are split on every non-letter
        assert_eq!(keywords(&["x\" OR project = A"], "Z"), ["or"]);
    }

    #[tokio::test]
    async fn one_clear_match() {
        let m = found(&[("UQA26-1", "UAT QA Activity Dashboard URL Referral Pengajuan Kartu Kredit"), ("UQA26-2", "UAT Dashboard Monitoring")]);
        match lookup(&m, "UQA26", &TITLES, "CCEDUR").await {
            Lookup::Match { best, jql, others } => {
                assert_eq!((best.key.as_str(), best.score), ("UQA26-1", 1.0));
                assert_eq!(others.len(), 1);
                assert!(jql.contains("dashboard url referral"));
            }
            o => panic!("{o:?}"),
        }
    }

    #[tokio::test]
    async fn ambiguous_gives_the_top_three_and_no_value() {
        let m = found(&[
            ("UQA26-1", "Dashboard URL Referral tahap 1"),
            ("UQA26-2", "Dashboard URL Referral tahap 2"),
            ("UQA26-3", "Dashboard URL Monitoring"),
            ("UQA26-4", "Dashboard Report"),
        ]);
        match lookup(&m, "UQA26", &TITLES, "CCEDUR").await {
            Lookup::Ambiguous { candidates, .. } => {
                assert_eq!(candidates.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["UQA26-1", "UQA26-2", "UQA26-3"]);
            }
            o => panic!("{o:?}"),
        }
        // a single weak candidate is not a match either
        let weak = found(&[("UQA26-9", "Dashboard Report")]);
        assert!(matches!(lookup(&weak, "UQA26", &TITLES, "CCEDUR").await, Lookup::Ambiguous { .. }));
        assert!(describe(&lookup(&weak, "UQA26", &TITLES, "CCEDUR").await).contains("UQA26-9"));
    }

    #[tokio::test]
    async fn no_match_and_jira_down_never_fail() {
        assert!(matches!(lookup(&found(&[]), "UQA26", &TITLES, "CCEDUR").await, Lookup::NoMatch { .. }));
        let down = Mock(Err("timeout".into()));
        match lookup(&down, "UQA26", &TITLES, "CCEDUR").await {
            Lookup::Unavailable(r) => assert!(r.contains("timeout") && r.contains("project = UQA26"), "{r}"),
            o => panic!("{o:?}"),
        }
        assert!(matches!(lookup(&found(&[]), "bad key", &TITLES, "CCEDUR").await, Lookup::Unavailable(_)));
        assert!(matches!(lookup(&found(&[]), "UQA26", &["BRD 2026"], "X").await, Lookup::Unavailable(_)));
    }
}
