//! Replaceable values inside Confluence Storage Format that are not plain text: the params of a
//! Jira macro and the href/text of an `<a>` link. Each value is addressed by `FieldTarget`
//! (ordinal of the macro/link in the page + which value), read, validated and written without
//! touching anything else in the markup.
//!
//! shortcut: string scanning, not a XML parser. Only `<a href>` links and plain-text Jira params
//! are addressable (`ac:link` to a Confluence page is not); a value with nested markup is not
//! addressable. Upgrade to offsets recorded by the parser if that is needed.

use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FieldTarget {
    /// `ordinal`-th Jira macro of the page, parameter `param` (`key`, `jqlQuery`).
    JiraParam { ordinal: usize, param: String },
    /// `ordinal`-th `<a>` that has an href.
    LinkHref { ordinal: usize },
    LinkText { ordinal: usize },
    /// A link to a Confluence page written right after a cell's fixed text (`prefix`, e.g. "BRD :"),
    /// as Confluence writes it: `<ac:link><ri:page ri:space-key=".." ri:content-title=".." /></ac:link>`.
    /// The value is the page title (in `space_key`), or an http(s) URL typed in review (`<a href>`).
    PageLink {
        prefix: String,
        #[serde(rename = "spaceKey")]
        space_key: String,
    },
    /// The first `<td>` after the one cell (td or th) whose whole text is `anchor` (the row name
    /// "Perencanaan", or the header "Test Status & Progress"). Its content is replaced by one link:
    /// a Confluence page link (value = page title) or an http(s) URL (value = URL; a `/browse/KEY`
    /// URL shows KEY). Needed where the cell holds a placeholder, so no fixed text can be found.
    AnchoredCell {
        anchor: String,
        #[serde(rename = "spaceKey")]
        space_key: String,
        /// Fixed text kept before the link (the template's "Bagian :").
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
    },
}

fn is_url(v: &str) -> bool {
    let lower = v.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
        && !v.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
        && v.len() <= 2000
}

/// The markup written for a `PageLink` value. Every part is escaped.
pub fn page_link_xml(prefix: &str, space_key: &str, value: &str) -> String {
    format!("{} {}", escape_text(prefix.trim()), link_xml(space_key, value))
}

fn link_xml(space_key: &str, value: &str) -> String {
    let v = value.trim();
    if is_url(v) {
        // a Jira issue URL shows its key
        let text = v.split_once("/browse/").map(|(_, k)| k).filter(|k| is_issue_key(k)).unwrap_or(v);
        format!("<a href=\"{}\">{}</a>", escape_attr(v), escape_text(text))
    } else {
        format!("<ac:link><ri:page ri:space-key=\"{}\" ri:content-title=\"{}\" /></ac:link>", escape_attr(space_key.trim()), escape_attr(v))
    }
}

/// `(whole cell, inner content)` ranges of every td/th of `s` (a cell holding a table is skipped).
fn cells(s: &str) -> Vec<(Range<usize>, Range<usize>, bool)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = s[from..].find('<') {
        let start = from + p;
        from = start + 1;
        let is_td = s[start..].starts_with("<td");
        if !(is_td || s[start..].starts_with("<th")) || !s[start + 3..].starts_with([' ', '>']) {
            continue;
        }
        let Some(open_end) = s[start..].find('>').map(|i| start + i + 1) else { break };
        let close = if is_td { "</td>" } else { "</th>" };
        let Some(inner_end) = s[open_end..].find(close).map(|i| open_end + i) else { break };
        from = inner_end + close.len();
        if !s[open_end..inner_end].contains("<table") {
            out.push((start..from, open_end..inner_end, is_td));
        }
    }
    out
}

fn plain_norm(s: &str) -> String {
    let mut t = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => t.push(c),
            _ => {}
        }
    }
    unescape(&t).replace('\u{a0}', " ").replace('*', "").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The value cell of an `AnchoredCell`: its inner range, whole range. `None` unless the anchor
