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
    let v = value.trim();
    let link = if is_url(v) {
        format!("<a href=\"{}\">{}</a>", escape_attr(v), escape_text(v))
    } else {
        format!("<ac:link><ri:page ri:space-key=\"{}\" ri:content-title=\"{}\" /></ac:link>", escape_attr(space_key.trim()), escape_attr(v))
    };
    format!("{} {link}", escape_text(prefix.trim()))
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
        FieldTarget::PageLink { .. } if v.chars().count() > 255 => Err("judul page terlalu panjang (maks 255 karakter)".into()),
        FieldTarget::PageLink { .. } if v.to_ascii_lowercase().starts_with("http") && !is_url(v) => Err("URL harus http atau https tanpa spasi atau tanda kutip".into()),
        FieldTarget::PageLink { .. } => Ok(()),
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
        FieldTarget::PageLink { .. } => None,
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
    if let FieldTarget::PageLink { prefix, .. } = t {
        // Addressable while the fixed text occurs exactly once (the template cell, not yet linked).
        return (storage.matches(&escape_text(prefix.trim())).count() == 1).then(|| prefix.trim().to_string());
    }
    locate(storage, t).map(|(r, _)| unescape(&storage[r]))
}

/// Replace the value; everything else stays byte for byte. The caller validates first.
pub fn write(storage: &str, t: &FieldTarget, value: &str) -> Option<String> {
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
}
