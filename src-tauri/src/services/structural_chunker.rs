//! Structure-aware chunking of Confluence storage-format HTML.
//!
//! The old pipeline flattened a page to plain text and cut it into 800-character
//! windows, so a chunk could start in the middle of one table row and end in the
//! next. Here every paragraph, list item and table row becomes its own chunk and
//! carries the heading path it sits under.
//!
//! Measured on 70 retrieval cases from real project pages (EmbeddingGemma,
//! passage-level hit): top-5 recall 0.90 against 0.63 for 800-char windows.
//! Prepending the heading path to the embedded text did not help (0.83), so the
//! path is kept as metadata only and is not embedded.

use std::sync::OnceLock;

use regex::Regex;

use crate::services::rag::chunk_text;
use crate::services::text_utils::decode_entities;

/// Blocks shorter than this carry too little to be searched usefully.
const MIN_CHUNK_CHARS: usize = 20;
/// Blocks longer than this are split with the sliding window.
const MAX_CHUNK_CHARS: usize = 800;

/// Tags whose content is not page text (macro parameters, code bodies, ...).
const SKIP_TAGS: [&str; 4] = ["script", "style", "ac:parameter", "ac:plain-text-body"];

/// One searchable piece of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuredChunk {
    /// Heading path, e.g. `Risk > Product Risk`. Empty before the first heading.
    pub section: String,
    pub text: String,
}

fn token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?s)<!--.*?-->|<!\[CDATA\[.*?\]\]>|<[^>]*>|[^<]+").unwrap()
    })
}

fn ws_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

fn normalize(s: &str) -> String {
    ws_re().replace_all(s.trim(), " ").to_string()
}

fn heading_level(name: &str) -> Option<usize> {
    let b = name.as_bytes();
    if b.len() == 2 && b[0] == b'h' && (b'1'..=b'6').contains(&b[1]) {
        Some((b[1] - b'0') as usize)
    } else {
        None
    }
}

#[derive(Default)]
struct Builder {
    path: Vec<String>,
    blocks: Vec<StructuredChunk>,
    heading_level: usize,
    heading_buf: String,
    /// Text outside tables (paragraphs, list items, loose text).
    buf: String,
    table_depth: usize,
    row: Vec<String>,
    /// Current cell of the outermost table; text of nested tables lands here too.
    cell: Option<String>,
    skip: usize,
}

