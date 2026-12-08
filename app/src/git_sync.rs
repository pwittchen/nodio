//! Git Sync (SPEC §4.5): commits every change in the workspace with a short generated message
//! and pushes it. The only place nodio runs git commands that write; it acts on the workspace's
//! own paths only, and only when the user confirms the commit message.
//!
//! `plan` is read-only (as `git_files`): it lists the changes and proposes a message. `run`
//! stages the workspace (`git add -A -- <workspace>`), commits only those paths, brings in what
//! the upstream has that the branch doesn't (`git fetch`, then a fast-forward — or, when both
//! sides have new commits, a rebase of the local ones, aborted on conflicts) and pushes the
//! current branch (setting `origin` as its upstream when it has none).
//!
//! `discard` is the one exception to "the workspace's own paths only": `git reset --hard` resets
//! the whole repository (it takes no paths), after the user confirms a dialog that says so.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde::Serialize;

use crate::git_files::{git_binary, repo_root};

/// Longest subject line before the message falls back to counts.
const SUBJECT_MAX: usize = 72;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    /// Workspace-relative path (`/`-separated).
    pub path: String,
    /// The old path of a rename.
    pub from: Option<String>,
}

/// What a sync would do, shown for confirmation.
#[derive(Debug, Serialize)]
pub struct SyncPlan {
    pub changes: Vec<Change>,
    /// Proposed commit message: a subject line, then the files for more than one change.
    pub message: String,
    pub branch: Option<String>,
    /// Where it pushes, e.g. `origin/main` (`None`: no remote — the commit stays local).
    pub push_to: Option<String>,
    /// Commits already waiting to be pushed.
    pub ahead: usize,
    /// The branch has an upstream: the sync pulls from it before pushing.
    pub pull_from: Option<String>,
    /// Conflicted paths: a sync is refused until they're resolved.
    pub conflicts: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct SyncResult {
    /// Short hash of the new commit (`None`: there was nothing to commit, only to push).
    pub commit: Option<String>,
    pub message: String,
    pub pushed_to: Option<String>,
    /// Why the push failed; the commit is kept.
    pub push_error: Option<String>,
    /// Commits brought in from the upstream before pushing.
    pub pulled: usize,
    /// Why the pull failed (nothing was pushed then); the commit is kept.
    pub pull_error: Option<String>,
}

struct Repo {
    git: &'static Path,
    root: PathBuf,
    /// The workspace relative to the repository root (`""`: the root itself).
    scope: String,
}

impl Repo {
    fn open(workspace: &Path) -> Result<Repo, String> {
        let workspace = workspace.canonicalize().map_err(|e| e.to_string())?;
        let root = repo_root(&workspace).ok_or("The workspace is not in a git repository")?;
        let git = git_binary().ok_or("git is not available (install the Command Line Tools)")?;
        let scope = workspace
            .strip_prefix(&root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        Ok(Repo { git, root, scope })
    }

    fn pathspec(&self) -> &str {
        if self.scope.is_empty() {
            "."
        } else {
            &self.scope
        }
    }

    fn command(&self) -> Command {
        let mut c = Command::new(self.git);
        c.current_dir(&self.root)
            .env("GIT_LITERAL_PATHSPECS", "1")
            // Never wait for a password on a terminal nobody sees.
            .env("GIT_TERMINAL_PROMPT", "0");
        c
    }

    fn output(&self, args: &[&str]) -> Result<Output, String> {
        self.command()
            .args(args)
            .output()
            .map_err(|e| e.to_string())
    }

    /// Runs git and returns its stdout, or its stderr as the error.
    fn run(&self, args: &[&str]) -> Result<String, String> {
        let out = self.output(args)?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(failure(&out))
        }
    }

