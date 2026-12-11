//! Pane de terminal do GSH (`gsh-app`): conecta [`TermSession`] ao canvas do
//! `iced`, teclado (`keyboard::listen`), área de transferência
//! (`Ctrl+Shift+C`/`Ctrl+Shift+V`), mouse (scrollback e seleção) e resize.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gsh_term::{Cell, Cursor, GridPos, ShellCommand, TermSession, TermSnapshot};
use iced::widget::{button, canvas, column, container, mouse_area, row, stack, text, Space};
use iced::{
    clipboard, keyboard, Background, Border, Element, Fill, Length, Subscription, Task, Theme,
};

use crate::labels;
use crate::settings::claude::profiles;
use crate::terminal_canvas::TerminalCanvasProgram;
pub use crate::terminal_grid::{
    exceeds_drag_threshold, pixel_to_grid, scroll_delta_to_step, should_resize, CellMetrics,
    ScrollStep, SelectionRange, DEFAULT_COLS, DEFAULT_ROWS,
};
pub use crate::terminal_input::{
    classify_key_press, classify_key_press_with_modes, ctrl_char_byte, key_bytes,
    key_bytes_with_modifiers, key_bytes_with_terminal_modes, named_key_bytes, paste_bytes,
    KeyAction,
};
use crate::theme;

/// Intervalo do ticker de sincronização do snapshot (~60 Hz).
pub const TICK_INTERVAL_MS: u64 = 16;

/// Mensagens tratadas pelo [`TerminalPane`].
#[derive(Debug, Clone)]
pub enum TerminalMsg {
    /// Prazo para enviar o Enter pendente de uma mensagem entre agentes.
    Tick,
    /// Evento global de teclado vindo de `iced::keyboard::listen`.
    Keyboard(keyboard::Event),
    /// Redimensionamento do grid em `(cols, rows)` calculado pelas métricas da fonte.
    Resize(u16, u16),
    /// Texto composto pelo IME (acentos por tecla morta): vai ao PTY como digitado.
    Commit(String),
    /// Rolagem do histórico para cima em `N` linhas.
    ScrollUp(usize),
    /// Rolagem do histórico para baixo em `N` linhas.
    ScrollDown(usize),
    /// Início de seleção por arraste entre `anchor` e `focus`.
    StartSelection { anchor: GridPos, focus: GridPos },
    /// Extensão da seleção ativa até `focus`.
    ExtendSelection(GridPos),
    /// Limpeza da seleção ativa (clique simples).
    ClearSelection,
    /// Conteúdo lido da área de transferência após `Ctrl+Shift+V`.
    ClipboardLoaded(Option<String>),
    /// Indica que a leitura de clipboard encontrou imagem.
    ClipboardImageRead(bool),
    /// Bytes de reporte de mouse destinados à TUI ativa.
    MouseReport(Vec<u8>),
    /// Abre o menu compartilhado de link no ponto do botão direito.
    ShowLinkMenu {
        target: crate::terminal_canvas::TerminalLinkTarget,
        position: iced::Point,
    },
    /// Fecha o menu de link.
    DismissLinkMenu,
    /// Abre um link/caminho detectado no buffer.
    OpenTerminalLink(crate::terminal_canvas::TerminalLinkTarget),
    /// Revela a pasta do caminho detectado.
    RevealTerminalPath(std::path::PathBuf),
    /// Copia o link/caminho para a área de transferência.
    CopyTerminalLink(String),
}

/// Estado e controlador de um pane de terminal.
pub struct TerminalPane {
    pane_id: String,
    spawn_env: Vec<(String, String)>,
    session: Option<TermSession>,
    output_wake: Option<crate::ui_wake::Wake>,
    snapshot: TermSnapshot,
    selection: Option<SelectionRange>,
    cache: canvas::Cache,
    metrics: CellMetrics,
    cwd: Option<PathBuf>,
    spawn_error: Option<String>,
    config: gsh_config::Config,
    pending_agent_enters: VecDeque<Instant>,
    modifiers: keyboard::Modifiers,
    link_menu: Option<(crate::terminal_canvas::TerminalLinkTarget, iced::Point)>,
}

impl Default for TerminalPane {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalPane {
    /// Inicia um novo pane de terminal com o shell padrão da plataforma.
    pub fn new() -> Self {
        Self::new_in_dir(None)
    }

    /// Inicia um novo pane de terminal no diretório `cwd` informado (ou no
    /// diretório atual do processo quando `None`).
    pub fn new_in_dir(cwd: Option<&Path>) -> Self {
        Self::spawn_with_dims(
            String::new(),
            cwd,
            Vec::new(),
            DEFAULT_COLS,
            DEFAULT_ROWS,
            gsh_config::Config::default(),
        )
    }

    /// Inicia um novo pane de terminal com `pane_id` estável e variáveis de ambiente
    /// do hook (`GSH_PANE_ID`, `GSH_TAB_ID`, `GSH_STATUS_SOCK`) injetadas no processo filho.
    pub fn new_with_env(
        pane_id: impl Into<String>,
        cwd: Option<&Path>,
        spawn_env: Vec<(String, String)>,
    ) -> Self {
        Self::new_with_config(pane_id, cwd, spawn_env, gsh_config::Config::default())
    }

