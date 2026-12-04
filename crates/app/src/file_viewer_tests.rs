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
