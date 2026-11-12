//! FR-005: parse Confluence Storage Format into ordered elements, and
//! FR-017: check that generated output still has the baseline structure.
//!
//! Deterministic only: no embeddings, no network. Tolerant of malformed markup (never panics).
//! shortcut: hand-written tokenizer (no XML crate in the project); colspan/rowspan are tracked
//! per column (capped at 64) so labels stay aligned; with stacked header rows the lowest one
//! names the column. An unclosed <p>/<li> is closed at the next matching end tag or at EOF.
//! Upgrade to a real XML/HTML parser if templates get more complex than that.

use crate::models::template::{Element, ElementKind, StructureViolation};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug)]
enum Tok {
    Start { name: String, attrs: BTreeMap<String, String>, self_closing: bool },
    End(String),
    Text(String),
    Cdata(String),
}

const VOID: &[&str] = &["br", "hr", "img", "input", "col", "meta", "link"];
/// Tags that are page chrome, never document content (FR-005: no Edit button, menu, navigation).
const UI_TAGS: &[&str] = &[
    "button", "nav", "script", "style", "header", "footer", "aside", "form", "select", "noscript",
    "svg", "template",
];
const UI_CLASSES: &[&str] = &[
    "aui-button", "aui-nav", "aui-navgroup", "aui-dropdown2", "edit-button", "page-metadata",
    "breadcrumbs", "aui-header", "confluence-edit",
];
const UI_IDS: &[&str] = &[
    "header", "navigation", "breadcrumb-section", "page-metadata-banner", "footer",
    "likes-and-labels-container", "comments-section", "main-header",
];
const FORMAT_TAGS: &[&str] = &["strong", "b", "em", "i", "u", "s", "del", "code", "sub", "sup"];

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        // entity names are short; bound the search so a stray '&' stays literal
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let rep = end.and_then(|e| {
            let name = &rest[1..e];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "rsquo" | "lsquo" => Some('\''),
                "ldquo" | "rdquo" => Some('"'),
                "ndash" => Some('–'),
                "mdash" => Some('—'),
                _ => name
                    .strip_prefix("#x")
                    .or_else(|| name.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            ch.map(|c| (c, e))
        });
        match rep {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn parse_tag(inner: &str) -> Tok {
    let inner = inner.trim();
    if let Some(n) = inner.strip_prefix('/') {
        return Tok::End(n.trim().to_ascii_lowercase());
    }
    let self_closing = inner.ends_with('/');
    let inner = inner.trim_end_matches('/').trim();
    let name_end = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
    let name = inner[..name_end].to_ascii_lowercase();
    let mut attrs = BTreeMap::new();
    let mut rest = inner[name_end..].trim_start();
    while !rest.is_empty() {
        let k_end = rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len());
        let key = rest[..k_end].to_ascii_lowercase();
        rest = rest[k_end..].trim_start();
        let mut val = String::new();
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            if let Some(q) = r.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let body = &r[1..];
                let e = body.find(q).unwrap_or(body.len());
                val = decode_entities(&body[..e]);
                rest = body[(e + 1).min(body.len())..].trim_start();
            } else {
                let e = r.find(char::is_whitespace).unwrap_or(r.len());
                val = decode_entities(&r[..e]);
                rest = r[e..].trim_start();
            }
        }
        if !key.is_empty() {
            attrs.insert(key, val);
        }
    }
    Tok::Start { name, attrs, self_closing }
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            toks.push(Tok::Text(decode_entities(rest)));
            break;
        };
        if lt > 0 {
            toks.push(Tok::Text(decode_entities(&rest[..lt])));
        }
        rest = &rest[lt..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map(|e| &r[e + 3..]).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let e = r.find("]]>").unwrap_or(r.len());
            toks.push(Tok::Cdata(r[..e].to_string()));
            rest = &r[(e + 3).min(r.len())..];
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map(|e| &rest[e + 1..]).unwrap_or("");
        } else {
            // find '>' outside quotes
            let mut quote: Option<char> = None;
            let mut end = None;
            for (i, c) in rest.char_indices().skip(1) {
                match (quote, c) {
                    (Some(q), c) if c == q => quote = None,
                    (None, '"') | (None, '\'') => quote = Some(c),
                    (None, '>') => {
                        end = Some(i);
                        break;
                    }
                    _ => {}
                }
            }
            match end {
                Some(e) => {
                    toks.push(parse_tag(&rest[1..e]));
                    rest = &rest[e + 1..];
                }
                None => {
                    // unterminated tag: keep as literal text
                    toks.push(Tok::Text(decode_entities(rest)));
                    break;
                }
            }
        }
    }
    toks
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Heading(u8),
    Para,
    Item,
    Th,
    Td,
    TaskBody,
    Task,
    TaskStatus,
    Param,
    Macro,
    Anchor,
    AcLink,
    LinkBody,
    Table,
    Tr,
    Swallow, // plain-text-body: code/script payload, not document text
    Format,
    Skip,
    Other,
}

