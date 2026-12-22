//! The preview pipeline (SPEC §8.1): pulldown-cmark events → own HTML writer (every block
//! carries `data-line`) with tables evaluated by the sheet engine and chart blocks rendered to
//! SVG → `ammonia` → trusted SVG substituted into placeholder slots.
//!
//! The DOM contract with the UI is documented in `ui/lib/api.ts` ("Preview DOM").

use std::collections::HashMap;
use std::fmt::Write as _;

use nodio_sheet::{Cell, EvaluatedTable, Locale, Value};
use pulldown_cmark::{
    BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
use serde::Serialize;

use crate::sanitize;
use crate::tables::Sheets;

/// Notes over this size render as plain text without sheets (SPEC §6).
pub const LARGE_NOTE: usize = 5 * 1024 * 1024;

pub fn parser_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_GFM
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TableInfo {
    pub index: usize,
    pub id: String,
    pub start_line: usize,
    pub end_line: usize,
    pub directive_line: Option<usize>,
    pub headers: Vec<String>,
    pub kinds: Vec<&'static str>,
    pub has_summary: bool,
    /// Per column: its dropdown options (SPEC §8.3 `options`), `None` for a plain column.
    pub options: Vec<Option<Vec<crate::tables::ColumnOption>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Rendered {
    pub html: String,
    pub title: String,
    pub headings: Vec<Heading>,
    pub tables: Vec<TableInfo>,
    pub words: usize,
    pub large: bool,
    /// Notes linking to this one (SPEC §4.2): filled in by the app from the workspace index.
    pub backlinks: Vec<crate::links::Backlink>,
    /// Existing notes this one links to: filled in by the app, like `backlinks`.
    pub links: Vec<crate::links::LinkedNote>,
    /// The note's task list items, in source order.
    pub tasks: Vec<crate::tasks::Task>,
}

/// How images are referenced in the output.
pub enum ImageMode<'a> {
    /// `nodio-img://localhost/<path>` (preview).
    Protocol,
    /// Custom resolver from a workspace-relative path to a URL (export: `data:` URIs).
    Custom(&'a dyn Fn(&str) -> Option<String>),
}

pub struct RenderOptions<'a> {
    pub locale: Locale,
    pub inline_formulas: bool,
    /// Workspace-relative path of the note (to resolve relative links / images).
    pub note_path: &'a str,
    pub images: ImageMode<'a>,
    /// Preview-only grouping (SPEC §8.6): `(table id or tableN, column header)` pairs; a table
    /// listed here renders as one table per value of that column. The Markdown is untouched.
    pub groups: &'a [(String, String)],
}

impl Default for RenderOptions<'_> {
    fn default() -> Self {
        RenderOptions {
            locale: Locale::default(),
            inline_formulas: true,
            note_path: "",
            images: ImageMode::Protocol,
            groups: &[],
        }
    }
}

/// Renders a note for the preview / export.
pub fn render(text: &str, opts: &RenderOptions) -> Rendered {
    let stem = opts
        .note_path
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim_end_matches(".markdown")
        .trim_end_matches(".md");
    let title = crate::notes::title(text, stem);
    if text.len() > LARGE_NOTE {
        return Rendered {
            html: format!("<pre data-line=\"0\">{}</pre>", escape(text)),
            title,
            headings: Vec::new(),
            tables: Vec::new(),
            words: crate::notes::word_count(text),
            large: true,
            backlinks: Vec::new(),
            links: Vec::new(),
            tasks: Vec::new(),
        };
    }
    let sheets = Sheets::analyze(text, &opts.locale);
    let mut w = Writer::new(text, opts, &sheets);
    w.run();
    let mut html = sanitize::clean(&w.out);
    for (key, svg) in &w.slots {
        html = html.replace(&slot_tag(key), svg);
    }
    let tables = sheets
        .blocks
        .iter()
        .zip(&sheets.tables)
        .map(|(b, t)| TableInfo {
            index: b.index,
            id: t.id.clone(),
            start_line: b.start_line,
            end_line: b.end_line,
            directive_line: b.directive.as_ref().map(|d| d.line),
            headers: t.headers.clone(),
            kinds: sheets.column_kinds(b.index),
            has_summary: t.summary_start < t.rows.len(),
            options: b.options.clone(),
        })
        .collect();
    Rendered {
        html,
        title,
        headings: w.headings,
        tables,
        words: crate::notes::word_count(text),
        large: false,
        backlinks: Vec::new(),
        links: Vec::new(),
        tasks: crate::tasks::extract(text),
    }
}

