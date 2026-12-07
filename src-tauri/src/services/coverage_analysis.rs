//! Coverage analysis of SIT scenarios against BRD requirements (spec `saya-mau-di-menu-coverage`).
//!
//! Pure logic, no I/O and no LLM:
//! 1. `extract_requirements` reads three sections of the BRD body (Kebutuhan Fungsional, Alur Proses
//!    Bisnis, Fungsi Fungsi yang Diharapkan). A section ends by heading numbering, not heading level,
//!    because the real BRD keeps the feature tables under unnumbered `A.`/`B.`/`C.` headings.
//! 2. `parse_scenarios` reads the scenario tables of the SIT "Scenario Detail and Screen Capture" page.
//! 3. `classify` tags a scenario with a path type, a test level and dimensions by fixed keywords.
//! 4. `build_report` links requirements and scenarios (`coverage::build_matrix`) and builds the summary,
//!    the gaps and the suggested drafts.

use crate::services::coverage::{build_matrix, Item, Link};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// shortcut: a page with more requirements or scenarios than this is cut, with a notice.
pub const MAX_ITEMS: usize = 2000;
/// Warn when Positive scenarios are more than this percent of all scenarios.
pub const POSITIVE_HEAVY_PCT: u64 = 70;
const MIN_NARRATIVE_CHARS: usize = 40;

// ---------- errors ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalysisError {
    NoRequirementSections,
    NoScenarios,
}

impl std::fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnalysisError::NoRequirementSections => write!(f, "Bagian Kebutuhan Fungsional, Alur Proses Bisnis, dan Fungsi Fungsi yang diharapkan tidak ditemukan di page BRD."),
            AnalysisError::NoScenarios => write!(f, "Page SIT tidak berisi tabel scenario (butuh label Scenario atau Steps)."),
        }
    }
}

// ---------- minimal XHTML tree ----------

#[derive(Debug, Clone)]
enum Node {
    Text(String),
    El(El),
}

