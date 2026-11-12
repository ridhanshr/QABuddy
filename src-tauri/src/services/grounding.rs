//! Grounding check for LLM output (FRD FR-028): numbers, requirement IDs and
//! system/role names in the output must appear in the context that was sent to
//! the model. Claims that do not are returned so the caller can flag or reject.
//!
//! shortcut: role/system names are detected only when written as ALL-CAPS or
//! CamelCase tokens; plain capitalised words ("Admin") are not checked because
//! they are indistinguishable from sentence starts. Upgrade with a project
//! glossary of role names.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;

/// Marker the model must write when the context lacks the answer.
pub const NOT_FOUND_MARKER: &str = "TIDAK DITEMUKAN";

const IGNORED_NAMES: &[&str] = &["TIDAK", "DITEMUKAN", "JSON", "OK", "AI", "LLM"];

fn id_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\b[A-Z][A-Z0-9]*-\d+\b").unwrap())
}
fn num_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\d+(?:[.,]\d+)*").unwrap())
}
fn name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\b(?:[A-Z]{2,}[A-Za-z0-9]*|[A-Z][a-z]+[A-Z][A-Za-z0-9]*)\b").unwrap())
}

/// True when the model says the context does not contain the answer.
pub fn is_not_found(text: &str) -> bool {
    text.to_uppercase().contains(NOT_FOUND_MARKER)
}

/// Claims in `output` that are absent from `context`. Empty = grounded.
pub fn ungrounded_claims(output: &str, context: &str) -> Vec<String> {
    let ctx_lower = context.to_lowercase();
    let mut claims: Vec<String> = Vec::new();
    let mut push = |c: &str| {
        if !claims.iter().any(|x| x == c) {
            claims.push(c.to_string());
        }
    };

    // IDs first, then blank them out so their digits are not re-checked as numbers.
    let ids: HashSet<&str> = id_re().find_iter(output).map(|m| m.as_str()).collect();
    let mut rest = output.to_string();
    let mut ids: Vec<&str> = ids.into_iter().collect();
    ids.sort();
    for id in ids {
        if !has_token(&ctx_lower, &id.to_lowercase()) {
            push(id);
        }
        rest = rest.replace(id, " ");
    }
    let ctx_nums: HashSet<String> = num_re()
        .find_iter(context)
        .map(|m| m.as_str().to_string())
        .collect();
    for m in num_re().find_iter(&rest) {
        if !ctx_nums.contains(m.as_str()) {
            push(m.as_str());
        }
    }
    for m in name_re().find_iter(&rest) {
        let n = m.as_str();
        if IGNORED_NAMES.contains(&n) {
            continue;
        }
        if !has_token(&ctx_lower, &n.to_lowercase()) {
            push(n);
        }
    }
    claims
}

/// `needle` occurs in `hay` not glued to a longer alphanumeric/`-` run
/// (so `FR-1` does not match inside `FR-10`).
fn has_token(hay: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(p) = hay[start..].find(needle) {
        let s = start + p;
        let e = s + needle.len();
        let before_ok = hay[..s].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
        let after_ok = hay[e..]
            .chars()
            .next()
            .map_or(true, |c| !(c.is_alphanumeric() || c == '-' && hay[e + 1..].starts_with(|d: char| d.is_ascii_digit())));
        if before_ok && after_ok {
            return true;
        }
        start = s + needle.chars().next().map_or(1, |c| c.len_utf8());
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTX: &str = "FR-028 membatasi 5 test case. Role QA Lead memakai BRISILK, timeout 120 detik.";

    #[test]
    fn grounded_output_has_no_claims() {
        assert!(ungrounded_claims("QA Lead memakai BRISILK, maksimal 5 test case (FR-028), 120 detik.", CTX).is_empty());
    }

    #[test]
    fn invented_number_id_and_system_are_flagged() {
        let c = ungrounded_claims("FR-099 memakai SAPCore dengan 7 langkah", CTX);
        assert_eq!(c, vec!["FR-099", "7", "SAPCore"]);
    }

    #[test]
    fn id_prefix_does_not_match_longer_id() {
        assert_eq!(ungrounded_claims("FR-02", CTX), vec!["FR-02"]);
        assert_eq!(ungrounded_claims("FR-28", CTX), vec!["FR-28"]);
        assert!(ungrounded_claims("fr-028", CTX).is_empty());
    }

    #[test]
    fn empty_and_not_found() {
        assert!(ungrounded_claims("", CTX).is_empty());
        assert!(ungrounded_claims("tanpa klaim", "").is_empty());
        assert!(is_not_found("tidak ditemukan"));
        assert!(!is_not_found("ditemukan"));
    }

    #[test]
    fn unicode_context_does_not_panic() {
        assert!(ungrounded_claims("Ünïcode ok 5", "日本語 5 テスト").is_empty());
    }
}