    fn branch(&self) -> Option<String> {
        self.run(&["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
    }

    fn upstream(&self) -> Option<String> {
        self.run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
            .ok()
    }

    fn has_origin(&self) -> bool {
        self.run(&["remote", "get-url", "origin"]).is_ok()
    }

    /// Where a push goes: the upstream, else `origin/<branch>` (set up on push).
    fn push_target(&self, branch: Option<&str>) -> Option<String> {
        self.upstream().or_else(|| {
            branch
                .filter(|_| self.has_origin())
                .map(|b| format!("origin/{b}"))
        })
    }

    fn count(&self, range: &str) -> usize {
        self.run(&["rev-list", "--count", range])
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    }

    fn ahead(&self) -> usize {
        self.count("@{u}..HEAD")
    }

    fn behind(&self) -> usize {
        self.count("HEAD..@{u}")
    }

    /// Brings in the upstream's new commits: fetch, then fast-forward when the branch has
    /// nothing of its own, else rebase its own commits on top (changes outside the workspace
    /// are stashed meanwhile). A rebase that conflicts is aborted: the branch is left as it
    /// was. Returns the number of commits brought in.
    fn pull(&self, upstream: &str) -> Result<usize, String> {
        self.run(&["fetch", "--quiet"])
            .map_err(|e| format!("Couldn’t fetch from {upstream}: {e}"))?;
        let behind = self.behind();
        if behind == 0 {
            return Ok(0);
        }
        if self.ahead() == 0 {
            self.run(&["merge", "--ff-only", "--quiet", "@{u}"])
                .map_err(|e| format!("Couldn’t update from {upstream}: {e}"))?;
            return Ok(behind);
        }
        if let Err(e) = self.run(&["rebase", "--quiet", "--autostash", "@{u}"]) {
            let _ = self.run(&["rebase", "--abort"]);
            return Err(format!(
                "Your commits and {upstream} change the same lines, so nothing was pulled or \
                 pushed. Resolve it in a git tool, then sync again.\n{e}"
            ));
        }
        Ok(behind)
    }

    fn changes(&self) -> Result<(Vec<Change>, Vec<String>), String> {
        let out = self.output(&[
            "--no-optional-locks",
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--",
            self.pathspec(),
        ])?;
        if !out.status.success() {
            return Err(failure(&out));
        }
        Ok(parse(&out.stdout, &self.scope))
    }
}

/// git's error output, trimmed to something a dialog can show.
fn failure(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    let err = err.trim();
    let text = if err.is_empty() {
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else {
        err.to_string()
    };
    if text.is_empty() {
        format!("git failed ({})", out.status)
    } else {
        text
    }
}

/// What a sync of `workspace` would commit and where it would push.
pub fn plan(workspace: &Path) -> Result<SyncPlan, String> {
    let repo = Repo::open(workspace)?;
    let (changes, conflicts) = repo.changes()?;
    let branch = repo.branch();
    let upstream = repo.upstream();
    Ok(SyncPlan {
        message: message(&changes),
        push_to: repo.push_target(branch.as_deref()),
        ahead: if upstream.is_some() { repo.ahead() } else { 0 },
        pull_from: upstream,
        branch,
        changes,
        conflicts,
    })
}

/// Discards every uncommitted change of the repository (`git reset --hard`): tracked files go
/// back to the last commit, the index is cleared of staged changes. Untracked files stay. Run
/// only after the user confirms (SPEC §4.5).
pub fn discard(workspace: &Path) -> Result<(), String> {
    let repo = Repo::open(workspace)?;
    repo.run(&["reset", "--hard", "--quiet"]).map(|_| ())
}

/// Commits the workspace's changes with `message` (unless there are none) and pushes.
pub fn run(workspace: &Path, message: &str) -> Result<SyncResult, String> {
    let repo = Repo::open(workspace)?;
    let message = message.trim();
    let branch = repo
        .branch()
        .ok_or("HEAD is detached: check out a branch to sync")?;
    let (changes, conflicts) = repo.changes()?;
    if !conflicts.is_empty() {
        return Err(format!(
            "Resolve the conflicts first: {}",
            conflicts.join(", ")
        ));
    }

    let upstream = repo.upstream();
    if changes.is_empty() && upstream.is_none() {
        return Err("Nothing to sync".into());
    }

    let commit = if changes.is_empty() {
        None
    } else {
        if message.is_empty() {
            return Err("The commit message is empty".into());
        }
        repo.run(&["add", "--all", "--", repo.pathspec()])?;
        repo.run(&["commit", "--quiet", "-m", message, "--", repo.pathspec()])?;
        Some(repo.run(&["rev-parse", "--short", "HEAD"])?)
    };

    let (pulled, pull_error) = match &upstream {
        Some(u) => match repo.pull(u) {
            Ok(n) => (n, None),
            Err(e) => (0, Some(e)),
        },
        None => (0, None),
    };

    let pushed = if pull_error.is_some() {
        None
    } else {
        match &upstream {
            Some(_) if repo.ahead() == 0 => None,
            Some(_) => Some(repo.run(&["push", "--quiet"])),
            None if repo.has_origin() => {
                Some(repo.run(&["push", "--quiet", "--set-upstream", "origin", &branch]))
            }
            None => Some(Err("No remote named origin: the commit stays local".into())),
        }
    };
    let (pushed_to, push_error) = match pushed {
        Some(Ok(_)) => (repo.push_target(Some(&branch)), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    Ok(SyncResult {
        commit,
        message: if changes.is_empty() {
            String::new()
        } else {
            message.to_string()
        },
        pushed_to,
        push_error,
        pulled,
        pull_error,
    })
}

/// Parses `git status --porcelain -z` output into the changes below the workspace at `prefix`
/// (paths made workspace-relative) and its conflicted paths.
fn parse(out: &[u8], prefix: &str) -> (Vec<Change>, Vec<String>) {
    let rel = |p: &[u8]| -> Option<String> {
        let p = String::from_utf8_lossy(p);
        if prefix.is_empty() {
            return Some(p.into_owned());
        }
        p.strip_prefix(prefix)?
            .strip_prefix('/')
            .map(str::to_string)
    };
    let mut changes = Vec::new();
    let mut conflicts = Vec::new();
    let mut records = out.split(|&b| b == 0);
    while let Some(record) = records.next() {
        let [x, y, b' ', path @ ..] = record else {
            continue;
        };
        let from = if matches!(x, b'R' | b'C') {
            records.next().and_then(rel)
        } else {
            None
        };
        let Some(path) = rel(path) else { continue };
        let kind = match (x, y) {
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => {
                conflicts.push(path);
                continue;
            }
            (b'R', _) => ChangeKind::Renamed,
            (_, b'D') | (b'D', _) => ChangeKind::Deleted,
            (b'?', b'?') | (b'A' | b'C', _) => ChangeKind::Added,
            _ => ChangeKind::Modified,
        };
        let from = if kind == ChangeKind::Renamed {
            from
        } else {
            None
        };
        changes.push(Change { kind, path, from });
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    (changes, conflicts)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn verb(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "Add",
        ChangeKind::Modified => "Update",
        ChangeKind::Deleted => "Delete",
        ChangeKind::Renamed => "Rename",
    }
}

const KINDS: [ChangeKind; 4] = [
    ChangeKind::Added,
    ChangeKind::Modified,
    ChangeKind::Renamed,
    ChangeKind::Deleted,
];

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A short commit message describing `changes`: the subject names the files when it fits
/// (`Update ideas.md, add todo.md`), else counts them (`Sync 12 files: 9 updated, 3 added`);
/// with more than one change a body lists them all.
pub fn message(changes: &[Change]) -> String {
    if changes.is_empty() {
        return String::new();
    }
    let mut groups = Vec::new();
    for kind in KINDS {
        let names: Vec<String> = changes
            .iter()
            .filter(|c| c.kind == kind)
            .map(|c| match (&c.from, kind) {
                (Some(from), ChangeKind::Renamed) => {
                    format!("{} to {}", file_name(from), file_name(&c.path))
                }
                _ => file_name(&c.path).to_string(),
            })
            .collect();
        if !names.is_empty() {
            groups.push((kind, names));
        }
    }
    let named = groups
        .iter()
        .enumerate()
        .map(|(i, (kind, names))| {
            let v = verb(*kind);
            let v = if i == 0 {
                v.to_string()
            } else {
                v.to_lowercase()
            };
            format!("{v} {}", and_list(names))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let subject = if changes.len() <= 3 && named.chars().count() <= SUBJECT_MAX {
        named
    } else {
        let counts = groups
            .iter()
            .map(|(kind, names)| {
                let word = match kind {
                    ChangeKind::Added => "added",
                    ChangeKind::Modified => "updated",
                    ChangeKind::Deleted => "deleted",
                    ChangeKind::Renamed => "renamed",
                };
                format!("{} {word}", names.len())
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("Sync {} files: {counts}", changes.len())
    };
    if changes.len() == 1 {
        return subject;
    }
    let body = changes
        .iter()
        .map(|c| match &c.from {
            Some(from) => format!("- {}: {from} → {}", verb(c.kind), c.path),
            None => format!("- {}: {}", verb(c.kind), c.path),
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{subject}\n\n{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(kind: ChangeKind, path: &str) -> Change {
        Change {
            kind,
            path: path.into(),
            from: None,
        }
    }

    #[test]
    fn parses_changes_relative_to_the_workspace() {
        let (changes, conflicts) = parse(
            b" M notes/a.md\0?? notes/new.md\0 D notes/old.md\0R  notes/b2.md\0notes/b.md\0UU notes/c.md\0 M other/x.md\0",
            "notes",
        );
        assert_eq!(
            changes,
            vec![
                change(ChangeKind::Modified, "a.md"),
                Change {
                    kind: ChangeKind::Renamed,
                    path: "b2.md".into(),
                    from: Some("b.md".into())
                },
                change(ChangeKind::Added, "new.md"),
                change(ChangeKind::Deleted, "old.md"),
            ]
        );
        assert_eq!(conflicts, vec!["c.md".to_string()]);
    }

    #[test]
    fn one_change_is_just_a_subject() {
        assert_eq!(
            message(&[change(ChangeKind::Modified, "work/ideas.md")]),
            "Update ideas.md"
        );
        assert_eq!(message(&[]), "");
    }

    #[test]
    fn a_few_changes_are_named() {
        let m = message(&[
            change(ChangeKind::Modified, "a.md"),
            change(ChangeKind::Added, "b.md"),
            change(ChangeKind::Modified, "c.md"),
        ]);
        assert_eq!(
            m,
            "Add b.md, update a.md and c.md\n\n- Update: a.md\n- Add: b.md\n- Update: c.md"
        );
    }

    #[test]
    fn many_changes_are_counted() {
        let mut changes: Vec<Change> = (0..5)
            .map(|i| change(ChangeKind::Modified, &format!("n{i}.md")))
            .collect();
        changes.push(change(ChangeKind::Deleted, "gone.md"));
        let m = message(&changes);
        assert!(m.starts_with("Sync 6 files: 5 updated, 1 deleted\n\n- Update: n0.md\n"));
        assert!(m.ends_with("- Delete: gone.md"));
    }

    #[test]
    fn commits_and_pushes_a_real_repository() {
        let base = tempfile::tempdir().unwrap();
        let remote = base.path().join("remote.git");
        let work = base.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let git = |dir: &Path, args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if git_binary().is_none()
            || !git(base.path(), &["init", "--bare", "-b", "main", "remote.git"])
        {
            return; // no git available
        }
        assert!(git(&work, &["init", "-b", "main"]));
        assert!(git(&work, &["config", "user.name", "t"]));
        assert!(git(&work, &["config", "user.email", "t@t"]));
        assert!(git(
            &work,
            &["remote", "add", "origin", remote.to_str().unwrap()]
        ));
        std::fs::create_dir(work.join("notes")).unwrap();
        std::fs::write(work.join("notes/a.md"), "a").unwrap();
        std::fs::write(work.join("outside.md"), "o").unwrap();

        let ws = work.join("notes");
        let p = plan(&ws).unwrap();
        assert_eq!(p.changes, vec![change(ChangeKind::Added, "a.md")]);
        assert_eq!(p.message, "Add a.md");
        assert_eq!(p.push_to.as_deref(), Some("origin/main"));

        let r = run(&ws, &p.message).unwrap();
        assert!(r.commit.is_some());
        assert_eq!(r.push_error, None);
        assert_eq!(r.pushed_to.as_deref(), Some("origin/main"));
        // Only the workspace was committed.
        let p = plan(&ws).unwrap();
        assert_eq!(p.changes, vec![]);
        let out = Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&work)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "?? outside.md");
    }

    #[test]
    fn discard_resets_tracked_files_and_keeps_untracked_ones() {
        let Some((_base, a, _b)) = two_machines() else {
            return;
        };
        std::fs::write(a.join("shared.md"), "changed\n").unwrap();
        std::fs::write(a.join("new.md"), "new").unwrap();
        assert!(
            Command::new("git")
                .args(["add", "new.md"])
                .current_dir(&a)
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(a.join("untracked.md"), "keep").unwrap();
        discard(&a).unwrap();
        assert_eq!(
            std::fs::read_to_string(a.join("shared.md")).unwrap(),
            "one\ntwo\nthree\n"
        );
        // A staged new file is dropped like `git reset --hard` does; untracked files stay.
        assert!(!a.join("new.md").exists());
        assert!(a.join("untracked.md").is_file());
    }

    /// Two clones of one remote, like two Macs syncing the same notes.
    fn two_machines() -> Option<(tempfile::TempDir, PathBuf, PathBuf)> {
        let base = tempfile::tempdir().unwrap();
        let ok = |dir: &Path, args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if git_binary().is_none()
            || !ok(base.path(), &["init", "--bare", "-b", "main", "remote.git"])
        {
            return None;
        }
        let (a, b) = (base.path().join("a"), base.path().join("b"));
        assert!(ok(base.path(), &["clone", "--quiet", "remote.git", "a"]));
        assert!(ok(&a, &["config", "user.name", "t"]));
        assert!(ok(&a, &["config", "user.email", "t@t"]));
        assert!(ok(&a, &["checkout", "--quiet", "-b", "main"]));
        std::fs::write(a.join("shared.md"), "one\ntwo\nthree\n").unwrap();
        assert!(run(&a, "Start").is_ok_and(|r| r.push_error.is_none()));
        assert!(ok(base.path(), &["clone", "--quiet", "remote.git", "b"]));
        assert!(ok(&b, &["config", "user.name", "t"]));
        assert!(ok(&b, &["config", "user.email", "t@t"]));
        Some((base, a, b))
    }

    #[test]
    fn pulls_before_pushing_when_the_other_machine_pushed() {
        let Some((_base, a, b)) = two_machines() else {
            return;
        };
        // b pushes a new note; a edits another one.
        std::fs::write(b.join("from-b.md"), "b").unwrap();
        let r = run(&b, "Add from-b.md").unwrap();
        assert_eq!(r.push_error, None);
        std::fs::write(a.join("from-a.md"), "a").unwrap();
        let p = plan(&a).unwrap();
        assert_eq!(p.pull_from.as_deref(), Some("origin/main"));
        let info = crate::git::status(&a).unwrap();
        assert_eq!(info.upstream.as_deref(), Some("origin/main"));
        let r = run(&a, "Add from-a.md").unwrap();
        assert_eq!(
            (r.pulled, r.pull_error.as_deref(), r.push_error.as_deref()),
            (1, None, None)
        );
        assert_eq!(r.pushed_to.as_deref(), Some("origin/main"));
        assert!(a.join("from-b.md").is_file());

        // Nothing local: a sync only pulls (a fast-forward) and pushes nothing.
        let r = run(&b, "").unwrap();
        assert_eq!((r.commit, r.pulled, r.pushed_to), (None, 1, None));
        assert!(b.join("from-a.md").is_file());
    }

    #[test]
    fn a_conflicting_pull_keeps_the_commit_and_pushes_nothing() {
        let Some((_base, a, b)) = two_machines() else {
            return;
        };
        std::fs::write(b.join("shared.md"), "one\nTWO from b\nthree\n").unwrap();
        assert!(run(&b, "Edit on b").unwrap().push_error.is_none());
        std::fs::write(a.join("shared.md"), "one\nTWO from a\nthree\n").unwrap();
        let r = run(&a, "Edit on a").unwrap();
        assert!(r.commit.is_some());
        assert!(
            r.pull_error
                .as_deref()
                .is_some_and(|e| e.contains("change the same lines"))
        );
        assert_eq!((r.pushed_to, r.push_error), (None, None));
        // The rebase was aborted: a's commit is there, the tree is clean, nothing is pulled.
        assert_eq!(
            std::fs::read_to_string(a.join("shared.md")).unwrap(),
            "one\nTWO from a\nthree\n"
        );
        let p = plan(&a).unwrap();
        assert!(p.changes.is_empty() && p.conflicts.is_empty());
        assert_eq!(p.ahead, 1);
    }
}
