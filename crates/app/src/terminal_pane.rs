//! Pane de terminal do GSH (`gsh-app`): conecta [`TermSession`] ao canvas do
//! `iced`, teclado (`keyboard::listen`), área de transferência
//! (`Ctrl+Shift+C`/`Ctrl+Shift+V`), mouse (scrollback e seleção) e resize.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gsh_term::{Cell, Cursor, GridPos, ShellCommand, TermSession, TermSnapshot};
use iced::widget::{canvas, container, text};
use iced::{clipboard, keyboard, Element, Fill, Subscription, Task};

use crate::labels;
use crate::settings::claude::profiles;
use crate::terminal_canvas::TerminalCanvasProgram;
pub use crate::terminal_grid::{
    compute_grid_size, exceeds_drag_threshold, pixel_to_grid, scroll_delta_to_step, should_resize,
    CellMetrics, ScrollStep, SelectionRange, DEFAULT_COLS, DEFAULT_ROWS, MIN_COLS, MIN_ROWS,
};
pub use crate::terminal_input::{
    classify_key_press, ctrl_char_byte, key_bytes, key_bytes_with_modifiers, named_key_bytes,
    KeyAction,
};
use crate::theme;

/// Intervalo do ticker de sincronização do snapshot (~60 Hz).
pub const TICK_INTERVAL_MS: u64 = 16;
/// Ritmo do timer com o terminal parado: sem saída nova nem teclas, redesenhar a
/// 60 Hz só gasta CPU/GPU (e carrega o WindowServer, que desenha o Dock).
const IDLE_TICK_INTERVAL_MS: u64 = 200;
/// Tempo depois da última atividade em que o timer continua rápido.
const ACTIVE_WINDOW_MS: u128 = 600;

/// Mensagens tratadas pelo [`TerminalPane`].
#[derive(Debug, Clone)]
pub enum TerminalMsg {
    /// Pulso periódico (~16 ms) para sincronizar o snapshot quando houver mudança.
    Tick,
    /// Evento global de teclado vindo de `iced::keyboard::listen`.
    Keyboard(keyboard::Event),
    /// Redimensionamento do grid em `(cols, rows)` calculado pelas métricas da fonte.
    Resize(u16, u16),
    /// Texto composto pelo IME (acentos por tecla morta): vai ao PTY como digitado.
    Commit(String),
    /// Volta da roda em `lines` linhas sobre a célula `at`: rola o histórico, ou
    /// vira evento de mouse/setas se o programa pediu (ver `TermSession::wheel`).
    Wheel { up: bool, lines: usize, at: GridPos },
    /// Início de seleção por arraste entre `anchor` e `focus`.
    StartSelection { anchor: GridPos, focus: GridPos },
    /// Extensão da seleção ativa até `focus`.
    ExtendSelection(GridPos),
    /// Limpeza da seleção ativa (clique simples).
    ClearSelection,
    /// Conteúdo lido da área de transferência após `Ctrl+Shift+V`.
    ClipboardLoaded(Option<String>),
}