fn slot_tag(key: &str) -> String {
    format!("<span class=\"nodio-slot\" data-slot=\"{key}\"></span>")
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// Resolves a relative URL against the note's folder into a normalized workspace-relative
/// path. `None` for absolute URLs, anchors and paths escaping the workspace.
pub fn resolve_relative(note_path: &str, url: &str) -> Option<String> {
    if url.is_empty() || url.starts_with(['#', '/', '?']) {
        return None;
    }
    if let Some(colon) = url.find(':')
        && url.find(['/', '?', '#']).is_none_or(|s| colon < s)
    {
        return None;
    }
    let path = url.split(['#', '?']).next().unwrap_or("");
    let path = percent_encoding::percent_decode_str(path).decode_utf8_lossy();
    let mut parts: Vec<&str> = note_path.split('/').collect();
    parts.pop(); // file name
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    let p = parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    (!p.is_empty()).then_some(p)
}

/// `nodio-img://localhost/<encoded path>`.
pub fn image_url(rel: &str) -> String {
    const SEG: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    let enc: Vec<String> = rel
        .split('/')
        .map(|s| percent_encoding::utf8_percent_encode(s, SEG).to_string())
        .collect();
    format!("nodio-img://localhost/{}", enc.join("/"))
}

struct Writer<'a> {
    text: &'a str,
    opts: &'a RenderOptions<'a>,
    sheets: &'a Sheets,
    line_starts: Vec<usize>,
    out: String,
    headings: Vec<Heading>,
    slots: Vec<(String, String)>,
    nonce: String,
    /// Positions of open `<li` tags (to mark task items).
    li_stack: Vec<usize>,
    /// Open heading: (level, line, text so far, start position in out).
    heading: Option<(u8, usize, String)>,
    table_counter: usize,
    footnotes: HashMap<String, usize>,
    /// Whether the current list is tight (paragraphs inside items are not wrapped).
    tight: Vec<bool>,
    /// Open links (Markdown or inline HTML `<a>`): bare URLs inside them stay text.
    in_link: usize,
    /// Source range of the HTML block whose first `Html` event hasn't been written yet.
    html_block: Option<(usize, usize)>,
}

impl<'a> Writer<'a> {
    fn new(text: &'a str, opts: &'a RenderOptions<'a>, sheets: &'a Sheets) -> Self {
        let nonce = format!(
            "{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
                ^ (text.len() as u128)
        );
        Writer {
            text,
            opts,
            sheets,
            line_starts: std::iter::once(0)
                .chain(text.match_indices('\n').map(|(i, _)| i + 1))
                .collect(),
            out: String::with_capacity(text.len() * 2),
            headings: Vec::new(),
            slots: Vec::new(),
            nonce,
            li_stack: Vec::new(),
            heading: None,
            table_counter: 0,
            footnotes: HashMap::new(),
            tight: Vec::new(),
            in_link: 0,
            html_block: None,
        }
    }

    fn line_of(&self, off: usize) -> usize {
        self.line_starts.partition_point(|&s| s <= off) - 1
    }

    /// Exclusive end line of a block's source range (for `data-end`), without trailing blank
    /// lines (a list item's range runs up to the next item).
    fn end_line_of(&self, range: &std::ops::Range<usize>) -> usize {
        let start = self.line_of(range.start);
        let mut end = self.line_of(range.end.saturating_sub(1).max(range.start)) + 1;
        while end > start + 1 && self.line_text(end - 1).trim().is_empty() {
            end -= 1;
        }
        end
    }

    fn line_text(&self, line: usize) -> &str {
        let from = self.line_starts[line];
        let to = self
            .line_starts
            .get(line + 1)
            .map_or(self.text.len(), |&n| n - 1);
        &self.text[from..to.max(from)]
    }

    fn slot(&mut self, svg: String) -> String {
        let key = format!("{}-{}", self.nonce, self.slots.len());
        let tag = slot_tag(&key);
        self.slots.push((key, svg));
        tag
    }

    fn push_text(&mut self, s: &str) {
        if let Some(h) = &mut self.heading {
            h.2.push_str(s);
        }
        if self.in_link > 0 {
            self.out.push_str(&escape(s));
            return;
        }
        // Bare URLs become links (SPEC §8.1).
        let mut at = 0;
        for link in crate::autolink::find(s) {
            self.out.push_str(&escape(&s[at..link.range.start]));
            let _ = write!(
                self.out,
                "<a href=\"{0}\" data-href=\"{0}\">{1}</a>",
                escape(&link.href),
                escape(&s[link.range.clone()])
            );
            at = link.range.end;
        }
        self.out.push_str(&escape(&s[at..]));
    }