    pub fn new_with_config(
        pane_id: impl Into<String>,
        cwd: Option<&Path>,
        spawn_env: Vec<(String, String)>,
        config: gsh_config::Config,
    ) -> Self {
        Self::spawn_with_dims(
            pane_id.into(),
            cwd,
            spawn_env,
            DEFAULT_COLS,
            DEFAULT_ROWS,
            config,
        )
    }

    /// Reinicia a sessão de terminal no diretório `cwd` preservando `(cols, rows)`,
    /// `pane_id` e `spawn_env` atuais.
    /// Em modo estático de teste (sem sessão ou erro), mantém o snapshot
    /// e apenas atualiza `cwd`.
    pub fn respawn_in_dir(&mut self, cwd: Option<&Path>) {
        if self.session.as_ref().is_some_and(TermSession::is_remote) {
            return;
        }
        if self.session.is_none() && self.spawn_error.is_none() {
            self.cwd = cwd.map(Path::to_path_buf);
            return;
        }
        let (cols, rows) = self.size();
        let pane_id = self.pane_id.clone();
        let spawn_env = self.spawn_env.clone();
        *self = Self::spawn_with_dims(pane_id, cwd, spawn_env, cols, rows, self.config.clone());
    }

    fn spawn_with_dims(
        pane_id: String,
        cwd: Option<&Path>,
        spawn_env: Vec<(String, String)>,
        cols: u16,
        rows: u16,
        config: gsh_config::Config,
    ) -> Self {
        let mut cmd = ShellCommand::new(
            config
                .terminal
                .shell
                .as_deref()
                .unwrap_or(gsh_term::default_shell()),
        )
        .scrollback_lines(config.terminal.scrollback.clamp(1000, 100_000));
        // No macOS o app aberto pelo Dock herda um PATH mínimo (/usr/bin:/bin...).
        // Como o Terminal.app e o Ghostty, abre o shell de login, que carrega o
        // PATH do usuário (Homebrew, starship, ~/.local/bin).
        #[cfg(target_os = "macos")]
        {
            cmd = cmd.args(["-l"]);
        }
        let scale =
            (config.effective_terminal_size().clamp(8.0, 32.0) as f32) / theme::TERM_FONT_SIZE;
        if let Some(dir) = cwd {
            cmd = cmd.cwd(dir);
        }
        let session = profiles::selected(&config).and_then(|profile| {
            for (key, value) in &spawn_env {
                if profile.is_none()
                    || !gsh_chat::settings::PROFILE_AUTH_ENV.contains(&key.as_str())
                {
                    cmd = cmd.env(key, value);
                }
            }
            if let Some(profile) = profile {
                for key in gsh_chat::settings::PROFILE_AUTH_ENV {
                    cmd = cmd.env_remove(key);
                }
                cmd = cmd.env(profiles::CONFIG_DIR, profile);
            }
            TermSession::spawn(cmd, cols, rows).map_err(|_| labels::TERMINAL_SPAWN_ERROR.to_owned())
        });
        let cwd_owned = cwd.map(Path::to_path_buf);
        match session {
            Ok(session) => {
                let mut pane = Self::with_session(session);
                pane.pane_id = pane_id;
                pane.spawn_env = spawn_env;
                pane.cwd = cwd_owned;
                pane.metrics.cell_width *= scale;
                pane.metrics.cell_height *= scale;
                pane.config = config;
                pane
            }
            Err(error) => Self {
                pane_id,
                spawn_env,
                session: None,
                output_wake: None,
                snapshot: empty_snapshot(cols, rows),
                selection: None,
                cache: canvas::Cache::new(),
                metrics: CellMetrics::default(),
                cwd: cwd_owned,
                spawn_error: Some(error),
                config,
                pending_agent_enters: VecDeque::new(),
                modifiers: keyboard::Modifiers::NONE,
                link_menu: None,
            },
        }
    }

    /// Constrói um [`TerminalPane`] a partir de uma [`TermSession`] já iniciada.
    pub fn with_session(session: TermSession) -> Self {
        let output_wake = crate::ui_wake::Wake::default();
        session.set_output_waker(output_wake.callback());
        let snapshot = session.snapshot();
        Self {
            pane_id: String::new(),
            spawn_env: Vec::new(),
            session: Some(session),
            output_wake: Some(output_wake),
            snapshot,
            selection: None,
            cache: canvas::Cache::new(),
            metrics: CellMetrics::default(),
            cwd: None,
            spawn_error: None,
            config: gsh_config::Config::default(),
            pending_agent_enters: VecDeque::new(),
            modifiers: keyboard::Modifiers::NONE,
            link_menu: None,
        }
    }

    /// Constrói um pane com sessão existente, respeitando a configuração visual atual.
    pub fn with_session_config(session: TermSession, config: gsh_config::Config) -> Self {
        let mut pane = Self::with_session(session);
        pane.config = config;
        let scale =
            (pane.config.effective_terminal_size().clamp(8.0, 32.0) as f32) / theme::TERM_FONT_SIZE;
        pane.metrics.cell_width *= scale;
        pane.metrics.cell_height *= scale;
        pane
    }

    /// Aplica ao terminal aberto as preferências que afetam seu renderer.
    pub fn set_config(&mut self, config: gsh_config::Config) {
        let previous =
            self.config.effective_terminal_size().clamp(8.0, 32.0) as f32 / theme::TERM_FONT_SIZE;
        let next = config.effective_terminal_size().clamp(8.0, 32.0) as f32 / theme::TERM_FONT_SIZE;
        if previous > 0.0 {
            self.metrics.cell_width = self.metrics.cell_width / previous * next;
            self.metrics.cell_height = self.metrics.cell_height / previous * next;
        }
        self.config = config;
        self.cache.clear();
    }

