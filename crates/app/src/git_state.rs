//! Estado de apresentação e operações assíncronas do controle de versão.
use gsh_config::schema::Automation;
use gsh_git::{FileDiff, GitCommitInfo, GitError, GitRepoStatus};
use iced::Task;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[path = "git_diff_notes.rs"]
mod diff_notes;
use diff_notes::{NoteFile, Notes};
const HISTORY_LIMIT: usize = 100;
const REFRESH_INTERVAL: Duration = Duration::from_secs(3);
#[path = "git_state/actions.rs"]
mod actions;

#[derive(Debug, Clone)]
pub enum Action {
    Refresh,
    HistoryAt(PathBuf),
    Stage(String),
    Unstage(String),
    StageAll(Vec<String>),
    UnstageAll(Vec<String>),
    Commit(String),
    Amend(String),
    Discard(Vec<String>),
    CommitFiles {
        path: String,
        message: String,
    },
    CommitFilesList(String),
    RevisionDiff {
        hash: String,
        path: String,
    },
    CreateWorktree {
        name: String,
        base_ref: Option<String>,
    },
    Diff(String, bool),
    SwitchBranch(String),
    SuggestCommit(Automation),
    FetchPr,
    FetchPrLog(usize, crate::git_pr::LogRequest),
}
#[derive(Debug, Clone)]
pub enum Value {
    Snapshot {
        root: PathBuf,
        status: Box<GitRepoStatus>,
        history: Result<Vec<GitCommitInfo>, GitError>,
        history_repositories: Vec<PathBuf>,
        renames: BTreeMap<String, String>,
        selected_diff: Option<Result<FileDiff, GitError>>,
        branches: Vec<String>,
    },
    Diff {
        root: PathBuf,
        diff: FileDiff,
    },
    CommitMessage(String),
    Pr(Box<crate::git_pr::PrFeedback>),
    PrLog(usize, Result<String, String>),
    Mutated,
    CommitFiles(Vec<(String, String)>),
    Process {
        output: String,
        success: bool,
    },
    History {
        root: PathBuf,
        status: Result<GitRepoStatus, GitError>,
        history: Result<Vec<GitCommitInfo>, GitError>,
    },
}
#[derive(Debug, Clone)]
pub struct ResultMsg {
    pub repo: PathBuf,
    pub generation: u64,
    pub result: Result<Value, GitError>,
    pub action: Action,
}
#[derive(Debug, Default)]
pub struct GitState {
    pub repo: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub status: Option<GitRepoStatus>,
    pub history: Vec<GitCommitInfo>,
    pub history_repositories: Vec<PathBuf>,
    pub history_repo: Option<PathBuf>,
    pub history_status: Option<GitRepoStatus>,
    pub branches: Vec<String>,
    pub diff: Option<FileDiff>,
    pub diff_notes: Notes,
    pub active_note: Option<((usize, usize), String)>,
    pub note_agent: Option<String>,
    pub error: Option<GitError>,
    pub message: String,
    pub message_editor: iced::widget::text_editor::Content,
    pub amend: bool,
    pub amend_hash: Option<String>,
    pub composer_height: f32,
    pub tree_view: bool,
    pub expanded_commit: Option<String>,
    pub commit_files: BTreeMap<String, Vec<(String, String)>>,
    pub dialog: Option<GitDialog>,
    pub busy: bool,
    pub history_open: bool,
    pub branches_open: bool,
    pub committing: bool,
    pub suggesting: bool,
    pub fetching_pr: bool,
    pub pr: Option<crate::git_pr::PrFeedback>,
    pub pr_revision: u64,
    pub pr_agent: Option<String>,
    pub pr_notice: Option<&'static str>,
    pub renames: BTreeMap<String, String>,
    generation: u64,
    last_started_at: Option<Instant>,
    refresh_failed: bool,
    notes_directory: Option<PathBuf>,
    note_file: Option<NoteFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitDialog {
    Discard(Vec<String>),
    CommitFile {
        path: String,
        staged: bool,
        message: String,
    },
    Worktree {
        fork: bool,
        name: String,
        advanced: bool,
        output: Option<(bool, String)>,
    },
}
impl GitState {
    pub fn valid_commit_subject(message: &str) -> bool {
        !message.trim().is_empty() && Self::commit_subject_error(message).is_none()
    }

