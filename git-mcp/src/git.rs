use std::{ffi::OsStr, path::Path};

use git2::{
    Commit, DiffFormat, DiffOptions, ErrorCode, Repository, RepositoryOpenFlags, Sort,
    StatusOptions,
};
use serde_json::{json, Value};

const PATCH_LIMIT: usize = 32 * 1024;
const SUMMARY_LIMIT: usize = 250;

pub fn open(root: &Path) -> Result<Repository, String> {
    let repo = Repository::open_ext(
        root,
        RepositoryOpenFlags::NO_SEARCH,
        std::iter::empty::<&OsStr>(),
    )
    .map_err(|error| error.message().to_owned())?;

    let repo_root = repo.workdir().unwrap_or_else(|| repo.path());
    if repo_root
        .canonicalize()
        .map_err(|error| error.to_string())?
        != root
    {
        return Err("select the repository's worktree root or bare repository directory".into());
    }
    Ok(repo)
}

pub fn status(repo: &Repository, limit: usize) -> Result<Value, git2::Error> {
    let (branch, head_commit) = match repo.head() {
        Ok(head) => (
            head.is_branch()
                .then(|| head.shorthand())
                .flatten()
                .map(str::to_owned),
            head.target().map(|id| id.to_string()),
        ),
        Err(error) if error.code() == ErrorCode::UnbornBranch => (
            repo.find_reference("HEAD")?
                .symbolic_target()
                .and_then(|refname| refname.strip_prefix("refs/heads/"))
                .map(str::to_owned),
            None,
        ),
        Err(error) => return Err(error),
    };

    let mut files = Vec::new();
    let mut total = 0;
    if !repo.is_bare() {
        let mut options = StatusOptions::new();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .update_index(false);
        let statuses = repo.statuses(Some(&mut options))?;
        total = statuses.len();
        for entry in statuses.iter().take(limit) {
            let flags = entry.status();
            files.push(json!({
                "path": String::from_utf8_lossy(entry.path_bytes()),
                "index_status": entry.head_to_index().map(|delta| format!("{:?}", delta.status())),
                "worktree_status": entry.index_to_workdir().map(|delta| format!("{:?}", delta.status())),
                "conflicted": flags.is_conflicted(),
                "untracked": flags.is_wt_new(),
            }));
        }
    }

    Ok(json!({
        "branch": branch,
        "head_commit": head_commit,
        "bare": repo.is_bare(),
        "state": format!("{:?}", repo.state()),
        "files": files,
        "total": total,
        "truncated": total > limit,
    }))
}

pub fn branches(repo: &Repository, limit: usize) -> Result<Value, git2::Error> {
    let mut entries = Vec::new();
    for branch in repo.branches(None)?.take(limit + 1) {
        let (branch, branch_type) = branch?;
        let reference = branch.get();
        entries.push(json!({
            "name": String::from_utf8_lossy(reference.shorthand_bytes()),
            "ref": String::from_utf8_lossy(reference.name_bytes()),
            "remote_tracking": branch_type == git2::BranchType::Remote,
            "current": branch.is_head(),
        }));
    }
    let truncated = entries.len() > limit;
    entries.truncate(limit);
    Ok(json!({ "branches": entries, "truncated": truncated }))
}

fn commit_summary(commit: &Commit<'_>) -> Value {
    let summary = commit.summary().unwrap_or_default();
    let subject: String = summary.chars().take(SUMMARY_LIMIT).collect();
    json!({
        "id": commit.id().to_string(),
        "committed_at": commit.time().seconds(),
        "subject_truncated": subject.len() < summary.len(),
        "subject": subject,
    })
}

pub fn log(repo: &Repository, revision: &str, limit: usize) -> Result<Value, git2::Error> {
    let commit = match resolve_commit(repo, revision) {
        Ok(commit) => commit,
        Err(error) if revision == "HEAD" && error.code() == ErrorCode::UnbornBranch => {
            return Ok(json!({ "revision": revision, "commits": [], "truncated": false }));
        }
        Err(error) => return Err(error),
    };
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    walk.push(commit.id())?;

    let mut commits = Vec::new();
    for id in walk.by_ref().take(limit) {
        commits.push(commit_summary(&repo.find_commit(id?)?));
    }
    let truncated = walk.next().transpose()?.is_some();
    Ok(json!({ "revision": revision, "commits": commits, "truncated": truncated }))
}

fn resolve_commit<'repo>(
    repo: &'repo Repository,
    revision: &str,
) -> Result<Commit<'repo>, git2::Error> {
    if revision == "HEAD" {
        return repo.head()?.peel_to_commit();
    }
    repo.revparse_single(revision)?.peel_to_commit()
}

pub fn compare(repo: &Repository, base: &str, target: &str) -> Result<Value, git2::Error> {
    let base_id = resolve_commit(repo, base)?.id();
    let target_id = resolve_commit(repo, target)?.id();
    let (ahead, behind) = repo.graph_ahead_behind(target_id, base_id)?;
    Ok(json!({
        "base": base,
        "base_commit": base_id.to_string(),
        "target": target,
        "target_commit": target_id.to_string(),
        "ahead": ahead,
        "behind": behind,
    }))
}

pub fn diff(repo: &Repository, base: &str, target: &str) -> Result<Value, git2::Error> {
    let base_commit = resolve_commit(repo, base)?;
    let target_commit = resolve_commit(repo, target)?;
    let base_tree = base_commit.tree()?;
    let target_tree = target_commit.tree()?;
    let mut options = DiffOptions::new();
    options.include_typechange(true).max_size(1024 * 1024);
    let diff = repo.diff_tree_to_tree(Some(&base_tree), Some(&target_tree), Some(&mut options))?;

    let mut patch = Vec::new();
    let mut truncated = false;
    let printed = diff.print(DiffFormat::Patch, |_, _, line| {
        let prefix = match line.origin() {
            ' ' | '+' | '-' => Some(line.origin() as u8),
            _ => None,
        };
        if patch.len() + usize::from(prefix.is_some()) + line.content().len() > PATCH_LIMIT {
            truncated = true;
            return false;
        }
        patch.extend(prefix);
        patch.extend_from_slice(line.content());
        true
    });
    if !truncated {
        printed?;
    }

    Ok(json!({
        "base_commit": base_commit.id().to_string(),
        "target_commit": target_commit.id().to_string(),
        "files_changed": diff.deltas().len(),
        "patch": String::from_utf8_lossy(&patch),
        "truncated": truncated,
    }))
}