    /// Constrói um [`TerminalPane`] estático a partir de um [`TermSnapshot`] (útil para testes).
    pub fn from_snapshot(snapshot: TermSnapshot) -> Self {
        Self::from_snapshot_in_dir(snapshot, None)
    }

    /// Constrói um [`TerminalPane`] estático associado a `cwd` (útil para testes).
    pub fn from_snapshot_in_dir(snapshot: TermSnapshot, cwd: Option<PathBuf>) -> Self {
        Self {
            pane_id: String::new(),
            spawn_env: Vec::new(),
            session: None,
            output_wake: None,
            snapshot,
            selection: None,
            cache: canvas::Cache::new(),
            metrics: CellMetrics::default(),
            cwd,
            spawn_error: None,
            config: gsh_config::Config::default(),
            pending_agent_enters: VecDeque::new(),
            modifiers: keyboard::Modifiers::NONE,
            link_menu: None,
        }
    }

    /// Define o `pane_id` estável desta aba de terminal.
    pub fn with_pane_id(mut self, pane_id: impl Into<String>) -> Self {
        self.pane_id = pane_id.into();
        self
    }

    /// Define as variáveis de ambiente de hook a injetar em respawns futuros.
    pub fn with_spawn_env(mut self, spawn_env: Vec<(String, String)>) -> Self {
        self.spawn_env = spawn_env;
        self
    }

    /// Identificador estável desta aba de terminal (ex.: `"t1"`).
    pub fn pane_id(&self) -> &str {
        &self.pane_id
    }

    /// PID da raiz da árvore do PTY, usado para associar harnesses iniciados à mão.
    pub fn child_pid(&self) -> Option<u32> {
        self.session.as_ref().and_then(TermSession::child_pid)
    }

    pub fn shell_exited(&self) -> bool {
        self.session.as_ref().is_some_and(TermSession::child_exited)
    }

    pub fn is_remote(&self) -> bool {
        self.session.as_ref().is_some_and(TermSession::is_remote)
    }

    /// Título curto OSC 0/2, como `_shortTitle` do Flutter.
    pub fn title(&self) -> Option<String> {
        let title = self.session.as_ref()?.title()?;
        let title = title.trim();
        if title.is_empty() {
            return None;
        }
        Some(if title.contains('/') {
            title
                .rsplit('/')
                .find(|segment| !segment.is_empty())
                .unwrap_or(title)
                .to_owned()
        } else {
            title.to_owned()
        })
    }

    /// Variáveis de ambiente injetadas no processo filho desta sessão.
    pub fn spawn_env(&self) -> &[(String, String)] {
        &self.spawn_env
    }

    /// Envia texto ao shell ativo, usado pelo handoff da sessão de chat.
    pub fn send_text(&mut self, value: &str) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        if session.send(value.as_bytes()).is_err() {
            return false;
        }
        self.sync_snapshot();
        true
    }

    pub fn output_page(
        &self,
        limit: usize,
        offset: usize,
        from_start: bool,
    ) -> Option<(String, usize, usize)> {
        self.session
            .as_ref()
            .map(|session| session.output_page(limit, offset, from_start))
    }

    /// Diretório de trabalho configurado para esta aba de terminal.
    pub fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    /// Encerra explicitamente a sessão PTY associada a esta aba, se ativa.
    pub fn close_session(&mut self) {
        self.output_wake = None;
        let _ = self.session.take();
    }

    /// Envia um comando seguido de quebra de linha para a sessão PTY, se ativa.
    pub fn send_command(&mut self, command: &str) {
        let trimmed = command.trim_start();
        if let Some(args) = trimmed
            .strip_prefix("claude")
            .filter(|args| args.is_empty() || args.starts_with(char::is_whitespace))
        {
            match profiles::selected(&self.config).and_then(|path| {
                path.map(|path| profiles::command(Some(&path), args.trim_start()))
                    .transpose()
            }) {
                Ok(Some(command)) => return self.send_unscoped_command(&command),
                Ok(None) => {}
                Err(error) => {
                    let quoted = crate::settings::claude::profiles::quote_error(&error);
                    return self.send_unscoped_command(&format!("printf '%s\\n' {quoted} >&2"));
                }
            }
        }
        self.send_unscoped_command(command);
    }

    pub fn send_unscoped_command(&mut self, command: &str) {
        if let Some(session) = &self.session {
            session.scroll_to_bottom();
            let line = format!("{command}\n");
            let _ = session.send(line.as_bytes());
            self.sync_snapshot();
        }
    }

    /// Escreve a mensagem e envia Enter após a pausa que os TUI precisam para
    /// distinguir texto submetido de uma colagem.
    pub fn send_agent_message(&mut self, message: &str) -> bool {
        if !self.send_text(message) {
            return false;
        }
        self.pending_agent_enters
            .push_back(Instant::now() + Duration::from_millis(400));
        true
    }

    /// Fotografia atual do grid visível.
    pub fn snapshot(&self) -> &TermSnapshot {
        &self.snapshot
    }

    /// Seleção visual atualmente ativa, se houver.
    pub fn selection(&self) -> Option<SelectionRange> {
        self.selection
    }

