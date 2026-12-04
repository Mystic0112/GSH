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
    OpenLink(String),
    ToggleSource(PathBuf),
    OpenPath(PathBuf),
    MoveKanbanCard(PathBuf, usize, usize),
    SetKanbanCardDraft(PathBuf, usize, String),
    SubmitKanbanCard(PathBuf, usize),
    SetKanbanColumnDraft(PathBuf, String),
    SubmitKanbanColumn(PathBuf),
    SetKanbanListView(PathBuf, bool),
    EditNotebook(PathBuf, PathBuf, iced::widget::text_editor::Action),
    FormatNotebook(PathBuf, PathBuf, String),
    SelectNotebookNote(PathBuf, PathBuf),
    AddNotebookNote(PathBuf),
    SetNotebookQuery(PathBuf, String),
    SetKanbanFilter(PathBuf, String),
    OpenPanelInBrowser(PathBuf),
    Ignore,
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
    Svg(PathBuf, String),
    Image(PathBuf, Vec<u8>),
    Media(PathBuf),
    Kanban(PathBuf, crate::document_viewers::KanbanDocument),
    Notebook(crate::document_viewers::NotebookDocument),
    Panel(PathBuf, crate::document_viewers::PanelDocument),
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
        if meta.is_dir() && crate::document_viewers::is_notebook_directory(path) {
            let mut notes = Vec::new();
            let entries = match fs::read_dir(path) {
                Ok(entries) => entries,
                Err(error) => return Self::Error(path.to_path_buf(), ViewerReadError::from_io(&error)),
            };
            for entry in entries.flatten() {
                let note_path = entry.path();
                if !note_path.is_file() || !note_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md")) { continue; }
                if fs::metadata(&note_path).is_ok_and(|metadata| metadata.len() > MAX_VIEWER_BYTES) { continue; }
                let Ok(raw) = fs::read_to_string(&note_path) else { continue; };
                notes.push(crate::document_viewers::NotebookNote::parse(note_path, &raw));
            }
            notes.sort_by(|left, right| {
                match (left.updated.as_ref().or(left.created.as_ref()), right.updated.as_ref().or(right.created.as_ref())) {
                    (Some(left), Some(right)) => right.cmp(left),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => left.title.to_lowercase().cmp(&right.title.to_lowercase()),
                }
            });
            return Self::Notebook(crate::document_viewers::NotebookDocument::from_notes(path.to_path_buf(), notes));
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
                Ok(png) => Self::Image(path.to_path_buf(), png),
                Err(error) => Self::Error(path.to_path_buf(), ViewerReadError::Io(error)),
            };
        }
        let (content, encoding) = assets::decode_text(bytes);
        match content {
            content if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("kanban")) => {
                let document = crate::document_viewers::KanbanDocument::parse(&content);
                if document.columns.is_empty() {
                    let body = assets::split_frontmatter(&content).map_or_else(|| content.clone(), |frontmatter| frontmatter.body);
                    Self::Markdown(TextDocument::from_encoded_text(path.to_path_buf(), content, encoding), iced::widget::markdown::Content::parse(&body))
                } else {
                    Self::Kanban(path.to_path_buf(), document)
                }
            }
            content if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("panel")) => {
                Self::Panel(path.to_path_buf(), crate::document_viewers::PanelDocument::parse(&content))
            }
            content if assets::is_svg(path) => Self::Svg(path.to_path_buf(), content),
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
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempFile {
        dir: PathBuf,
    }

    impl TempFile {
        fn new() -> Self {
            let id = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("gsh-viewer-test-{}-{}", std::process::id(), id));
            fs::create_dir_all(&dir).expect("create temp viewer dir");
            Self { dir }
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let p = self.dir.join(name);
            fs::write(&p, bytes).expect("write test file");
            p
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn carrega_texto_utf8_e_gera_numeros_de_linha_alinhados() {
        let tmp = TempFile::new();
        let path = tmp.write("hello.rs", b"fn main() {\n    println!(\"oi\");\n}\n");

        let state = FileViewerState::load(&path);
        let FileViewerState::Loaded(doc) = state else {
            panic!("esperava FileViewerState::Loaded");
        };
        assert_eq!(doc.line_count(), 3);
        assert_eq!(doc.lines(), &["fn main() {", "    println!(\"oi\");", "}"]);
        assert_eq!(doc.gutter_text(), " 1\n 2\n 3");
    }

    #[test]
    fn markdown_com_frontmatter_abre_como_viewer_de_renderizado() {
        let tmp = TempFile::new();
        let path = tmp.write("README.md", b"---\ntitle: Teste\n---\n# Conteudo\n");
        let FileViewerState::Markdown(doc, _) = FileViewerState::load(&path) else {
            panic!("esperava viewer Markdown");
        };
        assert_eq!(doc.source(), "---\ntitle: Teste\n---\n# Conteudo\n");
        assert_eq!(
            assets::split_frontmatter(doc.source())
                .map(|frontmatter| frontmatter.body)
                .as_deref(),
            Some("# Conteudo\n")
        );
    }

    #[test]
    fn roteia_kanban_panel_e_pasta_notebook_para_viewers_proprios() {
        let tmp = TempFile::new();
        let kanban = tmp.write("board.kanban", b"## Backlog\n- [ ] Card\n");
        assert!(matches!(FileViewerState::load(&kanban), FileViewerState::Kanban(_, _)));
        let markdown = tmp.write("notes.kanban", b"# Plain markdown\n");
        assert!(matches!(FileViewerState::load(&markdown), FileViewerState::Markdown(_, _)));
        let panel = tmp.write("status.panel", b"---\ntitle: Status\n---\n<h1>OK</h1>");
        assert!(matches!(FileViewerState::load(&panel), FileViewerState::Panel(_, _)));
        let notebook = tmp.dir.join("notes.notebook");
        fs::create_dir_all(&notebook).expect("create notebook folder");
        fs::write(notebook.join("one.md"), b"---\ntitle: Nota\n---\nTexto").expect("write note");
        assert!(matches!(FileViewerState::load(&notebook), FileViewerState::Notebook(_)));
    }

    #[test]
    fn arquivo_acima_do_limite_retorna_aviso_tipado_sem_carregar() {
        let tmp = TempFile::new();
        let path = tmp.write("big.log", &[b'a'; 128]);

        let state = FileViewerState::load_with_limit(&path, 64);
        assert!(matches!(
            state,
            FileViewerState::LargePreview {
                size_bytes: 128,
                max_bytes: 64,
                ..
            }
        ));
        assert!(state
            .ui_notice()
            .unwrap()
            .starts_with(labels::VIEWER_TOO_LARGE_PREFIX));
    }

    #[test]
    fn decodifica_arquivo_latin1_e_preserva_o_encoding_ao_salvar() {
        let tmp = TempFile::new();
        let null_file = tmp.write("bin.dat", b"abc\0def");
        assert!(matches!(
            FileViewerState::load(&null_file),
            FileViewerState::Loaded(_)
        ));

        let bad_utf8 = tmp.write("latin.bin", &[0xFF, 0xFE, 0xFD]);
        let FileViewerState::Loaded(document) = FileViewerState::load(&bad_utf8) else {
            panic!("Latin-1 should load as text");
        };
        assert_eq!(document.source(), "ÿþý");
        let (source, encoding) = document.into_parts();
        let mut editor =
            crate::editor_state::EditorState::with_encoding(bad_utf8.clone(), source, encoding);
        editor.replace_text("café").unwrap();
        editor.save();
        assert_eq!(
            std::fs::read(&bad_utf8).unwrap(),
            vec![b'c', b'a', b'f', 0xe9]
        );
    }

    #[test]
    fn erro_de_leitura_retorna_estado_tipado_sem_panic() {
        let missing = std::env::temp_dir().join("gsh-viewer-arquivo-inexistente-999999.txt");
        let state = FileViewerState::load(&missing);
        assert!(matches!(
            state,
            FileViewerState::Error(_, ViewerReadError::NotFound)
        ));
        assert_eq!(
            state.ui_notice().as_deref(),
            Some(labels::VIEWER_ERR_NOT_FOUND)
        );
    }
}
