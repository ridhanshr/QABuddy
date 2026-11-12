//! Human labels for draft fields. A field is named by where it sits in the page:
//! heading > table banner > row name > column header, never by the internal position key
//! (`|TableCell|Link|1`).

use crate::models::template::{Element, ElementKind};
use crate::services::draft_generator::FieldDraft;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldMeta {
    /// "Test Strategy > Testing Schedule > Perencanaan > Link"
    pub title: String,
    /// Nearest headings, used to group cards. Never empty.
    pub group: String,
    /// Small badge: Tabel, Checklist, Link, Macro Jira, Daftar, Teks.
    pub element_type: &'static str,
}

/// Group name for elements above the first heading.
pub const TOP_GROUP: &str = "Bagian awal halaman";

fn clean(s: &str) -> String {
    s.trim().trim_end_matches('*').trim().to_string()
}

/// A column or row called "Link": its cells hold addresses, which are never written from prose.
pub fn is_link_label(label: Option<&str>) -> bool {
    label.is_some_and(|l| clean(l.rsplit(": ").next().unwrap_or(l)).eq_ignore_ascii_case("link"))
}

fn ordinal(key: &str) -> usize {
    key.rsplit('|').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

pub fn field_meta(el: &Element) -> FieldMeta {
    let is_jira = el.kind == ElementKind::Macro && el.attrs.get("name").is_some_and(|n| n == "jira");
    let element_type = match el.kind {
        _ if is_jira => "Macro Jira",
        ElementKind::Link => "Link",
        ElementKind::TableCell if is_link_label(el.label.as_deref()) => "Link",
        ElementKind::TableCell => "Tabel",
        ElementKind::ChecklistItem => "Checklist",
        ElementKind::ListItem => "Daftar",
        _ => "Teks",
    };
    let headings: Vec<String> = el.section_path.iter().map(|h| clean(h)).filter(|h| !h.is_empty()).collect();
    let n = ordinal(&el.key);
    let mut parts = headings.clone();
    match el.kind {
        ElementKind::TableCell => {
            if let Some(r) = el.attrs.get("row").map(|r| clean(r)).filter(|r| !r.is_empty()) {
                parts.push(r);
            }
            if let Some(c) = el.label.as_deref().map(clean).filter(|c| !c.is_empty()) {
                // Without a row name the ordinal tells cells of one column apart.
                let numbered = !el.attrs.contains_key("row") && n > 0;
                parts.push(if numbered { format!("{c} {}", n + 1) } else { c });
            }
        }
        ElementKind::Macro | ElementKind::Link => parts.push(if n > 0 { format!("{element_type} {}", n + 1) } else { element_type.to_string() }),
        ElementKind::ChecklistItem => parts.push(clean(&el.text)),
        _ => {}
    }
    let title = if parts.len() > headings.len() || !headings.is_empty() {
        parts.join(" > ")
    } else {
        format!("{element_type} {}", el.index + 1)
    };
    let group = if headings.is_empty() { TOP_GROUP.to_string() } else { headings.join(" > ") };
    FieldMeta { title, group, element_type }
}

/// Fill `title`, `group` and `element_type` of every draft from the element it came from.
/// Values inside a Jira macro or link (`<element key>#param`) get the element's name plus what
/// part they are.
pub fn apply_meta(drafts: &mut [FieldDraft], elements: &[Element]) {
    let by_key: HashMap<&str, &Element> = elements.iter().map(|e| (e.key.as_str(), e)).collect();
    for d in drafts {
        let (base, part) = match d.key.split_once('#') {
            Some((b, p)) => (b, Some(p)),
            None => (d.key.as_str(), None),
        };
        let Some(el) = by_key.get(base) else { continue };
        let m = field_meta(el);
        d.title = match part {
            Some("jqlQuery") => format!("{} (JQL)", m.title),
            Some("key") => format!("{} (nomor issue)", m.title),
            Some("href") => format!("{} (alamat link)", m.title),
            Some("text") => format!("{} (teks link)", m.title),
            _ => m.title,
        };
        d.group = m.group;
        d.element_type = m.element_type.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::template_parser::parse_storage;

    fn find(els: &[Element], f: impl Fn(&Element) -> bool) -> &Element {
        els.iter().find(|e| f(e)).expect("element")
    }

    const PAGE: &str = "<table><tbody><tr><th><p><strong>Checklist</strong></p></th><th><p><strong>Link</strong></p></th></tr>\
        <tr><td><p>Jira</p></td><td><p>&lt;Link&gt;</p></td></tr><tr><td><p>Perencanaan</p></td><td><p>&lt;Link&gt;</p></td></tr></tbody></table>\
        <h1>Test Strategy</h1><h2>Testing Schedule</h2>\
        <table><tbody><tr><th><p>Aktivitas *</p></th><th><p>Tanggal *</p></th></tr><tr><td><p>Code Review</p></td><td><p></p></td></tr></tbody></table>";

    #[test]
    fn labels_come_from_heading_row_and_column_without_internal_codes() {
        let els = parse_storage(PAGE);
        let cell = find(&els, |e| e.kind == ElementKind::TableCell && e.attrs.get("row").is_some_and(|r| r == "Code Review"));
        let m = field_meta(cell);
        assert_eq!(m.title, "Test Strategy > Testing Schedule > Code Review > Tanggal");
        assert_eq!((m.group.as_str(), m.element_type), ("Test Strategy > Testing Schedule", "Tabel"));
        for e in &els {
            let m = field_meta(e);
            assert!(!m.title.starts_with('|') && !m.title.contains("|TableCell") && !m.title.contains('*'), "{}", m.title);
            assert!(!m.group.is_empty());
        }
    }

    #[test]
    fn link_column_cells_are_named_by_row_and_get_the_link_badge() {
        let els = parse_storage(PAGE);
        let links: Vec<_> = els.iter().filter(|e| e.kind == ElementKind::TableCell && e.label.as_deref() == Some("Link")).collect();
        assert_eq!(links.len(), 2);
        let (a, b) = (field_meta(links[0]), field_meta(links[1]));
        assert_eq!((a.title.as_str(), a.group.as_str(), a.element_type), ("Jira > Link", TOP_GROUP, "Link"));
        assert_eq!(b.title, "Perencanaan > Link");
    }

    #[test]
    fn cells_without_a_row_name_are_numbered_by_position() {
        let els = parse_storage("<h1>Risiko</h1><table><tbody><tr><th><p>Catatan</p></th></tr><tr><td><p>a</p></td></tr><tr><td><p>b</p></td></tr></tbody></table>");
        let cells: Vec<_> = els.iter().filter(|e| e.kind == ElementKind::TableCell).map(|e| field_meta(e).title).collect();
        assert_eq!(cells, vec!["Risiko > Catatan", "Risiko > Catatan 2"]);
    }

    #[test]
    fn link_labels_are_recognised() {
        assert!(is_link_label(Some("Link")));
        assert!(is_link_label(Some("Perencanaan: Link")));
        assert!(is_link_label(Some(" link * ")));
        assert!(!is_link_label(Some("Linkage")));
        assert!(!is_link_label(Some("Link: href")));
        assert!(!is_link_label(None));
    }
}