#[derive(Debug, Clone, Default)]
struct El {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

impl El {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

fn decode_entities(s: &str) -> String {
    let re = Regex::new(r"&#(x?)([0-9a-fA-F]+);").unwrap();
    let s = re.replace_all(s, |c: &regex::Captures| {
        let radix = if &c[1] == "x" { 16 } else { 10 };
        u32::from_str_radix(&c[2], radix).ok().and_then(char::from_u32).map(String::from).unwrap_or_default()
    });
    s.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").replace('\u{00a0}', " ")
}

const VOID: [&str; 6] = ["br", "hr", "img", "col", "input", "meta"];

fn parse_tree(storage: &str) -> El {
    let tok = Regex::new(r#"(?s)<!\[CDATA\[.*?\]\]>|<!--.*?-->|</([A-Za-z][\w:.-]*)\s*>|<([A-Za-z][\w:.-]*)((?:[^>"']|"[^"]*"|'[^']*')*?)(/?)>|([^<]+)|(<)"#).unwrap();
    let attr_re = Regex::new(r#"([\w:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap();
    let mut stack: Vec<El> = vec![El { name: "#root".into(), ..Default::default() }];
    fn pop(stack: &mut Vec<El>) {
        if stack.len() > 1 {
            let e = stack.pop().unwrap();
            stack.last_mut().unwrap().children.push(Node::El(e));
        }
    }
    for c in tok.captures_iter(storage) {
        if let Some(close) = c.get(1) {
            let name = close.as_str().to_lowercase();
            if let Some(pos) = stack.iter().rposition(|e| e.name == name) {
                if pos > 0 {
                    while stack.len() > pos {
                        pop(&mut stack);
                    }
                }
            }
        } else if let Some(open) = c.get(2) {
            let name = open.as_str().to_lowercase();
            let attrs = attr_re
                .captures_iter(c.get(3).map_or("", |m| m.as_str()))
                .map(|a| (a[1].to_lowercase(), decode_entities(a.get(2).or(a.get(3)).map_or("", |m| m.as_str()))))
                .collect();
            let el = El { name: name.clone(), attrs, children: vec![] };
            let self_closing = c.get(4).is_some_and(|m| !m.as_str().is_empty());
            if self_closing || VOID.contains(&name.as_str()) {
                stack.last_mut().unwrap().children.push(Node::El(el));
            } else {
                stack.push(el);
            }
        } else if let Some(text) = c.get(5) {
            stack.last_mut().unwrap().children.push(Node::Text(decode_entities(text.as_str())));
        } else if c.get(6).is_some() {
            stack.last_mut().unwrap().children.push(Node::Text("<".into()));
        }
    }
    while stack.len() > 1 {
        pop(&mut stack);
    }
    stack.pop().unwrap()
}

/// Macros that hold template instructions, diagrams or generated lists: never read as text.
const SKIP_MACROS: [&str; 11] = ["information", "info", "warning", "note", "tip", "drawio", "gliffy", "toc", "children", "jira", "code"];
const SKIP_ELEMENTS: [&str; 6] = ["ac:parameter", "ri:attachment", "ac:image", "ac:plain-text-body", "script", "style"];
const BLOCK_ELEMENTS: [&str; 16] = ["p", "div", "br", "tr", "td", "th", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "table", "ac:rich-text-body"];

fn is_skipped(e: &El) -> bool {
    SKIP_ELEMENTS.contains(&e.name.as_str()) || (e.name == "ac:structured-macro" && e.attr("ac:name").is_some_and(|n| SKIP_MACROS.contains(&n.to_lowercase().as_str())))
}

fn collect_text(n: &Node, out: &mut String) {
    match n {
        Node::Text(t) => out.push_str(t),
        Node::El(e) => {
            if is_skipped(e) {
                return;
            }
            if e.name == "li" {
                out.push_str(" ; ");
            } else if BLOCK_ELEMENTS.contains(&e.name.as_str()) {
                out.push(' ');
            }
            for c in &e.children {
                collect_text(c, out);
            }
            if BLOCK_ELEMENTS.contains(&e.name.as_str()) {
                out.push(' ');
            }
        }
    }
}

/// Visible text with single spaces; list items joined with " ; ".
fn clean(raw: &str) -> String {
    let parts: Vec<String> = raw.split(';').map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect();
    parts.join(" ; ")
}

fn text_of(e: &El) -> String {
    let mut s = String::new();
    for c in &e.children {
        collect_text(c, &mut s);
    }
    clean(&s)
}

// ---------- blocks ----------

#[derive(Debug, Clone)]
struct Cell {
    text: String,
    /// Jira issue keys of Jira macros (or browse links) inside the cell. The macro itself is not text.
    jira_keys: Vec<String>,
}

#[derive(Debug, Clone)]
enum Block {
    Heading { level: u8, text: String },
    Table(Vec<Vec<Cell>>),
    Item(String),
    Para(String),
}

fn collect_jira_keys(n: &Node, out: &mut Vec<String>) {
    let Node::El(e) = n else { return };
    if e.name == "ac:structured-macro" && e.attr("ac:name").is_some_and(|n| n.eq_ignore_ascii_case("jira")) {
        for c in &e.children {
            if let Node::El(p) = c {
                if p.name == "ac:parameter" && p.attr("ac:name") == Some("key") {
                    let k = text_of(p).trim().to_uppercase();
                    if is_jira_key(&k) && !out.contains(&k) {
                        out.push(k);
                    }
                }
            }
        }
        return;
    }
    if e.name == "a" {
        if let Some(href) = e.attr("href") {
            let re = Regex::new(r"/browse/([A-Za-z][A-Za-z0-9_]+-\d+)").unwrap();
            if let Some(c) = re.captures(href) {
                let k = c[1].to_uppercase();
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
    }
    for c in &e.children {
        collect_jira_keys(c, out);
    }
}

/// Jira issue keys in a cell, in page order, without repeats.
fn jira_keys_in(e: &El) -> Vec<String> {
    let mut out = Vec::new();
    for c in &e.children {
        collect_jira_keys(c, &mut out);
    }
    out
}

pub fn is_jira_key(s: &str) -> bool {
    Regex::new(r"^[A-Z][A-Z0-9_]+-\d+$").unwrap().is_match(s)
}

fn table_rows(table: &El) -> Vec<Vec<Cell>> {
    fn walk(e: &El, rows: &mut Vec<Vec<Cell>>) {
        for n in &e.children {
            if let Node::El(c) = n {
                match c.name.as_str() {
                    "tr" => {
                        let cells: Vec<Cell> = c
                            .children
                            .iter()
                            .filter_map(|n| if let Node::El(x) = n { Some(x) } else { None })
                            .filter(|x| x.name == "th" || x.name == "td")
                            .map(|x| Cell { text: text_of(x), jira_keys: jira_keys_in(x) })
                            .collect();
                        rows.push(cells);
                    }
                    "thead" | "tbody" | "tfoot" => walk(c, rows),
                    _ => {}
                }
            }
        }
    }
    let mut rows = Vec::new();
    walk(table, &mut rows);
    rows
}

fn walk_blocks(n: &Node, out: &mut Vec<Block>) {
    let Node::El(e) = n else { return };
    if is_skipped(e) {
        return;
    }
    match e.name.as_str() {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = e.name.as_bytes()[1] - b'0';
            out.push(Block::Heading { level, text: text_of(e) });
        }
        "table" => out.push(Block::Table(table_rows(e))),
        "p" => {
            let t = text_of(e);
            if !t.is_empty() {
                out.push(Block::Para(t));
            }
        }
        "li" => {
            let mut own = String::new();
            for c in &e.children {
                if let Node::El(x) = c {
                    if x.name == "ul" || x.name == "ol" {
                        continue;
                    }
                }
                collect_text(c, &mut own);
            }
            let t = clean(&own);
            if !t.is_empty() {
                out.push(Block::Item(t));
            }
            for c in &e.children {
                if let Node::El(x) = c {
                    if x.name == "ul" || x.name == "ol" {
                        walk_blocks(c, out);
                    }
                }
            }
        }
        _ => {
            for c in &e.children {
                walk_blocks(c, out);
            }
        }
    }
}

fn blocks(storage: &str) -> Vec<Block> {
    let root = parse_tree(storage);
    let mut out = Vec::new();
    for c in &root.children {
        walk_blocks(c, &mut out);
    }
    out
}

/// Lowercase, punctuation to spaces, single spaces.
pub fn norm(s: &str) -> String {
    let mapped: String = s.chars().map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { ' ' }).collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------- requirements ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
    KebutuhanFungsional,
    AlurProsesBisnis,
    FungsiDiharapkan,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::KebutuhanFungsional => "Kebutuhan Fungsional",
            Section::AlurProsesBisnis => "Alur Proses Bisnis",
            Section::FungsiDiharapkan => "Fungsi Fungsi yang diharapkan",
        }
    }
    fn from_title(norm_title: &str) -> Option<Section> {
        match norm_title {
            "kebutuhan fungsional" => Some(Section::KebutuhanFungsional),
            "alur proses bisnis" => Some(Section::AlurProsesBisnis),
            "fungsi fungsi yang diharapkan" => Some(Section::FungsiDiharapkan),
            _ => None,
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Section::KebutuhanFungsional => "KF",
            Section::AlurProsesBisnis => "APB",
            Section::FungsiDiharapkan => "FFH",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Requirement {
    pub id: String,
    pub title: String,
    pub text: String,
    pub section: Section,
    pub auto_id: bool,
    /// Other sections that list the same feature (merged into this requirement).
    pub also_in: Vec<Section>,
    /// Narrative paragraph (Alur Proses Bisnis): coarse, shown with a "narasi" mark.
    pub narrative: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extraction {
    pub requirements: Vec<Requirement>,
    /// Sections that gave no requirement (heading absent, or present without items of its own).
    pub missing_sections: Vec<Section>,
    /// Subset of missing_sections whose heading was not found at all.
    pub absent_sections: Vec<Section>,
}

fn parse_heading(text: &str) -> (Option<Vec<u32>>, String) {
    let re = Regex::new(r"^(\d+(?:\.\d+)*)\.?\s+(.*)$").unwrap();
    if let Some(c) = re.captures(text.trim()) {
        let nums: Vec<u32> = c[1].split('.').filter_map(|n| n.parse().ok()).collect();
        return (Some(nums), norm(&c[2]));
    }
    (None, norm(text))
}

struct Open {
    sec: Section,
    level: u8,
    num: Option<Vec<u32>>,
}

#[derive(Default)]
struct Bucket {
    opened: bool,
    tables: Vec<(Option<String>, Vec<Vec<Cell>>)>,
    items: Vec<String>,
    paras: Vec<String>,
}

fn ends_section(open: &Open, level: u8, num: &Option<Vec<u32>>) -> bool {
    match (&open.num, num) {
        (Some(n), Some(m)) => {
            let descendant = m.len() > n.len() && m[..n.len()] == n[..];
            // Kebutuhan Fungsional keeps only its own text: it stops at its first numbered sub-heading.
            !descendant || open.sec == Section::KebutuhanFungsional
        }
        (Some(_), None) => false,
        (None, _) => level <= open.level,
    }
}

fn split_title(feature: &str) -> String {
    let re = Regex::new(r"(?i)\bAs an?\b").unwrap();
    let t = match re.find(feature) {
        Some(m) => feature[..m.start()].trim().to_string(),
        None => String::new(),
    };
    if t.is_empty() {
        feature.chars().take(80).collect::<String>().trim().to_string()
    } else {
        t
    }
}

fn explicit_id(text: &str) -> Option<String> {
    let re = Regex::new(r"(?i)\b(?:FR|NFR|KF|BR|REQ|UC)-?\d{1,4}\b").unwrap();
    re.find(text).map(|m| m.as_str().to_uppercase())
}

fn col_index(header: &[Cell], name: &str) -> Option<usize> {
    header.iter().position(|c| norm(&c.text) == name)
}

pub fn extract_requirements(storage: &str) -> Result<Extraction, AnalysisError> {
    let mut buckets: HashMap<Section, Bucket> = HashMap::new();
    let mut open: Option<Open> = None;
    let mut letter: Option<String> = None;
    let letter_re = Regex::new(r"^([A-Za-z])\.\s").unwrap();

    for b in blocks(storage) {
        match b {
            Block::Heading { level, text } => {
                let (num, title) = parse_heading(&text);
                if let Some(sec) = Section::from_title(&title) {
                    open = Some(Open { sec, level, num });
                    letter = None;
                    buckets.entry(sec).or_default().opened = true;
                    continue;
                }
                if let Some(o) = &open {
                    if ends_section(o, level, &num) {
                        open = None;
                    }
                }
                if num.is_none() {
                    letter = letter_re.captures(text.trim()).map(|c| c[1].to_uppercase());
                }
            }
            Block::Table(rows) => {
                if let Some(o) = &open {
                    buckets.entry(o.sec).or_default().tables.push((letter.clone(), rows));
                }
            }
            Block::Item(t) => {
                if let Some(o) = &open {
                    buckets.entry(o.sec).or_default().items.push(t);
                }
            }
            Block::Para(t) => {
                if let Some(o) = &open {
                    buckets.entry(o.sec).or_default().paras.push(t);
                }
            }
        }
    }

    let mut used: HashSet<String> = HashSet::new();
    let mut seen: HashSet<(Section, String)> = HashSet::new();
    let mut fungsi: Vec<Requirement> = Vec::new();

    // Fungsi Fungsi yang Diharapkan: rows of the Feature / Acceptance Criteria tables.
    if let Some(b) = buckets.get(&Section::FungsiDiharapkan) {
        let mut counter = 0usize;
        let mut any_table = false;
        for (blk_letter, rows) in &b.tables {
            let Some(header) = rows.first() else { continue };
            let (Some(fi), Some(ai)) = (col_index(header, "feature"), col_index(header, "acceptance criteria")) else { continue };
            any_table = true;
            let ni = col_index(header, "no");
            for (idx, row) in rows.iter().enumerate().skip(1) {
                let feature = row.get(fi).map(|c| c.text.clone()).unwrap_or_default();
                if feature.chars().count() < 3 {
                    continue;
                }
                let ac = row.get(ai).map(|c| c.text.clone()).unwrap_or_default();
                let text = format!("{feature} {ac}").trim().to_string();
                if !seen.insert((Section::FungsiDiharapkan, norm(&text))) {
                    continue;
                }
                counter += 1;
                let title = split_title(&feature);
                let no = ni.and_then(|i| row.get(i)).map(|c| c.text.trim().to_string()).filter(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty()).map(|s| s.parse::<usize>().unwrap_or(idx)).unwrap_or(idx);
                let auto = match blk_letter {
                    Some(l) => format!("FFH-{l}-{no:02}"),
                    None => format!("FFH-{counter:03}"),
                };
                let (id, auto_id) = match explicit_id(&text) {
                    Some(e) if !used.contains(&e) => (e, false),
                    _ => (auto, true),
                };
                let id = unique(&mut used, id);
                fungsi.push(Requirement { id, title, text, section: Section::FungsiDiharapkan, auto_id, also_in: vec![], narrative: false });
            }
        }
        if !any_table {
            let fallback: Vec<&String> = if !b.items.is_empty() { b.items.iter().collect() } else { b.paras.iter().filter(|p| p.chars().count() >= MIN_NARRATIVE_CHARS).collect() };
            for (i, t) in fallback.iter().enumerate() {
                if t.chars().count() < 3 || !seen.insert((Section::FungsiDiharapkan, norm(t))) {
                    continue;
                }
                let (id, auto_id) = match explicit_id(t) {
                    Some(e) if !used.contains(&e) => (e, false),
                    _ => (format!("FFH-{:03}", i + 1), true),
                };
                let id = unique(&mut used, id);
                fungsi.push(Requirement { id, title: t.chars().take(80).collect(), text: (*t).clone(), section: Section::FungsiDiharapkan, auto_id, also_in: vec![], narrative: false });
            }
        }
    }

    // Only the Fungsi Fungsi yang Diharapkan section gives requirements (user decision): the other two
    // headings are still recognised so they end this section correctly, but nothing is read from them.
    let missing: Vec<Section> = if fungsi.is_empty() { vec![Section::FungsiDiharapkan] } else { Vec::new() };
    let requirements = fungsi;
    if requirements.is_empty() {
        return Err(AnalysisError::NoRequirementSections);
    }
    let absent: Vec<Section> = missing.iter().copied().filter(|s| !buckets.get(s).is_some_and(|b| b.opened)).collect();
    Ok(Extraction { requirements, missing_sections: missing, absent_sections: absent })
}

fn unique(used: &mut HashSet<String>, id: String) -> String {
    let mut candidate = id.clone();
    let mut n = 2;
    while used.contains(&candidate) {
        candidate = format!("{id}-{n}");
        n += 1;
    }
    used.insert(candidate.clone());
    candidate
}

/// Heading texts of a page body (used as extra context when matching requirements).
pub fn heading_texts(storage: &str) -> Vec<String> {
    blocks(storage)
        .into_iter()
        .filter_map(|b| if let Block::Heading { text, .. } = b { Some(parse_heading(&text).1) } else { None })
        .filter(|t| t.chars().count() >= 4)
        .collect()
}

pub fn requirement_embed_text(r: &Requirement) -> String {
    format!("{} {}", r.title, r.text).chars().take(1500).collect()
}

// ---------- scenarios ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scenario {
    pub test_case_no: String,
    pub function_name: String,
    pub scenario: String,
    pub input_data: String,
    pub steps: String,
    pub expected: String,
    /// Jira keys found in the Scenario cell (Jira macro). When the cell holds only the macro, the title comes from Jira.
    #[serde(default)]
    pub jira_keys: Vec<String>,
    /// `scenario` holds the Jira summary of `jira_keys`.
    #[serde(default)]
    pub scenario_from_jira: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    No,
    Function,
    Scenario,
    Input,
    Steps,
    Expected,
}

fn field_of(label: &str) -> Option<Field> {
    match norm(label).as_str() {
        "no test case" | "no tc" | "test case no" | "test case" | "no" | "id" | "tc" => Some(Field::No),
        "function" | "function name" | "fungsi" | "nama fungsi" => Some(Field::Function),
        "scenario" | "skenario" => Some(Field::Scenario),
        "input data" | "input" | "data input" => Some(Field::Input),
        "steps" | "step" | "langkah" | "langkah langkah" => Some(Field::Steps),
        "expected result" | "expected" | "hasil yang diharapkan" | "hasil diharapkan" => Some(Field::Expected),
        _ => None,
    }
}

fn fill(s: &mut Scenario, f: Field, v: String) {
    match f {
        Field::No => s.test_case_no = v,
        Field::Function => s.function_name = v,
        Field::Scenario => s.scenario = v,
        Field::Input => s.input_data = v,
        Field::Steps => s.steps = v,
        Field::Expected => s.expected = v,
    }
}

fn empty_scenario() -> Scenario {
    Scenario { test_case_no: String::new(), function_name: String::new(), scenario: String::new(), input_data: String::new(), steps: String::new(), expected: String::new(), jira_keys: Vec::new(), scenario_from_jira: false }
}

pub fn parse_scenarios(storage: &str) -> Result<Vec<Scenario>, AnalysisError> {
    let mut found: Vec<Scenario> = Vec::new();
    for b in blocks(storage) {
        let Block::Table(rows) = b else { continue };
        let Some(first) = rows.first() else { continue };
        let header_fields: Vec<Option<Field>> = first.iter().map(|c| field_of(&c.text)).collect();
        let recognized = header_fields.iter().flatten().count();
        let horizontal = first.len() >= 3 && recognized >= 2 && header_fields.iter().flatten().any(|f| matches!(f, Field::Scenario | Field::Steps));
        let mut produced: Vec<Scenario> = Vec::new();
        if horizontal {
            for row in rows.iter().skip(1) {
                let mut s = empty_scenario();
                for (i, f) in header_fields.iter().enumerate() {
                    if let (Some(f), Some(c)) = (f, row.get(i)) {
                        fill(&mut s, *f, c.text.clone());
                        if *f == Field::Scenario {
                            s.jira_keys = c.jira_keys.clone();
                        }
                    }
                }
                produced.push(s);
            }
        } else {
            let mut s = empty_scenario();
            for row in &rows {
                if row.len() < 2 {
                    continue;
                }
                if let Some(f) = field_of(&row[0].text) {
                    let v = row[1..].iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
                    fill(&mut s, f, v.trim().to_string());
                    if f == Field::Scenario {
                        for k in row[1..].iter().flat_map(|c| c.jira_keys.iter()) {
                            if !s.jira_keys.contains(k) {
                                s.jira_keys.push(k.clone());
                            }
                        }
                    }
                }
            }
            produced.push(s);
        }
        for s in produced {
            if s.scenario.is_empty() && s.steps.is_empty() && s.jira_keys.is_empty() {
                continue;
            }
            found.push(s);
        }
    }
    if found.is_empty() {
        return Err(AnalysisError::NoScenarios);
    }
    let mut used: HashSet<String> = HashSet::new();
    for (i, s) in found.iter_mut().enumerate() {
        let base = if s.test_case_no.trim().is_empty() { format!("SC-{:03}", i + 1) } else { s.test_case_no.trim().to_string() };
        s.test_case_no = unique(&mut used, base);
    }
    Ok(found)
}

/// The Scenario cell has only Jira key(s): a macro (no text) or a link whose text is the key.
fn needs_jira_title(s: &Scenario) -> bool {
    if s.jira_keys.is_empty() {
        return false;
    }
    let rest = s.jira_keys.iter().fold(s.scenario.to_uppercase(), |t, k| t.replace(k.as_str(), ""));
    rest.chars().all(|c| !c.is_alphanumeric())
}

/// Keys of scenarios whose Scenario cell holds only a Jira macro: their title lives in Jira.
pub fn jira_keys_needing_title(scenarios: &[Scenario]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in scenarios.iter().filter(|s| needs_jira_title(s)) {
        for k in &s.jira_keys {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
    }
    out
}

/// Put the Jira summary in `scenario` for scenarios that only had the macro. Keys Jira did not return
/// stay as the key itself (title = key) and are returned so the caller can say so.
pub fn apply_jira_titles(scenarios: &mut [Scenario], titles: &HashMap<String, String>) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    for s in scenarios.iter_mut().filter(|s| needs_jira_title(s)) {
        let found: Vec<&str> = s.jira_keys.iter().filter_map(|k| titles.get(k)).map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
        for k in &s.jira_keys {
            if titles.get(k).map_or(true, |t| t.trim().is_empty()) && !missing.contains(k) {
                missing.push(k.clone());
            }
        }
        if found.is_empty() {
            s.scenario = s.jira_keys.join(", ");
        } else {
            s.scenario = found.join(" ; ");
            s.scenario_from_jira = true;
        }
    }
    missing
}

pub fn scenario_embed_text(s: &Scenario) -> String {
    format!("{} {} {}", s.function_name, s.scenario, s.steps).chars().take(1500).collect()
}

fn scenario_link_text(s: &Scenario) -> String {
    format!("{} {} {} {}", s.test_case_no, s.scenario, s.steps, s.expected)
}

// ---------- classification ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PathType {
    Positive,
    Negative,
    Edge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Unit,
    Api,
    Ui,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dimension {
    InputBoundary,
    Network,
    Security,
    Concurrency,
    NegativePath,
}

pub const ALL_DIMENSIONS: [Dimension; 5] = [Dimension::InputBoundary, Dimension::Network, Dimension::Security, Dimension::Concurrency, Dimension::NegativePath];

impl Dimension {
    pub fn label(self) -> &'static str {
        match self {
            Dimension::InputBoundary => "Validasi input / boundary value",
            Dimension::Network => "Error jaringan / timeout",
            Dimension::Security => "Keamanan (authorization, IDOR, injeksi)",
            Dimension::Concurrency => "Konkurensi / race condition",
            Dimension::NegativePath => "Negative path",
        }
    }
}

const EDGE_KW: &[&str] = &["batas", "boundary", "maksimum", "minimum", "maksimal", "minimal", "max", "min", "tepat", "limit", "panjang karakter", "karakter spesial", "nol", "hari ke-"];
const NEGATIVE_KW: &[&str] = &["tidak valid", "invalid", "gagal", "error", "salah", "ditolak", "reject", "kosong", "tidak boleh", "tidak bisa", "unauthorized", "expired", "duplikat", "not found", "tidak ditemukan"];
const UNIT_KW: &[&str] = &["unit test", "method", "class", "helper", "perhitungan", "kalkulasi", "fungsi helper"];
const API_KW: &[&str] = &["api", "endpoint", "kafka", "consumer", "sftp", "batch", "job", "database", "query", "response", "request", "json", "integrasi", "queue", "http"];
const UI_KW: &[&str] = &["menu", "halaman", "tombol", "klik", "layar", "login", "form", "notifikasi", "tampil", "buka", "pilih"];
const INPUT_KW: &[&str] = &["validasi", "format", "panjang", "karakter", "maksimum", "minimum", "batas", "boundary", "wajib diisi", "kosong", "angka"];
const NETWORK_KW: &[&str] = &["timeout", "time out", "koneksi", "jaringan", "network", "retry", "tidak merespons", "offline", "503", "504", "gagal kirim"];
const SECURITY_KW: &[&str] = &["otorisasi", "authorization", "hak akses", "role", "token", "idor", "injeksi", "injection", "xss", "tanpa login", "unauthorized", "401", "403", "sesi"];
const CONCURRENCY_KW: &[&str] = &["bersamaan", "dua kali", "double click", "race", "concurrent", "paralel", "idempoten"];

fn has_kw(lower: &str, tokens: &[&str], kw: &str) -> bool {
    if kw.contains(' ') || kw.contains('-') {
        lower.contains(kw)
    } else if kw.chars().count() < 5 {
        tokens.contains(&kw)
    } else {
        tokens.iter().any(|t| t.starts_with(kw))
    }
}

fn hits(lower: &str, tokens: &[&str], list: &[&str]) -> usize {
    list.iter().filter(|k| has_kw(lower, tokens, k)).count()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Classification {
    pub path: PathType,
    pub level: Level,
    pub dimensions: Vec<Dimension>,
    pub path_guessed: bool,
    pub level_guessed: bool,
}

pub fn classify(s: &Scenario) -> Classification {
    let text = format!("{} {} {} {} {}", s.function_name, s.scenario, s.input_data, s.steps, s.expected);
    let lower = text.to_lowercase();
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let (edge, neg) = (hits(&lower, &tokens, EDGE_KW), hits(&lower, &tokens, NEGATIVE_KW));
    let (path, path_guessed) = if edge > 0 {
        (PathType::Edge, false)
    } else if neg > 0 {
        (PathType::Negative, false)
    } else {
        (PathType::Positive, true)
    };
    let (unit, api, ui) = (hits(&lower, &tokens, UNIT_KW), hits(&lower, &tokens, API_KW), hits(&lower, &tokens, UI_KW));
    let (level, level_guessed) = if unit > 0 {
        (Level::Unit, false)
    } else if api > ui {
        (Level::Api, false)
    } else if ui > 0 {
        (Level::Ui, false)
    } else {
        (Level::Ui, true)
    };
    let mut dimensions = Vec::new();
    if hits(&lower, &tokens, INPUT_KW) > 0 {
        dimensions.push(Dimension::InputBoundary);
    }
    if hits(&lower, &tokens, NETWORK_KW) > 0 {
        dimensions.push(Dimension::Network);
    }
    if hits(&lower, &tokens, SECURITY_KW) > 0 {
        dimensions.push(Dimension::Security);
    }
    if hits(&lower, &tokens, CONCURRENCY_KW) > 0 {
        dimensions.push(Dimension::Concurrency);
    }
    if path == PathType::Negative && !path_guessed {
        dimensions.push(Dimension::NegativePath);
    }
    Classification { path, level, dimensions, path_guessed, level_guessed }
}

// ---------- report ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionStatus {
    Draft,
    Usulan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// `<requirement_id>|<kind>`: one draft per key.
    pub key: String,
    pub requirement_id: String,
    pub title: String,
    pub path: PathType,
    pub level: Level,
    pub steps: Vec<String>,
    pub expected: String,
    pub status: SuggestionStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioView {
    #[serde(flatten)]
    pub scenario: Scenario,
    pub path: PathType,
    pub level: Level,
    pub path_guessed: bool,
    pub level_guessed: bool,
    pub dimensions: Vec<Dimension>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub count: usize,
    /// Percent with one decimal; `None` when there are no scenarios.
    pub pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionCoverage {
    pub section: Section,
    pub total: usize,
    pub covered: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total_requirements: usize,
    pub covered: usize,
    pub coverage_pct: Option<f64>,
    pub by_section: Vec<SectionCoverage>,
    pub total_scenarios: usize,
    pub positive: Share,
    pub negative: Share,
    pub edge: Share,
    pub unit: Share,
    pub api: Share,
    pub ui: Share,
    pub guessed_path: usize,
    pub guessed_level: usize,
    /// Requirements with a scenario or with a saved suggestion.
    pub with_suggestions: usize,
    pub with_suggestions_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionStat {
    pub dimension: Dimension,
    pub label: String,
    pub scenario_count: usize,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GapReport {
    pub uncovered: Vec<Requirement>,
    pub dimensions: Vec<DimensionStat>,
    /// Percent of Positive scenarios when it is above `POSITIVE_HEAVY_PCT`.
    pub positive_heavy_pct: Option<f64>,
    pub positive_only_requirements: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageReport {
    pub requirements: Vec<Requirement>,
    pub scenarios: Vec<ScenarioView>,
    pub links: Vec<Link>,
    pub gaps: Vec<String>,
    pub orphan_scenarios: Vec<String>,
    pub summary: Summary,
    pub gap_report: GapReport,
    pub suggestions: Vec<Suggestion>,
    pub saved_suggestions: Vec<Suggestion>,
    pub notices: Vec<String>,
}

/// Percent with one decimal per group, summing to 100.0 (largest remainder on tenths of a percent).
fn distribute(counts: &[usize]) -> Vec<Option<f64>> {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return counts.iter().map(|_| None).collect();
    }
    let mut tenths: Vec<usize> = counts.iter().map(|c| c * 1000 / total).collect();
    let mut left = 1000 - tenths.iter().sum::<usize>();
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse((counts[*i] * 1000) % total));
    for i in order {
        if left == 0 {
            break;
        }
        if counts[i] > 0 {
            tenths[i] += 1;
            left -= 1;
        }
    }
    tenths.iter().map(|t| Some(*t as f64 / 10.0)).collect()
}

fn pct(part: usize, total: usize) -> Option<f64> {
    if total == 0 {
        None
    } else {
        Some(((part as f64 / total as f64) * 1000.0).round() / 10.0)
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(n).collect::<String>())
    }
}

fn template(dim: Dimension) -> (&'static str, PathType, Level, Vec<String>, &'static str) {
    match dim {
        Dimension::InputBoundary => ("Validasi input dan nilai batas", PathType::Edge, Level::Ui, vec!["Isi input dengan nilai batas bawah".into(), "Isi input dengan nilai batas atas".into(), "Isi input di luar batas".into()], "Nilai batas yang valid diterima dan nilai di luar batas ditolak dengan pesan yang jelas"),
        Dimension::Network => ("Penanganan error jaringan dan timeout", PathType::Negative, Level::Api, vec!["Putuskan koneksi atau buat layanan tidak merespons".into(), "Jalankan fungsi yang memanggil layanan itu".into(), "Amati pesan error dan percobaan ulang".into()], "Pesan error jelas, tidak ada data setengah tersimpan, dan aksi bisa dicoba ulang"),
        Dimension::Security => ("Otorisasi dan akses data pengguna lain", PathType::Negative, Level::Api, vec!["Akses fungsi tanpa hak akses".into(), "Ganti ID data dengan milik pengguna lain".into(), "Kirim input berisi karakter injeksi".into()], "Akses ditolak (401/403), data pengguna lain tidak terbuka, dan input berbahaya ditolak"),
        Dimension::Concurrency => ("Aksi yang sama dikirim dua kali bersamaan", PathType::Negative, Level::Api, vec!["Kirim aksi yang sama dua kali pada waktu hampir bersamaan".into(), "Periksa data hasil dan saldo".into()], "Aksi diproses sekali saja dan tidak ada data ganda"),
        Dimension::NegativePath => ("Skenario negatif umum", PathType::Negative, Level::Ui, vec!["Jalankan fungsi dengan data tidak valid".into(), "Amati pesan yang tampil".into()], "Sistem menolak data dan menampilkan pesan error yang jelas"),
    }
}

fn dim_key(d: Dimension) -> &'static str {
    match d {
        Dimension::InputBoundary => "inputBoundary",
        Dimension::Network => "network",
        Dimension::Security => "security",
        Dimension::Concurrency => "concurrency",
        Dimension::NegativePath => "negativePath",
    }
}

pub struct ReportInput<'a> {
    pub requirements: Vec<Requirement>,
    pub scenarios: Vec<Scenario>,
    pub req_embeddings: &'a [Vec<f64>],
    pub scenario_embeddings: &'a [Vec<f64>],
    pub coverage_threshold: f64,
    /// Manual path/level per test case number.
    pub overrides: &'a HashMap<String, (PathType, Level)>,
    pub saved: &'a [Suggestion],
    pub notices: Vec<String>,
}

pub fn build_report(input: ReportInput<'_>) -> CoverageReport {
    let ReportInput { requirements, scenarios, req_embeddings, scenario_embeddings, coverage_threshold, overrides, saved, mut notices } = input;

    let views: Vec<ScenarioView> = scenarios
        .iter()
        .map(|s| {
            let mut c = classify(s);
            if let Some((p, l)) = overrides.get(&s.test_case_no) {
                c.path = *p;
                c.level = *l;
                c.path_guessed = false;
                c.level_guessed = false;
            }
            ScenarioView { scenario: s.clone(), path: c.path, level: c.level, path_guessed: c.path_guessed, level_guessed: c.level_guessed, dimensions: c.dimensions }
        })
        .collect();

    let req_items: Vec<Item> = requirements.iter().enumerate().map(|(i, r)| Item { id: r.id.clone(), text: r.text.clone(), embedding: req_embeddings.get(i).cloned().unwrap_or_default() }).collect();
    let case_items: Vec<Item> = scenarios.iter().enumerate().map(|(i, s)| Item { id: s.test_case_no.clone(), text: scenario_link_text(s), embedding: scenario_embeddings.get(i).cloned().unwrap_or_default() }).collect();
    let matrix = build_matrix(&req_items, &case_items, coverage_threshold);

    let linked_reqs: HashSet<&str> = matrix.links.iter().map(|l| l.requirement_id.as_str()).collect();
    let linked_cases: HashSet<&str> = matrix.links.iter().map(|l| l.test_case_id.as_str()).collect();
    let orphan_scenarios: Vec<String> = scenarios.iter().filter(|s| !linked_cases.contains(s.test_case_no.as_str())).map(|s| s.test_case_no.clone()).collect();

    // ---- summary ----
    let total_req = requirements.len();
    let covered = requirements.iter().filter(|r| linked_reqs.contains(r.id.as_str())).count();
    let by_section = [Section::KebutuhanFungsional, Section::AlurProsesBisnis, Section::FungsiDiharapkan]
        .iter()
        .map(|s| {
            let of: Vec<&Requirement> = requirements.iter().filter(|r| r.section == *s).collect();
            SectionCoverage { section: *s, total: of.len(), covered: of.iter().filter(|r| linked_reqs.contains(r.id.as_str())).count() }
        })
        .collect();
    let count_path = |p: PathType| views.iter().filter(|v| v.path == p).count();
    let count_level = |l: Level| views.iter().filter(|v| v.level == l).count();
    let (pos, neg, edge) = (count_path(PathType::Positive), count_path(PathType::Negative), count_path(PathType::Edge));
    let (unit, api, ui) = (count_level(Level::Unit), count_level(Level::Api), count_level(Level::Ui));
    let pp = distribute(&[pos, neg, edge]);
    let lp = distribute(&[unit, api, ui]);
    let saved_reqs: HashSet<&str> = saved.iter().map(|s| s.requirement_id.as_str()).collect();
    let with_sugg = requirements.iter().filter(|r| linked_reqs.contains(r.id.as_str()) || saved_reqs.contains(r.id.as_str())).count();
    let summary = Summary {
        total_requirements: total_req,
        covered,
        coverage_pct: pct(covered, total_req),
        by_section,
        total_scenarios: views.len(),
        positive: Share { count: pos, pct: pp[0] },
        negative: Share { count: neg, pct: pp[1] },
        edge: Share { count: edge, pct: pp[2] },
        unit: Share { count: unit, pct: lp[0] },
        api: Share { count: api, pct: lp[1] },
        ui: Share { count: ui, pct: lp[2] },
        guessed_path: views.iter().filter(|v| v.path_guessed).count(),
        guessed_level: views.iter().filter(|v| v.level_guessed).count(),
        with_suggestions: with_sugg,
        with_suggestions_pct: pct(with_sugg, total_req),
    };

    // ---- gaps ----
    let uncovered: Vec<Requirement> = requirements.iter().filter(|r| !linked_reqs.contains(r.id.as_str())).cloned().collect();
    let total_sc = views.len();
    let dimensions: Vec<DimensionStat> = ALL_DIMENSIONS
        .iter()
        .map(|d| {
            let n = views.iter().filter(|v| v.dimensions.contains(d)).count();
            let warning = if total_sc > 0 && n == 0 { Some(format!("Tidak ada scenario untuk dimensi \"{}\" (0 dari {} scenario).", d.label(), total_sc)) } else { None };
            DimensionStat { dimension: *d, label: d.label().to_string(), scenario_count: n, warning }
        })
        .collect();
    let positive_heavy_pct = if total_sc > 0 && pos * 100 > POSITIVE_HEAVY_PCT as usize * total_sc { pct(pos, total_sc) } else { None };
    if let Some(p) = positive_heavy_pct {
        notices.push(format!("Scenario Positive {p}% dari total, lebih dari {POSITIVE_HEAVY_PCT}%."));
    }
    let view_by_no: HashMap<&str, &ScenarioView> = views.iter().map(|v| (v.scenario.test_case_no.as_str(), v)).collect();
    let mut positive_only = Vec::new();
    let mut level_of: HashMap<&str, Level> = HashMap::new();
    for r in &requirements {
        let linked: Vec<&ScenarioView> = matrix.links.iter().filter(|l| l.requirement_id == r.id).filter_map(|l| view_by_no.get(l.test_case_id.as_str()).copied()).collect();
        if linked.is_empty() {
            continue;
        }
        if linked.iter().all(|v| v.path == PathType::Positive) {
            positive_only.push(r.id.clone());
        }
        let mut tally: HashMap<Level, usize> = HashMap::new();
        for v in &linked {
            *tally.entry(v.level).or_default() += 1;
        }
        if let Some((lvl, _)) = tally.into_iter().max_by_key(|(l, n)| (*n, std::cmp::Reverse(*l as u8))) {
            level_of.insert(r.id.as_str(), lvl);
        }
    }
    let gap_report = GapReport { uncovered: uncovered.clone(), dimensions: dimensions.clone(), positive_heavy_pct, positive_only_requirements: positive_only.clone() };

    // ---- suggestions ----
    let saved_keys: HashSet<&str> = saved.iter().map(|s| s.key.as_str()).collect();
    let mut drafts: Vec<Suggestion> = Vec::new();
    let mut push = |s: Suggestion| {
        if !saved_keys.contains(s.key.as_str()) && !drafts.iter().any(|d| d.key == s.key) {
            drafts.push(s);
        }
    };
    for r in &uncovered {
        let t = truncate(&r.title, 120);
        push(Suggestion { key: format!("{}|positive", r.id), requirement_id: r.id.clone(), title: format!("Verifikasi: {t}"), path: PathType::Positive, level: Level::Ui, steps: vec![format!("Siapkan data valid untuk: {}", truncate(&r.text, 200)), "Jalankan fungsi sesuai requirement".into()], expected: truncate(&r.text, 200), status: SuggestionStatus::Draft });
        push(Suggestion { key: format!("{}|negative", r.id), requirement_id: r.id.clone(), title: format!("Verifikasi penolakan: {t} dengan data tidak valid"), path: PathType::Negative, level: Level::Ui, steps: vec![format!("Siapkan data tidak valid untuk: {}", truncate(&r.text, 200)), "Jalankan fungsi sesuai requirement".into()], expected: "Sistem menolak data dan menampilkan pesan error yang jelas".into(), status: SuggestionStatus::Draft });
    }
    for id in &positive_only {
        if let Some(r) = requirements.iter().find(|r| &r.id == id) {
            push(Suggestion { key: format!("{}|negative", r.id), requirement_id: r.id.clone(), title: format!("Verifikasi penolakan: {} dengan data tidak valid", truncate(&r.title, 120)), path: PathType::Negative, level: level_of.get(r.id.as_str()).copied().unwrap_or(Level::Ui), steps: vec![format!("Siapkan data tidak valid untuk: {}", truncate(&r.text, 200)), "Jalankan fungsi sesuai requirement".into()], expected: "Sistem menolak data dan menampilkan pesan error yang jelas".into(), status: SuggestionStatus::Draft });
        }
    }
    for d in &dimensions {
        if d.warning.is_some() {
            let (title, path, level, steps, expected) = template(d.dimension);
            push(Suggestion { key: format!("UMUM|{}", dim_key(d.dimension)), requirement_id: "UMUM".into(), title: title.into(), path, level, steps, expected: expected.into(), status: SuggestionStatus::Draft });
        }
    }

    if requirements.iter().any(|r| r.auto_id) {
        notices.push("Sebagian requirement memakai ID otomatis karena page BRD tidak memuat ID eksplisit.".into());
    }

    CoverageReport { requirements, scenarios: views, links: matrix.links, gaps: matrix.gaps, orphan_scenarios, summary, gap_report, suggestions: drafts, saved_suggestions: saved.to_vec(), notices }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRD: &str = include_str!("../../tests/fixtures/coverage/brd_sample.xml");
    const SIT_V: &str = include_str!("../../tests/fixtures/coverage/sit_vertical.xml");
    const SIT_H: &str = include_str!("../../tests/fixtures/coverage/sit_horizontal.xml");

    fn by_section(e: &Extraction, s: Section) -> Vec<&Requirement> {
        e.requirements.iter().filter(|r| r.section == s).collect()
    }

    #[test]
    fn scanner_decodes_entities_nbsp_and_skips_macros() {
        let s = "<p>A&amp;B&nbsp;C\u{00a0}D</p><ac:structured-macro ac:name=\"information\"><ac:rich-text-body><p>petunjuk</p></ac:rich-text-body></ac:structured-macro><p>E<br/>F</p>";
        let b = blocks(s);
        let paras: Vec<String> = b.iter().filter_map(|b| if let Block::Para(t) = b { Some(t.clone()) } else { None }).collect();
        assert_eq!(paras, vec!["A&B C D".to_string(), "E F".to_string()]);
    }

    #[test]
    fn nested_table_rows_are_not_top_level_rows() {
        let s = "<table><tbody><tr><td>x</td><td><table><tbody><tr><td>a</td></tr><tr><td>b</td></tr></tbody></table></td></tr></tbody></table>";
        let Block::Table(rows) = &blocks(s)[0] else { panic!() };
        assert_eq!(rows.len(), 1);
        assert!(rows[0][1].text.contains('a') && rows[0][1].text.contains('b'));
    }

    #[test]
    fn heading_titles_normalize_hyphen_number_and_nbsp() {
        assert_eq!(parse_heading("2.1.3 Fungsi-Fungsi yang Diharapkan"), (Some(vec![2, 1, 3]), "fungsi fungsi yang diharapkan".into()));
        assert_eq!(Section::from_title(&parse_heading("2.1.1 Alur Proses Bisnis").1), Some(Section::AlurProsesBisnis));
        assert_eq!(Section::from_title(&parse_heading("3. Kebutuhan Non Fungsional").1), None);
        assert_eq!(parse_heading("A. Pengembangan X").0, None);
    }

    #[test]
    fn extracts_only_the_fungsi_section_from_brd_fixture() {
        let e = extract_requirements(BRD).unwrap();
        let ids: Vec<&str> = e.requirements.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["FFH-A-01", "FFH-A-02", "FR-12", "FFH-B-01"]);
        assert!(e.requirements.iter().all(|r| r.section == Section::FungsiDiharapkan && !r.narrative));
        let f = &e.requirements;
        assert!(!f[2].auto_id && f[0].auto_id);
        assert_eq!(f[0].title, "Screening Awal Whitelist");
        assert!(f[0].text.contains("Usia nasabah"));
        // nothing from the field-mapping table, the response-code table, 2.1.4, the feature names of
        // Kebutuhan Fungsional, the narrative of Alur Proses Bisnis, Aturan Bisnis or the NFR section
        for bad in ["FirstName", "Success", "di luar bagian", "Scheduler proses screening", "Fitur Hanya Di Daftar Nama", "Berdasarkan hasil pembahasan", "Volume transaksi", "Aturan bisnis"] {
            assert!(!e.requirements.iter().any(|r| r.text.contains(bad) || r.title.contains(bad)), "{bad}");
        }
        assert!(e.missing_sections.is_empty());
        assert_eq!(e.requirements.len(), 4);
    }
    #[test]
    fn section_ends_by_numbering_not_level() {
        let s = "<h3>2.1.3 Fungsi-Fungsi yang Diharapkan</h3><h2>A. Blok</h2><table><tbody><tr><td>No</td><th>Feature</th><th>Acceptance Criteria</th></tr><tr><td>1</td><td>Satu</td><td>AC satu</td></tr></tbody></table><h3>2.1.4 Lain</h3><table><tbody><tr><td>No</td><th>Feature</th><th>Acceptance Criteria</th></tr><tr><td>1</td><td>Dua</td><td>AC dua</td></tr></tbody></table>";
        let e = extract_requirements(s).unwrap();
        assert_eq!(e.requirements.len(), 1);
        assert_eq!(e.requirements[0].title, "Satu");
        assert!(e.missing_sections.is_empty());
    }

    #[test]
    fn unnumbered_section_ends_at_same_or_higher_level() {
        let table = |name: &str| format!("<table><tbody><tr><td>No</td><th>Feature</th><th>Acceptance Criteria</th></tr><tr><td>1</td><td>{name}</td><td>AC {name}</td></tr></tbody></table>");
        let s = format!("<h2>Fungsi-Fungsi yang Diharapkan</h2>{}<h3>Anak</h3>{}<h2>Lain</h2>{}", table("Satu"), table("Dua"), table("Tiga"));
        let titles: Vec<String> = extract_requirements(&s).unwrap().requirements.into_iter().map(|r| r.title).collect();
        assert_eq!(titles, vec!["Satu", "Dua"]);
    }

    #[test]
    fn other_brd_sections_give_no_requirements() {
        let s = "<h1>2. Kebutuhan Fungsional</h1><ul><li>Fitur nama saja</li></ul><h3>2.1.1 Alur Proses Bisnis</h3><p>Narasi alur yang cukup panjang untuk lolos batas empat puluh karakter.</p>";
        assert_eq!(extract_requirements(s).unwrap_err(), AnalysisError::NoRequirementSections);
    }
    #[test]
    fn kebutuhan_fungsional_without_content_does_not_matter_when_fungsi_has_rows() {
        let s = "<h1>2. Kebutuhan Fungsional</h1><h2>2.1 Proses Bisnis</h2><h3>2.1.3 Fungsi-Fungsi yang Diharapkan</h3><table><tbody><tr><td>No</td><th>Feature</th><th>Acceptance Criteria</th></tr><tr><td>1</td><td>As a Maker I want melihat daftar kartu</td><td>Daftar tampil</td></tr></tbody></table>";
        let e = extract_requirements(s).unwrap();
        assert_eq!(e.requirements.len(), 1);
        assert_eq!(e.requirements[0].id, "FFH-001");
        assert!(e.missing_sections.is_empty() && e.absent_sections.is_empty());
    }
    #[test]
    fn no_sections_is_an_error_and_missing_sections_are_reported() {
        assert_eq!(extract_requirements("<h1>Lain</h1><p>x</p>").unwrap_err(), AnalysisError::NoRequirementSections);
        assert_eq!(extract_requirements("<h1>Kebutuhan Fungsional</h1><p>Intro</p>").unwrap_err(), AnalysisError::NoRequirementSections);
    }

    #[test]
    fn jira_key_is_not_a_requirement_id_and_fallback_without_feature_table() {
        let s = "<h3>2.1.3 Fungsi-Fungsi yang Diharapkan</h3><ul><li>Kirim notifikasi ABC-123 ke nasabah</li><li>Simpan data FR-7 ke database</li></ul>";
        let e = extract_requirements(s).unwrap();
        assert_eq!(e.requirements.len(), 2);
        assert_eq!(e.requirements[0].id, "FFH-001");
        assert_eq!(e.requirements[1].id, "FR-7");
    }

    #[test]
    fn duplicate_rows_are_dropped() {
        let row = "<tr><td>1</td><td>Sama</td><td>AC sama</td></tr>";
        let s = format!("<h3>2.1.3 Fungsi-Fungsi yang Diharapkan</h3><table><tbody><tr><td>No</td><th>Feature</th><th>Acceptance Criteria</th></tr>{row}{row}</tbody></table>");
        assert_eq!(extract_requirements(&s).unwrap().requirements.len(), 1);
    }

    #[test]
    fn parses_vertical_scenarios_and_ignores_result_and_screen_capture() {
        let v = parse_scenarios(SIT_V).unwrap();
        assert_eq!(v.iter().map(|s| s.test_case_no.as_str()).collect::<Vec<_>>(), vec!["TC-001", "TC-002", "SC-003"]);
        assert_eq!(v[0].function_name, "Screening Awal Whitelist");
        assert!(v[0].steps.contains("Buka menu screening") && v[0].steps.contains("Klik tombol proses"));
        assert!(!v[0].expected.contains("PASS") && !v[0].expected.contains("a.png"));
        assert!(v[0].expected.contains("FR-12"));
    }

    #[test]
    fn parses_horizontal_scenarios_and_skips_other_tables() {
        let h = parse_scenarios(SIT_H).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[1].test_case_no, "H-02");
        assert!(h[1].expected.contains("melebihi batas"));
    }

    #[test]
    fn no_scenario_tables_is_an_error() {
        assert_eq!(parse_scenarios("<table><tbody><tr><th>A</th><td>b</td></tr></tbody></table>").unwrap_err(), AnalysisError::NoScenarios);
        assert_eq!(parse_scenarios("<p>kosong</p>").unwrap_err(), AnalysisError::NoScenarios);
    }

    fn sc(text: &str) -> Scenario {
        Scenario { test_case_no: "T".into(), function_name: String::new(), scenario: text.into(), input_data: String::new(), steps: String::new(), expected: String::new(), jira_keys: vec![], scenario_from_jira: false }
    }

    #[test]
    fn classify_path_priority_and_guess() {
        assert_eq!(classify(&sc("Nama dengan panjang karakter maksimum ditolak")).path, PathType::Edge);
        assert_eq!(classify(&sc("Login gagal karena password salah")).path, PathType::Negative);
        let c = classify(&sc("Nasabah membuka layar utama"));
        assert_eq!(c.path, PathType::Positive);
        assert!(c.path_guessed);
        assert!(classify(&sc("Pengajuan berhasil")).path_guessed);
    }

    #[test]
    fn classify_level_rules() {
        assert_eq!(classify(&sc("Unit test perhitungan bunga")).level, Level::Unit);
        assert_eq!(classify(&sc("Kirim request ke endpoint API dan cek response")).level, Level::Api);
        assert_eq!(classify(&sc("Klik tombol di halaman")).level, Level::Ui);
        // tie between API and UI falls to UI
        assert_eq!(classify(&sc("Klik tombol lalu panggil api")).level, Level::Ui);
        let c = classify(&sc("Sesuatu terjadi"));
        assert_eq!((c.level, c.level_guessed), (Level::Ui, true));
    }

    #[test]
    fn classify_dimensions_use_whole_words_for_short_keywords() {
        let c = classify(&sc("Timeout koneksi saat dua kali klik bersamaan tanpa login"));
        for d in [Dimension::Network, Dimension::Concurrency, Dimension::Security] {
            assert!(c.dimensions.contains(&d), "{d:?}");
        }
        assert!(classify(&sc("Pengguna bermain role")).dimensions.contains(&Dimension::Security));
        assert!(!classify(&sc("Pengguna melihat paroles")).dimensions.contains(&Dimension::Security));
        assert!(classify(&sc("Validasi format gagal")).dimensions.contains(&Dimension::NegativePath));
    }

    fn req(id: &str, section: Section) -> Requirement {
        Requirement { id: id.into(), title: format!("Judul {id}"), text: format!("Teks {id}"), section, auto_id: false, also_in: vec![], narrative: false }
    }

    fn case(no: &str, text: &str) -> Scenario {
        Scenario { test_case_no: no.into(), function_name: String::new(), scenario: text.into(), input_data: String::new(), steps: String::new(), expected: String::new(), jira_keys: vec![], scenario_from_jira: false }
    }

    fn run(reqs: Vec<Requirement>, cases: Vec<Scenario>, re: &[Vec<f64>], se: &[Vec<f64>], th: f64, saved: &[Suggestion]) -> CoverageReport {
        let ov = HashMap::new();
        build_report(ReportInput { requirements: reqs, scenarios: cases, req_embeddings: re, scenario_embeddings: se, coverage_threshold: th, overrides: &ov, saved, notices: vec![] })
    }

    #[test]
    fn report_links_by_id_by_similarity_and_lists_gaps_and_orphans() {
        let reqs = vec![req("FR-1", Section::FungsiDiharapkan), req("FR-10", Section::FungsiDiharapkan), req("R3", Section::AlurProsesBisnis)];
        let cases = vec![case("T1", "memenuhi FR-10"), case("T2", "tanpa id"), case("T3", "tidak menaut")];
        let re = vec![vec![1.0, 0.0], vec![0.0, 1.0], vec![0.5, 0.5]];
        let se = vec![vec![], vec![1.0, 0.0], vec![0.0, 0.0]];
        let r = run(reqs, cases, &re, &se, 1.0, &[]);
        assert!(r.links.iter().any(|l| l.requirement_id == "FR-10" && l.test_case_id == "T1" && l.status == "Confirmed"));
        assert!(r.links.iter().any(|l| l.requirement_id == "FR-1" && l.test_case_id == "T2" && l.status == "Suggested"));
        assert_eq!(r.gaps, vec!["R3"]);
        assert_eq!(r.orphan_scenarios, vec!["T3"]);
        assert_eq!(r.summary.covered, 2);
        assert_eq!(r.summary.coverage_pct, Some(66.7));
    }

    #[test]
    fn without_embeddings_only_id_links_exist() {
        let r = run(vec![req("FR-1", Section::FungsiDiharapkan)], vec![case("T1", "FR-1 ok"), case("T2", "lain")], &[], &[], 0.0, &[]);
        assert_eq!(r.links.len(), 1);
        assert_eq!(r.orphan_scenarios, vec!["T2"]);
    }

    #[test]
    fn summary_with_no_scenarios_has_no_percentages() {
        let r = run(vec![req("FR-1", Section::FungsiDiharapkan)], vec![], &[], &[], 0.5, &[]);
        assert_eq!(r.summary.total_scenarios, 0);
        assert_eq!(r.summary.positive.pct, None);
        assert_eq!(r.summary.unit.pct, None);
        assert_eq!(r.summary.coverage_pct, Some(0.0));
        assert!(r.gap_report.dimensions.iter().all(|d| d.warning.is_none()));
        let none = run(vec![], vec![], &[], &[], 0.5, &[]);
        assert_eq!(none.summary.coverage_pct, None);
    }

    #[test]
    fn distribution_sums_to_total_and_to_one_hundred_percent() {
        let p = distribute(&[1, 1, 1]);
        let sum: f64 = p.iter().flatten().sum();
        assert!((sum - 100.0).abs() < 1e-9, "{p:?}");
        assert!(p.iter().flatten().all(|v| *v <= 100.0));
        assert_eq!(distribute(&[0, 0]), vec![None, None]);
        let cases: Vec<Scenario> = (0..7).map(|i| case(&format!("T{i}"), "Klik tombol")).collect();
        let r = run(vec![req("R", Section::FungsiDiharapkan)], cases, &[], &[], 0.5, &[]);
        assert_eq!(r.summary.positive.count + r.summary.negative.count + r.summary.edge.count, 7);
        assert_eq!(r.summary.unit.count + r.summary.api.count + r.summary.ui.count, 7);
    }

    #[test]
    fn positive_heavy_threshold_is_strictly_above_seventy_percent() {
        let mk = |pos: usize, neg: usize| -> Vec<Scenario> {
            (0..pos).map(|i| case(&format!("P{i}"), "Klik tombol")).chain((0..neg).map(|i| case(&format!("N{i}"), "Klik tombol gagal"))).collect()
        };
        let at = run(vec![req("R", Section::FungsiDiharapkan)], mk(7, 3), &[], &[], 0.5, &[]);
        assert_eq!(at.gap_report.positive_heavy_pct, None);
        let above = run(vec![req("R", Section::FungsiDiharapkan)], mk(71, 29), &[], &[], 0.5, &[]);
        assert_eq!(above.gap_report.positive_heavy_pct, Some(71.0));
    }

    #[test]
    fn dimension_with_zero_scenarios_warns_and_gets_a_general_draft() {
        let r = run(vec![req("R", Section::FungsiDiharapkan)], vec![case("T1", "Klik tombol")], &[], &[], 0.5, &[]);
        let net = r.gap_report.dimensions.iter().find(|d| d.dimension == Dimension::Network).unwrap();
        assert_eq!(net.scenario_count, 0);
        assert!(net.warning.is_some());
        assert!(r.suggestions.iter().any(|s| s.key == "UMUM|network"));
    }

    #[test]
    fn uncovered_requirement_gets_positive_and_negative_drafts_and_saved_ones_are_not_repeated() {
        let r = run(vec![req("R1", Section::FungsiDiharapkan)], vec![case("T1", "lain")], &[], &[], 0.5, &[]);
        assert!(r.suggestions.iter().any(|s| s.key == "R1|positive") && r.suggestions.iter().any(|s| s.key == "R1|negative"));
        let mut kept = r.suggestions.iter().find(|s| s.key == "R1|negative").unwrap().clone();
        kept.status = SuggestionStatus::Usulan;
        let again = run(vec![req("R1", Section::FungsiDiharapkan)], vec![case("T1", "lain")], &[], &[], 0.5, std::slice::from_ref(&kept));
        assert!(!again.suggestions.iter().any(|s| s.key == "R1|negative"));
        assert_eq!(again.saved_suggestions.len(), 1);
        assert_eq!(again.summary.covered, 0);
        assert_eq!(again.summary.with_suggestions, 1);
    }

    #[test]
    fn positive_only_requirement_gets_a_negative_draft() {
        let r = run(vec![req("R1", Section::FungsiDiharapkan)], vec![case("T1", "R1 klik tombol")], &[], &[], 0.5, &[]);
        assert_eq!(r.gap_report.positive_only_requirements, vec!["R1"]);
        assert!(r.suggestions.iter().any(|s| s.key == "R1|negative"));
    }

    #[test]
    fn override_replaces_keyword_result() {
        let mut ov = HashMap::new();
        ov.insert("T1".to_string(), (PathType::Edge, Level::Unit));
        let r = build_report(ReportInput { requirements: vec![req("R", Section::FungsiDiharapkan)], scenarios: vec![case("T1", "Klik tombol")], req_embeddings: &[], scenario_embeddings: &[], coverage_threshold: 0.5, overrides: &ov, saved: &[], notices: vec![] });
        assert_eq!((r.scenarios[0].path, r.scenarios[0].level, r.scenarios[0].path_guessed), (PathType::Edge, Level::Unit, false));
    }

    #[test]
    fn long_text_is_truncated_in_drafts() {
        let mut long = req("R1", Section::FungsiDiharapkan);
        long.text = "x".repeat(500);
        let r = run(vec![long], vec![case("T1", "lain")], &[], &[], 0.5, &[]);
        let d = r.suggestions.iter().find(|s| s.key == "R1|positive").unwrap();
        assert!(d.expected.chars().count() <= 203);
    }

    /// Manual check against a real BRD read through the connector: `COVERAGE_REAL_BRD=<json file> cargo test --lib real_brd -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_brd_counts() {
        let Ok(path) = std::env::var("COVERAGE_REAL_BRD") else { return };
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let e = extract_requirements(v["body"]["storage"]["value"].as_str().unwrap()).unwrap();
        for sec in [Section::KebutuhanFungsional, Section::AlurProsesBisnis, Section::FungsiDiharapkan] {
            let of: Vec<&Requirement> = e.requirements.iter().filter(|r| r.section == sec).collect();
            println!("{}: {} (merged from KF: {})", sec.label(), of.len(), of.iter().filter(|r| r.also_in.contains(&Section::KebutuhanFungsional)).count());
            for r in of {
                println!("  {} | {}", r.id, r.title.chars().take(70).collect::<String>());
            }
        }
        println!("missing: {:?}", e.missing_sections);
    }

