//! Viewer read-only de arquivo de texto (`file_viewer.dart` e
//! `file_reader_impl.dart` do app Flutter).
//!
//! Carrega arquivos UTF-8 até [`MAX_VIEWER_BYTES`] (2 MiB) com numeração de
//! linha à esquerda em `JetBrains Mono` (`TEXT2`) e corpo em `PANEL`.
//! Acima do limite, binários (bytes nulos ou UTF-8 inválido) e falhas de I/O
//! viram estados tipados sem carregar nem causar `panic`.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::file_viewer_assets as assets;
use crate::labels;

#[derive(Debug, Clone)]
pub enum FileViewerMsg {
    OpenMedia(PathBuf),
    ToggleAudio(PathBuf),
    SeekAudio(PathBuf, u64),
    SetAudioVolume(PathBuf, u8),
    OpenLink(String),
    ToggleSource(PathBuf),
    OpenPath(PathBuf),
    MoveKanbanCard(PathBuf, usize, usize),
    BeginKanbanDrag(PathBuf, usize),
    MoveKanbanDrag(PathBuf, iced::Point),
    DropKanbanCard(PathBuf, usize, usize),
    CancelKanbanDrag(PathBuf),
    SetKanbanCardDraft(PathBuf, usize, String),
    SubmitKanbanCard(PathBuf, usize),
    SetKanbanColumnDraft(PathBuf, String),
    SubmitKanbanColumn(PathBuf),
    SetKanbanColumnNameDraft(PathBuf, usize, String),
    SubmitKanbanColumnRename(PathBuf, usize),
    DeleteKanbanColumn(PathBuf, usize, bool),
    SetKanbanDependencyDraft(PathBuf, usize, String),
    SubmitKanbanDependencies(PathBuf, usize),
    SetKanbanCardTitleDraft(PathBuf, usize, String),
    SubmitKanbanCardTitle(PathBuf, usize),
    SetKanbanCommentDraft(PathBuf, usize, String),
    SubmitKanbanComment(PathBuf, usize),
    SetKanbanCommentEdit(PathBuf, usize, usize, String),
    SaveKanbanCommentEdit(PathBuf, usize, usize),
    DeleteKanbanComment(PathBuf, usize, usize),
    ToggleKanbanLabel(PathBuf, usize, String),
    SetKanbanLabelDraft(PathBuf, String),
    SubmitKanbanLabel(PathBuf),
    CycleKanbanLabelColor(PathBuf, String),
    DeleteKanbanLabel(PathBuf, String),
    SetKanbanListView(PathBuf, bool),
    EditNotebook(PathBuf, PathBuf, iced::widget::text_editor::Action),
    FormatNotebook(PathBuf, PathBuf, String),
    SelectNotebookNote(PathBuf, PathBuf),
    AddNotebookNote(PathBuf),
    SetNotebookQuery(PathBuf, String),
    SetNotebookSort(PathBuf, crate::notebook_viewers::NotebookSort),
    SetNotebookTitleDraft(PathBuf, String),
    SubmitNotebookTitle(PathBuf, PathBuf),
    SetNotebookTagsDraft(PathBuf, String),
    SubmitNotebookTags(PathBuf, PathBuf),
    SetNotebookTagFilter(PathBuf, Option<String>),
    ToggleNotebookTagGroup(PathBuf, String),
    ToggleNotebookSidebar(PathBuf),
    ReloadNotebook(PathBuf),
    DeleteNotebookNote(PathBuf, PathBuf),
    NotebookShortcut(PathBuf, String),
    NotebookPickImage(PathBuf, PathBuf),
    NotebookImagePicked(PathBuf, PathBuf, Option<PathBuf>),
    SetKanbanFilter(PathBuf, String),
    OpenPanelInBrowser(PathBuf),
}

/// Limite máximo de tamanho para abertura no viewer de texto (2 MiB, igual a
/// `_maxTextBytes` em `file_reader_impl.dart`).
pub const MAX_VIEWER_BYTES: u64 = 2 * 1024 * 1024;
const LARGE_PREVIEW_BYTES: u64 = 64 * 1024;

/// Motivo tipado pelo qual um arquivo foi classificado como binário.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryKind {
    /// Contém ao menos um byte nulo (`0x00`).
    NullBytes,
    /// Sequência de bytes não é UTF-8 válido.
    InvalidUtf8,
}

impl BinaryKind {
    pub fn ui_message(self) -> &'static str {
        match self {
            Self::NullBytes => labels::VIEWER_BINARY_NULL_BYTES,
            Self::InvalidUtf8 => labels::VIEWER_BINARY_INVALID_UTF8,
        }
    }
}

