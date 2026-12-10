//! Operações específicas dos fluxos do painel Git.
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::Stdio,
    sync::mpsc,
};

use super::GitClient;
use crate::{
    error::GitError,
    parse::parse_unified_diff,
    types::{normalize_rel_path, FileDiff},
};

fn validated_relative_path(path: &Path) -> Result<String, GitError> {
    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(GitError::InvalidPath);
    }
    Ok(normalize_rel_path(path))
}

impl GitClient {
    /// Descarta alterações versionadas e remove arquivos novos dos caminhos recebidos.
    pub fn discard<P: AsRef<Path>>(&self, repo: &Path, paths: &[P]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Err(GitError::EmptyPaths);
        }
        let status = self.status(repo)?;
        let mut tracked = Vec::new();
        let mut staged_new = Vec::new();
        for path in paths {
            let rel = validated_relative_path(path.as_ref())?;
            if status.unstaged.get(&rel) == Some(&crate::types::GitFileStatus::Untracked) {
                let target = repo.join(&rel);
                if target.is_file() {
                    fs::remove_file(target).map_err(|error| GitError::Io {
                        detail: error.to_string(),
                    })?;
                } else if target.is_dir() {
                    fs::remove_dir_all(target).map_err(|error| GitError::Io {
                        detail: error.to_string(),
                    })?;
                }
            } else if self
                .run_args(repo, &["cat-file", "-e", &format!("HEAD^{{tree}}:{rel}")])
                .is_err()
            {
                staged_new.push(rel);
            } else {
                tracked.push(rel);
            }
        }
        if !staged_new.is_empty() {
            let mut args = vec!["--literal-pathspecs", "rm", "-f", "--cached", "--"];
            args.extend(staged_new.iter().map(String::as_str));
            let _ = self.run_args(repo, &args)?;
            for rel in staged_new {
                let target = repo.join(rel);
                if target.is_file() {
                    fs::remove_file(target).map_err(|error| GitError::Io {
                        detail: error.to_string(),
                    })?;
                }
            }
        }
        if !tracked.is_empty() {
            let mut args = vec![
                "--literal-pathspecs",
                "restore",
                "--source=HEAD",
                "--staged",
                "--worktree",
                "--",
            ];
            args.extend(tracked.iter().map(String::as_str));
            let _ = self.run_args(repo, &args)?;
        }
        Ok(())
    }

    /// Retorna arquivos alterados por um commit.
    pub fn commit_files(&self, repo: &Path, hash: &str) -> Result<Vec<(String, String)>, GitError> {
        if hash.is_empty() || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(GitError::InvalidCommitHash);
        }
        let output = self.run_args(
            repo,
            &[
                "diff-tree",
                "--root",
                "--no-commit-id",
                "--name-status",
                "-r",
                "-z",
                hash,
            ],
        )?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut fields = text.split('\0').filter(|field| !field.is_empty());
        let mut files = Vec::new();
        while let Some(status) = fields.next() {
            if status.starts_with('R') || status.starts_with('C') {
                let Some(_) = fields.next() else { break };
                let Some(new) = fields.next() else { break };
                files.push((status.to_owned(), new.to_owned()));
            } else if let Some(path) = fields.next() {
                files.push((status.to_owned(), path.to_owned()));
            }
        }
        Ok(files)
    }

    /// Lê o diff de um caminho em uma revisão específica.
    pub fn revision_diff(&self, repo: &Path, hash: &str, path: &str) -> Result<FileDiff, GitError> {
        if hash.is_empty() || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(GitError::InvalidCommitHash);
        }
        let rel = validated_relative_path(Path::new(path))?;
        let output = self.run_args(
            repo,
            &[
                "--literal-pathspecs",
                "show",
                "--format=",
                "--no-ext-diff",
                "--no-textconv",
                hash,
                "--",
                &rel,
            ],
        )?;
        Ok(parse_unified_diff(
            &String::from_utf8_lossy(&output.stdout),
            &rel,
            true,
        ))
    }

    /// Cria uma worktree irmã com uma nova branch derivada de HEAD.
    pub fn create_worktree(
        &self,
        repo: &Path,
        name: &str,
        base_ref: Option<&str>,
    ) -> Result<String, GitError> {
        self.create_worktree_with_output(repo, name, base_ref, |_| {})
    }

    /// Cria uma worktree e encaminha stdout/stderr à medida que o Git os escreve.
    pub fn create_worktree_with_output(
        &self,
        repo: &Path,
        name: &str,
        base_ref: Option<&str>,
        mut on_output: impl FnMut(&str),
    ) -> Result<String, GitError> {
        let name = name.trim();
        if name.is_empty() || name.starts_with('-') || name.contains("..") {
            return Err(GitError::InvalidWorktreeName);
        }
        let _ = self.run_args(repo, &["check-ref-format", "--branch", name])?;
        if self.branches(repo)?.iter().any(|branch| branch == name) {
            return Err(GitError::WorktreeBranchExists);
        }
        let parent = repo.parent().ok_or(GitError::WorktreeNoParent)?;
        let folder = name.rsplit('/').next().unwrap_or(name);
        let target = parent.join(folder);
        if target.exists() {
            return Err(GitError::WorktreeTargetExists);
        }
        let target_text = target.to_string_lossy().into_owned();
        let base = base_ref.unwrap_or("HEAD");
        if base.starts_with('-') {
            return Err(GitError::WorktreeInvalidBase);
        }
        let _ = self.run_args(repo, &["rev-parse", "--verify", base])?;
        let args = ["worktree", "add", "-b", name, &target_text, base];
        let mut command = self.base_command(repo);
        let mut child = command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| self.map_spawn_error(repo, &error))?;
        let stdout = child.stdout.take().ok_or_else(|| GitError::Io {
            detail: "git worktree subprocess did not provide stdout".to_owned(),
        })?;
        let stderr = child.stderr.take().ok_or_else(|| GitError::Io {
            detail: "git worktree subprocess did not provide stderr".to_owned(),
        })?;
        let (sender, receiver) = mpsc::channel();
        let stdout_sender = sender.clone();
        let stdout_reader = std::thread::spawn(move || {
            let mut reader = stdout;
            let mut buffer = [0_u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(size) => {
                        let Some(bytes) = buffer.get(..size) else {
                            break;
                        };
                        if stdout_sender.send(bytes.to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let stderr_reader = std::thread::spawn(move || {
            let mut reader = stderr;
            let mut buffer = [0_u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(size) => {
                        let Some(bytes) = buffer.get(..size) else {
                            break;
                        };
                        if sender.send(bytes.to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let mut combined = Vec::new();
        let mut pending = Vec::new();
        while let Ok(chunk) = receiver.recv() {
            combined.extend_from_slice(&chunk);
            pending.extend_from_slice(&chunk);
            if let Err(error) = std::str::from_utf8(&pending) {
                let valid = error.valid_up_to();
                if let Some(prefix) = pending
                    .get(..valid)
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
                {
                    if !prefix.is_empty() {
                        on_output(prefix);
                    }
                }
                if valid > 0 {
                    pending.drain(..valid);
                }
                if error.error_len().is_some() {
                    on_output(&String::from_utf8_lossy(&pending));
                    pending.clear();
                }
            } else if let Ok(text) = std::str::from_utf8(&pending) {
                on_output(text);
                pending.clear();
            }
        }
        if !pending.is_empty() {
            on_output(&String::from_utf8_lossy(&pending));
        }
        let status = child.wait().map_err(|error| GitError::Io {
            detail: error.to_string(),
        })?;
        let _ = stdout_reader.join();
        let _ = stderr_reader.join();
        if !status.success() {
            return Err(GitError::Io {
                detail: String::from_utf8_lossy(&combined).trim().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&combined).trim().to_owned())
    }

    /// Prepara e commita apenas um arquivo, preservando os demais itens do index.
    pub fn commit_file(&self, repo: &Path, path: &str, message: &str) -> Result<String, GitError> {
        if message.trim().is_empty() {
            return Err(GitError::EmptyCommitMessage);
        }
        let rel = validated_relative_path(Path::new(path))?;
        let _ = self.run_args(repo, &["add", "--", &rel])?;
        let mut command = self.base_command(repo);
        let args = [
            "--literal-pathspecs",
            "commit",
            "--only",
            "-F",
            "-",
            "--",
            rel.as_str(),
        ];
        let output = command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = output
            .spawn()
            .map_err(|error| self.map_spawn_error(repo, &error))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(message.as_bytes())
                .map_err(|error| GitError::Io {
                    detail: error.to_string(),
                })?;
        }
        self.check_output(
            repo,
            &args,
            child.wait_with_output().map_err(|error| GitError::Io {
                detail: error.to_string(),
            })?,
        )?;
        Ok(self
            .run_args(repo, &["rev-parse", "--short", "HEAD"])
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default())
    }
}