    fn run(&mut self) {
        let parser = Parser::new_ext(self.text, parser_options());
        let mut events = crate::highlight::apply(parser.into_offset_iter())
            .into_iter()
            .peekable();
        while let Some((ev, range)) = events.next() {
            let line = self.line_of(range.start);
            let end = self.end_line_of(&range);
            match ev {
                Event::Start(Tag::MetadataBlock(_)) => {
                    for (e, _) in events.by_ref() {
                        if matches!(e, Event::End(TagEnd::MetadataBlock(_))) {
                            break;
                        }
                    }
                }
                Event::Start(Tag::Table(_)) => {
                    let mut depth = 1;
                    for (e, _) in events.by_ref() {
                        match e {
                            Event::Start(Tag::Table(_)) => depth += 1,
                            Event::End(TagEnd::Table) => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    let idx = self.table_counter;
                    self.table_counter += 1;
                    self.table(idx, line);
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let info = match &kind {
                        CodeBlockKind::Fenced(i) => {
                            i.split_whitespace().next().unwrap_or("").to_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    let mut body = String::new();
                    for (e, _) in events.by_ref() {
                        match e {
                            Event::Text(t) => body.push_str(&t),
                            Event::End(TagEnd::CodeBlock) => break,
                            _ => {}
                        }
                    }
                    if info.eq_ignore_ascii_case("chart") {
                        self.chart(&body, line, end);
                    } else {
                        let class = if info.is_empty() {
                            String::new()
                        } else {
                            format!(" class=\"language-{}\"", escape(&info))
                        };
                        let _ = writeln!(
                            self.out,
                            "<pre data-line=\"{line}\" data-end=\"{end}\"><code{class}>{}</code></pre>",
                            escape(&body)
                        );
                    }
                }
                Event::Start(Tag::Image {
                    dest_url, title, ..
                }) => {
                    let mut alt = String::new();
                    let mut depth = 1;
                    for (e, _) in events.by_ref() {
                        match e {
                            Event::Start(Tag::Image { .. }) => depth += 1,
                            Event::End(TagEnd::Image) => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                            _ => {}
                        }
                    }
                    let src = self.image_src(&dest_url);
                    let title = if title.is_empty() {
                        String::new()
                    } else {
                        format!(" title=\"{}\"", escape(&title))
                    };
                    let _ = write!(
                        self.out,
                        "<img src=\"{}\" alt=\"{}\"{title}>",
                        escape(&src),
                        escape(&alt)
                    );
                }
                Event::Start(Tag::HtmlBlock) => self.html_block = Some((line, end)),
                Event::End(TagEnd::HtmlBlock) => self.html_block = None,
                Event::Start(tag) => self.start(tag, line, end),
                Event::End(tag) => self.end(tag),
                Event::Text(t) => self.push_text(&t),
                Event::Code(c) => self.inline_code(&c),
                Event::Html(h) | Event::InlineHtml(h) => {
                    let tag = h.trim_start().to_ascii_lowercase();
                    if tag.starts_with("<a ") || tag.starts_with("<a>") {
                        self.in_link += 1;
                    } else if tag.starts_with("</a") {
                        self.in_link = self.in_link.saturating_sub(1);
                    }
                    // An HTML block's first element carries the block's source range, so a
                    // click on it edits the block's lines (SPEC §8.9).
                    match self.html_block.take() {
                        Some((line, end)) => self.out.push_str(&with_range(&h, line, end)),
                        None => self.out.push_str(&h),
                    }
                }
                Event::FootnoteReference(name) => {
                    let n = self.footnote_number(&name);
                    let _ = write!(
                        self.out,
                        "<sup class=\"footnote-ref\"><a href=\"#fn-{0}\">{n}</a></sup>",
                        escape(&name)
                    );
                }
                Event::SoftBreak => self.out.push('\n'),
                Event::HardBreak => self.out.push_str("<br>\n"),
                Event::Rule => {
                    let _ = writeln!(self.out, "<hr data-line=\"{line}\" data-end=\"{end}\">");
                }
                Event::TaskListMarker(checked) => {
                    if let Some(&pos) = self.li_stack.last() {
                        let class = if checked {
                            " class=\"task done\""
                        } else {
                            " class=\"task\""
                        };
                        self.out.insert_str(pos + 3, class);
                    }
                    let ck = if checked { " checked" } else { "" };
                    let li_line = self.li_line().unwrap_or(line);
                    let _ = write!(
                        self.out,
                        "<input type=\"checkbox\" class=\"task-box\" data-line=\"{li_line}\"{ck}> "
                    );
                }
                Event::InlineMath(m) => self.push_text(&format!("${m}$")),
                Event::DisplayMath(m) => self.push_text(&format!("$${m}$$")),
            }
        }
    }

    fn li_line(&self) -> Option<usize> {
        let pos = *self.li_stack.last()?;
        let rest = &self.out[pos..];
        let s = rest.find("data-line=\"")? + 11;
        rest[s..].split('"').next()?.parse().ok()
    }

    fn footnote_number(&mut self, name: &str) -> usize {
        let n = self.footnotes.len() + 1;
        *self.footnotes.entry(name.to_string()).or_insert(n)
    }

    /// Opens a block; `end` is its exclusive end line. Blocks whose source lines can be edited
    /// from the preview (SPEC §8.9) carry it as `data-end`.
    fn start(&mut self, tag: Tag, line: usize, end: usize) {
        let in_tight_item =
            self.tight.last().copied().unwrap_or(false) && !self.li_stack.is_empty();
        match tag {
            Tag::Paragraph => {
                if !in_tight_item {
                    let _ = write!(self.out, "<p data-line=\"{line}\" data-end=\"{end}\">");
                }
            }
            Tag::Heading { level, .. } => {
                let n = heading_level(level);
                let _ = write!(self.out, "<h{n} data-line=\"{line}\" data-end=\"{end}\">");
                self.heading = Some((n, line, String::new()));
            }
            Tag::BlockQuote(kind) => match kind {
                Some(k) => {
                    let (class, title) = match k {
                        BlockQuoteKind::Note => ("note", "Note"),
                        BlockQuoteKind::Tip => ("tip", "Tip"),
                        BlockQuoteKind::Important => ("important", "Important"),
                        BlockQuoteKind::Warning => ("warning", "Warning"),
                        BlockQuoteKind::Caution => ("caution", "Caution"),
                    };
                    let _ = writeln!(
                        self.out,
                        "<div class=\"callout callout-{class}\" data-line=\"{line}\" data-end=\"{end}\"><p class=\"callout-title\">{title}</p>"
                    );
                }
                None => {
                    let _ = writeln!(
                        self.out,
                        "<blockquote data-line=\"{line}\" data-end=\"{end}\">"
                    );
                }
            },
            Tag::List(start) => {
                let tight = self.is_tight_list(line);
                self.tight.push(tight);
                match start {
                    Some(1) => self.out.push_str("<ol>\n"),
                    Some(n) => {
                        let _ = writeln!(self.out, "<ol start=\"{n}\">");
                    }
                    None => self.out.push_str("<ul>\n"),
                }
            }
            Tag::Item => {
                self.li_stack.push(self.out.len());
                let _ = write!(self.out, "<li data-line=\"{line}\" data-end=\"{end}\">");
            }
            Tag::FootnoteDefinition(name) => {
                let n = self.footnote_number(&name);
                let _ = write!(
                    self.out,
                    "<div class=\"footnote-definition\" id=\"fn-{}\" data-line=\"{line}\" data-end=\"{end}\"><sup class=\"footnote-label\">{n}</sup>",
                    escape(&name)
                );
            }
            Tag::Emphasis => self.out.push_str("<em>"),
            Tag::Strong => self.out.push_str("<strong>"),
            Tag::Strikethrough => self.out.push_str("<del>"),
            Tag::Superscript => self.out.push_str("<sup>"),
            Tag::Subscript => self.out.push_str("<sub>"),
            Tag::Link {
                dest_url, title, ..
            } => {
                self.in_link += 1;
                let title = if title.is_empty() {
                    String::new()
                } else {
                    format!(" title=\"{}\"", escape(&title))
                };
                let note = resolve_relative(self.opts.note_path, &dest_url)
                    .filter(|p| crate::index::is_note_path(std::path::Path::new(p)))
                    .map(|p| format!(" data-note=\"{}\"", escape(&p)))
                    .unwrap_or_default();
                let _ = write!(
                    self.out,
                    "<a href=\"{0}\" data-href=\"{0}\"{note}{title}>",
                    escape(&dest_url)
                );
            }
            Tag::HtmlBlock
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::CodeBlock(_)
            | Tag::Image { .. }
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        let in_tight_item =
            self.tight.last().copied().unwrap_or(false) && !self.li_stack.is_empty();
        match tag {
            TagEnd::Paragraph => {
                if !in_tight_item {
                    self.out.push_str("</p>\n");
                }
            }
            TagEnd::Heading(level) => {
                let n = heading_level(level);
                let _ = writeln!(self.out, "</h{n}>");
                if let Some((level, line, text)) = self.heading.take() {
                    self.headings.push(Heading {
                        level,
                        text: text.trim().to_string(),
                        line,
                    });
                }
            }
            TagEnd::BlockQuote(kind) => {
                if kind.is_some() {
                    self.out.push_str("</div>\n");
                } else {
                    self.out.push_str("</blockquote>\n");
                }
            }
            TagEnd::List(ordered) => {
                self.tight.pop();
                self.out
                    .push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
            }
            TagEnd::Item => {
                self.li_stack.pop();
                self.out.push_str("</li>\n");
            }
            TagEnd::FootnoteDefinition => self.out.push_str("</div>\n"),
            TagEnd::Emphasis => self.out.push_str("</em>"),
            TagEnd::Strong => self.out.push_str("</strong>"),
            TagEnd::Strikethrough => self.out.push_str("</del>"),
            TagEnd::Superscript => self.out.push_str("</sup>"),
            TagEnd::Subscript => self.out.push_str("</sub>"),
            TagEnd::Link => {
                self.in_link = self.in_link.saturating_sub(1);
                self.out.push_str("</a>");
            }
            _ => {}
        }
    }

    /// A list is loose when any of its items are separated by blank lines; pulldown-cmark
    /// only tells us via paragraph events, so look at the source: a blank line directly
    /// followed by an item marker at the same indentation inside the list.
    fn is_tight_list(&self, start_line: usize) -> bool {
        let ls: Vec<&str> = self.text.split('\n').collect();
        let indent = |l: &str| l.len() - l.trim_start().len();
        let first = ls.get(start_line).copied().unwrap_or("");
        let base = indent(first);
        let is_item = |l: &str| {
            let t = l.trim_start();
            t.starts_with("- ")
                || t.starts_with("* ")
                || t.starts_with("+ ")
                || t.split_once(['.', ')']).is_some_and(|(n, r)| {
                    !n.is_empty()
                        && n.chars().all(|c| c.is_ascii_digit())
                        && (r.is_empty() || r.starts_with(' '))
                })
        };
        let mut i = start_line + 1;
        while i < ls.len() {
            let l = ls[i];
            if l.trim().is_empty() {
                // Blank line: loose if the list continues afterwards with an item at base indent.
                let next = ls.get(i + 1).copied().unwrap_or("");
                if !next.trim().is_empty() && indent(next) == base && is_item(next) {
                    return false;
                }
                if next.trim().is_empty() || indent(next) <= base && !is_item(next) {
                    return true;
                }
            } else if indent(l) < base
                || (indent(l) == base && !is_item(l) && !l.trim_start().starts_with('>'))
            {
                return true;
            }
            i += 1;
        }
        true
    }

    fn inline_code(&mut self, code: &str) {
        if let Some(h) = &mut self.heading {
            h.2.push_str(code);
        }
        if self.opts.inline_formulas && code.starts_with('=') && code.len() > 1 {
            let value = self.sheets.workbook.eval_formula(code, None, None);
            if let Value::Error(e) = &value {
                let _ = write!(
                    self.out,
                    "<span class=\"sheet-error\" title=\"{}\">{}</span>",
                    escape(&format!("{code} — {}", e.message)),
                    escape(e.kind.code())
                );
            } else {
                let display = self.sheets.workbook.eval_formula_display(code, None, None);
                let _ = write!(
                    self.out,
                    "<span class=\"inline-formula\" title=\"{}\">{}</span>",
                    escape(code),
                    escape(&display)
                );
            }
            return;
        }
        let _ = write!(self.out, "<code>{}</code>", escape(code));
    }

    fn image_src(&self, url: &str) -> String {
        match resolve_relative(self.opts.note_path, url) {
            Some(rel) => match &self.opts.images {
                ImageMode::Protocol => image_url(&rel),
                ImageMode::Custom(f) => f(&rel).unwrap_or_else(|| url.to_string()),
            },
            None => url.to_string(),
        }
    }

    fn table(&mut self, idx: usize, line: usize) {
        let (Some(_), Some(t)) = (self.sheets.blocks.get(idx), self.sheets.tables.get(idx)) else {
            return;
        };
        let group_col = self
            .opts
            .groups
            .iter()
            .find(|(table, _)| *table == t.id)
            .and_then(|(_, column)| t.column(column));
        if let Some(col) = group_col
            && let Some(groups) = crate::groups::group(self.sheets, idx, col)
        {
            self.grouped_table(idx, line, col, &groups);
            return;
        }
        let head = self.table_head(idx);
        let _ = write!(
            self.out,
            "<div class=\"nodio-table\" data-table=\"{idx}\" data-line=\"{line}\"><table>\n{head}<tbody>\n"
        );
        for r in 0..t.rows.len() {
            self.table_row(idx, r, t, r);
        }
        self.out.push_str("</tbody></table></div>\n");
    }

    /// `<thead>` of table `idx`.
    fn table_head(&mut self, idx: usize) -> String {
        let block = &self.sheets.blocks[idx];
        let mut out = String::from("<thead><tr>");
        for (c, h) in block.header.iter().enumerate() {
            let style = align_style(block.aligns.get(c));
            let inner = self.inline(h);
            let _ = write!(out, "<th data-col=\"{c}\"{style}>{inner}</th>");
        }
        out.push_str("</tr></thead>\n");
        out
    }

    /// Row `r` of `t` (the table or a group's re-evaluation), shown as the table's row
    /// `source_row` (its line, `data-row` and whether it is a summary row).
    fn table_row(&mut self, idx: usize, r: usize, t: &EvaluatedTable, source_row: usize) {
        let block = &self.sheets.blocks[idx];
        let summary = source_row >= self.sheets.tables[idx].summary_start;
        let class = if summary { " class=\"summary\"" } else { "" };
        let _ = write!(
            self.out,
            "<tr{class} data-line=\"{}\">",
            block.start_line + 2 + source_row
        );
        for (c, cell) in t.rows[r].iter().enumerate() {
            let html = self.cell(idx, source_row, c, cell, t);
            self.out.push_str(&html);
        }
        self.out.push_str("</tr>\n");
    }

    /// Table `idx` grouped by column `col` (SPEC §8.6): a container with one table per group,
    /// each headed by the value and its row count, with the group's own summary rows.
    fn grouped_table(
        &mut self,
        idx: usize,
        line: usize,
        col: usize,
        groups: &[crate::groups::Group],
    ) {
        let t = &self.sheets.tables[idx];
        let head = self.table_head(idx);
        let _ = writeln!(
            self.out,
            "<div class=\"nodio-table-groups\" data-table=\"{idx}\" data-line=\"{line}\" data-group-col=\"{col}\">"
        );
        for (g, group) in groups.iter().enumerate() {
            let (name, empty) = if group.label.is_empty() {
                ("No value".to_string(), " empty")
            } else {
                (escape(&group.label), "")
            };
            let _ = write!(
                self.out,
                "<div class=\"nodio-table nodio-group\" data-table=\"{idx}\" data-group=\"{g}\"><div class=\"nodio-group-head\"><span class=\"nodio-group-name{empty}\">{name}</span><span class=\"nodio-group-count\">{}</span></div><table>\n{head}<tbody>\n",
                group.rows.len()
            );
            for &r in &group.rows {
                self.table_row(idx, r, t, r);
            }
            if let Some(sub) = &group.summary {
                for (k, r) in (sub.summary_start..sub.rows.len()).enumerate() {
                    self.table_row(idx, r, sub, t.summary_start + k);
                }
            }
            self.out.push_str("</tbody></table></div>\n");
        }
        self.out.push_str("</div>\n");
    }

    fn cell(
        &mut self,
        table: usize,
        r: usize,
        c: usize,
        cell: &Cell,
        t: &EvaluatedTable,
    ) -> String {
        let block = &self.sheets.blocks[table];
        let mut classes: Vec<&str> = Vec::new();
        let mut attrs = format!(" data-row=\"{r}\" data-col=\"{c}\"");
        let explicit_align = block
            .aligns
            .get(c)
            .filter(|a| !matches!(a, crate::tables::Align::None));
        let numeric = matches!(cell.value, Value::Number(_) | Value::Date(_));
        // Numbers: tabular, unwrapped; right-aligned unless the column sets its own alignment
        // (an inline style, which wins over the class).
        if numeric {
            classes.push("num");
        }
        attrs.push_str(&align_style(explicit_align));
        let inner = if let Some(f) = &cell.formula {
            classes.push("formula");
            let _ = write!(attrs, " title=\"={}\"", escape(f));
            if let Value::Error(e) = &cell.value {
                format!(
                    "<span class=\"sheet-error\" title=\"{}\">{}</span>",
                    escape(&e.message),
                    escape(e.kind.code())
                )
            } else if let Some(series) = &cell.spark {
                self.slot(nodio_chart::sparkline(series))
            } else if let Some(frac) = cell.bar {
                bar_html(frac, &cell.display)
            } else {
                escape(&cell.display)
            }
        } else if let Some(options) = block
            .options
            .get(c)
            .and_then(Option::as_ref)
            .filter(|_| r < self.sheets.tables[table].summary_start)
        {
            // A dropdown cell (SPEC §8.6): the value as a pill colored by its option's position.
            classes.push("select");
            let raw = cell.raw.trim();
            if raw.is_empty() {
                String::new()
            } else {
                let tone = options.iter().position(|o| o.name == raw).map_or_else(
                    || "tag-none".to_string(),
                    |i| match &options[i].color {
                        Some(c) => format!("tag-{c}"),
                        None => format!("tag-{}", i % 8 + 1),
                    },
                );
                let inner = self.inline(raw);
                format!("<span class=\"nodio-tag {tone}\">{inner}</span>")
            }
        } else {
            let raw = cell.raw.trim();
            match raw {
                "[ ]" | "[x]" | "[X]" => {
                    let ck = if raw == "[ ]" { "" } else { " checked" };
                    classes.push("check");
                    format!(
                        "<input type=\"checkbox\" class=\"cell-box\" data-table=\"{table}\" data-row=\"{r}\" data-col=\"{c}\"{ck}>"
                    )
                }
                _ if t.formats.get(c).is_some_and(Option::is_some) && numeric => match cell.bar {
                    Some(frac) => bar_html(frac, &cell.display),
                    None => escape(&cell.display),
                },
                _ => self.inline(raw),
            }
        };
        let class = if classes.is_empty() {
            String::new()
        } else {
            format!(" class=\"{}\"", classes.join(" "))
        };
        format!("<td{class}{attrs}>{inner}</td>")
    }

    /// Inline Markdown of a table cell / header (no block wrappers).
    fn inline(&mut self, src: &str) -> String {
        if src.is_empty() {
            return String::new();
        }
        let saved = std::mem::take(&mut self.out);
        let saved_heading = self.heading.take();
        // Render with a child writer sharing options / sheets / slots.
        let mut child = Writer::new(src, self.opts, self.sheets);
        child.nonce.clone_from(&self.nonce);
        child.slots = std::mem::take(&mut self.slots);
        child.tight.push(true);
        child.li_stack.push(0); // makes paragraphs tight (no <p>)
        child.out.push_str("<li>");
        child.run();
        self.slots = std::mem::take(&mut child.slots);
        self.out = saved;
        self.heading = saved_heading;
        let s = child.out.trim_start_matches("<li>").trim().to_string();
        // Cells can't contain block elements other than what inline parsing yields.
        s.replace(" data-line=\"0\" data-end=\"1\"", "")
            .replace(" data-line=\"0\"", "")
    }

    /// A ` ```chart ` block on lines [`line`, `end`): its SVG, or the error naming the problem.
    fn chart(&mut self, body: &str, line: usize, end: usize) {
        let result = render_chart(body, line, self.sheets, &self.opts.locale);
        match result {
            Ok(svg) => {
                let k = self.slots.len();
                let slot = self.slot(svg);
                let _ = writeln!(
                    self.out,
                    "<div class=\"nodio-chart-block\" data-line=\"{line}\" data-end=\"{end}\" data-chart=\"{k}\">{slot}</div>"
                );
            }
            Err(e) => {
                let _ = writeln!(
                    self.out,
                    "<div class=\"nodio-chart-error\" data-line=\"{line}\" data-end=\"{end}\">Chart: {}</div>",
                    escape(&e.0)
                );
            }
        }
    }
}

/// `html` with ` data-line` / ` data-end` added to its first tag when it opens with an element
/// (comments, doctypes and closing tags stay as they are).
fn with_range(html: &str, line: usize, end: usize) -> String {
    let lead = html.len() - html.trim_start().len();
    let rest = &html[lead..];
    if !rest.starts_with('<') || !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        return html.to_string();
    }
    let name_end = rest[1..]
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .map_or(rest.len(), |i| i + 1);
    let at = lead + name_end;
    format!(
        "{} data-line=\"{line}\" data-end=\"{end}\"{}",
        &html[..at],
        &html[at..]
    )
}

/// Renders the body of a ` ```chart ` block whose fence is on 0-based `line` to SVG, with data
/// from the note's evaluated tables (`data:` by id / `tableN`, else the nearest table above).
///
/// # Errors
/// A bad spec, an unknown table or column, or no usable data (the preview shows the message).
pub fn render_chart(
    body: &str,
    line: usize,
    sheets: &Sheets,
    locale: &nodio_sheet::Locale,
) -> Result<String, nodio_chart::ChartError> {
    let spec = nodio_chart::parse_spec(body)?;
    let table = if spec.values.is_empty() {
        let idx = match &spec.data {
            Some(name) => Some(
                sheets
                    .table_by_name(name)
                    .ok_or_else(|| nodio_chart::ChartError(format!("unknown table \"{name}\"")))?,
            ),
            None => sheets
                .blocks
                .iter()
                .rev()
                .find(|b| b.start_line < line)
                .map(|b| b.index),
        };
        idx.and_then(|i| sheets.tables.get(i))
    } else {
        None
    };
    nodio_chart::render(&spec, table, locale)
}

fn heading_level(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn align_style(a: Option<&crate::tables::Align>) -> String {
    match a {
        Some(crate::tables::Align::Left) => " style=\"text-align:left\"".into(),
        Some(crate::tables::Align::Center) => " style=\"text-align:center\"".into(),
        Some(crate::tables::Align::Right) => " style=\"text-align:right\"".into(),
        _ => String::new(),
    }
}

fn bar_html(frac: f64, display: &str) -> String {
    let pct = (frac.clamp(0.0, 1.0) * 100.0 * 10.0).round() / 10.0;
    format!(
        "<span class=\"cell-bar\" data-value=\"{frac:.4}\"><span class=\"cell-bar-fill\" style=\"width:{pct}%\"></span></span><span class=\"cell-bar-label\">{}</span>",
        escape(display)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_tables_render_one_table_per_value_and_leave_others_alone() {
        let text = "<!-- nodio:table id=sales -->\n| Year | Amount |\n|---|---|\n| 2025 | 10 |\n| 2024 | 5 |\n| 2025 | 7 |\n| Total | =SUM([Amount]) |\n\n| A | B |\n|---|---|\n| x | 1 |\n";
        let groups = [
            ("sales".to_string(), "year".to_string()),
            ("table2".to_string(), "Nope".to_string()),
        ];
        let opts = RenderOptions {
            groups: &groups,
            ..RenderOptions::default()
        };
        let html = render(text, &opts).html;
        assert!(html.contains("<div class=\"nodio-table-groups\" data-table=\"0\" data-line=\"1\" data-group-col=\"0\">"), "{html}");
        assert_eq!(html.matches("class=\"nodio-table nodio-group\"").count(), 2);
        let first = html.find("nodio-group-name\">2024").unwrap();
        let second = html.find("nodio-group-name\">2025").unwrap();
        assert!(first < second);
        // Each group has its own Total, on the source line of the Total row (line 6).
        assert_eq!(
            html.matches("<tr class=\"summary\" data-line=\"6\">")
                .count(),
            2
        );
        assert!(html[second..].contains(">17</td>"), "{html}");
        assert!(html[first..second].contains(">5</td>"));
        // Rows keep their source lines and indices (checkboxes, ⌥-click).
        assert!(
            html.contains("<tr data-line=\"5\"><td class=\"num\" data-row=\"2\" data-col=\"0\""),
            "{html}"
        );
        // A grouping by an unknown column renders the table as usual.
        assert!(html.contains("<div class=\"nodio-table\" data-table=\"1\""));
        // Without grouping: one plain table, as before.
        let plain = render(text, &RenderOptions::default()).html;
        assert!(!plain.contains("nodio-table-groups"));
    }

    #[test]
    fn resolves_relative_paths() {
        assert_eq!(
            resolve_relative("trips/Lisbon.md", ".img/a b.png").as_deref(),
            Some("trips/.img/a b.png")
        );
        assert_eq!(
            resolve_relative("trips/Lisbon.md", "../Oslo.md#x").as_deref(),
            Some("Oslo.md")
        );
        assert_eq!(
            resolve_relative("trips/Lisbon.md", "a%20b.md").as_deref(),
            Some("trips/a b.md")
        );
        assert_eq!(resolve_relative("Lisbon.md", "../x.png"), None);
        assert_eq!(resolve_relative("a.md", "https://x.y/z.png"), None);
        assert_eq!(resolve_relative("a.md", "#top"), None);
        assert_eq!(resolve_relative("a.md", "mailto:x@y"), None);
        assert_eq!(
            image_url("trips/.img/a b.png"),
            "nodio-img://localhost/trips/.img/a%20b.png"
        );
    }

    #[test]
    fn blocks_carry_their_source_line_range() {
        let text = "# Title\n\nOne\ntwo\n\n- a\n  b\n- c\n\n```js\nx\n```\n";
        let html = render(text, &RenderOptions::default()).html;
        assert!(
            html.contains("<h1 data-line=\"0\" data-end=\"1\">"),
            "{html}"
        );
        assert!(
            html.contains("<p data-line=\"2\" data-end=\"4\">"),
            "{html}"
        );
        assert!(
            html.contains("<li data-line=\"5\" data-end=\"7\">"),
            "{html}"
        );
        assert!(
            html.contains("<li data-line=\"7\" data-end=\"8\">"),
            "{html}"
        );
        assert!(
            html.contains("<pre data-line=\"9\" data-end=\"12\">"),
            "{html}"
        );
    }

    #[test]
    fn rules_charts_and_html_blocks_carry_their_source_line_range() {
        let text = "Intro\n\n---\n\n```chart\nvalues: 1, 2\n```\n\n```chart\ntype: nope\n```\n\n<div align=\"center\">\n<b>Hi</b>\n</div>\n\n<!-- just a comment -->\n\n<details>\n<summary>More</summary>\n\nBody\n\n</details>\n";
        let html = render(text, &RenderOptions::default()).html;
        assert!(
            html.contains("<hr data-line=\"2\" data-end=\"3\">"),
            "{html}"
        );
        assert!(
            html.contains("class=\"nodio-chart-block\" data-line=\"4\" data-end=\"7\""),
            "{html}"
        );
        assert!(
            html.contains("class=\"nodio-chart-error\" data-line=\"8\" data-end=\"11\""),
            "{html}"
        );
        assert!(
            html.contains("<div data-line=\"12\" data-end=\"15\""),
            "{html}"
        );
        // The opening lines of a block that encloses Markdown; Markdown inside keeps its own.
        assert!(
            html.contains("<details data-line=\"18\" data-end=\"20\">"),
            "{html}"
        );
        assert!(
            html.contains("<p data-line=\"21\" data-end=\"22\">Body</p>"),
            "{html}"
        );
        assert!(
            with_range("<!-- x -->", 0, 1) == "<!-- x -->"
                && with_range("</div>", 0, 1) == "</div>"
        );
        assert_eq!(
            with_range("<br/>", 3, 4),
            "<br data-line=\"3\" data-end=\"4\"/>"
        );
    }

    #[test]
    fn bare_urls_become_links_outside_links_and_code() {
        let text = "See https://example.com/a. And [x](https://b.c) or <a href=\"https://d.e\">www.f.gh</a>.\n\n`https://code.x`\n\n```\nhttps://fence.x\n```\n\n| A |\n|---|\n| www.cell.io |\n";
        let html = render(text, &RenderOptions::default()).html;
        assert!(
            html.contains("See <a href=\"https://example.com/a\" data-href=\"https://example.com/a\" rel=\"noopener noreferrer\">https://example.com/a</a>."),
            "{html}"
        );
        assert!(html.contains(">x</a>"), "{html}");
        assert!(!html.contains("http://www.f.gh"), "{html}");
        assert!(!html.contains("href=\"https://code.x"), "{html}");
        assert!(!html.contains("href=\"https://fence.x"), "{html}");
        assert!(html.contains("href=\"http://www.cell.io\""), "{html}");
        // The heading text (outline, anchors) stays the plain text.
        let r = render("# Docs at https://x.io\n", &RenderOptions::default());
        assert_eq!(r.headings[0].text, "Docs at https://x.io");
    }

    #[test]
    fn dropdown_cells_render_as_tags() {
        let t = "<!-- nodio:table options=\"Status: Todo, Done, Late=red\" -->\n| Task | Status |\n|---|---|\n| a | Done |\n| l | Late |\n| b | Other |\n| c | |\n| n | =COUNTA([Status]) |\n";
        let r = render(t, &RenderOptions::default());
        let html = &r.html;
        assert!(
            html.contains("<td class=\"select\" data-row=\"0\" data-col=\"1\"><span class=\"nodio-tag tag-2\">Done</span></td>"),
            "{html}"
        );
        assert!(html.contains("<span class=\"nodio-tag tag-red\">Late</span>"));
        assert!(html.contains("<span class=\"nodio-tag tag-none\">Other</span>"));
        assert!(html.contains("<td class=\"select\" data-row=\"3\" data-col=\"1\"></td>"));
        // Summary rows keep their formula.
        assert!(!html.contains("data-row=\"4\" data-col=\"1\"><span"));
        assert_eq!(
            r.tables[0].options[1].as_ref().unwrap()[2].color.as_deref(),
            Some("red")
        );
    }
}