impl Builder {
    fn section(&self) -> String {
        self.path
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" > ")
    }

    fn emit(&mut self, text: &str) {
        let text = normalize(text);
        if text.chars().count() >= MIN_CHUNK_CHARS {
            let section = self.section();
            self.blocks.push(StructuredChunk { section, text });
        }
    }

    fn flush(&mut self) {
        let buf = std::mem::take(&mut self.buf);
        self.emit(&buf);
    }

    fn push_space(&mut self) {
        if let Some(cell) = self.cell.as_mut() {
            cell.push(' ');
        }
    }

    fn start(&mut self, name: &str, self_closing: bool) {
        if SKIP_TAGS.contains(&name) {
            if !self_closing {
                self.skip += 1;
            }
            return;
        }
        if self.skip > 0 {
            return;
        }
        if let Some(level) = heading_level(name) {
            self.flush();
            self.heading_level = level;
            self.heading_buf.clear();
            return;
        }
        match name {
            "table" => {
                if self.table_depth == 0 {
                    self.flush();
                }
                self.table_depth += 1;
            }
            "tr" if self.table_depth == 1 => self.row.clear(),
            "td" | "th" => {
                if self.table_depth == 1 {
                    self.cell = Some(String::new());
                } else if self.table_depth > 1 {
                    self.push_space();
                }
            }
            "p" | "li" | "ul" | "ol" => {
                if self.table_depth == 0 {
                    self.flush();
                } else {
                    self.push_space();
                }
            }
            "br" | "div" => {
                if self.table_depth > 0 {
                    self.push_space();
                } else {
                    self.buf.push(' ');
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        if SKIP_TAGS.contains(&name) {
            self.skip = self.skip.saturating_sub(1);
            return;
        }
        if self.skip > 0 {
            return;
        }
        if heading_level(name).is_some() {
            if self.heading_level > 0 {
                let level = self.heading_level;
                let title = normalize(&self.heading_buf);
                self.path.truncate(level - 1);
                while self.path.len() < level - 1 {
                    self.path.push(String::new());
                }
                self.path.push(title);
                self.heading_level = 0;
                self.heading_buf.clear();
            }
            return;
        }
        match name {
            "td" | "th" => {
                if self.table_depth == 1 {
                    if let Some(cell) = self.cell.take() {
                        self.row.push(normalize(&cell));
                    }
                } else if self.table_depth > 1 {
                    self.push_space();
                }
            }
            "tr" if self.table_depth == 1 => {
                let cells: Vec<String> = self
                    .row
                    .drain(..)
                    .filter(|c| !c.is_empty())
                    .collect();
                self.emit(&cells.join(" | "));
            }
            "table" => self.table_depth = self.table_depth.saturating_sub(1),
            "p" | "li" | "ul" | "ol" => {
                if self.table_depth == 0 {
                    self.flush();
                } else {
                    self.push_space();
                }
            }
            _ => {}
        }
    }

    fn text(&mut self, raw: &str) {
        if self.skip > 0 {
            return;
        }
        let text = decode_entities(raw);
        if self.heading_level > 0 {
            self.heading_buf.push_str(&text);
        } else if self.table_depth > 0 {
            if let Some(cell) = self.cell.as_mut() {
                cell.push_str(&text);
            }
        } else {
            self.buf.push_str(&text);
        }
    }
}

/// Split a Confluence storage-format page into searchable chunks.
///
/// Paragraphs and list items become one chunk each, a table row becomes one chunk
/// with its cells joined by ` | `, and every chunk carries its heading path.
/// Text inside macro parameters and code bodies is ignored. Blocks over
/// [`MAX_CHUNK_CHARS`] are split with the sliding window; blocks under
/// [`MIN_CHUNK_CHARS`] are dropped.
pub fn chunk_confluence_storage(html: &str) -> Vec<StructuredChunk> {
    let mut builder = Builder::default();
    for m in token_re().find_iter(html) {
        let tok = m.as_str();
        let Some(inner) = tok.strip_prefix('<') else {
            builder.text(tok);
            continue;
        };
        if inner.starts_with('!') {
            continue; // comment or CDATA
        }
        let inner = inner.trim_end_matches('>');
        let (closing, rest) = match inner.strip_prefix('/') {
            Some(rest) => (true, rest),
            None => (false, inner),
        };
        let self_closing = rest.trim_end().ends_with('/');
        let name = rest
            .trim_start()
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        if closing {
            builder.end(&name);
        } else {
            builder.start(&name, self_closing);
            if self_closing && !SKIP_TAGS.contains(&name.as_str()) {
                builder.end(&name);
            }
        }
    }
    builder.flush();

    let mut out = Vec::with_capacity(builder.blocks.len());
    for block in builder.blocks {
        if block.text.chars().count() > MAX_CHUNK_CHARS {
            for piece in chunk_text(&block.text) {
                out.push(StructuredChunk {
                    section: block.section.clone(),
                    text: piece,
                });
            }
        } else {
            out.push(block);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(chunks: &[StructuredChunk]) -> Vec<&str> {
        chunks.iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn paragraphs_carry_their_heading_path() {
        let html = "<h1>Risk</h1><h2>Product Risk</h2>\
            <p>Data URL referral dapat tidak akurat karena database.</p>\
            <h2>Project Risk</h2><p>Jadwal sangat ketat untuk rilis.</p>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(
            chunks,
            vec![
                StructuredChunk {
                    section: "Risk > Product Risk".into(),
                    text: "Data URL referral dapat tidak akurat karena database.".into()
                },
                StructuredChunk {
                    section: "Risk > Project Risk".into(),
                    text: "Jadwal sangat ketat untuk rilis.".into()
                },
            ]
        );
    }

    #[test]
    fn a_higher_heading_resets_the_deeper_levels() {
        let html = "<h1>A</h1><h2>A1</h2><p>Paragraf pertama di bawah A1 ok.</p>\
            <h1>B</h1><p>Paragraf kedua langsung di bawah B ok.</p>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(chunks[0].section, "A > A1");
        assert_eq!(chunks[1].section, "B");
    }

    #[test]
    fn table_rows_become_one_chunk_each_with_cells_joined() {
        let html = "<table><tr><th>No</th><th>Risiko description</th></tr>\
            <tr><td>1</td><td>Database referral tidak akurat dan lambat</td></tr></table>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(
            texts(&chunks),
            vec![
                "No | Risiko description",
                "1 | Database referral tidak akurat dan lambat"
            ]
        );
    }

    #[test]
    fn nested_tables_do_not_drop_the_outer_row() {
        let html = "<table><tr><td>Outer cell text here <table><tr><td>inner cell text</td></tr></table> after</td>\
            <td>Second column value</td></tr></table>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(
            texts(&chunks),
            vec!["Outer cell text here inner cell text after | Second column value"]
        );
    }

    #[test]
    fn macro_parameters_and_code_bodies_are_ignored() {
        let html = "<p>Visible paragraph that is long enough</p>\
            <ac:structured-macro ac:name=\"code\">\
            <ac:parameter ac:name=\"language\">hidden-param-value-xxxxxxxxxxxx</ac:parameter>\
            <ac:plain-text-body><![CDATA[secret code body that is long enough]]></ac:plain-text-body>\
            </ac:structured-macro>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(texts(&chunks), vec!["Visible paragraph that is long enough"]);
    }

    #[test]
    fn nested_list_items_keep_the_parent_text() {
        let html = "<ul><li>Parent item with enough text<ul><li>Child item with enough text</li></ul></li></ul>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(
            texts(&chunks),
            vec!["Parent item with enough text", "Child item with enough text"]
        );
    }

    #[test]
    fn loose_text_outside_paragraphs_is_kept() {
        let html = "<div>Loose text directly in a div element</div><p>Para after loose text here</p>";
        let chunks = chunk_confluence_storage(html);
        assert_eq!(
            texts(&chunks),
            vec!["Loose text directly in a div element", "Para after loose text here"]
        );
    }

    #[test]
    fn short_blocks_are_dropped_and_entities_decoded() {
        assert!(chunk_confluence_storage("<p>Pendek</p>").is_empty());
        let chunks = chunk_confluence_storage("<p>Tom &amp; Jerry membahas risiko produk</p>");
        assert_eq!(texts(&chunks), vec!["Tom & Jerry membahas risiko produk"]);
    }

    #[test]
    fn oversized_block_is_split_and_keeps_its_section() {
        let sentence = "Kalimat ini berisi informasi pengujian yang cukup panjang. ";
        let body = sentence.repeat(30);
        let html = format!("<h1>H</h1><p>{body}</p>");
        let chunks = chunk_confluence_storage(&html);
        assert!(chunks.len() >= 2, "got {}", chunks.len());
        assert!(chunks.iter().all(|c| c.section == "H"));
        assert!(chunks.iter().all(|c| c.text.chars().count() <= MAX_CHUNK_CHARS));
    }
}