impl Role {
    fn collects(self) -> bool {
        matches!(
            self,
            Role::Heading(_)
                | Role::Para
                | Role::Item
                | Role::Th
                | Role::Td
                | Role::TaskBody
                | Role::TaskStatus
                | Role::Param
                | Role::Anchor
                | Role::AcLink
                | Role::LinkBody
        )
    }
    fn is_block(self) -> bool {
        matches!(self, Role::Heading(_) | Role::Para | Role::Item | Role::Td | Role::Th | Role::TaskBody)
    }
}

struct Frame {
    tag: String,
    role: Role,
    buf: String,
    attrs: BTreeMap<String, String>,
    formats: Vec<String>,
    params: Vec<(String, String)>,
    status: Option<bool>,
}

/// Column bookkeeping for one table, so colspan/rowspan do not shift the labels of later cells.
#[derive(Default)]
struct TableState {
    /// Header text per column; a spanning header fills every column it covers.
    headers: Vec<String>,
    col: usize,
    seen_td: bool,
    /// Rows still covered per column by a rowspan from an earlier row.
    occupied: Vec<usize>,
    /// Columns covered in the current row by a rowspan from above.
    covered: Vec<bool>,
    /// Text of the first cell of the current row (the row name in key/value tables).
    row_first: Option<String>,
    /// A full-width banner pushed a pseudo-heading that must end with the table.
    banner: bool,
    /// Columns named by a real `<th>` (a banner does not count): `<td>` cells there are data.
    real_th: Vec<bool>,
}

/// Span attributes are user data: missing, zero or junk means 1; huge values are capped.
fn span(attrs: &BTreeMap<String, String>, name: &str) -> usize {
    attrs.get(name).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 64)
}

impl TableState {
    fn new_row(&mut self) {
        self.col = 0;
        self.row_first = None;
        self.covered = self.occupied.iter().map(|n| *n > 0).collect();
        for n in self.occupied.iter_mut() {
            *n = n.saturating_sub(1);
        }
    }

    /// First column of the next cell; marks the columns it covers.
    fn place(&mut self, attrs: &BTreeMap<String, String>) -> (usize, usize) {
        while self.covered.get(self.col).copied().unwrap_or(false) {
            self.col += 1;
        }
        let (start, cs, rs) = (self.col, span(attrs, "colspan"), span(attrs, "rowspan"));
        if self.occupied.len() < start + cs {
            self.occupied.resize(start + cs, 0);
        }
        for n in &mut self.occupied[start..start + cs] {
            *n = (*n).max(rs - 1);
        }
        self.col += cs;
        (start, cs)
    }

    /// A cell that spans every column of the table (at least two) is a section banner.
    fn is_banner(&self, start: usize, cs: usize) -> bool {
        cs >= 2 && start == 0 && cs == self.occupied.len()
    }
}

/// A `<td>` label longer than this is content, not a column header.
const MAX_TD_HEADER_LEN: usize = 60;

/// Pseudo-heading level for a full-width table banner (below h1..h6, so a real heading ends it).
const BANNER_LEVEL: u8 = 7;