    #[test]
    fn end_to_end_on_fixtures() {
        let e = extract_requirements(BRD).unwrap();
        let s = parse_scenarios(SIT_V).unwrap();
        let r = run(e.requirements, s, &[], &[], 0.5, &[]);
        // TC-001 cites FR-12 in its expected result
        assert!(r.links.iter().any(|l| l.requirement_id == "FR-12" && l.test_case_id == "TC-001"));
        assert_eq!(r.summary.total_scenarios, 3);
        assert!(r.summary.covered >= 1 && r.summary.covered < r.summary.total_requirements);
    }
    const SIT_JIRA: &str = r#"<table><tbody>
<tr><th>No. Test Case</th><td>TC-J1</td></tr>
<tr><th>Function</th><td>Screening</td></tr>
<tr><th>Scenario</th><td><p><ac:structured-macro ac:name="jira"><ac:parameter ac:name="server">System JIRA</ac:parameter><ac:parameter ac:name="serverId">abc</ac:parameter><ac:parameter ac:name="key">abc-101</ac:parameter></ac:structured-macro></p></td></tr>
<tr><th>Steps</th><td>Buka menu</td></tr>
</tbody></table>
<table><tbody>
<tr><th>No. Test Case</th><td>TC-J2</td></tr>
<tr><th>Scenario</th><td><p>Judul tertulis</p><p><ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">ABC-102</ac:parameter></ac:structured-macro></p></td></tr>
<tr><th>Steps</th><td>Klik tombol</td></tr>
</tbody></table>
<table><tbody>
<tr><th>No. Test Case</th><td>TC-J3</td></tr>
<tr><th>Scenario</th><td><p><a href="https://jira.example.id/browse/XYZ-7">XYZ-7</a></p></td></tr>
</tbody></table>"#;