/// Estado e controlador de um pane de terminal.
pub struct TerminalPane {
    pane_id: String,
    spawn_env: Vec<(String, String)>,
    session: Option<TermSession>,
    snapshot: TermSnapshot,
    selection: Option<SelectionRange>,
    cache: canvas::Cache,
    metrics: CellMetrics,
    cwd: Option<PathBuf>,
    spawn_error: Option<String>,
    config: gsh_config::Config,
    pending_agent_enters: VecDeque<Instant>,
    /// Última saída nova do PTY ou ação do usuário; decide o ritmo do timer.
    last_activity: Instant,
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
                snapshot: empty_snapshot(cols, rows),
                selection: None,
                cache: canvas::Cache::new(),
                metrics: CellMetrics::default(),
                cwd: cwd_owned,
                spawn_error: Some(error),
                config,
                pending_agent_enters: VecDeque::new(),
                last_activity: Instant::now(),
            },
        }
    }

    /// Constrói um [`TerminalPane`] a partir de uma [`TermSession`] já iniciada.
    pub fn with_session(session: TermSession) -> Self {
        let snapshot = session.snapshot();
        Self {
            pane_id: String::new(),
            spawn_env: Vec::new(),
            session: Some(session),
            snapshot,
            selection: None,
            cache: canvas::Cache::new(),
            metrics: CellMetrics::default(),
            cwd: None,
            spawn_error: None,
            config: gsh_config::Config::default(),
            pending_agent_enters: VecDeque::new(),
            last_activity: Instant::now(),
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
            snapshot,
            selection: None,
            cache: canvas::Cache::new(),
            metrics: CellMetrics::default(),
            cwd,
            spawn_error: None,
            config: gsh_config::Config::default(),
            pending_agent_enters: VecDeque::new(),
            last_activity: Instant::now(),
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
        if !matches!(msg, TerminalMsg::Tick) {
            self.last_activity = Instant::now();
        }
        match msg {
            TerminalMsg::Tick => {
                if self
                    .pending_agent_enters
                    .front()
                    .is_some_and(|due| *due <= Instant::now())
                {
                    self.pending_agent_enters.pop_front();
                    let _ = self.send_text("\r");
                }
                if self.sync_snapshot() {
                    self.last_activity = Instant::now();
                }
                Task::none()
            }
            TerminalMsg::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                modifiers,
                ..
            }) => self.handle_key_press(&key, &modified_key, modifiers),
            TerminalMsg::Keyboard(_) => Task::none(),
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
            TerminalMsg::Wheel { up, lines, at } => {
                if let Some(session) = &self.session {
                    let _ = session.wheel(up, lines, at.col, at.row);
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
                if let Some(session) = &self.session {
                    if contents.is_empty() {
                        let _ = session.send(b"\x16");
                    } else {
                        session.scroll_to_bottom();
                        let _ = session.paste(&contents);
                        self.sync_snapshot();
                    }
                }
                Task::none()
            }
            // Área de transferência sem texto (print, arquivo): manda Ctrl+V, como o
            // Ghostty e o iTerm. Programas como o Claude Code leem a imagem sozinhos.
            TerminalMsg::ClipboardLoaded(None) => {
                if let Some(session) = &self.session {
                    let _ = session.send(b"\x16");
                }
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
        let Some(action) = classify_key_press(key, modified_key, modifiers) else {
            return Task::none();
        };

        match action {
            KeyAction::Copy => {
                if let Some(selected) = self.selected_text().filter(|s| !s.is_empty()) {
                    return clipboard::write(selected);
                }
                Task::none()
            }
            KeyAction::Paste => clipboard::read().map(TerminalMsg::ClipboardLoaded),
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

    /// Assinatura de eventos do terminal: ticker de ~16 ms e listener de teclado.
    pub fn subscription(&self, hidden: bool) -> Subscription<TerminalMsg> {
        let active = !self.pending_agent_enters.is_empty()
            || self.last_activity.elapsed().as_millis() < ACTIVE_WINDOW_MS;
        let interval = if hidden {
            crate::HIDDEN_TERMINAL_TICK_MS
        } else if active {
            TICK_INTERVAL_MS
        } else {
            IDLE_TICK_INTERVAL_MS
        };
        let tick = iced::time::every(Duration::from_millis(interval)).map(|_| TerminalMsg::Tick);
        let keys = keyboard::listen().map(TerminalMsg::Keyboard);
        Subscription::batch([tick, keys])
    }

    /// Renderiza o canvas do terminal ou a mensagem de erro caso o PTY não tenha iniciado.
    pub fn view(&self, ime: bool) -> Element<'_, TerminalMsg> {
        if let Some(error) = &self.spawn_error {
            return container(text(error).size(13).color(theme::SHELL_MUTED))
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
        };

        crate::terminal_ime::ImeHost::new(
            canvas::Canvas::new(program).width(Fill).height(Fill),
            ime,
            TerminalMsg::Commit,
        )
        .into()
    }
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

    /// Rolagem do trackpad (deltas em pixels, como o macOS manda) chega ao
    /// histórico do terminal passando pelo canvas do iced.
    #[cfg(unix)]
    #[test]
    fn trackpad_em_pixels_rola_o_historico_pelo_canvas() {
        use iced::mouse::{Event as MouseEvent, ScrollDelta};
        use iced::{Point, Size};
        use iced_test::simulator::Simulator;

        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
        let mut cmd = ShellCommand::new(gsh_term::DEFAULT_UNIX_SHELL).env("PS1", "$ ");
        cmd = cmd.args(["--norc", "--noprofile"]);
        let session = TermSession::spawn(cmd, 80, 24).expect("spawn shell");
        let mut pane = TerminalPane::with_session(session);
        // Histórico + uma linha que se redesenha sem parar (como o spinner do Claude Code).
        let _ = pane.send_text(
            "seq 1 300; while true; do printf '\\r\\033[Kspinner %s' $RANDOM; sleep 0.05; done\r",
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !pane
            .snapshot()
            .text()
            .lines()
            .any(|line| line.trim() == "300")
        {
            assert!(Instant::now() < deadline, "seq nao terminou");
            std::thread::sleep(Duration::from_millis(20));
            let _ = pane.update(TerminalMsg::Tick);
        }
        assert_eq!(pane.snapshot().display_offset, 0);

        let settings = iced::Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::FONT_BODY,
            ..Default::default()
        };
        let messages: Vec<TerminalMsg> = {
            let mut ui = Simulator::with_size(settings, Size::new(800.0, 500.0), pane.view(false));
            ui.point_at(Point::new(400.0, 250.0));
            for _ in 0..40 {
                let _ = ui.simulate([iced::Event::Mouse(MouseEvent::WheelScrolled {
                    delta: ScrollDelta::Pixels { x: 0.0, y: 4.0 },
                })]);
            }
            ui.into_messages().collect()
        };
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, TerminalMsg::Wheel { up: true, .. })),
            "nenhuma rolagem publicada: {messages:?}"
        );
        for message in messages {
            let _ = pane.update(message);
        }
        let scrolled = pane.snapshot().display_offset;
        assert!(scrolled > 0, "o historico nao rolou");
        // O terminal continua recebendo redesenhos: a posição não pode voltar ao fim sozinha.
        let until = Instant::now() + Duration::from_millis(800);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
            let _ = pane.update(TerminalMsg::Tick);
        }
        assert!(
            pane.snapshot().display_offset > 0,
            "a rolagem voltou ao fim sozinha (era {scrolled}, agora {})",
            pane.snapshot().display_offset
        );
        assert!(
            pane.snapshot().display_offset > 0,
            "o historico nao rolou (display_offset = {})",
            pane.snapshot().display_offset
        );
    }

    #[test]
    fn live_session_receives_keyboard_paste_and_selection_via_pane() {
        #[cfg(unix)]
        let shell = gsh_term::DEFAULT_UNIX_SHELL;
        #[cfg(not(unix))]
        let shell = default_shell();
        let mut cmd = ShellCommand::new(shell).env("PS1", "$ ");
        #[cfg(unix)]
        {
            cmd = cmd.args(["--norc", "--noprofile"]);
        }
        let session = TermSession::spawn(cmd, 80, 24).expect("spawn shell");
        let mut pane = TerminalPane::with_session(session);

        // Cola comando via ClipboardLoaded e envia Enter pelo teclado
        let _ = pane.update(TerminalMsg::ClipboardLoaded(Some(
            "printf 'PANE_UI_%s\\n' OK".to_owned(),
        )));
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

        let _ = pane.update(TerminalMsg::ClipboardLoaded(Some(
            "printf 'HOOK_ENV=%s|%s|%s\\n' \"$GSH_PANE_ID\" \"$GSH_TAB_ID\" \"$GSH_STATUS_SOCK\""
                .to_owned(),
        )));
        let _ = pane.update(key_press_msg(
            keyboard::Key::Named(Named::Enter),
            keyboard::Modifiers::NONE,
        ));

        let deadline = Instant::now() + Duration::from_secs(5);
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