/// cell occurs exactly once.
fn anchored(s: &str, anchor: &str) -> Option<(Range<usize>, Range<usize>)> {
    let want = plain_norm(anchor);
    let all = cells(s);
    let mut hits = all.iter().filter(|(_, inner, _)| plain_norm(&s[inner.clone()]) == want && !want.is_empty());
    let (anchor_cell, _, _) = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    all.iter().find(|(whole, _, is_td)| *is_td && whole.start >= anchor_cell.end).map(|(whole, inner, _)| (inner.clone(), whole.clone()))
}

/// Jira project key, e.g. `OPCERMSMC`.
pub fn is_project_key(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_uppercase())
        && (1..=9).contains(&c.clone().count())
        && c.all(|x| x.is_ascii_uppercase() || x.is_ascii_digit() || x == '_')
}

/// Jira issue key, e.g. `OPCERMSMC-31`.
pub fn is_issue_key(s: &str) -> bool {
    s.split_once('-').is_some_and(|(p, n)| is_project_key(p) && !n.is_empty() && n.len() <= 9 && n.chars().all(|c| c.is_ascii_digit()))
}

fn bad_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Reject a value that must not be written (used for suggestions and for reviewer edits).
pub fn validate(t: &FieldTarget, v: &str) -> Result<(), String> {
    let v = v.trim();
    if v.is_empty() {
        return Err("nilai tidak boleh kosong".into());
    }
    if bad_chars(v) {
        return Err("nilai memuat karakter kontrol".into());
    }
    match t {
        FieldTarget::JiraParam { param, .. } if param == "key" => {
            if is_project_key(v) || is_issue_key(v) {
                Ok(())
            } else {
                Err("key Jira harus berpola project key (ABC) atau issue key (ABC-123)".into())
            }
        }
        FieldTarget::JiraParam { .. } if v.chars().count() > 1000 => Err("JQL terlalu panjang (maks 1000 karakter)".into()),
        FieldTarget::JiraParam { .. } => Ok(()),
        FieldTarget::LinkHref { .. } => {
            let lower = v.to_ascii_lowercase();
            let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
            let ok = rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
                && !v.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
                && v.len() <= 2000;
            if ok {
                Ok(())
            } else {
                Err("href harus berupa URL http atau https tanpa spasi atau tanda kutip".into())
            }
        }
        FieldTarget::LinkText { .. } if v.chars().count() > 300 => Err("teks link terlalu panjang (maks 300 karakter)".into()),
        FieldTarget::LinkText { .. } => Ok(()),
        FieldTarget::PageLink { .. } | FieldTarget::AnchoredCell { .. } if v.chars().count() > 255 => Err("judul page terlalu panjang (maks 255 karakter)".into()),
        FieldTarget::PageLink { .. } | FieldTarget::AnchoredCell { .. } if v.to_ascii_lowercase().starts_with("http") && !is_url(v) => Err("URL harus http atau https tanpa spasi atau tanda kutip".into()),
        FieldTarget::PageLink { .. } | FieldTarget::AnchoredCell { .. } => Ok(()),
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn escape_attr(s: &str) -> String {
    escape_text(s).replace('"', "&quot;").replace('\'', "&#39;")
}

/// Range of the raw value for `t` inside `s`, and whether it sits in an attribute.
fn locate(s: &str, t: &FieldTarget) -> Option<(Range<usize>, bool)> {
    match t {
        FieldTarget::PageLink { .. } | FieldTarget::AnchoredCell { .. } => None,
        FieldTarget::JiraParam { ordinal, param } => {
            let mut from = 0;
            let mut n = 0;
            while let Some(p) = s[from..].find("<ac:structured-macro") {
                let start = from + p;
                let tag_end = start + s[start..].find('>')?;
                let end = s[tag_end..].find("</ac:structured-macro>").map_or(s.len(), |e| tag_end + e);
                from = tag_end;
                if !s[start..tag_end].contains("ac:name=\"jira\"") {
                    continue;
                }
                if n == *ordinal {
                    let open = format!("<ac:parameter ac:name=\"{param}\">");
                    let v0 = tag_end + s[tag_end..end].find(&open)? + open.len();
                    let v1 = v0 + s[v0..end].find("</ac:parameter>")?;
                    return (!s[v0..v1].contains('<')).then_some((v0..v1, false));
                }
                n += 1;
            }
            None
        }
        FieldTarget::LinkHref { ordinal } | FieldTarget::LinkText { ordinal } => {
            let mut from = 0;
            let mut n = 0;
            while let Some(p) = s[from..].find("<a ") {
                let start = from + p;
                let tag_end = start + s[start..].find('>')?;
                from = tag_end;
                let tag = &s[start..tag_end];
                let Some(h) = tag.find("href=") else { continue };
                if n != *ordinal {
                    n += 1;
                    continue;
                }
                if matches!(t, FieldTarget::LinkText { .. }) {
                    let v0 = tag_end + 1;
                    let v1 = v0 + s[v0..].find("</a>")?;
                    return (!s[v0..v1].contains('<')).then_some((v0..v1, false));
                }
                let q = tag[h + 5..].chars().next().filter(|c| *c == '"' || *c == '\'')?;
                let v0 = start + h + 6;
                let v1 = v0 + s[v0..].find(q)?;
                return Some((v0..v1, true));
            }
            None
        }
    }
}

pub fn read(storage: &str, t: &FieldTarget) -> Option<String> {
    if let FieldTarget::AnchoredCell { anchor, .. } = t {
        // The cell text as the parser reads it, so it can be compared with the field's current value.
        let (_, whole) = anchored(storage, anchor)?;
        let els = crate::services::template_parser::parse_storage(&format!("<table><tbody><tr><th>h</th></tr><tr>{}</tr></tbody></table>", &storage[whole]));
        return Some(els.iter().find(|e| e.kind == crate::models::template::ElementKind::TableCell).map(|e| e.text.clone()).unwrap_or_default());
    }
    if let FieldTarget::PageLink { prefix, .. } = t {
        // Addressable while the fixed text occurs exactly once (the template cell, not yet linked).
        return (storage.matches(&escape_text(prefix.trim())).count() == 1).then(|| prefix.trim().to_string());
    }
    locate(storage, t).map(|(r, _)| unescape(&storage[r]))
}

/// Replace the value; everything else stays byte for byte. The caller validates first.
pub fn write(storage: &str, t: &FieldTarget, value: &str) -> Option<String> {
    if let FieldTarget::AnchoredCell { anchor, space_key, prefix } = t {
        let (inner, _) = anchored(storage, anchor)?;
        let lead = if prefix.trim().is_empty() { String::new() } else { format!("{} ", escape_text(prefix.trim())) };
        return Some(format!("{}<p>{lead}{}</p>{}", &storage[..inner.start], link_xml(space_key, value), &storage[inner.end..]));
    }
    if let FieldTarget::PageLink { prefix, space_key } = t {
        let from = escape_text(prefix.trim());
        if storage.matches(&from).count() != 1 {
            return None;
        }
        return Some(storage.replacen(&from, &page_link_xml(prefix, space_key, value), 1));
    }
    let (r, attr) = locate(storage, t)?;
    let v = if attr { escape_attr(value.trim()) } else { escape_text(value.trim()) };
    Some(format!("{}{}{}", &storage[..r.start], v, &storage[r.end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = r#"<p>x</p><ac:structured-macro ac:name="info"><ac:rich-text-body><p>n</p></ac:rich-text-body></ac:structured-macro><ac:structured-macro ac:name="jira" ac:schema-version="1"><ac:parameter ac:name="key">AB-1</ac:parameter></ac:structured-macro><ac:structured-macro ac:name="jira"><ac:parameter ac:name="jqlQuery">key in (AB-2) &amp; x</ac:parameter><ac:parameter ac:name="columns">key,summary</ac:parameter></ac:structured-macro><a name="top">t</a><a class="c" href="https://old.test/a?x=1&amp;y=2">Old <b>b</b></a><a href='http://old.test/b'>Plain</a>"#;

    #[test]
    fn reads_and_writes_only_the_addressed_value() {
        let jql = FieldTarget::JiraParam { ordinal: 1, param: "jqlQuery".into() };
        assert_eq!(read(S, &jql).as_deref(), Some("key in (AB-2) & x"));
        let w = write(S, &jql, "project = NEW & <x>").unwrap();
        assert!(w.contains(">project = NEW &amp; &lt;x&gt;</ac:parameter><ac:parameter ac:name=\"columns\">key,summary<"));
        assert_eq!(read(&w, &FieldTarget::JiraParam { ordinal: 0, param: "key".into() }).as_deref(), Some("AB-1"));
        let href = FieldTarget::LinkHref { ordinal: 0 };
        assert_eq!(read(S, &href).as_deref(), Some("https://old.test/a?x=1&y=2"));
        assert_eq!(read(S, &FieldTarget::LinkHref { ordinal: 1 }).as_deref(), Some("http://old.test/b"));
        let w = write(S, &href, "https://new.test/p?a=1&b=2").unwrap();
        assert!(w.contains("href=\"https://new.test/p?a=1&amp;b=2\">Old <b>b</b></a>"));
        // text with nested markup is not addressable; plain text is
        assert_eq!(read(S, &FieldTarget::LinkText { ordinal: 0 }), None);
        assert_eq!(read(S, &FieldTarget::LinkText { ordinal: 1 }).as_deref(), Some("Plain"));
        assert!(read(S, &FieldTarget::LinkHref { ordinal: 2 }).is_none());
        assert!(read(S, &FieldTarget::JiraParam { ordinal: 2, param: "key".into() }).is_none());
    }

    #[test]
    fn validation_refuses_bad_keys_and_hrefs() {
        let key = FieldTarget::JiraParam { ordinal: 0, param: "key".into() };
        for ok in ["ABC", "ABC-12", "A_1-5"] {
            assert!(validate(&key, ok).is_ok(), "{ok}");
        }
        for bad in ["", "abc", "ABC-", "ABC-x", "1ABC", "ABC DEF", "ABCDEFGHIJKL", "AB-1;DROP"] {
            assert!(validate(&key, bad).is_err(), "{bad}");
        }
        let href = FieldTarget::LinkHref { ordinal: 0 };
        assert!(validate(&href, "https://a.test/x?y=1&z=2").is_ok());
        assert!(validate(&href, " HTTP://a.test ").is_ok());
        for bad in ["javascript:alert(1)", "data:text/html,x", "ftp://a.test", "//a.test", "https://", "https:///x", "https://a.test/\"onclick=1", "https://a b.test", "https://a.test/<x>", "https://a.test/\u{7}"] {
            assert!(validate(&href, bad).is_err(), "{bad}");
        }
        assert!(validate(&FieldTarget::LinkText { ordinal: 0 }, "  ").is_err());
        assert!(validate(&FieldTarget::JiraParam { ordinal: 0, param: "jqlQuery".into() }, "project = A").is_ok());
    }

    #[test]
    fn page_link_is_written_after_the_cell_text_like_confluence_and_escaped() {
        let s = "<td><p>BRD :<span>&nbsp;</span></p></td><td><p>DSN :</p></td>";
        let t = FieldTarget::PageLink { prefix: "BRD :".into(), space_key: "BRD2022".into() };
        assert_eq!(read(s, &t).as_deref(), Some("BRD :"));
        let w = write(s, &t, "BRD 2026 043 Kartu \"Kredit\" & <x>").unwrap();
        assert!(w.contains(r#"<p>BRD : <ac:link><ri:page ri:space-key="BRD2022" ri:content-title="BRD 2026 043 Kartu &quot;Kredit&quot; &amp; &lt;x&gt;" /></ac:link><span>"#), "{w}");
        assert!(w.contains("<p>DSN :</p>"));
        // an http(s) URL typed in review becomes a plain link
        let w = write(s, &t, "https://c.example/x/AB?y=1&z=2").unwrap();
        assert!(w.contains(r#"BRD : <a href="https://c.example/x/AB?y=1&amp;z=2">https://c.example/x/AB?y=1&amp;z=2</a>"#), "{w}");
        assert!(validate(&t, "https://bad url").is_err() && validate(&t, "Judul page").is_ok() && validate(&t, "").is_err());
        // not addressable when the text is not there exactly once
        assert_eq!(read("<p>x</p>", &t), None);
        assert_eq!(write("<p>BRD :</p><p>BRD :</p>", &t, "T"), None);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json, r#"{"kind":"pageLink","prefix":"BRD :","spaceKey":"BRD2022"}"#);
    }

    #[test]
    fn anchored_cell_replaces_the_placeholder_of_one_row_only() {
        let s = "<table><tbody><tr><th><p>Checklist</p></th><th><p>Link</p></th></tr>\
            <tr><td><p>Jira</p></td><td><p><ac:placeholder>&lt;Link&gt;</ac:placeholder></p></td></tr>\
            <tr><td><p>Perencanaan</p></td><td><p><ac:placeholder>&lt;Link&gt;</ac:placeholder></p></td></tr>\
            <tr><td><p>Pengembangan</p></td><td><p><ac:placeholder>Bagian : &lt;Link&gt;</ac:placeholder></p></td></tr></tbody></table>\
            <table><tbody><tr><th><p><strong>Test Status &amp; Progress *</strong></p></th></tr><tr><td><p>UQA24-2603 - Getting issue details...</p></td></tr></tbody></table>";
        let row = |a: &str| FieldTarget::AnchoredCell { anchor: a.into(), space_key: "BRD2022".into(), prefix: String::new() };
        assert_eq!(read(s, &row("Perencanaan")).as_deref(), Some("<Link>"));
        assert_eq!(read(s, &row("Pengembangan")).as_deref(), Some("Bagian : <Link>"));
        let w = write(s, &row("Perencanaan"), "BRD 2026 & <x>").unwrap();
        assert!(w.contains(r#"<td><p>Perencanaan</p></td><td><p><ac:link><ri:page ri:space-key="BRD2022" ri:content-title="BRD 2026 &amp; &lt;x&gt;" /></ac:link></p></td>"#), "{w}");
        assert!(w.contains("<td><p>Jira</p></td><td><p><ac:placeholder>&lt;Link&gt;</ac:placeholder></p></td>"), "other rows stay");
        // the row name is still unique after the link was written, so the next field finds its cell
        assert_eq!(read(&w, &row("Pengembangan")).as_deref(), Some("Bagian : <Link>"));
        // a fixed prefix of the template cell is kept before the link
        let with = FieldTarget::AnchoredCell { anchor: "Pengembangan".into(), space_key: "SKU".into(), prefix: "Bagian :".into() };
        let w = write(s, &with, "CR1_Pengembangan X").unwrap();
        assert!(w.contains(r#"<td><p>Pengembangan</p></td><td><p>Bagian : <ac:link><ri:page ri:space-key="SKU" ri:content-title="CR1_Pengembangan X" /></ac:link></p></td>"#), "{w}");
        // a header anchors the cell of the next row; a Jira issue URL shows its key
        let w = write(s, &row("Test Status & Progress"), "https://jira.example/browse/UQA26-12").unwrap();
        assert!(w.contains(r#"<td><p><a href="https://jira.example/browse/UQA26-12">UQA26-12</a></p></td>"#), "{w}");
        assert_eq!(read(s, &row("Test Status & Progress")).as_deref(), Some("UQA24-2603 - Getting issue details..."));
        // no anchor, or an anchor that is not unique: not addressable
        assert_eq!(read(s, &row("Pentest")), None);
        assert_eq!(write("<table><tr><td>A</td><td>1</td></tr><tr><td>A</td><td>2</td></tr></table>", &row("A"), "T"), None);
        assert_eq!(serde_json::to_string(&row("A")).unwrap(), r#"{"kind":"anchoredCell","anchor":"A","spaceKey":"BRD2022"}"#);
    }
}