/// Erro tipado ao ler um arquivo para o viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewerReadError {
    NotFound,
    PermissionDenied,
    NotRegularFile,
    Io(String),
}

impl ViewerReadError {
    pub fn from_io(err: &io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::Io(err.to_string()),
        }
    }

    pub fn ui_message(&self) -> String {
        match self {
            Self::NotFound => labels::VIEWER_ERR_NOT_FOUND.to_string(),
            Self::PermissionDenied => labels::VIEWER_ERR_PERMISSION.to_string(),
            Self::NotRegularFile => labels::VIEWER_ERR_NOT_FILE.to_string(),
            Self::Io(detail) => format!("{}{detail}", labels::VIEWER_ERR_IO_PREFIX),
        }
    }
}

/// Documento de texto UTF-8 preparado para exibição com gutter de linhas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDocument {
    path: PathBuf,
    lines: Vec<String>,
    gutter_text: String,
    body_text: String,
    source: String,
    encoding: crate::editor_state::TextEncoding,
}

impl TextDocument {
    /// Constrói o documento numerando as linhas a partir de 1.
    pub fn from_text(path: PathBuf, content: &str) -> Self {
        Self::from_owned_text(path, content.to_owned())
    }
    pub fn from_owned_text(path: PathBuf, content: String) -> Self {
        Self::from_encoded_text(path, content, crate::editor_state::TextEncoding::Utf8)
    }
    pub fn from_encoded_text(
        path: PathBuf,
        content: String,
        encoding: crate::editor_state::TextEncoding,
    ) -> Self {
        let mut lines: Vec<String> = content.lines().map(ToOwned::to_owned).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        let digits = lines.len().to_string().len().max(2);
        let gutter_text = (1..=lines.len())
            .map(|n| format!("{n:>digits$}"))
            .collect::<Vec<_>>()
            .join("\n");
        let body_text = lines.join("\n");
        Self {
            path,
            lines,
            gutter_text,
            body_text,
            source: content,
            encoding,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn gutter_text(&self) -> &str {
        &self.gutter_text
    }

    pub fn body_text(&self) -> &str {
        &self.body_text
    }

    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn into_source(self) -> String {
        self.source
    }
    pub fn into_parts(self) -> (String, crate::editor_state::TextEncoding) {
        (self.source, self.encoding)
    }
}

/// Estado tipado do viewer de arquivo.
#[derive(Debug)]
pub enum FileViewerState {
    Loaded(TextDocument),
    Markdown(TextDocument, iced::widget::markdown::Content),
    Svg(PathBuf, String, iced::widget::svg::Handle),
    Image(PathBuf, iced::widget::image::Handle),
    Media(PathBuf),
    Kanban(PathBuf, crate::document_viewers::KanbanDocument),
    Notebook(crate::notebook_viewers::NotebookDocument),
    Panel(PathBuf, crate::panel_viewers::PanelDocument),
    TooLarge {
        path: PathBuf,
        size_bytes: u64,
        max_bytes: u64,
    },
    LargePreview {
        size_bytes: u64,
        max_bytes: u64,
        document: TextDocument,
    },
    Binary(PathBuf, BinaryKind),
    Error(PathBuf, ViewerReadError),
}

impl FileViewerState {
    /// Carrega `path` aplicando o limite padrão [`MAX_VIEWER_BYTES`].
    pub fn load(path: &Path) -> Self {
        Self::load_with_limit(path, MAX_VIEWER_BYTES)
    }

    /// Carrega `path` verificando metadados antes de ler os bytes.
    pub fn load_with_limit(path: &Path, max_bytes: u64) -> Self {
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) => return Self::Error(path.to_path_buf(), ViewerReadError::from_io(&e)),
        };
        if meta.is_dir() && crate::notebook_viewers::is_notebook_directory(path) {
            let mut notes = Vec::new();
            let entries = match fs::read_dir(path) {
                Ok(entries) => entries,
                Err(error) => {
                    return Self::Error(path.to_path_buf(), ViewerReadError::from_io(&error))
                }
            };
            for entry in entries.flatten() {
                let note_path = entry.path();
                if !note_path.is_file()
                    || !note_path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    continue;
                }
                if fs::metadata(&note_path).is_ok_and(|metadata| metadata.len() > MAX_VIEWER_BYTES)
                {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&note_path) else {
                    continue;
                };
                notes.push(crate::notebook_viewers::NotebookNote::parse(
                    note_path, &raw,
                ));
            }
            notes.sort_by(|left, right| {
                match (
                    left.updated.as_ref().or(left.created.as_ref()),
                    right.updated.as_ref().or(right.created.as_ref()),
                ) {
                    (Some(left), Some(right)) => right.cmp(left),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => left.title.to_lowercase().cmp(&right.title.to_lowercase()),
                }
            });
            return Self::Notebook(crate::notebook_viewers::NotebookDocument::from_notes(
                path.to_path_buf(),
                notes,
            ));
        }
        if !meta.is_file() {
            return Self::Error(path.to_path_buf(), ViewerReadError::NotRegularFile);
        }
        if assets::is_media(path) {
            return Self::Media(path.to_path_buf());
        }
        if meta.len() > max_bytes {
            return Self::large_preview(path, meta.len(), max_bytes);
        }

        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) => return Self::Error(path.to_path_buf(), ViewerReadError::from_io(&e)),
        };
        let mut bytes = Vec::new();
        if let Err(e) = file
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
        {
            return Self::Error(path.to_path_buf(), ViewerReadError::from_io(&e));
        }
        let read_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if read_len > max_bytes {
            return Self::large_preview(path, read_len, max_bytes);
        }

        if assets::is_image(path) {
            return match assets::preview_image(bytes) {
                Ok(png) => Self::Image(
                    path.to_path_buf(),
                    iced::widget::image::Handle::from_bytes(png),
                ),
                Err(error) => Self::Error(path.to_path_buf(), ViewerReadError::Io(error)),
            };
        }
        let (content, encoding) = assets::decode_text(bytes);
        match content {
            content
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("kanban")) =>
            {
                let document = crate::document_viewers::KanbanDocument::parse(&content);
                if document.columns.is_empty() {
                    let body = assets::split_frontmatter(&content)
                        .map_or_else(|| content.clone(), |frontmatter| frontmatter.body);
                    Self::Markdown(
                        TextDocument::from_encoded_text(path.to_path_buf(), content, encoding),
                        iced::widget::markdown::Content::parse(&body),
                    )
                } else {
                    Self::Kanban(path.to_path_buf(), document)
                }
            }
            content
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("panel")) =>
            {
                Self::Panel(
                    path.to_path_buf(),
                    crate::panel_viewers::PanelDocument::parse(&content),
                )
            }
            content if assets::is_svg(path) => {
                let handle = iced::widget::svg::Handle::from_memory(content.as_bytes().to_vec());
                Self::Svg(path.to_path_buf(), content, handle)
            }
            content if assets::is_markdown(path) => {
                let body = assets::split_frontmatter(&content)
                    .map_or_else(|| content.clone(), |frontmatter| frontmatter.body);
                let markdown = iced::widget::markdown::Content::parse(&body);
                Self::Markdown(
                    TextDocument::from_encoded_text(path.to_path_buf(), content, encoding),
                    markdown,
                )
            }
            content => Self::Loaded(TextDocument::from_encoded_text(
                path.to_path_buf(),
                content,
                encoding,
            )),
        }
    }

    fn large_preview(path: &Path, size_bytes: u64, max_bytes: u64) -> Self {
        let fallback = Self::TooLarge {
            path: path.to_path_buf(),
            size_bytes,
            max_bytes,
        };
        let Ok(file) = fs::File::open(path) else {
            return fallback;
        };
        let mut bytes = Vec::new();
        if file
            .take(max_bytes.min(LARGE_PREVIEW_BYTES))
            .read_to_end(&mut bytes)
            .is_err()
        {
            return fallback;
        }
        if bytes.contains(&0) {
            return Self::Binary(path.to_path_buf(), BinaryKind::NullBytes);
        }
        let content = match std::str::from_utf8(&bytes) {
            Ok(content) => content,
            Err(error) if error.error_len().is_none() => {
                match std::str::from_utf8(bytes.get(..error.valid_up_to()).unwrap_or_default()) {
                    Ok(content) => content,
                    Err(_) => return fallback,
                }
            }
            Err(_) => return Self::Binary(path.to_path_buf(), BinaryKind::InvalidUtf8),
        };
        Self::LargePreview {
            size_bytes,
            max_bytes,
            document: TextDocument::from_text(path.to_path_buf(), content),
        }
    }

    pub fn ui_notice(&self) -> Option<String> {
        match self {
            Self::Loaded(_)
            | Self::Markdown(..)
            | Self::Svg(..)
            | Self::Image(..)
            | Self::Media(_)
            | Self::Kanban(..)
            | Self::Notebook(..)
            | Self::Panel(..) => None,
            Self::TooLarge {
                size_bytes,
                max_bytes,
                ..
            }
            | Self::LargePreview {
                size_bytes,
                max_bytes,
                ..
            } => Some(labels::format_viewer_too_large(*size_bytes, *max_bytes)),
            Self::Binary(_, kind) => Some(kind.ui_message().to_string()),
            Self::Error(_, err) => Some(err.ui_message()),
        }
    }
}

#[cfg(test)]
#[path = "file_viewer_tests.rs"]
mod tests;
