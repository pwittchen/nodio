//! History of one note (SPEC §4.5): the commits that changed it, followed through renames, and
//! its text as of one of them. Read-only: `git log` and `git cat-file` through the same `git`
//! as the tree colors (`git_files::git_binary`), so nothing runs without a usable one.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::fs_ops;
use crate::git_files::{git_binary, repo_root};

/// Commits listed at most.
const LIMIT: &str = "50";

/// A commit that added, changed or renamed the note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteCommit {
    pub hash: String,
    /// Unix ms.
    pub time: i64,
    pub author: String,
    pub subject: String,
    /// Where the note was in that commit, workspace-relative.
    pub path: String,
}

/// The repository holding `workspace`, and the workspace's path in it (`""` or `dir/`).
fn repo(workspace: &Path) -> Option<(PathBuf, String)> {
    let workspace = workspace.canonicalize().ok()?;
    let root = repo_root(&workspace)?;
    let scope = workspace.strip_prefix(&root).ok()?.to_str()?;
    let prefix = if scope.is_empty() {
        String::new()
    } else {
        format!("{scope}/")
    };
    Some((root, prefix))
}

fn git(root: &Path) -> Option<Command> {
    let mut c = Command::new(git_binary()?);
    c.current_dir(root)
        .arg("--no-optional-locks")
        .env("GIT_LITERAL_PATHSPECS", "1");
    Some(c)
}

/// The latest commits that changed the note at `path`, newest first. Empty outside a repository,
/// without a usable `git` and for a note never committed under its current path.
pub fn log(workspace: &Path, path: &str) -> Result<Vec<NoteCommit>, String> {
    fs_ops::resolve(workspace, path)?;
    let Some((root, prefix)) = repo(workspace) else {
        return Ok(Vec::new());
    };
    let Some(mut cmd) = git(&root) else {
        return Ok(Vec::new());
    };
    let output = cmd
        .args([
            "-c",
            "log.showSignature=false",
            "log",
            "--follow",
            // Not the commits that deleted it: there is no version to show.
            "--diff-filter=AMR",
            "--name-only",
            "-z",
            "--format=%x1e%H%x1f%ct%x1f%an%x1f%s",
            "-n",
            LIMIT,
            "--",
        ])
        .arg(format!("{prefix}{path}"))
        .output()
        .map_err(|e| e.to_string())?;
    // A repository without commits yet fails: no history either.
    if !output.status.success() {
        return Ok(Vec::new());
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout), &prefix))
}

/// Parses `log`'s output: `\x1e<hash>\x1f<time>\x1f<author>\x1f<subject>\0\n<path>\0` per commit.
/// Commits from when the note was outside the workspace (`prefix`) are left out.
fn parse(out: &str, prefix: &str) -> Vec<NoteCommit> {
    out.split('\x1e')
        .filter_map(|record| {
            let (head, path) = record.split_once('\0')?;
            let mut fields = head.splitn(4, '\x1f');
            let hash = fields.next()?.to_string();
            let time = fields.next()?.parse::<i64>().ok()? * 1000;
            let author = fields.next()?.to_string();
            let subject = fields.next()?.to_string();
            let path = path
                .trim_start_matches('\n')
                .split('\0')
                .next()?
                .strip_prefix(prefix)?
                .to_string();
            Some(NoteCommit {
                hash,
                time,
                author,
                subject,
                path,
            })
        })
        .collect()
}

/// The text of the note at `path` as of the commit `hash` (both as [`log`] gave them).
pub fn version(workspace: &Path, path: &str, hash: &str) -> Result<String, String> {
    fs_ops::resolve(workspace, path)?;
    if !nodio_core::index::is_note_path(Path::new(path)) {
        return Err(format!("not a note: {path}"));
    }
    if hash.len() < 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("invalid commit: {hash}"));
    }
    let (root, prefix) = repo(workspace).ok_or("not in a git repository")?;
    let output = git(&root)
        .ok_or("git is not available")?
        .args(["cat-file", "blob"])
        .arg(format!("{hash}:{prefix}{path}"))
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) -> bool {
        Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "Ann")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "Ann")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn follows_a_note_through_renames() {
        let d = tempfile::tempdir().unwrap();
        if git_binary().is_none() || !run(d.path(), &["init", "-b", "main"]) {
            return; // no git available
        }
        // The workspace is a subfolder of the repository.
        let ws = d.path().join("notes");
        std::fs::create_dir(&ws).unwrap();
        assert_eq!(log(&ws, "B.md").unwrap(), vec![]);

        let commit = |message: &str| {
            assert!(run(d.path(), &["add", "--all"]));
            assert!(run(d.path(), &["commit", "-m", message]));
        };
        let first = "# Zażółć\n\none\ntwo\nthree\n";
        std::fs::write(ws.join("Zażółć [x].md"), first).unwrap();
        commit("first");
        std::fs::rename(ws.join("Zażółć [x].md"), ws.join("B.md")).unwrap();
        commit("rename");
        std::fs::write(ws.join("Other.md"), "other").unwrap();
        commit("unrelated");
        std::fs::write(ws.join("B.md"), format!("{first}four\n")).unwrap();
        commit("edit");

        let commits = log(&ws, "B.md").unwrap();
        let seen: Vec<_> = commits
            .iter()
            .map(|c| (c.subject.as_str(), c.path.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("edit", "B.md"),
                ("rename", "B.md"),
                ("first", "Zażółć [x].md")
            ]
        );
        assert_eq!(commits[0].author, "Ann");
        assert!(commits[0].time > 1_600_000_000_000);

        let oldest = &commits[2];
        assert_eq!(version(&ws, &oldest.path, &oldest.hash).unwrap(), first);
        assert!(version(&ws, "B.md", &oldest.hash).is_err());
    }

    #[test]
    fn refuses_bad_arguments() {
        let d = tempfile::tempdir().unwrap();
        let hash = "a".repeat(40);
        assert!(log(d.path(), "../x.md").is_err());
        assert!(version(d.path(), "../x.md", &hash).is_err());
        assert!(version(d.path(), "x.txt", &hash).is_err());
        assert!(version(d.path(), "x.md", "HEAD").is_err());
        assert!(version(d.path(), "x.md", "--batch").is_err());
        assert_eq!(log(d.path(), "x.md").unwrap(), vec![]);
    }
}
