//! The workspace index (SPEC §11.2): per-note metadata and text for the sidebar titles, quick
//! open, search, library and home widgets. Built by walking the workspace, kept current from
//! watcher events, persisted to `~/.nodio/cache/<hash>/index.json`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::images;
use crate::links::{self, Backlink, LinkedNote};
use crate::notes;
use crate::tasks::{self, Task};

const INDEX_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NoteEntry {
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub modified: i64,
    pub created: i64,
    pub size: u64,
    pub words: usize,
    pub excerpt: String,
    pub tasks: Vec<Task>,
    pub tables: usize,
    pub charts: usize,
    /// Workspace-relative paths of local images referenced.
    pub images: Vec<String>,
    /// Workspace-relative paths of the notes it links to (SPEC §4.2).
    #[serde(default)]
    pub links: Vec<String>,
    pub text: String,
    #[serde(skip)]
    pub lower: String,
}

impl NoteEntry {
    pub fn from_text(path: &str, text: &str, modified: i64, created: i64) -> Self {
        let stem = path
            .rsplit('/')
            .next()
            .unwrap_or(path)
            .trim_end_matches(".markdown")
            .trim_end_matches(".md");
        let (tables, charts) = count_blocks(text);
        NoteEntry {
            path: path.to_string(),
            title: notes::title(text, stem),
            tags: notes::tags(text),
            modified,
            created,
            size: text.len() as u64,
            words: notes::word_count(text),
            excerpt: notes::excerpt(text, 140),
            tasks: tasks::extract(text),
            tables,
            charts,
            images: images::local_images(path, text),
            links: links::note_links(path, text),
            text: text.to_string(),
            lower: text.to_lowercase(),
        }
    }

    pub fn folder(&self) -> &str {
        images::parent_dir(&self.path)
    }
}

fn count_blocks(text: &str) -> (usize, usize) {
    let tables = crate::tables::find_tables(text).len();
    let charts = text
        .lines()
        .filter(|l| {
            l.trim_start()
                .trim_start_matches(['>', ' '])
                .starts_with("```chart")
        })
        .count();
    (tables, charts)
}

/// All notes of a workspace, keyed by relative path.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Index {
    pub version: u32,
    pub notes: BTreeMap<String, NoteEntry>,
    /// Relative folder paths (excluding the root).
    pub folders: Vec<String>,
    /// Relative paths of every image file in `.img/` folders.
    pub image_files: Vec<String>,
}

pub fn is_note_path(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// Names never shown or indexed (SPEC §4.3): dot entries and `node_modules`.
pub fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

pub fn rel_path(root: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(root).ok()?;
    let s: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(s.join("/"))
}

fn times(meta: &std::fs::Metadata) -> (i64, i64) {
    let ms = |t: std::io::Result<std::time::SystemTime>| {
        t.ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
    };
    let m = ms(meta.modified());
    let c = ms(meta.created());
    (m, if c == 0 { m } else { c })
}

/// Files found by a walk: notes (with mtime) and folders.
struct Walk {
    notes: Vec<(String, PathBuf, i64, i64)>,
    folders: Vec<String>,
    images: Vec<String>,
}

fn walk(root: &Path) -> Walk {
    let mut w = Walk {
        notes: Vec::new(),
        folders: Vec::new(),
        images: Vec::new(),
    };
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if name == ".img" && ft.is_dir() {
                if let Ok(imgs) = std::fs::read_dir(&p) {
                    for i in imgs.flatten() {
                        let ip = i.path();
                        if ip.is_file()
                            && images::is_image_path(&i.file_name().to_string_lossy())
                            && let Some(r) = rel_path(root, &ip)
                        {
                            w.images.push(r);
                        }
                    }
                }
                continue;
            }
            if is_hidden_name(&name) {
                continue;
            }
            if ft.is_dir() {
                if let Some(r) = rel_path(root, &p) {
                    w.folders.push(r);
                }
                stack.push(p);
            } else if is_note_path(&p)
                && let (Ok(meta), Some(r)) = (e.metadata(), rel_path(root, &p))
            {
                let (m, c) = times(&meta);
                w.notes.push((r, p, m, c));
            }
        }
    }
    w.folders.sort();
    w.images.sort();
    w
}

