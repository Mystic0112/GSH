use super::*;
use crate::{git_harness, git_ops};

pub(super) fn run(
    workspace: &Path,
    action: Action,
    old: Option<String>,
    conflict: bool,
    selected: Option<(String, bool)>,
) -> Result<Value, GitError> {
    if let Action::HistoryAt(ref requested_root) = action {
        let workspace = git_ops::root(workspace)?
            .canonicalize()
            .map_err(|error| GitError::Io {
                detail: error.to_string(),
            })?;
        let root = requested_root
            .canonicalize()
            .map_err(|error| GitError::Io {
                detail: error.to_string(),
            })?;
        let git_root = git_ops::root(&root)?
            .canonicalize()
            .map_err(|error| GitError::Io {
                detail: error.to_string(),
            })?;
        if !root.starts_with(&workspace) || git_root != root {
            return Err(GitError::InvalidPath);
        }
        return Ok(Value::History {
            status: gsh_git::status(&root),
            history: gsh_git::log(&root, HISTORY_LIMIT),
            root,
        });
    }
    let repo = git_ops::root(workspace)?;
    match action {
        Action::Diff(path, staged) => {
            let diff = if conflict {
                git_ops::conflict_diff(&repo, &path)
            } else if let (true, Some(old)) = (staged, old) {
                git_ops::rename_diff(&repo, &path, &old)
            } else {
                gsh_git::diff_file(&repo, path.as_ref(), staged)
            }?;
            return Ok(Value::Diff { root: repo, diff });
        }
        Action::Stage(path) => {
            gsh_git::stage(&repo, &[path])?;
            return Ok(Value::Mutated);
        }
        Action::StageAll(paths) => {
            if !paths.is_empty() {
                gsh_git::stage(&repo, &paths)?;
            }
            return Ok(Value::Mutated);
        }
        Action::Unstage(path) => {
            let mut paths = vec![path];
            if let Some(old) = old {
                paths.push(old);
            }
            gsh_git::unstage(&repo, &paths)?;
            return Ok(Value::Mutated);
        }
        Action::UnstageAll(paths) => {
            if !paths.is_empty() {
                gsh_git::unstage(&repo, &paths)?;
            }
            return Ok(Value::Mutated);
        }
        Action::Commit(message) => {
            gsh_git::commit(&repo, &message)?;
            return Ok(Value::Mutated);
        }
        Action::Amend(message) => {
            gsh_git::amend(&repo, &message)?;
            return Ok(Value::Mutated);
        }
        Action::Discard(paths) => {
            gsh_git::discard(&repo, &paths)?;
            return Ok(Value::Mutated);
        }
        Action::CommitFiles { path, message } => {
            gsh_git::commit_file(&repo, &path, &message)?;
            return Ok(Value::Mutated);
        }
        Action::CommitFilesList(hash) => {
            return Ok(Value::CommitFiles(gsh_git::commit_files(&repo, &hash)?))
        }
        Action::RevisionDiff { hash, path } => {
            let diff = gsh_git::revision_diff(&repo, &hash, &path)?;
            return Ok(Value::Diff { root: repo, diff });
        }
        Action::CreateWorktree { name, base_ref } => {
            match gsh_git::create_worktree(&repo, &name, base_ref.as_deref()) {
                Ok(output) => {
                    return Ok(Value::Process {
                        output,
                        success: true,
                    })
                }
                Err(error) => {
                    return Ok(Value::Process {
                        output: crate::labels::format_git_error(&error),
                        success: false,
                    })
                }
            }
        }
        Action::SwitchBranch(branch) => {
            gsh_git::switch_branch(&repo, &branch)?;
            return Ok(Value::Mutated);
        }
        Action::SuggestCommit(automation) => {
            return git_harness::suggest_commit_message(&repo, &automation)
                .map(Value::CommitMessage);
        }
        Action::FetchPr => {
            return crate::git_pr::fetch_current_pr(&repo, git_ops::current_branch(&repo)?)
                .map(|pr| Value::Pr(Box::new(pr)));
        }
        Action::FetchPrLog(index, request) => {
            if git_ops::current_branch(&repo)? != request.branch {
                return Err(GitError::Io {
                    detail: "A branch mudou. Consulte o PR da branch atual.".to_owned(),
                });
            }
            return Ok(Value::PrLog(
                index,
                crate::git_pr::fetch_log(&repo, &request).map_err(|error| error.to_string()),
            ));
        }
        Action::Refresh => {}
        Action::HistoryAt(_) => return Err(GitError::InvalidPath),
    }
    let status = gsh_git::status(&repo)?;
    let history = gsh_git::log(&repo, HISTORY_LIMIT);
    let history_repositories = git_ops::repository_candidates(&repo);
    let renames = git_ops::renames(&repo)?;
    let branches = gsh_git::branches(&repo)?;
    let selected_diff = selected.and_then(|(path, staged)| {
        let files = if staged {
            &status.staged
        } else {
            &status.unstaged
        };
        files.get(&path).map(|file_status| {
            if *file_status == gsh_git::GitFileStatus::Conflict {
                git_ops::conflict_diff(&repo, &path)
            } else if let Some(old) = renames.get(&path).filter(|_| staged) {
                git_ops::rename_diff(&repo, &path, old)
            } else {
                gsh_git::diff_file(&repo, path.as_ref(), staged)
            }
        })
    });
    Ok(Value::Snapshot {
        root: repo,
        status: Box::new(status),
        history,
        history_repositories,
        renames,
        selected_diff,
        branches,
    })
}
