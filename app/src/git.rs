//! Read-only git awareness with `gix` (SPEC §4.5): repository, branch, remote kind, changed
//! files, ahead / behind (local refs only — nodio never fetches), last commit and commit dates
//! of `.md` files for the Activity widget. Nothing here ever writes to a repository.

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LastCommit {
    pub subject: String,
    pub time: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitInfo {
    pub root: String,
    pub branch: Option<String>,
    pub head_short: Option<String>,
    pub remote_url: Option<String>,
    pub is_github: bool,
    pub github_url: Option<String>,
    pub dirty: usize,
    pub ahead: usize,
    pub behind: usize,
    /// The branch's upstream, e.g. `origin/main` (Git Sync pulls from it).
    pub upstream: Option<String>,
    pub last_commit: Option<LastCommit>,
}

/// Git status of the repository containing `dir`, or `None` when it isn't in one.
pub fn status(dir: &Path) -> Option<GitInfo> {
    let repo = gix::discover(dir).ok()?;
    let root = repo
        .workdir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let head_name = repo.head_name().ok().flatten();
    let branch = head_name.as_ref().map(|n| n.shorten().to_string());
    let head_id = repo.head_id().ok();
    let head_short = head_id.as_ref().map(|id| id.shorten_or_id().to_string());

    let remote_url = repo.find_remote("origin").ok().and_then(|r| {
        r.url(gix::remote::Direction::Fetch)
            .map(|u| u.to_bstring().to_string())
    });
    let github_base = remote_url.as_deref().and_then(github_https);
    let is_github = github_base.is_some();
    let github_url = github_base.map(|base| match &branch {
        Some(b) => format!("{base}/tree/{b}"),
        None => base,
    });

    let (ahead, behind) = match (&head_name, &head_id) {
        (Some(name), Some(head)) => {
            ahead_behind(&repo, name.as_ref(), head.detach()).unwrap_or((0, 0))
        }
        _ => (0, 0),
    };

    let upstream = head_name.as_ref().and_then(|name| {
        let r = repo
            .branch_remote_tracking_ref_name(name.as_ref(), gix::remote::Direction::Fetch)?
            .ok()?;
        Some(r.shorten().to_string())
    });

    let last_commit = repo.head_commit().ok().and_then(|c| {
        let subject = c
            .message()
            .ok()
            .map(|m| m.summary().to_string())
            .unwrap_or_default();
        let time = c.time().ok()?.seconds * 1000;
        Some(LastCommit { subject, time })
    });

    Some(GitInfo {
        root,
        branch,
        head_short,
        remote_url,
        is_github,
        github_url,
        dirty: dirty_count(&repo),
        ahead,
        behind,
        upstream,
        last_commit,
    })
}

/// Number of changed paths (index vs HEAD, worktree vs index, untracked collapsed).
fn dirty_count(repo: &gix::Repository) -> usize {
    let Ok(platform) = repo.status(gix::progress::Discard) else {
        return 0;
    };
    let Ok(iter) = platform
        .untracked_files(gix::status::UntrackedFiles::Collapsed)
        .into_iter(None)
    else {
        return 0;
    };
    let mut paths = HashSet::new();
    for item in iter.flatten() {
        paths.insert(item.location().to_string());
        if paths.len() >= 10_000 {
            break;
        }
    }
    paths.len()
}

fn ahead_behind(
    repo: &gix::Repository,
    branch: &gix::refs::FullNameRef,
    head: gix::ObjectId,
) -> Option<(usize, usize)> {
    let upstream = repo
        .branch_remote_tracking_ref_name(branch, gix::remote::Direction::Fetch)?
        .ok()?;
    let mut r = repo.find_reference(upstream.as_ref()).ok()?;
    let up = r.peel_to_id().ok()?.detach();
    if up == head {
        return Some((0, 0));
    }
    let count = |tip: gix::ObjectId, hidden: gix::ObjectId| -> Option<usize> {
        let walk = repo.rev_walk([tip]).with_hidden([hidden]).all().ok()?;
        Some(walk.take(10_000).flatten().count())
    };
    Some((count(head, up)?, count(up, head)?))
}

/// `https://github.com/owner/repo` for GitHub remotes (https, ssh and scp-like forms).
pub fn github_https(url: &str) -> Option<String> {
    let u = url.trim().trim_end_matches('/');
    let path = if let Some(rest) = u.strip_prefix("git@github.com:") {
        rest
    } else {
        let no_scheme = u.split_once("://").map_or(u, |(_, r)| r);
        let after_user = no_scheme.split_once('@').map_or(no_scheme, |(_, r)| r);
        let (host, path) = after_user.split_once(['/', ':'])?;
        let host = host.split(':').next().unwrap_or(host);
        if !host.eq_ignore_ascii_case("github.com")
            && !host.ends_with(".github.com")
            && !host.starts_with("github.com")
        {
            // `github-personal` style SSH host aliases still point to GitHub.
            if !host.to_ascii_lowercase().starts_with("github") {
                return None;
            }
        }
        path
    };
    let path = path.trim_start_matches('/').trim_end_matches(".git");
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(format!("https://github.com/{owner}/{repo}"))
}

/// Commit dates (unix ms) of commits touching `.md` files under `workspace`, newer than
/// `since_ms`, from local history (SPEC §7.1 Activity). Returns (date ms, paths relative to the
/// workspace) per commit; capped to keep it cheap.
pub fn md_commit_dates(workspace: &Path, since_ms: i64) -> Vec<(i64, Vec<String>)> {
    let Ok(repo) = gix::discover(workspace) else {
        return Vec::new();
    };
    let Some(workdir) = repo.workdir().map(Path::to_path_buf) else {
        return Vec::new();
    };
    let Ok(ws_canon) = workspace.canonicalize() else {
        return Vec::new();
    };
    let Ok(wd_canon) = workdir.canonicalize() else {
        return Vec::new();
    };
    let prefix = ws_canon
        .strip_prefix(&wd_canon)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let prefix = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };
    let Ok(head) = repo.head_id() else {
        return Vec::new();
    };
    let Ok(walk) = repo
        .rev_walk([head.detach()])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            gix::revision::walk::CommitTimeOrder::default(),
        ))
        .all()
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for info in walk.take(2000).flatten() {
        let Ok(commit) = info.object() else { continue };
        let Ok(time) = commit.time() else { continue };
        let ms = time.seconds * 1000;
        if ms < since_ms {
            break;
        }
        let Ok(tree) = commit.tree() else { continue };
        let parent_tree = commit
            .parent_ids()
            .next()
            .and_then(|p| p.object().ok())
            .and_then(|o| o.into_commit().tree().ok());
        let mut paths = Vec::new();
        let Ok(mut changes) = tree.changes() else {
            continue;
        };
        let _ = changes.for_each_to_obtain_tree(
            &parent_tree.unwrap_or_else(|| repo.empty_tree()),
            |change| {
                let loc = change.location().to_string();
                if loc.starts_with(&prefix)
                    && nodio_core::index::is_note_path(std::path::Path::new(&loc))
                {
                    paths.push(loc[prefix.len()..].to_string());
                }
                Ok(std::ops::ControlFlow::Continue(()))
            },
        );
        if !paths.is_empty() {
            out.push((ms, paths));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls() {
        assert_eq!(
            github_https("https://github.com/pwittchen/nodio.git").as_deref(),
            Some("https://github.com/pwittchen/nodio")
        );
        assert_eq!(
            github_https("git@github.com:pwittchen/nodio.git").as_deref(),
            Some("https://github.com/pwittchen/nodio")
        );
        assert_eq!(
            github_https("ssh://git@github.com/a/b").as_deref(),
            Some("https://github.com/a/b")
        );
        assert_eq!(
            github_https("git@github-personal:a/b.git").as_deref(),
            Some("https://github.com/a/b")
        );
        assert_eq!(github_https("https://gitlab.com/a/b.git"), None);
    }

    #[test]
    fn not_a_repo() {
        let d = tempfile::tempdir().unwrap();
        assert!(status(d.path()).is_none());
    }

    #[test]
    fn repo_status() {
        let d = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(d.path())
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .output()
                .unwrap()
        };
        if run(&["init", "-b", "main"]).status.code() != Some(0) {
            return; // no git available
        }
        std::fs::write(d.path().join("a.md"), "a").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "first note"]);
        std::fs::write(d.path().join("b.md"), "b").unwrap();
        run(&["remote", "add", "origin", "git@github.com:me/notes.git"]);
        let s = status(d.path()).unwrap();
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert!(s.is_github);
        assert_eq!(
            s.github_url.as_deref(),
            Some("https://github.com/me/notes/tree/main")
        );
        assert_eq!(s.dirty, 1);
        assert_eq!(s.last_commit.unwrap().subject, "first note");
        let dates = md_commit_dates(d.path(), 0);
        assert_eq!(dates.len(), 1);
        assert_eq!(dates[0].1, vec!["a.md"]);
    }
}