#[derive(Default)]
struct Parser {
    out: Vec<Element>,
    stack: Vec<Frame>,
    headings: Vec<(u8, String)>,
    tables: Vec<TableState>,
    loose: String,
    skip_idx: Option<usize>,
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_ui(name: &str, attrs: &BTreeMap<String, String>) -> bool {
    UI_TAGS.contains(&name)
        || attrs.get("class").is_some_and(|c| c.split_whitespace().any(|t| UI_CLASSES.contains(&t)))
        || attrs.get("id").is_some_and(|i| UI_IDS.contains(&i.as_str()))
        || attrs.get("aria-hidden").is_some_and(|v| v == "true")
}

impl Parser {
    fn emit(&mut self, kind: ElementKind, text: String, label: Option<String>, attrs: BTreeMap<String, String>, formats: Vec<String>, checked: Option<bool>) {
        let section_path = self.headings.iter().map(|(_, t)| t.clone()).collect();
        let index = self.out.len();
        self.out.push(Element { index, kind, text, section_path, label, attrs, formats, checked, key: String::new() });
    }

    fn flush_loose(&mut self) {
        let t = norm(&std::mem::take(&mut self.loose));
        if !t.is_empty() {
            self.emit(ElementKind::Paragraph, t, None, BTreeMap::new(), vec![], None);
        }
    }

    /// Index of the innermost frame text should go to. `None` = loose text or swallowed.
    fn collector(&self) -> Option<Option<usize>> {
        for (i, f) in self.stack.iter().enumerate().rev() {
            if f.role == Role::Swallow || f.role == Role::Skip {
                return Some(None);
            }
            if f.role.collects() {
                return Some(Some(i));
            }
        }
        None
    }

    fn add_text(&mut self, t: &str) {
        match self.collector() {
            Some(Some(i)) => self.stack[i].buf.push_str(t),
            Some(None) => {}
            None => self.loose.push_str(t),
        }
    }

    fn start(&mut self, name: String, attrs: BTreeMap<String, String>) {
        if self.skip_idx.is_some() {
            self.push(name, Role::Skip, attrs);
            return;
        }
        if is_ui(&name, &attrs) {
            self.skip_idx = Some(self.stack.len());
            self.push(name, Role::Skip, attrs);
            return;
        }
        let in_block = self.stack.iter().any(|f| f.role.is_block());
        let n = name.as_str();
        let role = match n {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if !in_block => Role::Heading(n.as_bytes()[1] - b'0'),
            "p" if !in_block => Role::Para,
            "li" if !in_block => Role::Item,
            "th" => Role::Th,
            "td" => Role::Td,
            "table" => Role::Table,
            "tr" => Role::Tr,
            "a" => Role::Anchor,
            "ac:task" => Role::Task,
            "ac:task-status" => Role::TaskStatus,
            "ac:task-body" => Role::TaskBody,
            "ac:structured-macro" | "ac:macro" => Role::Macro,
            "ac:parameter" => Role::Param,
            "ac:link" => Role::AcLink,
            "ac:link-body" | "ac:plain-text-link-body" => Role::LinkBody,
            "ac:plain-text-body" => Role::Swallow,
            "ri:attachment" => {
                if let Some(f) = attrs.get("ri:filename") {
                    let mut a = BTreeMap::new();
                    a.insert("filename".to_string(), f.clone());
                    self.flush_loose();
                    self.emit(ElementKind::Attachment, f.clone(), None, a, vec![], None);
                }
                Role::Other
            }
            "ri:page" | "ri:space" | "ri:user" => {
                if let Some(i) = self.stack.iter().rposition(|f| f.role == Role::AcLink) {
                    let t = attrs.get("ri:content-title").or_else(|| attrs.get("ri:space-key")).cloned().unwrap_or_else(|| if n == "ri:user" { "@user".to_string() } else { String::new() });
                    self.stack[i].attrs.insert("target".into(), t);
                }
                Role::Other
            }
            "ri:url" => {
                if let Some(v) = attrs.get("ri:value") {
                    let mut a = BTreeMap::new();
                    a.insert("href".to_string(), v.clone());
                    self.emit(ElementKind::Link, v.clone(), None, a, vec![], None);
                }
                Role::Other
            }
            x if FORMAT_TAGS.contains(&x) => Role::Format,
            _ => Role::Other,
        };
        if matches!(role, Role::Heading(_) | Role::Para | Role::Item | Role::Macro | Role::Table | Role::Task) {
            self.flush_loose();
        }
        // Paragraphs/items inside one cell must not run together ("Leader" + "SAD Dev").
        if in_block && matches!(n, "p" | "li" | "div") {
            self.add_text(" ");
        }
        match role {
            Role::Table => self.tables.push(TableState::default()),
            Role::Tr => {
                if let Some(t) = self.tables.last_mut() {
                    t.new_row();
                }
            }
            Role::Format => {
                if let Some(Some(i)) = self.collector() {
                    let f = &mut self.stack[i].formats;
                    if !f.contains(&name) {
                        f.push(name.clone());
                    }
                }
            }
            _ => {}
        }
        self.push(name, role, attrs);
    }

