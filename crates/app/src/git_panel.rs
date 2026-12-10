//! Composição do painel de controle de versão.
use crate::{git_state::GitState, panel_widgets};
use iced::widget::column;
use iced::{Element, Fill};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTarget {
    pub id: String,
    pub label: String,
}

impl fmt::Display for AgentTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.label, self.id)
    }
}
#[derive(Debug, Clone)]
pub enum GitMsg {
    Refresh,
    DismissError,
    Changes,
    History,
    SelectHistoryRepo(String),
    Branches,
    Message(String),
    MessageAction(iced::widget::text_editor::Action),
    ToggleAmend(bool),
    SelectAmend(String),
    Commit,
    SuggestCommit,
    CancelSuggestion,
    Stage(String),
    Unstage(String),
    StageAll,
    UnstageAll,
    RequestDiscard(Vec<String>),
    ConfirmDiscard,
    CancelDialog,
    ToggleTreeView,
    ResizeComposer(f32),
    ExpandCommit(String),
    OpenRevisionDiff(String, String),
    CommitFile(String, bool),
    CommitFileMessage(String),
    ConfirmCommitFile,
    OpenWorktree(bool),
    WorktreeName(String),
    ToggleWorktreeAdvanced,
    CreateWorktree,
    CloseProcessDialog,
    Diff(String, bool),
    SwitchBranch(String),
    CloseDiff,
    StartNote(usize, usize),
    NoteInput(String),
    SaveNote,
    CancelNote,
    RemoveNote(usize, usize),
    SelectNoteAgent(String),
    SendNotesToAgent(String),
    RefreshPr,
    LoadPrLog(u64, usize),
    OpenPrUrl(u64, Option<crate::git_pr::PrItem>),
    SelectPrAgent(String),
    SendPrFeedback(u64, crate::git_pr::PrItem, String),
}

pub fn view(state: &GitState, agents: Vec<AgentTarget>) -> Element<'_, GitMsg> {
    let mut content =
        column![crate::git_header::view(state), panel_widgets::hairline_h()].height(Fill);
    let body = if state.branches_open {
        crate::git_branch_view::view(state)
    } else if state.history_open {
        crate::git_history_view::view(state)
    } else {
        crate::git_changes_view::view(state, agents)
    };
    content = content.push(body);
    content.into()
}