    pub fn commit_subject_error(message: &str) -> Option<&'static str> {
        let mut lines = message.split('\n');
        let subject = lines.next().unwrap_or_default().trim();
        if message.is_empty() {
            return None;
        }
        if subject.is_empty() {
            return Some(crate::labels::GIT_COMMIT_SUBJECT_EMPTY);
        }
        if subject.chars().count() < 3 {
            return Some(crate::labels::GIT_COMMIT_SUBJECT_SHORT);
        }
        if subject.chars().count() > 72 {
            return Some(crate::labels::GIT_COMMIT_SUBJECT_LONG);
        }
        if subject.ends_with('.') {
            return Some(crate::labels::GIT_COMMIT_SUBJECT_PERIOD);
        }
        if subject.chars().any(char::is_control) {
            return Some(crate::labels::GIT_COMMIT_SUBJECT_CONTROL);
        }
        if lines.next().is_some_and(|line| !line.trim().is_empty()) {
            return Some(crate::labels::GIT_COMMIT_SUBJECT_SECOND_LINE);
        }
        None
    }

    pub fn discard_dialog_title(&self, paths: &[String]) -> &'static str {
        let new_count = self.status.as_ref().map_or(0, |status| {
            paths
                .iter()
                .filter(|path| {
                    status.unstaged.get(*path) == Some(&gsh_git::GitFileStatus::Untracked)
                })
                .count()
        });
        if paths.len() > 1 && new_count == paths.len() {
            "Excluir todos os arquivos novos?"
        } else if paths.len() == 1 && new_count == 1 {
            "Excluir arquivo novo?"
        } else {
            "Descartar alterações?"
        }
    }

    pub fn set_message(&mut self, message: String) {
        self.message_editor = iced::widget::text_editor::Content::with_text(&message);
        self.message = message;
    }

    pub fn edit_message(&mut self, action: iced::widget::text_editor::Action) {
        self.message_editor.perform(action);
        self.message = self.message_editor.text();
    }

    pub fn cancel_suggestion(&mut self) {
        if self.suggesting {
            self.generation = self.generation.wrapping_add(1);
            self.busy = false;
            self.suggesting = false;
        }
    }
    pub fn enable_note_storage(&mut self, directory: Option<PathBuf>) {
        self.notes_directory = directory;
    }

    pub fn start_note(&mut self, hunk: usize, line: usize) {
        if !self
            .diff
            .as_ref()
            .and_then(|diff| diff.hunks.get(hunk))
            .and_then(|hunk| hunk.lines.get(line))
            .is_some_and(|line| line.kind != gsh_git::DiffLineKind::Context)
        {
            return;
        }
        let draft = self
            .diff_notes
            .get(&(hunk, line))
            .cloned()
            .unwrap_or_default();
        self.active_note = Some(((hunk, line), draft));
    }

    pub fn update_note_draft(&mut self, text: String) {
        if let Some((_, draft)) = &mut self.active_note {
            *draft = text;
        }
    }

    pub fn save_note(&mut self) -> bool {
        if let Some((key, draft)) = &self.active_note {
            let mut notes = self.diff_notes.clone();
            let trimmed = draft.trim();
            if trimmed.is_empty() {
                notes.remove(key);
            } else {
                notes.insert(*key, trimmed.to_owned());
            }
            if !self.store_notes(notes) {
                return false;
            }
            self.active_note = None;
        }
        true
    }

    pub fn cancel_note(&mut self) {
        self.active_note = None;
    }

    pub fn remove_note(&mut self, hunk: usize, line: usize) {
        let mut notes = self.diff_notes.clone();
        notes.remove(&(hunk, line));
        if self.store_notes(notes)
            && self
                .active_note
                .as_ref()
                .is_some_and(|(key, _)| *key == (hunk, line))
        {
            self.active_note = None;
        }
    }

    pub fn close_diff(&mut self) {
        self.diff = None;
        self.note_file = None;
        self.diff_notes.clear();
        self.active_note = None;
    }

    pub fn store_notes(&mut self, notes: Notes) -> bool {
        let result = match (&self.note_file, &self.notes_directory) {
            (Some(file), _) => file.save(&self.diff_notes, &notes),
            (None, Some(_)) => Err(std::io::Error::other(
                "armazenamento das notas indisponível",
            )),
            (None, None) => Ok(()),
        };
        if let Err(error) = result {
            self.error = Some(GitError::Io {
                detail: format!("Falha ao salvar notas do diff: {error}"),
            });
            return false;
        }
        self.diff_notes = notes;
        self.error = None;
        true
    }

    fn show_diff(&mut self, root: &Path, diff: FileDiff) -> Result<(), GitError> {
        if self.root.as_deref() == Some(root) && self.diff.as_ref() == Some(&diff) {
            return Ok(());
        }
        self.close_diff();
        self.diff = Some(diff);
        let result = (|| -> std::io::Result<()> {
            if let (Some(directory), Some(diff)) = (&self.notes_directory, &self.diff) {
                let file = NoteFile::new(directory, root, diff)?;
                self.diff_notes = file.load()?;
                self.note_file = Some(file);
            }
            Ok(())
        })();
        result.map_err(|error| GitError::Io {
            detail: format!("Falha ao carregar notas do diff: {error}"),
        })
    }

    pub fn set_repo(&mut self, repo: Option<PathBuf>) {
        let generation = self.generation.wrapping_add(1);
        *self = Self {
            repo,
            generation,
            last_started_at: Some(Instant::now()),
            notes_directory: self.notes_directory.take(),
            ..Self::default()
        };
    }
    pub fn can_commit(&self) -> bool {
        !self.busy
            && !self.message.trim().is_empty()
            && self.status.as_ref().is_some_and(|s| !s.staged.is_empty())
    }
    pub fn current_generation(&self) -> u64 {
        self.generation
    }
    pub fn can_suggest_commit(&self) -> bool {
        !self.busy
            && self
                .status
                .as_ref()
                .is_some_and(|status| !status.staged.is_empty())
    }
    pub fn can_switch_branch(&self) -> bool {
        !self.busy && self.status.as_ref().is_some_and(GitRepoStatus::is_clean)
    }
    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    pub(crate) fn refresh_due(&self) -> Option<Instant> {
        if self.repo.is_none() || self.busy {
            return None;
        }
        let started = self.last_started_at?;
        if self.status.is_none() && self.error.is_none() && !self.refresh_failed {
            return Some(started);
        }
        Some(started + REFRESH_INTERVAL)
    }
    pub fn begin(&mut self, action: &Action) -> Option<(PathBuf, u64)> {
        if self.busy {
            return None;
        }
        let repo = self.repo.clone()?;
        self.busy = true;
        self.committing = matches!(action, Action::Commit(_) | Action::Amend(_));
        self.suggesting = matches!(action, Action::SuggestCommit(_));
        self.fetching_pr = matches!(action, Action::FetchPr);
        if self.fetching_pr {
            self.pr = None;
            self.pr_notice = None;
        }
        self.last_started_at = Some(Instant::now());
        self.generation = self.generation.wrapping_add(1);
        Some((repo, self.generation))
    }
    pub fn start(&mut self, action: Action) -> Task<ResultMsg> {
        let Some((repo, generation)) = self.begin(&action) else {
            return Task::none();
        };
        let old = match &action {
            Action::Unstage(path) | Action::Diff(path, true) => self.renames.get(path).cloned(),
            _ => None,
        };
        let conflict = match &action {
            Action::Diff(path, _) => self
                .status
                .as_ref()
                .is_some_and(|s| s.files.get(path) == Some(&gsh_git::GitFileStatus::Conflict)),
            _ => false,
        };
        let selected = if matches!(action, Action::Refresh) {
            self.diff.as_ref().map(|d| (d.path.clone(), d.staged))
        } else {
            None
        };
        Task::perform(
            async move {
                let task_repo = repo.clone();
                let task_action = action.clone();
                let result = tokio::task::spawn_blocking(move || {
                    actions::run(&task_repo, task_action, old, conflict, selected)
                })
                .await
                .unwrap_or_else(|error| {
                    Err(GitError::Io {
                        detail: error.to_string(),
                    })
                });
                ResultMsg {
                    repo,
                    generation,
                    result,
                    action,
                }
            },
            |result| result,
        )
    }
    pub fn finish(&mut self, msg: ResultMsg) -> bool {
        if self.repo.as_ref() != Some(&msg.repo) || self.generation != msg.generation {
            return false;
        }
        self.busy = false;
        self.committing = false;
        self.suggesting = false;
        self.fetching_pr = false;
        match msg.result {
            Ok(Value::Snapshot {
                root,
                status,
                history,
                history_repositories,
                renames,
                selected_diff,
                branches,
            }) => {
                self.refresh_failed = false;
                if self.diff.is_some() {
                    match selected_diff {
                        Some(Ok(diff)) => {
                            // O diff continua disponível se a leitura das notas falhar.
                            let _ = self.show_diff(&root, diff);
                        }
                        Some(Err(_)) | None => self.close_diff(),
                    }
                }
                self.history_repo = Some(root.clone());
                self.history_status = Some((*status).clone());
                self.root = Some(root);
                self.history_repositories = history_repositories;
                if self
                    .pr
                    .as_ref()
                    .is_some_and(|pr| pr.branch != status.branch)
                {
                    self.pr = None;
                    self.pr_notice = None;
                }
                self.status = Some(*status);
                self.renames = renames;
                self.branches = branches;
                self.history = history.unwrap_or_default();
            }
            Ok(Value::Diff { root, diff }) => {
                self.error = self.show_diff(&root, diff).err();
                self.root = Some(root);
            }
            Ok(Value::CommitMessage(message)) => {
                self.set_message(message);
                self.error = None;
                return false;
            }
            Ok(Value::History {
                root,
                status,
                history,
            }) => {
                self.history_repo = Some(root);
                self.history_status = status.ok();
                match history {
                    Ok(history) => {
                        self.history = history;
                        self.error = None;
                    }
                    Err(error) => {
                        self.history.clear();
                        self.error = Some(error);
                    }
                }
                return false;
            }
            Ok(Value::CommitFiles(files)) => {
                if let Action::CommitFilesList(hash) = &msg.action {
                    self.commit_files.insert(hash.clone(), files);
                }
                return false;
            }
            Ok(Value::Process { output, success }) => {
                if let Some(GitDialog::Worktree {
                    fork,
                    name,
                    advanced,
                    ..
                }) = self.dialog.take()
                {
                    self.dialog = Some(GitDialog::Worktree {
                        fork,
                        name,
                        advanced,
                        output: Some((success, output)),
                    });
                }
                return false;
            }
            Ok(Value::Pr(pr)) => {
                self.pr = Some(*pr);
                self.pr_revision = msg.generation;
                self.error = None;
            }
            Ok(Value::PrLog(index, log)) => {
                if let Some(check) = self.pr.as_mut().and_then(|pr| pr.checks.get_mut(index)) {
                    check.log = Some(log);
                }
                self.error = None;
            }
            Ok(Value::Mutated) => {
                if matches!(msg.action, Action::Commit(_) | Action::Amend(_)) {
                    self.set_message(String::new());
                    self.amend = false;
                    self.amend_hash = None;
                }
                if matches!(msg.action, Action::CommitFiles { .. }) {
                    self.dialog = None;
                }
                if matches!(msg.action, Action::SwitchBranch(_)) {
                    self.pr = None;
                    self.pr_notice = None;
                }
                self.error = None;
                return true;
            }
            Err(_) if matches!(msg.action, Action::Refresh) => {
                self.refresh_failed = true;
                self.root = None;
                self.status = None;
                self.history.clear();
                self.history_repositories.clear();
                self.history_repo = None;
                self.history_status = None;
                self.renames.clear();
                self.branches.clear();
                self.pr = None;
                self.pr_notice = None;
                self.close_diff();
            }
            Err(error) => {
                if matches!(msg.action, Action::Diff(..)) {
                    self.close_diff();
                }
                self.error = Some(error);
            }
        }
        false
    }
}
#[cfg(test)]
#[path = "git_state_tests.rs"]
mod tests;