    fn push(&mut self, tag: String, role: Role, attrs: BTreeMap<String, String>) {
        self.stack.push(Frame { tag, role, buf: String::new(), attrs, formats: vec![], params: vec![], status: None });
    }

    fn end(&mut self, name: &str) {
        let Some(pos) = self.stack.iter().rposition(|f| f.tag == name) else { return };
        while self.stack.len() > pos {
            let idx = self.stack.len() - 1;
            let f = self.stack.pop().unwrap();
            if self.skip_idx == Some(idx) {
                self.skip_idx = None;
            } else if self.skip_idx.is_none() {
                self.close(f);
            }
        }
    }

    fn propagate(&mut self, text: &str) {
        if let Some(Some(i)) = self.collector() {
            self.stack[i].buf.push(' ');
            self.stack[i].buf.push_str(text);
        } else if self.collector().is_none() {
            self.loose.push(' ');
            self.loose.push_str(text);
        }
    }

    fn close(&mut self, f: Frame) {
        let text = norm(&f.buf);
        match f.role {
            Role::Heading(level) => {
                self.headings.retain(|(l, _)| *l < level);
                self.headings.push((level, text.clone()));
                let mut a = BTreeMap::new();
                a.insert("level".to_string(), level.to_string());
                self.emit(ElementKind::Heading, text, None, a, f.formats, None);
            }
            Role::Para | Role::Item => {
                if !text.is_empty() {
                    let k = if f.role == Role::Para { ElementKind::Paragraph } else { ElementKind::ListItem };
                    self.emit(k, text, None, BTreeMap::new(), f.formats, None);
                }
            }
            Role::Th => {
                let mut banner = false;
                if let Some(t) = self.tables.last_mut() {
                    let (start, cs) = t.place(&f.attrs);
                    banner = t.is_banner(start, cs);
                    t.banner |= banner;
                    if start == 0 {
                        t.row_first = Some(text.clone());
                    }
                    if !banner {
                        if t.real_th.len() < start + cs {
                            t.real_th.resize(start + cs, false);
                        }
                        t.real_th[start..start + cs].fill(true);
                    }
                    if !t.seen_td {
                        if t.headers.len() < start + cs {
                            t.headers.resize(start + cs, String::new());
                        }
                        // A lower header row names the sub-columns under a spanning header.
                        for h in &mut t.headers[start..start + cs] {
                            *h = text.clone();
                        }
                    }
                }
                self.emit(ElementKind::TableHeader, text.clone(), None, BTreeMap::new(), f.formats, None);
                if banner {
                    self.push_banner(text);
                }
            }
            Role::Td => {
                let mut label = None;
                let mut row = None;
                let mut banner = false;
                let mut td_header = false;
                let mut row_label = false;
                // A bold cell that spans the whole table names the block under it (e.g. "Project Risk").
                let bold = f.formats.iter().any(|x| x == "strong" || x == "b");
                if let Some(t) = self.tables.last_mut() {
                    let (start, cs) = t.place(&f.attrs);
                    if t.is_banner(start, cs) && bold && !text.is_empty() {
                        banner = true;
                        t.banner = true;
                        // A new block starts: the row under the banner may be its column header row.
                        t.seen_td = false;
                        t.headers.resize(t.headers.len().max(cs), String::new());
                        for h in &mut t.headers[..cs] {
                            *h = text.clone();
                        }
                    } else if (bold || text.ends_with('*'))
                        && !text.is_empty()
                        && text.chars().count() <= MAX_TD_HEADER_LEN
                        && !t.seen_td
                        && !t.real_th.get(start).copied().unwrap_or(false)
                    {
                        // Column header written as a `<td>` (bold / starred label above the data
                        // rows, e.g. "In Scope *"): structure, and the name of the cells below.
                        td_header = true;
                        if t.headers.len() < start + cs {
                            t.headers.resize(start + cs, String::new());
                        }
                        for h in &mut t.headers[start..start + cs] {
                            *h = text.clone();
                        }
                    } else if start == 0 && text.ends_with('*') && text.chars().count() <= MAX_TD_HEADER_LEN && !t.real_th.get(start).copied().unwrap_or(false) {
                        // A starred first cell ("Requirement *", "Team Leader *") is a row label: structure,
                        // and the name of the fields on its row.
                        row_label = true;
                        t.row_first = Some(text.clone());
                    } else {
                        t.seen_td = true;
                        label = t.headers.get(start).cloned();
                        if start == 0 {
                            t.row_first = Some(text.clone());
                        } else {
                            // Row name for key/value tables; bare row numbers say nothing, and a long
                            // first cell is content (an example risk), not a name.
                            row = t.row_first.clone().filter(|r| !r.is_empty() && r.chars().count() <= MAX_TD_HEADER_LEN && !r.chars().all(|c| c.is_ascii_digit()));
                        }
                    }
                }
                if banner {
                    self.emit(ElementKind::TableHeader, text.clone(), None, BTreeMap::new(), f.formats, None);
                    self.push_banner(text);
                } else if td_header || row_label {
                    self.emit(ElementKind::TableHeader, text, None, BTreeMap::new(), f.formats, None);
                } else {
                    let attrs = row.map(|r| BTreeMap::from([("row".to_string(), r)])).unwrap_or_default();
                    self.emit(ElementKind::TableCell, text, label, attrs, f.formats, None);
                }
            }
            Role::TaskStatus => {
                if let Some(i) = self.stack.iter().rposition(|x| x.role == Role::Task) {
                    self.stack[i].status = Some(text == "complete");
                }
            }
            Role::TaskBody => {
                let checked = self.stack.iter().rev().find(|x| x.role == Role::Task).and_then(|x| x.status).unwrap_or(false);
                self.emit(ElementKind::ChecklistItem, text, None, BTreeMap::new(), f.formats, Some(checked));
            }
            Role::Param => {
                let name = f.attrs.get("ac:name").cloned().unwrap_or_default();
                if let Some(i) = self.stack.iter().rposition(|x| x.role == Role::Macro) {
                    self.stack[i].params.push((name, text));
                }
            }
            Role::Macro => {
                let mut a = BTreeMap::new();
                let name = f.attrs.get("ac:name").cloned().unwrap_or_default();
                a.insert("name".to_string(), name.clone());
                for (k, v) in f.params {
                    a.insert(format!("param.{k}"), v);
                }
                self.emit(ElementKind::Macro, name, None, a, vec![], None);
            }
            Role::Anchor => {
                let mut a = BTreeMap::new();
                if let Some(h) = f.attrs.get("href") {
                    a.insert("href".to_string(), h.clone());
                }
                if let Some(h) = f.attrs.get("name") {
                    a.insert("anchor".to_string(), h.clone());
                }
                // <a> without href/name is just text, not a link
                if !a.is_empty() {
                    self.emit(ElementKind::Link, text.clone(), None, a, vec![], None);
                }
                self.propagate(&text);
            }
            Role::AcLink => {
                let mut a = BTreeMap::new();
                let target = f.attrs.get("target").cloned().or_else(|| f.attrs.get("ac:anchor").cloned());
                if let Some(t) = &target {
                    a.insert("target".to_string(), t.clone());
                }
                if !a.is_empty() {
                    let shown = if text.is_empty() { target.unwrap_or_default() } else { text.clone() };
                    self.emit(ElementKind::Link, shown, None, a, vec![], None);
                }
                self.propagate(&text);
            }
            Role::LinkBody => self.propagate(&text),
            Role::Table if self.tables.pop().is_some_and(|t| t.banner) => {
                self.headings.retain(|(l, _)| *l < BANNER_LEVEL);
            }
            Role::Table => {}
            _ => {}
        }
    }