    /// Texto selecionado na sessão do terminal.
    pub fn selected_text(&self) -> Option<String> {
        self.session.as_ref().and_then(TermSession::selected_text)
    }

    /// Dimensões atuais `(cols, rows)` do grid.
    pub fn size(&self) -> (u16, u16) {
        if let Some(session) = &self.session {
            session.size()
        } else {
            (self.snapshot.cols, self.snapshot.rows)
        }
    }

    /// Sincroniza o snapshot com a sessão e invalida o cache somente se houve alteração.
    pub fn sync_snapshot(&mut self) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        let next = session.snapshot();
        if next != self.snapshot {
            self.snapshot = next;
            self.cache.clear();
            true
        } else {
            false
        }
    }

    pub fn working_directory(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    /// Entrega texto a uma sessão de agente que já foi validada pelo status do harness.
    pub fn deliver_agent_text(&mut self, text: &str) -> Result<(), gsh_term::TermError> {
        let session = self.session.as_ref().ok_or(gsh_term::TermError::Closed)?;
        session.send(text.as_bytes())?;
        self.sync_snapshot();
        Ok(())
    }

    /// Processa uma [`TerminalMsg`] e devolve uma [`Task`] (como leitura/escrita de clipboard).
    pub fn update(&mut self, msg: TerminalMsg) -> Task<TerminalMsg> {
        match msg {
            TerminalMsg::Tick => {
                let now = Instant::now();
                while self
                    .pending_agent_enters
                    .front()
                    .is_some_and(|due| *due <= now)
                {
                    self.pending_agent_enters.pop_front();
                    let _ = self.send_text("\r");
                }
                self.sync_snapshot();
                Task::none()
            }
            TerminalMsg::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                modifiers,
                ..
            }) => {
                self.modifiers = modifiers;
                self.handle_key_press(&key, &modified_key, modifiers)
            }
            TerminalMsg::Keyboard(keyboard::Event::KeyReleased { modifiers, .. }) => {
                self.modifiers = modifiers;
                Task::none()
            }
            TerminalMsg::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                self.modifiers = modifiers;
                Task::none()
            }
            TerminalMsg::Resize(cols, rows) => {
                if should_resize(self.size(), (cols, rows)) {
                    if let Some(session) = &self.session {
                        if session.resize(cols, rows).is_ok() {
                            self.snapshot = session.snapshot();
                            self.cache.clear();
                        }
                    } else {
                        self.snapshot = empty_snapshot(cols, rows);
                        self.cache.clear();
                    }
                }
                Task::none()
            }
            TerminalMsg::Commit(text) => {
                if let Some(session) = &self.session {
                    session.scroll_to_bottom();
                    let _ = session.send(text.as_bytes());
                    self.sync_snapshot();
                }
                Task::none()
            }
            TerminalMsg::ScrollUp(lines) => {
                if let Some(session) = &self.session {
                    session.scroll_up(lines);
                    self.sync_snapshot();
                }
                Task::none()
            }
            TerminalMsg::ScrollDown(lines) => {
                if let Some(session) = &self.session {
                    session.scroll_down(lines);
                    self.sync_snapshot();
                }
                Task::none()
            }
            TerminalMsg::StartSelection { anchor, focus } => {
                if let Some(session) = &self.session {
                    session.start_selection(anchor.row, anchor.col);
                    session.extend_selection(focus.row, focus.col);
                }
                let next_sel = Some(SelectionRange::new(anchor, focus));
                if self.selection != next_sel {
                    self.selection = next_sel;
                    self.cache.clear();
                }
                Task::none()
            }
            TerminalMsg::ExtendSelection(focus) => {
                let anchor = self.selection.map_or(focus, |s| s.anchor);
                if let Some(session) = &self.session {
                    if self.selection.is_none() {
                        session.start_selection(anchor.row, anchor.col);
                    }
                    session.extend_selection(focus.row, focus.col);
                }
                let next_sel = Some(SelectionRange::new(anchor, focus));
                if self.selection != next_sel {
                    self.selection = next_sel;
                    self.cache.clear();
                }
                Task::none()
            }
            TerminalMsg::ClearSelection => {
                if let Some(session) = &self.session {
                    session.clear_selection();
                }
                if self.selection.take().is_some() {
                    self.cache.clear();
                }
                Task::none()
            }
            TerminalMsg::ClipboardLoaded(Some(contents)) => {
                if !contents.is_empty() {
                    if let Some(session) = &self.session {
                        session.scroll_to_bottom();
                        let bytes = paste_bytes(&contents, session.input_modes().bracketed_paste);
                        let _ = session.send(&bytes);
                        self.sync_snapshot();
                    }
                }
                Task::none()
            }
            TerminalMsg::ClipboardLoaded(None) => Task::none(),
            TerminalMsg::ClipboardImageRead(true) => {
                if let Some(session) = &self.session {
                    session.scroll_to_bottom();
                    let _ = session.send(b"\x16");
                    self.sync_snapshot();
                }
                Task::none()
            }
            TerminalMsg::ClipboardImageRead(false) => {
                clipboard::read().map(TerminalMsg::ClipboardLoaded)
            }
            TerminalMsg::MouseReport(bytes) => {
                if let Some(session) = &self.session {
                    let _ = session.send(&bytes);
                    self.sync_snapshot();
                }
                Task::none()
            }
            TerminalMsg::ShowLinkMenu { target, position } => {
                self.link_menu = Some((target, position));
                Task::none()
            }
            TerminalMsg::DismissLinkMenu => {
                self.link_menu = None;
                Task::none()
            }
            TerminalMsg::CopyTerminalLink(value) => {
                self.link_menu = None;
                clipboard::write(value)
            }
            TerminalMsg::OpenTerminalLink(_) | TerminalMsg::RevealTerminalPath(_) => {
                self.link_menu = None;
                Task::none()
            }
        }
    }

    fn handle_key_press(
        &mut self,
        key: &keyboard::Key,
        modified_key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<TerminalMsg> {
        if self.link_menu.is_some()
            && matches!(
                key.as_ref(),
                keyboard::Key::Named(keyboard::key::Named::Escape)
            )
        {
            self.link_menu = None;
            return Task::none();
        }
        let application_cursor = self
            .session
            .as_ref()
            .is_some_and(|session| session.input_modes().application_cursor);
        let Some(action) =
            classify_key_press_with_modes(key, modified_key, modifiers, application_cursor)
        else {
            return Task::none();
        };

        match action {
            KeyAction::Copy => {
                if let Some(selected) = self.selected_text().filter(|s| !s.is_empty()) {
                    return clipboard::write(selected);
                }
                Task::none()
            }
            KeyAction::CopyOrInterrupt => {
                if let Some(selected) = self.selected_text().filter(|s| !s.is_empty()) {
                    return clipboard::write(selected);
                }
                if let Some(session) = &self.session {
                    let _ = session.send(b"\x03");
                    self.sync_snapshot();
                }
                Task::none()
            }
            KeyAction::Paste => Task::perform(
                async {
                    tokio::task::spawn_blocking(crate::chat_pane::read_clipboard_png)
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .is_some()
                },
                TerminalMsg::ClipboardImageRead,
            ),
            KeyAction::Send(bytes) => {
                if let Some(session) = &self.session {
                    if self.snapshot.display_offset > 0 {
                        session.scroll_to_bottom();
                    }
                    let _ = session.send(&bytes);
                    self.sync_snapshot();
                }
                Task::none()
            }
        }
    }

    pub(crate) fn output_subscription(&self) -> Subscription<()> {
        self.output_wake
            .as_ref()
            .map_or_else(Subscription::none, |wake| {
                wake.coalesced_subscription(Duration::from_millis(TICK_INTERVAL_MS))
            })
    }

    pub(crate) fn shell_exit_subscription(&self) -> Subscription<()> {
        let Some(probe) = self
            .session
            .as_ref()
            .and_then(TermSession::child_exit_probe)
        else {
            return Subscription::none();
        };
        Subscription::run_with(probe, |probe| {
            let probe = probe.clone();
            iced::futures::stream::once(async move {
                while !probe.exited() {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            })
        })
    }

    pub(crate) fn pending_enter_subscription(&self) -> Subscription<TerminalMsg> {
        self.pending_agent_enters
            .front()
            .copied()
            .map_or_else(Subscription::none, crate::ui_wake::deadline)
            .map(|()| TerminalMsg::Tick)
    }

    /// Renderiza o canvas do terminal ou a mensagem de erro caso o PTY não tenha iniciado.
    pub fn view(&self, ime: bool) -> Element<'_, TerminalMsg> {
        if let Some(error) = &self.spawn_error {
            return container(
                text(error)
                    .size(crate::tokens::TypeRole::Px13.size())
                    .color(theme::SHELL_MUTED),
            )
            .padding(16)
            .width(Fill)
            .height(Fill)
            .into();
        }

        let program = TerminalCanvasProgram {
            snapshot: &self.snapshot,
            selection: self.selection,
            cache: &self.cache,
            metrics: self.metrics,
            input_modes: self
                .session
                .as_ref()
                .map_or_else(Default::default, TermSession::input_modes),
            modifiers: self.modifiers,
            cwd: self.cwd.as_deref(),
            font_family: self.config.terminal_font.as_deref(),
            font_weight: self.config.terminal_font_weight,
        };

        let canvas_host = crate::terminal_ime::ImeHost::new(
            canvas::Canvas::new(program).width(Fill).height(Fill),
            ime,
            TerminalMsg::Commit,
        );
        let terminal = container(canvas_host)
            .padding(iced::Padding {
                top: 8.0,
                right: 0.0,
                bottom: 8.0,
                left: 10.0,
            })
            .width(Fill)
            .height(Fill);
        if let Some((target, position)) = &self.link_menu {
            let actions = match target {
                crate::terminal_canvas::TerminalLinkTarget::File { path, .. } => column![
                    terminal_link_menu_button(
                        labels::TERMINAL_LINK_OPEN,
                        TerminalMsg::OpenTerminalLink(target.clone())
                    ),
                    terminal_link_menu_button(
                        labels::TERMINAL_LINK_REVEAL_FOLDER,
                        TerminalMsg::RevealTerminalPath(path.clone())
                    ),
                    terminal_link_menu_button(
                        labels::TERMINAL_LINK_COPY_PATH,
                        TerminalMsg::CopyTerminalLink(path.display().to_string())
                    ),
                ],
                crate::terminal_canvas::TerminalLinkTarget::Url(url) => column![
                    terminal_link_menu_button(
                        labels::TERMINAL_LINK_OPEN_LINK,
                        TerminalMsg::OpenTerminalLink(target.clone())
                    ),
                    terminal_link_menu_button(
                        labels::TERMINAL_LINK_COPY_LINK,
                        TerminalMsg::CopyTerminalLink(url.clone())
                    ),
                ],
            }
            .spacing(2);
            let menu = container(actions)
                .padding(6)
                .width(Length::Fixed(180.0))
                .style(|_: &Theme| container::Style {
                    background: Some(Background::Color(theme::palette().panel2)),
                    border: Border {
                        color: theme::palette().border,
                        width: 1.0,
                        radius: crate::tokens::Radius::Px6.px().into(),
                    },
                    ..Default::default()
                });
            let overlay = mouse_area(
                container(column![
                    Space::new().height(Length::Fixed(position.y + 8.0)),
                    row![Space::new().width(Length::Fixed(position.x + 10.0)), menu],
                ])
                .width(Fill)
                .height(Fill),
            )
            .on_press(TerminalMsg::DismissLinkMenu);
            stack![terminal, overlay].width(Fill).height(Fill).into()
        } else {
            terminal.into()
        }
    }
}