    #[test]
    fn scenario_cell_with_only_a_jira_macro_keeps_the_key_and_is_not_dropped() {
        let s = parse_scenarios(SIT_JIRA).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].jira_keys, vec!["ABC-101"]);
        assert_eq!(s[0].scenario, "");
        assert_eq!(s[1].scenario, "Judul tertulis");
        assert_eq!(s[1].jira_keys, vec!["ABC-102"]);
        // a row with only a browse link in the Scenario cell is still a scenario
        assert_eq!(s[2].jira_keys, vec!["XYZ-7"]);
        assert_eq!(jira_keys_needing_title(&s), vec!["ABC-101", "XYZ-7"]);
    }

    #[test]
    fn jira_titles_fill_only_macro_only_scenarios_and_report_missing_keys() {
        let mut s = parse_scenarios(SIT_JIRA).unwrap();
        let mut titles = HashMap::new();
        titles.insert("ABC-101".to_string(), "  Nasabah melakukan screening  ".to_string());
        titles.insert("ABC-102".to_string(), "Tidak dipakai".to_string());
        let missing = apply_jira_titles(&mut s, &titles);
        assert_eq!(s[0].scenario, "Nasabah melakukan screening");
        assert!(s[0].scenario_from_jira);
        assert_eq!(s[1].scenario, "Judul tertulis");
        assert!(!s[1].scenario_from_jira);
        assert_eq!(s[2].scenario, "XYZ-7");
        assert!(!s[2].scenario_from_jira);
        assert_eq!(missing, vec!["XYZ-7"]);
    }
}

