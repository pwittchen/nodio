//! Git status of the workspace's files, for coloring the sidebar tree (SPEC §4.5), as in kayet:
//! added or untracked green, modified (staged or not, renamed and deleted included) blue,
//! conflicted red, ignored muted.
//!
//! Runs `git --no-optional-locks status --porcelain -z --ignored` (read-only: it never refreshes
//! the index) restricted to the workspace. Nothing runs outside a repository or without a usable
//! `git`: `/usr/bin/git` is a stub that asks to install the Command Line Tools when they are
//! missing, so it is used only when they exist.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Untracked or added to the index.
    Added,
    /// Modified (in the index or the working tree), renamed or type-changed.
    Modified,
    Deleted,
    Conflict,
    Ignored,
}

impl Status {
    /// What a folder shows for a file below it with this status (`None`: nothing).
    fn for_folder(self) -> Option<Status> {
        match self {
            Status::Ignored => None,
            Status::Deleted => Some(Status::Modified),
            s => Some(s),
        }
    }

    /// Which status a folder shows when files below it differ: the most significant one.
    fn rank(self) -> u8 {
        match self {
            Status::Ignored => 0,
            Status::Added => 1,
            Status::Modified | Status::Deleted => 2,
            Status::Conflict => 3,
        }
    }
}

/// Statuses by workspace-relative path (`/`-separated, as in the tree).
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct GitFiles {
    /// Changed files, and the folders holding them (their most significant status).
    pub paths: BTreeMap<String, Status>,
    /// Folders whose whole contents share a status (untracked or ignored folders).
    pub trees: BTreeMap<String, Status>,
}

/// A `git` binary that runs without side effects (see the module docs).
pub(crate) fn git_binary() -> Option<&'static Path> {
    static GIT: OnceLock<Option<PathBuf>> = OnceLock::new();
    GIT.get_or_init(|| {
        let installed = ["/opt/homebrew/bin/git", "/usr/local/bin/git"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file());
        installed.or_else(|| {
            let dev = Command::new("/usr/bin/xcode-select")
                .arg("-p")
                .output()
                .ok()?;
            let dir = String::from_utf8(dev.stdout).ok()?;
            let usable =
                dev.status.success() && Path::new(dir.trim()).join("usr/bin/git").is_file();
            usable.then(|| PathBuf::from("/usr/bin/git"))
        })
    })
    .as_deref()
}

/// The working tree root of the repository holding `dir`: the nearest folder with a `.git`.
pub(crate) fn repo_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// The git status of the files in `workspace`, or `None` if it isn't in a git repository
/// (or `git` is unavailable or fails).
pub fn status(workspace: &Path) -> Option<GitFiles> {
    let workspace = workspace.canonicalize().ok()?;
    let root = repo_root(&workspace)?;
    let git = git_binary()?;
    let scope = workspace.strip_prefix(&root).ok()?;
    let output = Command::new(git)
        .current_dir(&root)
        .args([
            "--no-optional-locks",
            "status",
            "--porcelain",
            "-z",
            "--ignored",
            "--",
        ])
        .arg(if scope.as_os_str().is_empty() {
            Path::new(".")
        } else {
            scope
        })
        .env("GIT_LITERAL_PATHSPECS", "1")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let prefix = scope.to_string_lossy().replace('\\', "/");
    Some(parse(&output.stdout, &prefix))
}