    fn push_banner(&mut self, text: String) {
        self.headings.retain(|(l, _)| *l < BANNER_LEVEL);
        self.headings.push((BANNER_LEVEL, text));
    }

    fn add_br(&mut self) {
        self.add_text(" ");
    }
}

/// Parse Confluence Storage Format (or fallback HTML) into ordered elements.
/// UI chrome (buttons, nav, menus, breadcrumbs...) is dropped. Malformed input never panics.
pub fn parse_storage(storage: &str) -> Vec<Element> {
    let mut p = Parser::default();
    for tok in tokenize(storage) {
        match tok {
            Tok::Start { name, attrs, self_closing } => {
                let void = self_closing || VOID.contains(&name.as_str());
                if name == "br" && p.skip_idx.is_none() {
                    p.add_br();
                }
                p.start(name.clone(), attrs);
                if void {
                    p.end(&name);
                }
            }
            Tok::End(name) => p.end(&name),
            Tok::Text(t) | Tok::Cdata(t) => {
                if p.skip_idx.is_none() {
                    p.add_text(&t);
                }
            }
        }
    }
    while let Some(f) = p.stack.pop() {
        if p.skip_idx == Some(p.stack.len()) {
            p.skip_idx = None;
        } else if p.skip_idx.is_none() {
            p.close(f);
        }
    }
    p.flush_loose();
    let mut out = p.out;
    assign_keys(&mut out);
    out
}

/// Position key: section path + kind + column label + ordinal inside that group.
/// Used to pair a project element with its baseline counterpart.
fn assign_keys(els: &mut [Element]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for e in els.iter_mut() {
        let base = format!("{}|{:?}|{}", e.section_path.join(" > "), e.kind, e.label.as_deref().unwrap_or(""));
        let n = counts.entry(base.clone()).or_insert(0);
        e.key = format!("{base}|{n}");
        *n += 1;
    }
}

/// Jira macros and links carry per-project values (issue key, JQL, target page): FR-017 checks
/// that they are still there, not that they still point at the template's old project.
fn signature(e: &Element) -> String {
    let is_jira = e.kind == ElementKind::Macro && e.attrs.get("name").is_some_and(|n| n == "jira");
    if is_jira || e.kind == ElementKind::Link {
        return format!("{:?}|{}|{}", e.kind, e.section_path.join(" > "), if is_jira { "jira" } else { "" });
    }
    let attrs: Vec<String> = e.attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{:?}|{}|{}|{}", e.kind, e.section_path.join(" > "), e.text, attrs.join(";"))
}

fn structure_signatures(els: &[Element]) -> Vec<String> {
    els.iter().filter(|e| e.kind.is_structure()).map(signature).collect()
}

/// FR-017: compare structure (headings, order, table column names, macros, links, attachments)
/// of `output` against `baseline`. Content changes are ignored. Empty result = preserved.
/// shortcut: a moved element shows as Missing + Added; adjacent pairs are merged into Changed.
pub fn verify_structure(baseline: &[Element], output: &[Element]) -> Vec<StructureViolation> {
    let a = structure_signatures(baseline);
    let b = structure_signatures(output);
    let (n, m) = (a.len(), b.len());
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let mut v: Vec<StructureViolation> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if i < n && (j >= m || lcs[i + 1][j] >= lcs[i][j + 1]) {
            v.push(StructureViolation::Missing { expected: a[i].clone() });
            i += 1;
        } else {
            let found = b[j].clone();
            if let Some(StructureViolation::Missing { expected }) = v.last().cloned() {
                v.pop();
                v.push(StructureViolation::Changed { expected, found });
            } else {
                v.push(StructureViolation::Added { found });
            }
            j += 1;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(els: &[Element]) -> Vec<ElementKind> {
        els.iter().map(|e| e.kind).collect()
    }

    const PAGE: &str = r#"
<h1>Scope</h1><p>In <strong>scope</strong>: login &amp; logout</p>
<table><tbody><tr><th>Item</th><th>Status</th></tr><tr><td><p>Login</p></td><td>&nbsp;</td></tr></tbody></table>
<ac:task-list><ac:task><ac:task-status>complete</ac:task-status><ac:task-body>Done thing</ac:task-body></ac:task>
<ac:task><ac:task-status>incomplete</ac:task-status><ac:task-body>Todo</ac:task-body></ac:task></ac:task-list>
<ac:structured-macro ac:name="info"><ac:parameter ac:name="title">T</ac:parameter><ac:rich-text-body><p>Note</p></ac:rich-text-body></ac:structured-macro>
<ac:structured-macro ac:name="code"><ac:plain-text-body><![CDATA[secret <b>code</b>]]></ac:plain-text-body></ac:structured-macro>
<p><a href="https://x.test/a">link</a> <ac:link><ri:page ri:content-title="Other"/><ac:plain-text-link-body><![CDATA[Other page]]></ac:plain-text-link-body></ac:link></p>
<ac:image><ri:attachment ri:filename="a.png"/></ac:image>
"#;

    #[test]
    fn parses_all_element_types() {
        let e = parse_storage(PAGE);
        let k = kinds(&e);
        for want in [
            ElementKind::Heading, ElementKind::TableHeader, ElementKind::TableCell,
            ElementKind::ChecklistItem, ElementKind::Macro, ElementKind::Link, ElementKind::Attachment,
            ElementKind::Paragraph,
        ] {
            assert!(k.contains(&want), "missing {want:?}");
        }
        let cell = e.iter().find(|x| x.text == "Login").unwrap();
        assert_eq!(cell.kind, ElementKind::TableCell);
        assert_eq!(cell.label.as_deref(), Some("Item"));
        // nbsp-only cell is an empty cell, not text
        let empty = e.iter().find(|x| x.label.as_deref() == Some("Status")).unwrap();
        assert_eq!(empty.text, "");
        let tasks: Vec<_> = e.iter().filter(|x| x.kind == ElementKind::ChecklistItem).map(|x| x.checked).collect();
        assert_eq!(tasks, vec![Some(true), Some(false)]);
        let p = e.iter().find(|x| x.text.starts_with("In scope")).unwrap();
        assert_eq!(p.text, "In scope: login & logout");
        assert!(p.formats.contains(&"strong".to_string()));
        assert_eq!(p.section_path, vec!["Scope".to_string()]);
        let m = e.iter().find(|x| x.attrs.get("name").map(|s| s.as_str()) == Some("info")).unwrap();
        assert_eq!(m.attrs.get("param.title").map(|s| s.as_str()), Some("T"));
        assert!(e.iter().any(|x| x.kind == ElementKind::Link && x.attrs.get("target").map(|s| s.as_str()) == Some("Other")));
        // plain-text-body payload is not document text
        assert!(!e.iter().any(|x| x.text.contains("secret")));
    }

    #[test]
    fn ignores_ui_elements() {
        let html = r#"<nav><a href="/x">Menu</a></nav><button>Edit</button><div class="aui-button">Edit</div>
        <div id="breadcrumb-section"><p>Home</p></div><h1>Real</h1><p>Body</p><footer><p>foot</p></footer>"#;
        let e = parse_storage(html);
        let texts: Vec<_> = e.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, vec!["Real", "Body"]);
    }

    #[test]
    fn malformed_input_does_not_panic() {
        for s in ["", "   ", "<", "<p", "<p>unclosed", "</p></td>", "<table><td>x", "<a href=\"x>t", "&", "&#xZZ;&#99999999;", "<!-- c", "<![CDATA[x", "<td><td><td>", "<h1><h2>x"] {
            let _ = parse_storage(s);
        }
        let e = parse_storage("<p>unclosed text");
        assert_eq!(e[0].text, "unclosed text");
        assert_eq!(parse_storage("plain text only")[0].kind, ElementKind::Paragraph);
    }

    #[test]
    fn colspan_and_rowspan_keep_cell_labels_aligned() {
        let html = r#"<table><tbody>
<tr><th rowspan="2">ID</th><th colspan="2">Result</th><th>Note</th></tr>
<tr><th>Expected</th><th>Actual Result</th></tr>
<tr><td rowspan="2">TC-1</td><td>e1</td><td>a1</td><td>n1</td></tr>
<tr><td>e2</td><td>a2</td><td>n2</td></tr>
<tr><td colspan="3">wide</td><td>n3</td></tr>
<tr><td colspan="0">z</td><td colspan="junk">e4</td><td rowspan="99999">a4</td></tr>
</tbody></table>"#;
        let e = parse_storage(html);
        let label = |t: &str| e.iter().find(|x| x.text == t).and_then(|x| x.label.clone()).unwrap_or_default();
        for (t, l) in [("TC-1", "ID"), ("e1", "Expected"), ("a1", "Actual Result"), ("n1", "Note")] {
            assert_eq!(label(t), l, "{t}");
        }
        // TC-1 spans down: the next row starts at column 1.
        for (t, l) in [("e2", "Expected"), ("a2", "Actual Result"), ("n2", "Note")] {
            assert_eq!(label(t), l, "{t}");
        }
        assert_eq!((label("wide"), label("n3")), ("ID".into(), "Note".into()));
        // Bad span values count as 1; a huge rowspan is capped, never a panic.
        assert_eq!((label("z"), label("e4"), label("a4")), ("ID".into(), "Expected".into(), "Actual Result".into()));
    }

    #[test]
    fn full_width_bold_cell_is_a_banner_and_rows_get_names() {
        let html = "<h2>S</h2><table><tr><th>Item</th><th>Info</th></tr>\
<tr><td>Entry</td><td><ul><li>a</li><li>b</li></ul></td></tr>\
<tr><td colspan=\"2\"><strong>Block B</strong></td></tr><tr><td>1</td><td>x</td></tr>\
<tr><td colspan=\"2\">plain wide note</td></tr></table><p>after</p>";
        let e = parse_storage(html);
        let by = |t: &str| e.iter().find(|x| x.text == t).unwrap();
        assert_eq!(by("a b").attrs.get("row").map(String::as_str), Some("Entry"));
        assert_eq!(by("Block B").kind, ElementKind::TableHeader);
        assert_eq!(by("x").section_path, vec!["S", "Block B"]);
        assert_eq!(by("x").attrs.get("row"), None); // a bare row number is not a name
        // not bold: stays content; banner ends with its table
        assert_eq!(by("plain wide note").kind, ElementKind::TableCell);
        assert_eq!(by("after").section_path, vec!["S"]);
    }

    #[test]
    fn nested_tables_and_headings_levels() {
        let e = parse_storage("<h1>A</h1><h2>B</h2><h2>C</h2><p>x</p><h1>D</h1><p>y</p>");
        let x = e.iter().find(|e| e.text == "x").unwrap();
        assert_eq!(x.section_path, vec!["A", "C"]);
        let y = e.iter().find(|e| e.text == "y").unwrap();
        assert_eq!(y.section_path, vec!["D"]);
    }

    #[test]
    fn verify_structure_cases() {
        let base = parse_storage("<h1>A</h1><table><tr><th>Col</th></tr><tr><td>v</td></tr></table><h1>B</h1>");
        // content change only: preserved
        let ok = parse_storage("<h1>A</h1><table><tr><th>Col</th></tr><tr><td>NEW</td></tr></table><h1>B</h1>");
        assert!(verify_structure(&base, &ok).is_empty());
        // missing section
        let miss = parse_storage("<h1>A</h1><table><tr><th>Col</th></tr><tr><td>v</td></tr></table>");
        assert!(matches!(verify_structure(&base, &miss).as_slice(), [StructureViolation::Missing { .. }]));
        // renamed column
        let ren = parse_storage("<h1>A</h1><table><tr><th>Kolom</th></tr><tr><td>v</td></tr></table><h1>B</h1>");
        assert!(matches!(verify_structure(&base, &ren).as_slice(), [StructureViolation::Changed { .. }]));
        // added section
        let add = parse_storage("<h1>A</h1><table><tr><th>Col</th></tr><tr><td>v</td></tr></table><h1>B</h1><h1>C</h1>");
        assert!(matches!(verify_structure(&base, &add).as_slice(), [StructureViolation::Added { .. }]));
        // reordered sections
        let re = parse_storage("<h1>B</h1><h1>A</h1><table><tr><th>Col</th></tr></table>");
        assert!(!verify_structure(&base, &re).is_empty());
        // empty output: everything missing
        assert_eq!(verify_structure(&base, &[]).len(), 3);
    }

    #[test]
    fn a_starred_first_cell_is_a_row_label_not_a_field() {
        let els = parse_storage("<h1>Staffing</h1><table><tbody><tr><td><strong>Roles</strong></td><td>Responsibilities</td></tr><tr><td>Team Leader *</td><td>Mengawasi</td></tr></tbody></table>");
        let leader = els.iter().find(|e| e.text == "Team Leader *").unwrap();
        assert!(leader.kind.is_structure());
        let resp = els.iter().find(|e| e.text == "Mengawasi").unwrap();
        assert_eq!(resp.attrs.get("row").map(String::as_str), Some("Team Leader *"));
    }
}