fn terminal_link_menu_button<'a>(
    label: &'static str,
    message: TerminalMsg,
) -> iced::widget::Button<'a, TerminalMsg> {
    button(text(label).size(crate::tokens::TypeRole::Px12.size()))
        .width(Fill)
        .padding(iced::Padding {
            top: 5.0,
            right: 8.0,
            bottom: 5.0,
            left: 8.0,
        })
        .on_press(message)
        .style(|_: &Theme, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::Color(theme::palette().panel3)),
            text_color: theme::palette().text,
            border: Border {
                radius: crate::tokens::Radius::Px4.px().into(),
                ..Default::default()
            },
            ..Default::default()
        })
}

fn empty_snapshot(cols: u16, rows: u16) -> TermSnapshot {
    let c = usize::from(cols);
    let r = usize::from(rows);
    TermSnapshot {
        cols,
        rows,
        lines: (0..r).map(|_| vec![Cell::default(); c]).collect(),
        cursor: Cursor {
            row: 0,
            col: 0,
            visible: true,
        },
        display_offset: 0,
        history_size: 0,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    #[cfg(not(unix))]
    use gsh_term::default_shell;
    use gsh_term::ShellCommand;
    use iced::keyboard::key::{Named, NativeCode, Physical};

    use super::*;

    #[test]
    #[ignore = "gera snapshots visuais do terminal light e dark para revisão manual"]
    fn terminal_theme_padding_snapshots() {
        use iced_test::simulator::Simulator;

        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
        let settings = iced::Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::font_body(),
            ..Default::default()
        };
        let snapshot = empty_snapshot(20, 3);
        let mut pane = TerminalPane::from_snapshot(snapshot);
        if let Some(cell) = pane
            .snapshot
            .lines
            .get_mut(0)
            .and_then(|line| line.get_mut(0))
        {
            cell.ch = 'G';
        }
        if let Some(cell) = pane
            .snapshot
            .lines
            .get_mut(0)
            .and_then(|line| line.get_mut(1))
        {
            cell.ch = 'S';
        }
        if let Some(cell) = pane
            .snapshot
            .lines
            .get_mut(0)
            .and_then(|line| line.get_mut(2))
        {
            cell.ch = 'H';
        }
        pane.cache.clear();
        for (variant, name, iced_theme) in [
            (theme::ThemeVariant::Light, "light", iced::Theme::Light),
            (theme::ThemeVariant::Dark, "dark", iced::Theme::Dark),
        ] {
            theme::set_active(variant);
            pane.cache.clear();
            let mut simulator = Simulator::with_size(
                settings.clone(),
                iced::Size::new(420.0, 120.0),
                pane.view(false),
            );
            let directory = std::env::var_os("GSH_SHOTS_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join("gsh-shots"));
            std::fs::create_dir_all(&directory).expect("terminal snapshot directory");
            let target = directory.join(format!("gsh-term-{name}.png"));
            let generated = target.with_file_name(format!("gsh-term-{name}-tiny-skia.png"));
            let _ = std::fs::remove_file(&target);
            let _ = std::fs::remove_file(&generated);
            simulator
                .snapshot(&iced_theme)
                .expect("render terminal theme snapshot")
                .matches_image(&target)
                .expect("write terminal theme snapshot");
            std::fs::rename(generated, target).expect("rename terminal theme snapshot");
        }
        pane.link_menu = Some((
            crate::terminal_canvas::TerminalLinkTarget::Url("https://example.test".to_owned()),
            iced::Point::new(35.0, 24.0),
        ));
        pane.cache.clear();
        let mut simulator =
            Simulator::with_size(settings, iced::Size::new(420.0, 120.0), pane.view(false));
        let directory = std::env::var_os("GSH_SHOTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("gsh-shots"));
        std::fs::create_dir_all(&directory).expect("terminal snapshot directory");
        let target = directory.join("gsh-term-link-menu.png");
        let generated = target.with_file_name("gsh-term-link-menu-tiny-skia.png");
        let _ = std::fs::remove_file(&target);
        let _ = std::fs::remove_file(&generated);
        simulator
            .snapshot(&iced::Theme::Dark)
            .expect("render terminal link menu snapshot")
            .matches_image(&target)
            .expect("write terminal link menu snapshot");
        std::fs::rename(generated, target).expect("rename terminal link menu snapshot");
        theme::set_active(theme::ThemeVariant::Dark);
    }

    fn key_press_msg(key: keyboard::Key, modifiers: keyboard::Modifiers) -> TerminalMsg {
        TerminalMsg::Keyboard(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    }

    #[test]
    fn terminal_link_detection_accepts_http_and_rejects_unsupported_schemes() {
        let mut snapshot = empty_snapshot(80, 1);
        let line = "go https://example.test/path, file://localhost/tmp/a";
        if let Some(cells) = snapshot.lines.get_mut(0) {
            for (index, ch) in line.chars().enumerate() {
                if let Some(cell) = cells.get_mut(index) {
                    cell.ch = ch;
                }
            }
        }
        assert_eq!(
            crate::terminal_canvas::terminal_link_at(
                &snapshot,
                gsh_term::GridPos::new(0, 12),
                None,
            ),
            Some(crate::terminal_canvas::TerminalLinkTarget::Url(
                "https://example.test/path".to_owned()
            ))
        );
        assert_eq!(
            crate::terminal_canvas::terminal_link_at(
                &snapshot,
                gsh_term::GridPos::new(0, 41),
                None,
            ),
            None
        );
        let mut path_snapshot = empty_snapshot(80, 1);
        let dir = tempfile::tempdir().expect("temporary working directory");
        let source = dir.path().join("src");
        std::fs::create_dir(&source).expect("temporary source directory");
        let file = source.join("main.rs");
        std::fs::write(&file, "fn main() {}").expect("temporary source file");
        let file_token = "src/main.rs:42";
        if let Some(cells) = path_snapshot.lines.get_mut(0) {
            for (index, ch) in file_token.chars().enumerate() {
                if let Some(cell) = cells.get_mut(index) {
                    cell.ch = ch;
                }
            }
        }
        assert_eq!(
            crate::terminal_canvas::terminal_link_at(
                &path_snapshot,
                gsh_term::GridPos::new(0, 8),
                Some(dir.path()),
            ),
            Some(crate::terminal_canvas::TerminalLinkTarget::File {
                path: file,
                line: Some(42),
            })
        );
    }

    #[test]
    fn terminal_link_menu_publishes_exact_copy_action() {
        use iced_test::simulator::Simulator;

        let mut pane = TerminalPane::from_snapshot(empty_snapshot(80, 24));
        pane.link_menu = Some((
            crate::terminal_canvas::TerminalLinkTarget::Url("https://example.test".into()),
            iced::Point::new(5.0, 5.0),
        ));
        let settings = iced::Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::font_body(),
            ..Default::default()
        };
        let mut ui =
            Simulator::with_size(settings, iced::Size::new(400.0, 240.0), pane.view(false));
        ui.click("Copiar link").expect("item copiar link");
        assert!(ui.into_messages().any(|message| matches!(
            message,
            TerminalMsg::CopyTerminalLink(url) if url == "https://example.test"
        )));
    }

    #[test]
    fn resize_and_selection_update_state_only_when_changed() {
        let mut pane = TerminalPane::from_snapshot(empty_snapshot(80, 24));
        assert_eq!(pane.size(), (80, 24));

        // Mesmo tamanho não altera
        let _ = pane.update(TerminalMsg::Resize(80, 24));
        assert_eq!(pane.size(), (80, 24));

        // Novo tamanho redimensiona
        let _ = pane.update(TerminalMsg::Resize(100, 30));
        assert_eq!(pane.size(), (100, 30));

        // Seleção: iniciar, estender e limpar
        let anchor = GridPos::new(1, 2);
        let focus = GridPos::new(1, 8);
        let _ = pane.update(TerminalMsg::StartSelection { anchor, focus });
        assert_eq!(pane.selection(), Some(SelectionRange::new(anchor, focus)));

        let next_focus = GridPos::new(2, 4);
        let _ = pane.update(TerminalMsg::ExtendSelection(next_focus));
        assert_eq!(
            pane.selection(),
            Some(SelectionRange::new(anchor, next_focus))
        );

        let _ = pane.update(TerminalMsg::ClearSelection);
        assert_eq!(pane.selection(), None);
    }

    #[test]
    fn live_session_receives_keyboard_paste_and_selection_via_pane() {
        #[cfg(unix)]
        let cmd = ShellCommand::new(gsh_term::DEFAULT_UNIX_SHELL)
            .args(["--norc", "--noprofile"])
            .env("PS1", "$ ");
        #[cfg(windows)]
        let cmd = ShellCommand::new("cmd.exe").args(["/d", "/q"]);
        let session = TermSession::spawn(cmd, 80, 24).expect("spawn shell");
        let mut pane = TerminalPane::with_session(session);

        // Cola comando via ClipboardLoaded e envia Enter pelo teclado
        #[cfg(unix)]
        let command = "printf 'PANE_UI_%s\\n' OK";
        #[cfg(windows)]
        let command = "echo PANE_UI_^OK";
        let _ = pane.update(TerminalMsg::ClipboardLoaded(Some(command.to_owned())));
        let _ = pane.update(key_press_msg(
            keyboard::Key::Named(Named::Enter),
            keyboard::Modifiers::NONE,
        ));

        let deadline = Instant::now() + Duration::from_secs(5);
        while !pane.snapshot().text().contains("PANE_UI_OK") {
            assert!(Instant::now() < deadline, "timeout waiting for PANE_UI_OK");
            std::thread::sleep(Duration::from_millis(16));
            let _ = pane.update(TerminalMsg::Tick);
        }

        // Quando não há saída nova, sync_snapshot retorna false (sem redesenhar à toa)
        let _ = pane.sync_snapshot();
        assert!(!pane.sync_snapshot());

        // Seleciona "PANE_UI_OK" na linha onde apareceu e verifica selected_text
        let (row, col) = pane
            .snapshot()
            .lines
            .iter()
            .enumerate()
            .find_map(|(r, _)| {
                let line = pane.snapshot().line_text(r)?;
                if line.trim_start().starts_with("PANE_UI_OK") {
                    line.find("PANE_UI_OK").map(|c| (r, c))
                } else {
                    None
                }
            })
            .expect("output row found");

        let _ = pane.update(TerminalMsg::StartSelection {
            anchor: GridPos::new(row, col),
            focus: GridPos::new(row, col + "PANE_UI_OK".len() - 1),
        });
        assert_eq!(pane.selected_text().as_deref(), Some("PANE_UI_OK"));

        let _ = pane.update(TerminalMsg::ClearSelection);
        assert_eq!(pane.selected_text(), None);
    }

    #[test]
    fn spawned_shell_inherits_hook_env_variables() {
        let env_vars = vec![
            ("GSH_PANE_ID".to_owned(), "t42".to_owned()),
            ("GSH_TAB_ID".to_owned(), "t42".to_owned()),
            (
                "GSH_STATUS_SOCK".to_owned(),
                "/tmp/gsh-test.sock".to_owned(),
            ),
        ];
        let mut pane = TerminalPane::new_with_env("t42", None, env_vars.clone());
        assert_eq!(pane.pane_id(), "t42");
        assert_eq!(pane.spawn_env(), env_vars.as_slice());

        #[cfg(unix)]
        let command =
            "printf 'HOOK_ENV=%s|%s|%s\\n' \"$GSH_PANE_ID\" \"$GSH_TAB_ID\" \"$GSH_STATUS_SOCK\"";
        #[cfg(windows)]
        let command = if default_shell() == "pwsh.exe" {
            r#"Write-Output "HOOK_ENV=$env:GSH_PANE_ID|$env:GSH_TAB_ID|$env:GSH_STATUS_SOCK""#
        } else {
            "echo HOOK_ENV=%GSH_PANE_ID%^|%GSH_TAB_ID%^|%GSH_STATUS_SOCK%"
        };
        let _ = pane.update(TerminalMsg::ClipboardLoaded(Some(command.to_owned())));
        let _ = pane.update(key_press_msg(
            keyboard::Key::Named(Named::Enter),
            keyboard::Modifiers::NONE,
        ));

        let deadline = Instant::now() + Duration::from_secs(30);
        while !pane
            .snapshot()
            .text()
            .contains("HOOK_ENV=t42|t42|/tmp/gsh-test.sock")
        {
            assert!(
                Instant::now() < deadline,
                "timeout waiting for HOOK_ENV output; snapshot:\n{}",
                pane.snapshot().text()
            );
            std::thread::sleep(Duration::from_millis(16));
            let _ = pane.update(TerminalMsg::Tick);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn new_local_shell_uses_the_registered_profile_and_rejects_an_invalid_one() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = tempfile::tempdir().unwrap();
        let mode = |bits| std::fs::Permissions::from_mode(bits);
        std::fs::set_permissions(scratch.path(), mode(0o700)).unwrap();
        let profile = profiles::verify(&scratch.path().join("Conta A"), true).unwrap();
        let probe_shell = scratch.path().join("probe-shell");
        std::fs::write(
            &probe_shell,
            "#!/bin/sh\nprintf 'PROFILE=%s\\n' \"$CLAUDE_CONFIG_DIR\"\nprintf 'AUTH=%s|HOOK=%s\\n' \"${CLAUDE_CODE_OAUTH_TOKEN+x}\" \"$GSH_TAB_ID\"\nread -r ignored\n",
        )
        .unwrap();
        std::fs::set_permissions(&probe_shell, mode(0o700)).unwrap();

        let mut config = gsh_config::Config::default();
        config.terminal.shell = Some(probe_shell.to_string_lossy().into_owned());
        config
            .claude
            .profiles
            .insert("A".to_owned(), profile.to_string_lossy().into_owned());
        config.claude.active_profile = Some("A".to_owned());
        let env = vec![
            ("GSH_TAB_ID".into(), "t42".into()),
            ("CLAUDE_CODE_OAUTH_TOKEN".into(), "test-override".into()),
            (profiles::CONFIG_DIR.into(), "/tmp/other-profile".into()),
        ];
        let mut pane = TerminalPane::new_with_config("t42", None, env.clone(), config.clone());
        let expected = format!("PROFILE={}", profile.display());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let output = pane.snapshot().text();
            if output.contains(&expected) && output.contains("AUTH=|HOOK=t42") {
                break;
            }
            assert!(Instant::now() < deadline, "shell profile probe: {output}");
            std::thread::sleep(Duration::from_millis(16));
            let _ = pane.update(TerminalMsg::Tick);
        }

        config.claude.active_profile = Some("Desvinculado".into());
        let denied = TerminalPane::new_with_config("t43", None, env, config);
        assert!(denied.child_pid().is_none());
        assert!(denied
            .spawn_error
            .unwrap()
            .contains("Perfil do Claude desconhecido"));
    }
}