/// The status a porcelain `XY` code stands for.
fn classify(x: u8, y: u8) -> Status {
    match (x, y) {
        (b'!', b'!') => Status::Ignored,
        (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Status::Conflict,
        (_, b'D') | (b'D', _) => Status::Deleted,
        (b'?', b'?') | (b'A', b' ' | b'M' | b'T') => Status::Added,
        _ => Status::Modified,
    }
}

/// Parses `git status --porcelain -z` output (paths relative to the repository root) into
/// statuses of paths relative to the workspace at `prefix` (`""`: the root itself); folders
/// up to the workspace take the most significant status below them.
fn parse(out: &[u8], prefix: &str) -> GitFiles {
    let mut result = GitFiles::default();
    let mut records = out.split(|&b| b == 0);
    while let Some(record) = records.next() {
        let [x, y, b' ', path @ ..] = record else {
            continue;
        };
        if matches!(x, b'R' | b'C') {
            records.next(); // the original path of a rename / copy
        }
        let status = classify(*x, *y);
        let path = String::from_utf8_lossy(path);
        let is_tree = path.ends_with('/');
        let path = path.trim_end_matches('/');
        let rel = if prefix.is_empty() {
            path
        } else {
            match path.strip_prefix(prefix).and_then(|p| p.strip_prefix('/')) {
                Some(p) => p,
                None => continue,
            }
        };
        if rel.is_empty() {
            continue;
        }
        if is_tree {
            result.trees.insert(rel.to_string(), status);
        }
        result.paths.insert(rel.to_string(), status);
        let Some(folder) = status.for_folder() else {
            continue;
        };
        let mut dir = rel;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            dir = parent;
            let current = result.paths.entry(dir.to_string()).or_insert(folder);
            if current.rank() < folder.rank() {
                *current = folder;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get<'a>(map: &'a BTreeMap<String, Status>, path: &str) -> Option<&'a Status> {
        map.get(path)
    }

    #[test]
    fn classifies_porcelain_codes() {
        assert_eq!(classify(b'?', b'?'), Status::Added);
        assert_eq!(classify(b'A', b' '), Status::Added);
        assert_eq!(classify(b'A', b'M'), Status::Added);
        assert_eq!(classify(b'M', b' '), Status::Modified); // staged
        assert_eq!(classify(b' ', b'M'), Status::Modified); // unstaged
        assert_eq!(classify(b'M', b'M'), Status::Modified);
        assert_eq!(classify(b'R', b' '), Status::Modified);
        assert_eq!(classify(b' ', b'D'), Status::Deleted);
        assert_eq!(classify(b'D', b' '), Status::Deleted);
        assert_eq!(classify(b'U', b'U'), Status::Conflict);
        assert_eq!(classify(b'A', b'A'), Status::Conflict);
        assert_eq!(classify(b'!', b'!'), Status::Ignored);
    }

    #[test]
    fn parses_files_and_propagates_to_folders() {
        let s = parse(b" M a/b/c.md\0?? a/new.md\0UU x/y.md\0 D a/gone.md\0", "");
        assert_eq!(get(&s.paths, "a/b/c.md"), Some(&Status::Modified));
        assert_eq!(get(&s.paths, "a/new.md"), Some(&Status::Added));
        assert_eq!(get(&s.paths, "a/b"), Some(&Status::Modified));
        // Modified outranks added.
        assert_eq!(get(&s.paths, "a"), Some(&Status::Modified));
        assert_eq!(get(&s.paths, "x"), Some(&Status::Conflict));
        assert!(s.trees.is_empty());
    }

    #[test]
    fn renames_skip_the_original_path() {
        let s = parse(b"R  new.md\0old.md\0?? b.md\0", "");
        assert_eq!(get(&s.paths, "new.md"), Some(&Status::Modified));
        assert!(get(&s.paths, "old.md").is_none());
        assert_eq!(get(&s.paths, "b.md"), Some(&Status::Added));
    }

    #[test]
    fn whole_folders_and_ignored_entries() {
        let s = parse(b"?? notes/\0!! target/\0!! a/x.log\0", "");
        assert_eq!(get(&s.trees, "notes"), Some(&Status::Added));
        assert_eq!(get(&s.trees, "target"), Some(&Status::Ignored));
        assert_eq!(get(&s.paths, "a/x.log"), Some(&Status::Ignored));
        // Ignored files don't color the folders holding them.
        assert!(get(&s.paths, "a").is_none());
    }

    #[test]
    fn paths_are_relative_to_a_workspace_inside_the_repo() {
        let s = parse(b" M notes/work/a.md\0?? other/b.md\0", "notes");
        assert_eq!(get(&s.paths, "work/a.md"), Some(&Status::Modified));
        assert_eq!(get(&s.paths, "work"), Some(&Status::Modified));
        assert!(get(&s.paths, "other/b.md").is_none());
        assert!(get(&s.paths, "").is_none());
    }

    #[test]
    fn reads_a_real_repository() {
        let d = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(d.path())
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .output()
                .unwrap()
        };
        if git_binary().is_none() || run(&["init", "-b", "main"]).status.code() != Some(0) {
            return; // no git available
        }
        std::fs::write(d.path().join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(d.path().join("a.md"), "a").unwrap();
        std::fs::write(d.path().join("b.md"), "b").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "first"]);
        std::fs::write(d.path().join("a.md"), "a2").unwrap(); // unstaged
        std::fs::write(d.path().join("b.md"), "b2").unwrap();
        run(&["add", "b.md"]); // staged
        std::fs::write(d.path().join("c.md"), "c").unwrap(); // untracked
        std::fs::write(d.path().join("x.log"), "x").unwrap(); // ignored
        let s = status(d.path()).unwrap();
        assert_eq!(get(&s.paths, "a.md"), Some(&Status::Modified));
        assert_eq!(get(&s.paths, "b.md"), Some(&Status::Modified));
        assert_eq!(get(&s.paths, "c.md"), Some(&Status::Added));
        assert_eq!(get(&s.paths, "x.log"), Some(&Status::Ignored));
    }

    #[test]
    fn not_a_repo() {
        let d = tempfile::tempdir().unwrap();
        assert!(status(d.path()).is_none());
    }
}