impl Index {
    /// Builds the index, reusing entries of `cached` whose mtime is unchanged. Parsing runs
    /// on several threads.
    pub fn build(root: &Path, cached: Option<Index>) -> Index {
        let w = walk(root);
        let mut cached = cached
            .filter(|c| c.version == INDEX_VERSION)
            .map(|c| c.notes)
            .unwrap_or_default();
        let mut reuse = Vec::new();
        let mut todo = Vec::new();
        for (rel, abs, m, c) in w.notes {
            match cached.remove(&rel) {
                Some(mut e) if e.modified == m => {
                    if e.lower.is_empty() {
                        e.lower = e.text.to_lowercase();
                    }
                    reuse.push(e);
                }
                _ => todo.push((rel, abs, m, c)),
            }
        }
        let threads = std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .min(8);
        let chunk = todo.len().div_ceil(threads).max(1);
        let parsed: Vec<NoteEntry> = std::thread::scope(|s| {
            let handles: Vec<_> = todo
                .chunks(chunk)
                .map(|ch| {
                    s.spawn(move || {
                        ch.iter()
                            .filter_map(|(rel, abs, m, c)| {
                                let bytes = std::fs::read(abs).ok()?;
                                let text = String::from_utf8_lossy(&bytes);
                                Some(NoteEntry::from_text(rel, &text, *m, *c))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        });
        let notes = reuse
            .into_iter()
            .chain(parsed)
            .map(|e| (e.path.clone(), e))
            .collect();
        Index {
            version: INDEX_VERSION,
            notes,
            folders: w.folders,
            image_files: w.images,
        }
    }

    /// Re-reads one note (created / modified); removes it when it no longer exists.
    pub fn update_note(&mut self, root: &Path, rel: &str) {
        let abs = root.join(rel);
        match (std::fs::metadata(&abs), std::fs::read(&abs)) {
            (Ok(meta), Ok(bytes)) if meta.is_file() => {
                let (m, c) = times(&meta);
                let text = String::from_utf8_lossy(&bytes);
                self.notes
                    .insert(rel.to_string(), NoteEntry::from_text(rel, &text, m, c));
            }
            _ => {
                self.notes.remove(rel);
            }
        }
    }

    /// Re-walks the structure (folders, images, added / removed notes) after renames, moves and
    /// deletes, reusing unchanged entries.
    pub fn rescan(&mut self, root: &Path) {
        let old = std::mem::take(self);
        *self = Index::build(root, Some(old));
    }

    /// Writes the index atomically (temp file + rename).
    ///
    /// # Errors
    /// When it can't be serialized or written.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, file)
    }

    pub fn load(file: &Path) -> Option<Index> {
        let bytes = std::fs::read(file).ok()?;
        let idx: Index = serde_json::from_slice(&bytes).ok()?;
        (idx.version == INDEX_VERSION).then_some(idx)
    }

    /// Images in `.img/` folders that no note references (SPEC §4.4 Clean Up Unused Images).
    pub fn unused_images(&self) -> Vec<String> {
        let used: std::collections::HashSet<&str> = self
            .notes
            .values()
            .flat_map(|n| n.images.iter().map(String::as_str))
            .collect();
        self.image_files
            .iter()
            .filter(|i| !used.contains(i.as_str()))
            .cloned()
            .collect()
    }

    /// The existing notes that `text`, the note at `path`, links to, by title (itself left out).
    pub fn linked_notes(&self, path: &str, text: &str) -> Vec<LinkedNote> {
        // Compared ignoring case, as `links::same_path`; runs on every render, so lowercased once.
        let own = path.to_lowercase();
        let targets: HashSet<String> = links::note_links(path, text)
            .into_iter()
            .map(|t| t.to_lowercase())
            .filter(|t| *t != own)
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<LinkedNote> = self
            .notes
            .values()
            .filter(|n| targets.contains(&n.path.to_lowercase()))
            .map(|n| LinkedNote {
                path: n.path.clone(),
                title: n.title.clone(),
            })
            .collect();
        out.sort_by_cached_key(|n| (n.title.to_lowercase(), n.path.clone()));
        out
    }

    /// Notes linking to `path` (SPEC §4.2), each with its first linking line, by title.
    pub fn backlinks(&self, path: &str) -> Vec<Backlink> {
        let mut out: Vec<Backlink> = self
            .notes
            .values()
            .filter(|n| !links::same_path(&n.path, path))
            .filter(|n| n.links.iter().any(|l| links::same_path(l, path)))
            .filter_map(|n| {
                let (line, context) = links::first_link_line(&n.text, &n.path, path)?;
                Some(Backlink {
                    path: n.path.clone(),
                    title: n.title.clone(),
                    line,
                    context,
                })
            })
            .collect();
        out.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }

    /// Search (SPEC §5.6). `open` overrides the indexed text of the open note with its buffer.
    pub fn search(
        &self,
        query: &str,
        open: Option<(&str, &str)>,
        limit: usize,
    ) -> Vec<SearchResult> {
        let (needle, tag_filters) = parse_query(query);
        if needle.is_empty() && tag_filters.is_empty() {
            return Vec::new();
        }
        let case_sensitive = needle.chars().any(char::is_uppercase);
        let needle_cmp = if case_sensitive {
            needle.clone()
        } else {
            needle.to_lowercase()
        };
        let open_entry = open.map(|(p, t)| {
            let m = self.notes.get(p).map_or(0, |n| n.modified);
            NoteEntry::from_text(p, t, m, m)
        });
        let mut results: Vec<(bool, usize, i64, SearchResult)> = Vec::new();
        let entries = self
            .notes
            .values()
            .filter(|n| open_entry.as_ref().is_none_or(|o| o.path != n.path))
            .chain(open_entry.iter());
        for n in entries {
            if !tag_filters
                .iter()
                .all(|t| n.tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
            {
                continue;
            }
            let title_hit = !needle.is_empty()
                && if case_sensitive {
                    n.title.contains(&needle)
                } else {
                    n.title.to_lowercase().contains(&needle_cmp)
                };
            let mut hits = Vec::new();
            let mut count = 0;
            if !needle.is_empty() {
                let hay = if case_sensitive { &n.text } else { &n.lower };
                if !hay.contains(&needle_cmp) && !title_hit {
                    continue;
                }
                let orig_lines: Vec<&str> = n.text.split('\n').collect();
                for (i, l) in hay.split('\n').enumerate() {
                    if l.contains(&needle_cmp) {
                        count += 1;
                        if hits.len() < 3
                            && let Some(h) = make_hit(
                                orig_lines.get(i).copied().unwrap_or(""),
                                l,
                                &needle_cmp,
                                i,
                            )
                        {
                            hits.push(h);
                        }
                    }
                }
            }
            let result = SearchResult {
                path: n.path.clone(),
                title: n.title.clone(),
                folder: n.folder().to_string(),
                hits,
            };
            results.push((title_hit, count, n.modified, result));
        }
        results.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
        results.into_iter().take(limit).map(|r| r.3).collect()
    }

    pub fn tasks(&self, status: TaskFilter, folder: Option<&str>) -> Vec<TaskItem> {
        let mut notes: Vec<&NoteEntry> = self
            .notes
            .values()
            .filter(|n| folder.is_none_or(|f| f.is_empty() || n.path.starts_with(&format!("{f}/"))))
            .collect();
        notes.sort_by_key(|n| std::cmp::Reverse(n.modified));
        notes
            .into_iter()
            .flat_map(|n| {
                n.tasks
                    .iter()
                    .filter(move |t| match status {
                        TaskFilter::Open => !t.checked,
                        TaskFilter::Done => t.checked,
                        TaskFilter::All => true,
                    })
                    .map(move |t| TaskItem {
                        path: n.path.clone(),
                        title: n.title.clone(),
                        line: t.line,
                        text: t.text.clone(),
                        checked: t.checked,
                        modified: n.modified,
                    })
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskFilter {
    Open,
    Done,
    All,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TaskItem {
    pub path: String,
    pub title: String,
    pub line: usize,
    pub text: String,
    pub checked: bool,
    pub modified: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchHit {
    pub line: usize,
    pub text: String,
    /// UTF-16 offsets into `text`.
    pub ranges: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchResult {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub hits: Vec<SearchHit>,
}

/// Splits `#tag` / `tag:name` filters from the literal query.
fn parse_query(q: &str) -> (String, Vec<String>) {
    let mut tags = Vec::new();
    let mut rest = Vec::new();
    for w in q.split_whitespace() {
        if let Some(t) = w.strip_prefix("tag:").or_else(|| {
            w.strip_prefix('#')
                .filter(|t| !t.is_empty() && !t.starts_with('#'))
        }) && !t.is_empty()
        {
            tags.push(t.to_string());
            continue;
        }
        rest.push(w);
    }
    (rest.join(" "), tags)
}

/// A hit for one line: the line (cut to ~200 chars around the first match) with match ranges.
/// `cmp_line` is the line as compared (lowercased or not), `orig` as written.
fn make_hit(orig: &str, cmp_line: &str, needle: &str, line: usize) -> Option<SearchHit> {
    // Lowercasing can change byte lengths; map by chars when lengths differ.
    let orig_chars: Vec<char> = orig.chars().collect();
    let cmp_chars: Vec<char> = cmp_line.chars().collect();
    let needle_chars: Vec<char> = needle.chars().collect();
    if orig_chars.len() != cmp_chars.len() || needle_chars.is_empty() {
        return Some(SearchHit {
            line,
            text: orig.chars().take(200).collect(),
            ranges: Vec::new(),
        });
    }
    let mut matches = Vec::new();
    let mut i = 0;
    while i + needle_chars.len() <= cmp_chars.len() {
        if cmp_chars[i..i + needle_chars.len()] == needle_chars[..] {
            matches.push(i);
            i += needle_chars.len();
        } else {
            i += 1;
        }
    }
    let first = *matches.first()?;
    let start = first.saturating_sub(60);
    let end = (start + 200).min(orig_chars.len());
    let prefix = if start > 0 { "…" } else { "" };
    let lead_trim = orig_chars[start..end]
        .iter()
        .take_while(|c| c.is_whitespace())
        .count();
    let text_chars = &orig_chars[start + lead_trim..end];
    let mut text: String = prefix.to_string();
    text.extend(text_chars.iter());
    let to_u16 = |chars: &[char]| chars.iter().map(|c| c.len_utf16()).sum::<usize>();
    let base = start + lead_trim;
    let pre_u16 = prefix.encode_utf16().count();
    let ranges = matches
        .into_iter()
        .filter(|m| *m >= base && m + needle_chars.len() <= end)
        .map(|m| {
            let s = pre_u16 + to_u16(&orig_chars[base..m]);
            (s, s + to_u16(&orig_chars[m..m + needle_chars.len()]))
        })
        .collect();
    Some(SearchHit {
        line,
        text: text.trim_end().to_string(),
        ranges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("trips/.img")).unwrap();
        std::fs::create_dir_all(r.join(".git")).unwrap();
        std::fs::create_dir_all(r.join("node_modules")).unwrap();
        std::fs::write(
            r.join("Welcome.md"),
            "# Welcome\n\n- [ ] first task\n- [x] done\n\nHello World #intro\n",
        )
        .unwrap();
        std::fs::write(
            r.join("trips/Lisbon.md"),
            "---\ntags: [travel]\n---\n# Lisbon\n![](.img/a.png)\nworld tour\n",
        )
        .unwrap();
        std::fs::write(r.join("trips/.img/a.png"), b"png").unwrap();
        std::fs::write(r.join("trips/.img/orphan.png"), b"png").unwrap();
        std::fs::write(r.join(".git/x.md"), "no").unwrap();
        std::fs::write(r.join("node_modules/y.md"), "no").unwrap();
        d
    }

    #[test]
    fn backlinks_list_the_notes_linking_to_a_note() {
        let d = ws();
        let r = d.path();
        std::fs::write(
            r.join("trips/Plan.md"),
            "# Plan\n\nGo to [Lisbon](Lisbon.md#food).\n",
        )
        .unwrap();
        std::fs::write(
            r.join("Alpha.md"),
            "# Alpha\n[l](trips/lisbon.md) [w](Welcome.md)\n",
        )
        .unwrap();
        std::fs::write(r.join("trips/Self.md"), "# Self\n[me](Self.md)\n").unwrap();
        let idx = Index::build(r, None);
        assert_eq!(idx.notes["trips/Plan.md"].links, vec!["trips/Lisbon.md"]);
        let b = idx.backlinks("trips/Lisbon.md");
        let got: Vec<(&str, usize, &str)> = b
            .iter()
            .map(|b| (b.path.as_str(), b.line, b.context.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Alpha.md", 1, "[l](trips/lisbon.md) [w](Welcome.md)"),
                ("trips/Plan.md", 2, "Go to [Lisbon](Lisbon.md#food)."),
            ]
        );
        assert_eq!(idx.backlinks("trips/Self.md"), vec![]);
        // The other way round: from the text given, existing notes only, without itself.
        let text =
            "[w](../welcome.md) [p](Plan.md) [again](Plan.md#x) [me](Self.md) [no](Missing.md)\n";
        let titles: Vec<String> = idx
            .linked_notes("trips/Self.md", text)
            .into_iter()
            .map(|n| n.path)
            .collect();
        assert_eq!(titles, vec!["trips/Plan.md", "Welcome.md"]);
    }

    #[test]
    fn builds_and_skips_hidden() {
        let d = ws();
        let idx = Index::build(d.path(), None);
        let paths: Vec<&str> = idx.notes.keys().map(String::as_str).collect();
        assert_eq!(paths, vec!["Welcome.md", "trips/Lisbon.md"]);
        assert_eq!(idx.folders, vec!["trips"]);
        assert_eq!(idx.notes["trips/Lisbon.md"].title, "Lisbon");
        assert_eq!(
            idx.notes["trips/Lisbon.md"].images,
            vec!["trips/.img/a.png"]
        );
        assert_eq!(idx.unused_images(), vec!["trips/.img/orphan.png"]);
    }

    #[test]
    fn persists_and_reuses() {
        let d = ws();
        let idx = Index::build(d.path(), None);
        let f = d.path().join("cache/index.json");
        idx.save(&f).unwrap();
        let loaded = Index::load(&f).unwrap();
        assert_eq!(loaded.notes.len(), 2);
        let rebuilt = Index::build(d.path(), Some(loaded));
        assert_eq!(
            rebuilt.notes["Welcome.md"].lower,
            idx.notes["Welcome.md"].lower
        );
    }

    #[test]
    fn search_smart_case_and_tags() {
        let d = ws();
        let idx = Index::build(d.path(), None);
        let r = idx.search("world", None, 50);
        assert_eq!(r.len(), 2);
        let r = idx.search("World", None, 50);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].hits[0].ranges, vec![(6, 11)]);
        let r = idx.search("#travel", None, 50);
        assert_eq!(
            r.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(),
            vec!["trips/Lisbon.md"]
        );
        let r = idx.search("tag:travel tour", None, 50);
        assert_eq!(r.len(), 1);
        // Open buffer overrides the indexed text.
        let r = idx.search(
            "unsaved",
            Some(("Welcome.md", "# Welcome\nunsaved words")),
            50,
        );
        assert_eq!(r.len(), 1);
        // Title hits rank first.
        let r = idx.search("lisbon", None, 50);
        assert_eq!(r[0].path, "trips/Lisbon.md");
    }

    #[test]
    fn tasks_listing() {
        let d = ws();
        let idx = Index::build(d.path(), None);
        assert_eq!(idx.tasks(TaskFilter::Open, None).len(), 1);
        assert_eq!(idx.tasks(TaskFilter::All, None).len(), 2);
        assert_eq!(idx.tasks(TaskFilter::Open, Some("trips")).len(), 0);
    }

    #[test]
    fn hit_ranges_are_utf16() {
        let h = make_hit("😀 abc abc", "😀 abc abc", "abc", 0).unwrap();
        assert_eq!(h.ranges, vec![(3, 6), (7, 10)]);
    }
}
