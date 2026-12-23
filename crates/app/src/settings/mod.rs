//! Estado e persistência das configurações gerais.

mod appearance;
mod automation_models;
pub mod claude;
mod controls;
pub mod localsend;
pub mod view;

pub(crate) use automation_models::language_definitions;

use crate::theme::{self, ThemeVariant};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum Error {
    InvalidLocale,
    InvalidInterfaceSize,
    InvalidTheme,
    InvalidShell,
    InvalidScrollback,
    InvalidTerminalSize,
    InvalidTabSize,
    InvalidLocalSendLimit,
    InvalidLspSettings,
    InvalidAutomation,
    InvalidRemoteHost,
    InvalidSection,
    Config(gsh_config::ConfigError),
    Io(std::io::Error),
    Document(toml_edit::TomlError),
}

#[derive(Debug, Clone)]
pub enum Message {
    Back,
    SearchChanged(String),
    SideChanged(bool),
    LocaleChanged(String),
    Save,
    ShowAppearance(bool),
    InterfaceSizeChanged(String),
    InterfaceSizeStep(i8),
    CodeSizeStep(i8),
    TerminalSizeStep(i8),
    TerminalFontWeightChanged(gsh_config::schema::TerminalFontWeight),
    SwapSidePanelsChanged(bool),
    PinUserMessageChanged(bool),
    ShowGshChanged(bool),
    EditorEngineChanged(gsh_config::schema::FileEditorEngine),
    UpdateCheckChanged(gsh_config::schema::UpdateCheckFrequency),
    FarmSceneryChanged(gsh_config::schema::FarmScenery),
    CloseTabOnShellExitChanged(bool),
    RevealDiagnosticLog,
    ReportProblem,
    ShortcutChanged(String, String),
    ShortcutRestore(String),
    ShortcutCapture(String),
    ShortcutKey(String),
    SaveAppearance,
    Select(Section),
    ShellChanged(String),
    ScrollbackChanged(String),
    TerminalSizeChanged(String),
    TabSizeChanged(String),
    HighlightChanged(bool),
    WrapChanged(bool),
    NotificationsChanged(bool),
    PermissionSoundChanged(bool),
    TurnDoneSoundChanged(bool),
    SoundVolumeChanged(f64),
    FormatOnSaveChanged(bool),
    LspCommandChanged(String, String),
    LspFormatterChanged(String, String),
    LspSave(String),
    LspReset(String),
    LspToggle(String),
    LspProbeComplete(Vec<(String, bool)>),
    SoundOnActiveChanged(gsh_config::schema::SoundEvent, bool),
    ChooseSound(gsh_config::schema::SoundEvent),
    SoundFileChosen(gsh_config::schema::SoundEvent, Option<PathBuf>),
    PreviewSound(gsh_config::schema::SoundEvent),
    ResetSound(gsh_config::schema::SoundEvent),
    RemoteHostNameChanged(String),
    RemoteHostTargetChanged(String),
    RemoteHostPortChanged(String),
    RemoteHostAuthChanged(gsh_config::schema::RemoteHostAuth),
    RemoteHostIdentityChanged(Option<PathBuf>),
    ChooseRemoteHostIdentity,
    RemoteHostSave,
    RemoteHostEdit(String),
    RemoteHostRemove(String),
    RemoteHostConnect(String),
    TranscriptWidthChanged(gsh_config::schema::TranscriptWidth),
    ThemeSelected(gsh_config::schema::AppThemeMode),
    TeamEnabledChanged(bool),
    TeamNameChanged(String),
    TeamDisplayNameChanged(String),
    TeamShowTitlesChanged(bool),
    TeamSecretChanged(String),
    TeamNetworkChanged(String),
    TeamDoorAllowChanged(String),
    TeamDoorAskChanged(bool),
    SaveControls,
    AutomationHarnessChanged(String),
    RefreshAutomationHarnesses,
    AutomationModelChanged(String),
    AutomationModelSearchChanged(String),
    AutomationHarnessesDiscovered(Vec<gsh_config::schema::HarnessKind>),
    AutomationModelsDiscovered(Vec<String>),
    RoutineNameChanged(String),
    RoutineTimeChanged(String),
    RoutineWeekdayToggled(usize),
    RoutineWorkspaceChanged(String),
    RoutineHarnessChanged(String),
    RoutinePromptChanged(String),
    RoutineAdd,
    RoutineToggle(String, bool),
    RoutineRunNow(String),
    RoutineRemove(String),
    RoutineOpenLog(PathBuf),
    FeatureVisibilityChanged(gsh_config::schema::AppFeature, bool),
    IslandOnlyWhenActiveChanged(bool),
    IslandReducedMotionChanged(bool),
    IslandMediaChanged(bool),
    IslandOverlayChanged(bool),
    IslandMonitorChanged(String),
    IslandOffsetChanged(String),
    LspCommandsAction(iced::widget::text_editor::Action),
    LspFormattersAction(iced::widget::text_editor::Action),
    LocalSend(LocalSendMessage),
    Claude(claude::Message),
}

#[derive(Debug, Clone)]
pub enum LocalSendMessage {
    PopupTabChanged(LocalSendPopupTab),
    ClosePopup,
    PickFiles,
    PickFolder,
    FolderPicked(Option<PathBuf>),
    FolderFilesCollected(Result<Vec<PathBuf>, String>),
    FilesPicked(Vec<PathBuf>),
    FilesPickedResult(Result<Vec<PathBuf>, String>),
    TextChanged(String),
    SendText,
    PasteClipboard,
    ClipboardLoaded(Result<Vec<PathBuf>, String>),
    RefreshPeers,
    SendSelectedTo(String),
    RestartServer,
    StopServer,
    AlwaysOnChanged(bool),
    AliasChanged(String),
    ChooseReceiveDir,
    ReceiveDirPicked(Option<PathBuf>),
    LimitsChanged {
        max_file_mb: String,
        max_files: String,
    },
    SendTo(String),
    SendFilesPicked(String, Vec<PathBuf>),
    CancelSend,
    AcceptReceive,
    RejectReceive,
    ShowReceived,
    OpenReceivedFolder,
    Noop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LocalSendPopupTab {
    #[default]
    Receive,
    Send,
    SettingsReceive,
    SettingsNetwork,
}

#[derive(Debug, Clone)]
pub struct LocalSendState {
    pub popup_open: bool,
    pub popup_tab: LocalSendPopupTab,
    pub draft_text: String,
    pub selected_files: Vec<PathBuf>,
    pub transfer_status: Option<String>,
    pub server_alias: Option<String>,
    pub always_on: bool,
    pub alias: String,
    pub receive_dir: PathBuf,
    pub max_file_mb: String,
    pub max_files: String,
    pub server_status: Option<String>,
    pub error: Option<String>,
    pub peers: Vec<LocalSendPeer>,
    pub incoming: Option<LocalSendIncoming>,
    pub transfer: Option<LocalSendTransfer>,
    pub received_dir: Option<PathBuf>,
}

impl Default for LocalSendState {
    fn default() -> Self {
        let config = gsh_config::schema::LocalSend::default();
        Self {
            popup_open: false,
            popup_tab: LocalSendPopupTab::Receive,
            draft_text: String::new(),
            selected_files: Vec::new(),
            transfer_status: None,
            server_alias: None,
            always_on: config.always_on,
            alias: config.alias,
            receive_dir: PathBuf::from(config.receive_dir),
            max_file_mb: config.max_file_mb.to_string(),
            max_files: config.max_files.to_string(),
            server_status: None,
            error: None,
            peers: Vec::new(),
            incoming: None,
            transfer: None,
            received_dir: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSendPeer {
    pub alias: String,
    pub device_type: String,
    pub ip: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSendFile {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSendIncoming {
    pub sender_alias: String,
    pub sender_model: Option<String>,
    pub sender_ip: String,
    pub files: Vec<LocalSendFile>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSendTransfer {
    pub peer_alias: String,
    pub file_name: String,
    pub bytes: u64,
    pub total_bytes: u64,
    pub sending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Appearance,
    Terminal,
    Editor,
    Notifications,
    Team,
    LocalSend,
    Automations,
    LanguageServers,
    Features,
    Shortcuts,
    RemoteHosts,
}

pub struct Settings {
    path: Result<PathBuf, gsh_config::ConfigError>,
    pub nav_search: String,
    pub nav_claude: bool,
    pub locale: String,
    pub appearance: bool,
    pub section: Section,
    pub shell: String,
    pub scrollback: String,
    pub terminal_size: String,
    pub tab_size: String,
    pub highlight: bool,
    pub wrap: bool,
    pub notifications: bool,
    pub permission_sound: bool,
    pub transcript_width: gsh_config::schema::TranscriptWidth,
    pub theme_mode: gsh_config::schema::AppThemeMode,
    pub current: gsh_config::Config,
    pub shortcut_capture: Option<String>,
    pub shortcut_conflict: bool,
    pub interface_size: String,
    pub island_monitor_input: String,
    pub island_offset_input: String,
    pub scale: f32,
    pub error: Option<Error>,
    pub saved: bool,
    pub claude: claude::ClaudeState,
    pub localsend: LocalSendState,
    pub lsp_commands: iced::widget::text_editor::Content,
    pub lsp_formatters: iced::widget::text_editor::Content,
    pub routines: crate::scheduled_automations::ScheduledStore,
    pub routine_name: String,
    pub automation_models: Vec<String>,
    pub automation_model_search: String,
    pub automation_harnesses: Vec<gsh_config::schema::HarnessKind>,
    pub automation_discovering: bool,
    pub lsp_status: std::collections::BTreeMap<String, Option<bool>>,
    pub lsp_command_drafts: std::collections::BTreeMap<String, String>,
    pub lsp_formatter_drafts: std::collections::BTreeMap<String, String>,
    pub lsp_expanded: Option<String>,
    pub remote_host_name: String,
    pub remote_host_target: String,
    pub remote_host_port: String,
    pub remote_host_auth: gsh_config::schema::RemoteHostAuth,
    pub remote_host_identity: Option<String>,
    pub remote_host_edit_id: Option<String>,
    pub routine_time: String,
    pub routine_weekdays: [bool; 7],
    pub routine_workspace: String,
    pub routine_harness: String,
    pub routine_prompt: String,
    pub routine_error: Option<String>,
    pub pending_routine_run: Option<crate::scheduled_automations::ScheduledRoutine>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            path: gsh_config::default_path(),
            nav_search: String::new(),
            nav_claude: true,
            locale: String::new(),
            appearance: false,
            section: Section::General,
            shell: gsh_term::default_shell().to_owned(),
            scrollback: String::from("10000"),
            terminal_size: String::from("13"),
            tab_size: String::from("4"),
            highlight: true,
            wrap: false,
            notifications: true,
            permission_sound: true,
            transcript_width: gsh_config::schema::TranscriptWidth::Medium,
            theme_mode: gsh_config::schema::AppThemeMode::System,
            current: gsh_config::Config::default(),
            shortcut_capture: None,
            shortcut_conflict: false,
            interface_size: String::from("14"),
            island_monitor_input: String::from("0"),
            island_offset_input: String::from("0, 0"),
            scale: 1.0,
            error: None,
            saved: false,
            claude: claude::ClaudeState::default(),
            localsend: LocalSendState::default(),
            lsp_commands: iced::widget::text_editor::Content::new(),
            lsp_formatters: iced::widget::text_editor::Content::new(),
            routines: crate::scheduled_automations::ScheduledStore::load_default(),
            routine_name: String::new(),
            automation_models: Vec::new(),
            automation_model_search: String::new(),
            automation_harnesses: Vec::new(),
            automation_discovering: false,
            lsp_status: std::collections::BTreeMap::new(),
            lsp_command_drafts: std::collections::BTreeMap::new(),
            lsp_formatter_drafts: std::collections::BTreeMap::new(),
            lsp_expanded: None,
            remote_host_name: String::new(),
            remote_host_target: String::new(),
            remote_host_port: String::from("22"),
            remote_host_auth: gsh_config::schema::RemoteHostAuth::Key,
            remote_host_identity: None,
            remote_host_edit_id: None,
            routine_time: String::from("09:00"),
            routine_weekdays: crate::scheduled_automations::every_day(),
            routine_workspace: String::new(),
            routine_harness: String::from("claude"),
            routine_prompt: String::new(),
            routine_error: None,
            pending_routine_run: None,
        }
    }
}

impl Settings {
    pub fn enable_mobile(&mut self) -> Result<(), Error> {
        let path = self
            .path
            .as_ref()
            .map_err(|_| Error::Config(gsh_config::ConfigError::NoHome))?;
        let original = match std::fs::read_to_string(path) {
            Ok(text) => {
                let _ = gsh_config::load::parse(path, &text).map_err(Error::Config)?;
                text
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::Io(error)),
        };
        let mut doc = original
            .parse::<toml_edit::DocumentMut>()
            .map_err(Error::Document)?;
        controls::table(&mut doc, "mobile")?.insert("enabled", toml_edit::value(true));
        let contents = doc.to_string();
        let config = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(Error::Io)?;
        }
        write_atomic(path, &contents)?;
        self.current.mobile = config.mobile;
        Ok(())
    }

    pub fn persist_farm_scenery(&mut self, scenery: gsh_config::schema::FarmScenery) {
        let result = match &self.path {
            Ok(path) => controls::save_farm_scenery(path, scenery),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        match result {
            Ok(config) => {
                self.current = config;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn persist_farm_plots(&mut self, plots: std::collections::BTreeMap<String, usize>) {
        let result = match &self.path {
            Ok(path) => controls::save_farm_plots(path, &plots),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        match result {
            Ok(config) => {
                self.current = config;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn persist_chat_preference(&mut self, key: &str, value: &str) {
        let result = match &self.path {
            Ok(path) => controls::save_chat_preference(path, key, value),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        match result {
            Ok(config) => {
                self.current = config;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn reload(&mut self) {
        self.saved = false;
        self.claude.reset();
        match self.read_config() {
            Ok(config) => self.apply_config(config),
            Err(error) => self.error = Some(Error::Config(error)),
        }
    }

    /// Reconsulta o disco porque um aviso do observador pode chegar depois de outras gravações.
    pub fn reload_watched(&mut self) -> Option<iced::Task<Message>> {
        let config = match self.read_config() {
            Ok(config) => config,
            Err(error) => {
                self.error = Some(Error::Config(error));
                return None;
            }
        };
        if config == self.current {
            if matches!(self.error, Some(Error::Config(_))) {
                self.error = None;
            }
            return None;
        }
        let profile_changed = claude::update::profile_binding(&self.current.claude)
            != claude::update::profile_binding(&config.claude);
        self.saved = false;
        self.apply_config(config);
        Some(if profile_changed {
            claude::update::refresh_after_profile_change(self).map(Message::Claude)
        } else {
            iced::Task::none()
        })
    }

    fn read_config(&self) -> Result<gsh_config::Config, gsh_config::ConfigError> {
        let path = self
            .path
            .as_ref()
            .map_err(|_| gsh_config::ConfigError::NoHome)?;
        gsh_config::load(path)
    }

    fn apply_config(&mut self, config: gsh_config::Config) {
        theme::set_interface_font(config.interface_font.as_deref());
        crate::motion::set_reduce_motion(
            config.appearance.reduce_motion || config.island.reduced_motion,
        );
        self.locale = config.locale.clone().unwrap_or_default();
        crate::labels::set_locale(config.locale.as_deref());
        self.shell = config
            .terminal
            .shell
            .clone()
            .unwrap_or_else(|| gsh_term::default_shell().to_owned());
        self.scrollback = config.terminal.scrollback.to_string();
        self.terminal_size = config.effective_terminal_size().to_string();
        self.tab_size = config.editor.tab_size.to_string();
        self.highlight = config.editor.syntax_highlight;
        self.wrap = config.editor.word_wrap;
        self.notifications = config.notifications_enabled;
        self.permission_sound = config
            .sound
            .events
            .get(&gsh_config::schema::SoundEvent::ActionRequired)
            .copied()
            .unwrap_or(true);
        self.transcript_width = config.chat.transcript_width;
        self.theme_mode = config.theme_mode;
        let variant = ThemeVariant::from_mode(config.theme_mode);
        let spec = claude::themes::selected_theme_json(&self.claude.home, &config.theme_id);
        if !theme::set_theme_palette(&config.theme_id, spec.as_deref(), variant) {
            theme::set_active(variant);
        }
        self.lsp_commands =
            iced::widget::text_editor::Content::with_text(&format_lsp_map(&config.lsp_commands));
        self.lsp_formatters =
            iced::widget::text_editor::Content::with_text(&format_lsp_map(&config.lsp_formatters));
        self.localsend.always_on = config.localsend.always_on;
        self.localsend.alias.clone_from(&config.localsend.alias);
        self.localsend.receive_dir = PathBuf::from(&config.localsend.receive_dir);
        self.localsend.max_file_mb = config.localsend.max_file_mb.to_string();
        self.localsend.max_files = config.localsend.max_files.to_string();
        self.interface_size = config.interface_size.clamp(11.0, 22.0).to_string();
        self.island_monitor_input = config.island.monitor.to_string();
        self.island_offset_input =
            format!("{}, {}", config.island.offset_x, config.island.offset_y);
        self.scale = (config.interface_size.clamp(11.0, 22.0) / 14.0) as f32;
        self.current = config;
        self.error = None;
    }

    /// Grava o tema escolhido e o aplica ao vivo; se não gravar, mantém o anterior.
    pub(super) fn select_theme(&mut self, mode: gsh_config::schema::AppThemeMode) {
        let result = match &self.path {
            Ok(path) => appearance::save_theme(path, mode.name()),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        if let Ok(saved) = &result {
            self.theme_mode = *saved;
            self.current.theme_mode = *saved;
            let variant = ThemeVariant::from_mode(*saved);
            let spec =
                claude::themes::selected_theme_json(&self.claude.home, &self.current.theme_id);
            if !theme::set_theme_palette(&self.current.theme_id, spec.as_deref(), variant) {
                theme::set_active(variant);
            }
        }
        self.saved = result.is_ok();
        self.error = result.err();
    }

    pub fn update(&mut self, message: Message) -> iced::Task<Message> {
        match message {
            Message::Back => {
                self.shortcut_capture = None;
                return claude::update::commit_pending(self).map(Message::Claude);
            }
            Message::SearchChanged(value) => self.nav_search = value,
            Message::SideChanged(claude) => {
                let task = claude::update::commit_pending(self).map(Message::Claude);
                self.shortcut_capture = None;
                if self.nav_claude && !claude {
                    self.section = Section::General;
                } else if !self.nav_claude && claude {
                    self.claude.tab = claude::Tab::General;
                    self.claude.refresh_snapshot();
                }
                self.nav_claude = claude;
                return task;
            }
            Message::Claude(message) => {
                return claude::update::update(self, message).map(Message::Claude);
            }
            Message::Select(section) => {
                self.section = section;
                self.shortcut_capture = None;
                self.shortcut_conflict = false;
                self.error = None;
                self.saved = false;
                if section == Section::Automations {
                    self.automation_discovering = true;
                    return iced::Task::perform(
                        automation_models::discover_harnesses(),
                        Message::AutomationHarnessesDiscovered,
                    );
                }
                if section == Section::LanguageServers {
                    self.lsp_status = automation_models::language_definitions()
                        .iter()
                        .map(|definition| (definition.id.to_owned(), None))
                        .collect();
                    let commands = self.current.lsp_commands.clone();
                    return iced::Task::perform(
                        automation_models::probe_language_servers(commands),
                        Message::LspProbeComplete,
                    );
                }
            }
            Message::ShellChanged(v) => {
                self.shell = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::ScrollbackChanged(v) => {
                self.scrollback = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::TerminalSizeChanged(v) => {
                self.terminal_size = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::TabSizeChanged(v) => {
                self.tab_size = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::HighlightChanged(v) => {
                self.highlight = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::WrapChanged(v) => {
                self.wrap = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::NotificationsChanged(v) => {
                self.notifications = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::PermissionSoundChanged(v) => {
                self.permission_sound = v;
                self.current
                    .sound
                    .events
                    .insert(gsh_config::schema::SoundEvent::ActionRequired, v);
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::TurnDoneSoundChanged(v) => {
                self.current
                    .sound
                    .events
                    .insert(gsh_config::schema::SoundEvent::TurnDone, v);
                self.save_current_section(Section::Notifications);
            }
            Message::SoundVolumeChanged(v) => {
                self.current.sound.volume = v.clamp(0.0, 100.0);
                self.save_current_section(Section::Notifications);
            }
            Message::FormatOnSaveChanged(value) => {
                self.current.format_on_save = value;
                self.save_current_section(Section::LanguageServers);
            }
            Message::LspCommandChanged(language, command) => {
                self.lsp_command_drafts.insert(language, command);
            }
            Message::LspFormatterChanged(language, command) => {
                self.lsp_formatter_drafts.insert(language, command);
            }
            Message::LspSave(language) => {
                let command = self
                    .lsp_command_drafts
                    .get(&language)
                    .cloned()
                    .or_else(|| self.current.lsp_commands.get(&language).cloned())
                    .or_else(|| {
                        automation_models::language_definition(&language)
                            .map(|definition| definition.command.to_owned())
                    })
                    .unwrap_or_default();
                let formatter = self
                    .lsp_formatter_drafts
                    .get(&language)
                    .cloned()
                    .or_else(|| self.current.lsp_formatters.get(&language).cloned())
                    .unwrap_or_default();
                if automation_models::language_definition(&language).is_none()
                    || !valid_lsp_settings(&command, &formatter)
                {
                    self.error = Some(Error::InvalidLspSettings);
                } else {
                    self.lsp_command_drafts.remove(&language);
                    self.lsp_formatter_drafts.remove(&language);
                    let command = command.trim();
                    if automation_models::language_definition(&language)
                        .is_some_and(|definition| definition.command == command)
                        || command.is_empty()
                    {
                        self.current.lsp_commands.remove(&language);
                    } else {
                        self.current
                            .lsp_commands
                            .insert(language.clone(), command.to_owned());
                    }
                    let formatter = formatter.trim();
                    if formatter.is_empty() {
                        self.current.lsp_formatters.remove(&language);
                    } else {
                        self.current
                            .lsp_formatters
                            .insert(language.clone(), formatter.to_owned());
                    }
                    self.save_current_section(Section::LanguageServers);
                    self.sync_lsp_maps();
                    let commands = self.current.lsp_commands.clone();
                    return iced::Task::perform(
                        automation_models::probe_language_servers(commands),
                        Message::LspProbeComplete,
                    );
                }
            }
            Message::LspReset(language) => {
                self.lsp_command_drafts.remove(&language);
                self.lsp_formatter_drafts.remove(&language);
                self.current.lsp_commands.remove(&language);
                self.current.lsp_formatters.remove(&language);
                self.save_current_section(Section::LanguageServers);
                self.sync_lsp_maps();
                let commands = self.current.lsp_commands.clone();
                return iced::Task::perform(
                    automation_models::probe_language_servers(commands),
                    Message::LspProbeComplete,
                );
            }
            Message::LspProbeComplete(status) => {
                self.lsp_status = status
                    .into_iter()
                    .map(|(language, available)| (language, Some(available)))
                    .collect();
            }
            Message::LspToggle(language) => {
                self.lsp_expanded =
                    (self.lsp_expanded.as_deref() != Some(language.as_str())).then_some(language);
            }
            Message::SoundOnActiveChanged(event, value) => {
                self.current.sound.on_active_tab.insert(event, value);
                self.save_current_section(Section::Notifications);
            }
            Message::ChooseSound(event) => {
                return iced::Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .add_filter(crate::labels::SETTINGS_SOUND_FILE_FILTER, &["wav", "mp3"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_path_buf())
                    },
                    move |path| Message::SoundFileChosen(event, path),
                )
            }
            Message::SoundFileChosen(event, Some(path)) => {
                self.current
                    .sound
                    .files
                    .insert(event, path.to_string_lossy().into_owned());
                self.save_current_section(Section::Notifications);
            }
            Message::SoundFileChosen(_, None) => {}
            Message::PreviewSound(event) => {
                let _ = crate::sound_player::play(
                    event,
                    self.current.sound.files.get(&event).map(String::as_str),
                    self.current.sound.volume,
                );
            }
            Message::ResetSound(event) => {
                self.current.sound.files.remove(&event);
                self.save_current_section(Section::Notifications);
            }
            Message::RemoteHostNameChanged(value) => self.remote_host_name = value,
            Message::RemoteHostTargetChanged(value) => self.remote_host_target = value,
            Message::RemoteHostPortChanged(value) => self.remote_host_port = value,
            Message::RemoteHostAuthChanged(value) => self.remote_host_auth = value,
            Message::RemoteHostIdentityChanged(value) => {
                self.remote_host_identity = value.map(|path| path.to_string_lossy().into_owned())
            }
            Message::ChooseRemoteHostIdentity => {
                return iced::Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_file()
                            .await
                            .map(|file| file.path().to_path_buf())
                    },
                    Message::RemoteHostIdentityChanged,
                )
            }
            Message::RemoteHostSave => {
                let name = self.remote_host_name.trim();
                let target = self.remote_host_target.trim();
                let port = self.remote_host_port.trim().parse::<u16>();
                let identity_valid = self.remote_host_identity.as_deref().is_none_or(|path| {
                    let path = Path::new(path);
                    path.is_absolute() && path.is_file()
                });
                if !valid_remote_target(target)
                    || target.len() > 255
                    || name.len() > 80
                    || name.chars().any(char::is_control)
                    || !identity_valid
                    || port.is_err()
                    || port.as_ref().is_ok_and(|value| *value == 0)
                {
                    self.error = Some(Error::InvalidRemoteHost);
                } else {
                    let id = if let Some(id) = self.remote_host_edit_id.as_ref() {
                        id.clone()
                    } else {
                        format!(
                            "host-{}-{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0, |duration| duration.as_nanos()),
                            self.current.remote_hosts.len()
                        )
                    };
                    let host = gsh_config::schema::RemoteHost {
                        id: id.clone(),
                        name: if name.is_empty() {
                            target.to_owned()
                        } else {
                            name.to_owned()
                        },
                        ssh_target: target.to_owned(),
                        port: port.unwrap_or(22),
                        auth: self.remote_host_auth,
                        identity_file: self.remote_host_identity.clone(),
                    };
                    if let Some(index) = self
                        .current
                        .remote_hosts
                        .iter()
                        .position(|host| host.id == id)
                    {
                        if let Some(existing) = self.current.remote_hosts.get_mut(index) {
                            *existing = host;
                        }
                    } else {
                        self.current.remote_hosts.push(host);
                    }
                    self.error = None;
                    self.save_current_section(Section::RemoteHosts);
                    if self.error.is_none() {
                        self.remote_host_name.clear();
                        self.remote_host_target.clear();
                        self.remote_host_port = String::from("22");
                        self.remote_host_identity = None;
                        self.remote_host_edit_id = None;
                    }
                }
            }
            Message::RemoteHostEdit(id) => {
                if let Some(host) = self.current.remote_hosts.iter().find(|host| host.id == id) {
                    self.remote_host_name.clone_from(&host.name);
                    self.remote_host_target.clone_from(&host.ssh_target);
                    self.remote_host_port = host.port.to_string();
                    self.remote_host_auth = host.auth;
                    self.remote_host_identity.clone_from(&host.identity_file);
                    self.remote_host_edit_id = Some(id);
                }
            }
            Message::RemoteHostRemove(id) => {
                self.current.remote_hosts.retain(|host| host.id != id);
                self.save_current_section(Section::RemoteHosts);
            }
            Message::RemoteHostConnect(_) => {}
            Message::TranscriptWidthChanged(v) => {
                self.transcript_width = v;
                self.saved = false;
                self.error = None;
                let _ = self.update(Message::SaveControls);
            }
            Message::ThemeSelected(mode) => self.select_theme(mode),
            Message::AutomationHarnessChanged(value) => {
                self.current.automation.harness_id = automation_models::harness_from_label(&value);
                self.save_current_section(Section::Automations);
                return iced::Task::perform(
                    automation_models::discover_models(self.current.automation.harness_id),
                    Message::AutomationModelsDiscovered,
                );
            }
            Message::AutomationModelChanged(value) => {
                let model = value.trim();
                if model.len() > 128 || model.chars().any(char::is_control) {
                    self.error = Some(Error::InvalidAutomation);
                } else {
                    self.current.automation.model_id =
                        (!model.is_empty()).then(|| model.to_owned());
                    self.save_current_section(Section::Automations);
                }
            }
            Message::AutomationModelSearchChanged(value) => self.automation_model_search = value,
            Message::AutomationHarnessesDiscovered(harnesses) => {
                self.automation_harnesses = harnesses;
                self.automation_discovering = false;
                if !self
                    .current
                    .automation
                    .harness_id
                    .is_some_and(|id| self.automation_harnesses.contains(&id))
                {
                    self.automation_models.clear();
                } else {
                    return iced::Task::perform(
                        automation_models::discover_models(self.current.automation.harness_id),
                        Message::AutomationModelsDiscovered,
                    );
                }
            }
            Message::AutomationModelsDiscovered(models) => self.automation_models = models,
            Message::RefreshAutomationHarnesses => {
                self.automation_discovering = true;
                return iced::Task::perform(
                    automation_models::discover_harnesses(),
                    Message::AutomationHarnessesDiscovered,
                );
            }
            Message::RoutineNameChanged(v) => {
                self.routine_name = v;
                self.routine_error = None;
            }
            Message::RoutineTimeChanged(v) => {
                self.routine_time = v;
                self.routine_error = None;
            }
            Message::RoutineWeekdayToggled(day) => {
                if let Some(selected) = self.routine_weekdays.get_mut(day) {
                    *selected = !*selected;
                    self.routine_error = None;
                }
            }
            Message::RoutineWorkspaceChanged(v) => {
                self.routine_workspace = v;
                self.routine_error = None;
            }
            Message::RoutineHarnessChanged(v) => {
                self.routine_harness = v;
                self.routine_error = None;
            }
            Message::RoutinePromptChanged(v) => {
                self.routine_prompt = v;
                self.routine_error = None;
            }
            Message::RoutineAdd => {
                let ws = if self.routine_workspace.trim().is_empty() {
                    self.claude
                        .workspace
                        .as_ref()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    self.routine_workspace.clone()
                };
                match self.routines.add(
                    &self.routine_name,
                    &self.routine_time,
                    self.routine_weekdays,
                    &ws,
                    &self.routine_harness,
                    &self.routine_prompt,
                ) {
                    Ok(_) => {
                        self.routine_name.clear();
                        self.routine_prompt.clear();
                        self.routine_error = None;
                    }
                    Err(err) => {
                        self.routine_error = Some(err);
                    }
                }
            }
            Message::RoutineToggle(id, enabled) => {
                let _ = self.routines.set_enabled(&id, enabled);
            }
            Message::RoutineRunNow(id) => {
                self.pending_routine_run = self.routines.manual_run(&id);
            }
            Message::RoutineRemove(id) => {
                let _ = self.routines.remove(&id);
            }
            Message::RoutineOpenLog(_) => {}
            Message::FeatureVisibilityChanged(feature, visible) => {
                if visible {
                    self.current.features.hidden.remove(&feature);
                } else {
                    self.current.features.hidden.insert(feature);
                }
                self.save_current_section(Section::Features);
            }
            Message::IslandOnlyWhenActiveChanged(value) => {
                self.current.island.only_when_active = value;
                self.save_island();
            }
            Message::IslandReducedMotionChanged(value) => {
                self.current.island.reduced_motion = value;
                crate::motion::set_reduce_motion(self.current.appearance.reduce_motion || value);
                self.save_island();
            }
            Message::IslandMediaChanged(value) => {
                self.current.island.media = value;
                self.save_island();
            }
            Message::IslandOverlayChanged(value) => {
                self.current.island.overlay = value;
                self.save_island();
            }
            Message::IslandMonitorChanged(value) => {
                self.island_monitor_input.clone_from(&value);
                if let Ok(monitor) = value.trim().parse::<usize>() {
                    self.current.island.monitor = monitor.min(32);
                    self.save_island();
                }
            }
            Message::IslandOffsetChanged(value) => {
                self.island_offset_input.clone_from(&value);
                let mut parts = value.split(',').map(str::trim);
                let parsed = parts
                    .next()
                    .and_then(|x| x.parse::<i32>().ok())
                    .zip(parts.next().and_then(|y| y.parse::<i32>().ok()));
                if let Some((x, y)) = parsed.filter(|_| parts.next().is_none()) {
                    self.current.island.offset_x = x.clamp(-16_384, 16_384);
                    self.current.island.offset_y = y.clamp(-16_384, 16_384);
                    self.save_island();
                }
            }
            Message::LspCommandsAction(action) => {
                self.lsp_commands.perform(action);
                self.save_lsp_map(true);
            }
            Message::LspFormattersAction(action) => {
                self.lsp_formatters.perform(action);
                self.save_lsp_map(false);
            }
            Message::LocalSend(message) => self.update_localsend(message),
            Message::TeamEnabledChanged(value) => {
                self.current.farm.team.enabled = value;
                self.save_team();
            }
            Message::TeamNameChanged(value) => {
                self.current.farm.team.name = value;
                self.save_team();
            }
            Message::TeamDisplayNameChanged(value) => {
                self.current.farm.team.me = value;
                self.save_team();
            }
            Message::TeamShowTitlesChanged(value) => {
                self.current.farm.team.show_titles = value;
                self.save_team();
            }
            Message::TeamSecretChanged(value) => {
                self.current.farm.team.secret = value;
                self.save_team();
            }
            Message::TeamNetworkChanged(value) => {
                self.current.farm.team.network = value;
                self.save_team();
            }
            Message::TeamDoorAllowChanged(value) => {
                self.current.farm.team.door_allow = value;
                self.save_team();
            }
            Message::TeamDoorAskChanged(value) => {
                self.current.farm.team.door_ask = value;
                self.save_team();
            }
            Message::SaveControls => {
                let result = match &self.path {
                    Ok(path) => controls::save(path, self),
                    Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
                };
                if let Ok(config) = &result {
                    self.current = config.clone();
                    self.scale = (config.interface_size.clamp(11.0, 22.0) / 14.0) as f32;
                }
                self.saved = result.is_ok();
                self.error = result.err();
            }
            Message::ShowAppearance(value) => {
                self.appearance = value;
                self.error = None;
                self.saved = false;
            }
            Message::InterfaceSizeChanged(value) => {
                self.interface_size = value;
                self.error = None;
                self.saved = false;
                let _ = self.update(Message::SaveControls);
            }
            Message::InterfaceSizeStep(delta) => {
                let next = (self.current.interface_size + f64::from(delta)).clamp(11.0, 22.0);
                self.interface_size = next.to_string();
                self.save_current_section(Section::Appearance);
            }
            Message::CodeSizeStep(delta) => {
                self.current.code_size =
                    (self.current.code_size + f64::from(delta)).clamp(9.0, 20.0);
                self.save_current_section(Section::Appearance);
            }
            Message::TerminalSizeStep(delta) => {
                let current = self.current.terminal_size.unwrap_or(self.current.code_size);
                let next = (current + f64::from(delta)).clamp(9.0, 24.0);
                self.current.terminal_size = Some(next);
                self.terminal_size = next.to_string();
                self.save_current_section(Section::Appearance);
            }
            Message::TerminalFontWeightChanged(value) => {
                self.current.terminal_font_weight = value;
                self.save_current_section(Section::Appearance);
            }
            Message::SwapSidePanelsChanged(value) => {
                self.current.swap_side_panels = value;
                self.save_current_section(Section::Appearance);
            }
            Message::PinUserMessageChanged(value) => {
                self.current.pin_user_message = value;
                self.save_current_section(Section::Appearance);
            }
            Message::ShowGshChanged(value) => {
                self.current.show_gsh = value;
                self.save_current_section(Section::General);
            }
            Message::EditorEngineChanged(value) => {
                self.current.editor.engine = value;
                self.save_current_section(Section::General);
            }
            Message::UpdateCheckChanged(value) => {
                self.current.update_check_frequency = value;
                self.save_current_section(Section::General);
            }
            Message::FarmSceneryChanged(value) => {
                self.current.farm.scenery = value;
                self.save_current_section(Section::Features);
            }
            Message::CloseTabOnShellExitChanged(value) => {
                self.current.close_tab_on_shell_exit = value;
                self.save_current_section(Section::Terminal);
            }
            Message::RevealDiagnosticLog | Message::ReportProblem => {}
            Message::ShortcutChanged(id, binding) => {
                let entry_exists = crate::app_menu_model::ENTRIES
                    .iter()
                    .any(|entry| entry.id == id && entry.shortcut.is_some());
                let canonical =
                    |value: &str| value.replace("Ctrl+,", "Ctrl+comma").to_ascii_lowercase();
                let conflict = crate::app_menu_model::ENTRIES.iter().any(|entry| {
                    entry.id != id
                        && entry.shortcut.is_some()
                        && crate::app_menu_model::binding(entry, &self.current.shortcuts)
                            .is_some_and(|active| canonical(active) == canonical(&binding))
                });
                if entry_exists && crate::app_menu_model::valid_binding(&binding) && !conflict {
                    self.current.shortcuts.insert(id, binding);
                    self.save_current_section(Section::Shortcuts);
                    self.shortcut_conflict = false;
                } else {
                    self.shortcut_conflict = conflict;
                    if !conflict {
                        self.error = Some(Error::InvalidSection);
                    }
                }
                self.shortcut_capture = None;
            }
            Message::ShortcutRestore(id) => {
                self.current.shortcuts.remove(&id);
                self.shortcut_conflict = false;
                self.shortcut_capture = None;
                self.save_current_section(Section::Shortcuts);
            }
            Message::ShortcutCapture(id) => {
                self.shortcut_capture = if self.shortcut_capture.as_deref() == Some(id.as_str()) {
                    None
                } else {
                    Some(id)
                };
                self.shortcut_conflict = false;
            }
            Message::ShortcutKey(binding) => {
                if let Some(id) = self.shortcut_capture.clone() {
                    let _ = self.update(Message::ShortcutChanged(id, binding));
                }
            }
            Message::SaveAppearance => {
                let result = match &self.path {
                    Ok(path) => appearance::save(path, &self.interface_size),
                    Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
                };
                if let Ok(size) = &result {
                    self.scale = (*size / 14.0) as f32;
                }
                self.saved = result.is_ok();
                self.error = result.err();
            }
            Message::LocaleChanged(value) => {
                self.locale = value;
                crate::labels::set_locale(
                    (!self.locale.is_empty()).then_some(self.locale.as_str()),
                );
                self.error = None;
                self.saved = false;
                let _ = self.update(Message::Save);
            }
            Message::Save => {
                let result = match &self.path {
                    Ok(path) => save_locale(path, &self.locale),
                    Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
                };
                if result.is_ok() {
                    self.current.locale = if self.locale.is_empty() {
                        None
                    } else {
                        Some(self.locale.clone())
                    };
                    crate::labels::set_locale(self.current.locale.as_deref());
                }
                self.saved = result.is_ok();
                self.error = result.err();
            }
        }
        iced::Task::none()
    }

    fn save_team(&mut self) {
        self.error = None;
        self.saved = false;
        let result = match &self.path {
            Ok(path) => controls::save_team(path, &self.current.farm.team),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        self.saved = result.is_ok();
        self.error = result.err();
    }

    fn save_island(&mut self) {
        self.error = None;
        self.saved = false;
        let result = match &self.path {
            Ok(path) => controls::save_island(path, &self.current.island),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        match result {
            Ok(config) => {
                self.current = config;
                self.saved = true;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn save_assistant_name(&mut self, name: String) {
        self.current.assistant.name = name;
        let result = match &self.path {
            Ok(path) => controls::save_assistant(path, &self.current.assistant),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        match result {
            Ok(config) => self.current = config,
            Err(error) => self.error = Some(error),
        }
    }

    fn save_current_section(&mut self, section: Section) {
        self.section = section;
        self.saved = false;
        self.error = None;
        let result = match &self.path {
            Ok(path) => controls::save(path, self),
            Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
        };
        match result {
            Ok(config) => {
                self.current = config;
                self.saved = true;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn save_lsp_map(&mut self, commands: bool) {
        let text = if commands {
            self.lsp_commands.text()
        } else {
            self.lsp_formatters.text()
        };
        match parse_lsp_map(&text) {
            Ok(map) => {
                if commands {
                    self.current.lsp_commands = map;
                } else {
                    self.current.lsp_formatters = map;
                }
                self.save_current_section(Section::LanguageServers);
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn sync_lsp_maps(&mut self) {
        self.lsp_commands = iced::widget::text_editor::Content::with_text(&format_lsp_map(
            &self.current.lsp_commands,
        ));
        self.lsp_formatters = iced::widget::text_editor::Content::with_text(&format_lsp_map(
            &self.current.lsp_formatters,
        ));
    }

    fn update_localsend(&mut self, message: LocalSendMessage) {
        let settings_changed = match message {
            LocalSendMessage::AlwaysOnChanged(always_on) => {
                self.localsend.always_on = always_on;
                self.current.localsend.always_on = always_on;
                true
            }
            LocalSendMessage::AliasChanged(alias) => {
                self.localsend.alias = alias.clone();
                self.current.localsend.alias = alias;
                true
            }
            LocalSendMessage::ReceiveDirPicked(Some(path)) => {
                self.localsend.receive_dir.clone_from(&path);
                self.current.localsend.receive_dir = path.to_string_lossy().into_owned();
                true
            }
            LocalSendMessage::LimitsChanged {
                max_file_mb,
                max_files,
            } => {
                if !max_file_mb.is_empty() {
                    self.localsend.max_file_mb.clone_from(&max_file_mb);
                    match max_file_mb.parse::<u32>() {
                        Ok(value) if (1..=2048).contains(&value) => {
                            self.current.localsend.max_file_mb = value;
                        }
                        _ => {
                            self.localsend.error = Some(String::from(
                                crate::labels::SETTINGS_INVALID_LOCALSEND_LIMIT,
                            ));
                            return;
                        }
                    }
                }
                if !max_files.is_empty() {
                    self.localsend.max_files.clone_from(&max_files);
                    match max_files.parse::<usize>() {
                        Ok(value) if (1..=100).contains(&value) => {
                            self.current.localsend.max_files = value;
                        }
                        _ => {
                            self.localsend.error = Some(String::from(
                                crate::labels::SETTINGS_INVALID_LOCALSEND_LIMIT,
                            ));
                            return;
                        }
                    }
                }
                true
            }
            _ => false,
        };
        if settings_changed {
            self.localsend.error = None;
            self.saved = false;
            let result = match &self.path {
                Ok(path) => controls::save_localsend(path, &self.current.localsend),
                Err(_) => Err(Error::Config(gsh_config::ConfigError::NoHome)),
            };
            match result {
                Ok(config) => {
                    self.current = config;
                    self.saved = true;
                }
                Err(error) => self.error = Some(error),
            }
        }
    }
}

fn format_lsp_map(map: &std::collections::BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(language, command)| format!("{language} = {command}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn valid_lsp_settings(command: &str, formatter: &str) -> bool {
    let command = command.trim();
    let formatter = formatter.trim();
    command.len() <= 1024
        && formatter.len() <= 1024
        && !command.chars().any(char::is_control)
        && !formatter.chars().any(char::is_control)
        && (formatter.is_empty() || formatter.contains("%FILE%"))
}

fn parse_lsp_map(input: &str) -> Result<std::collections::BTreeMap<String, String>, Error> {
    let mut result = std::collections::BTreeMap::new();
    for line in input.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some((language, command)) = line.split_once('=') else {
            return Err(Error::InvalidLspSettings);
        };
        let language = language.trim();
        let command = command.trim();
        if language.is_empty()
            || language.len() > 32
            || !language
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || command.is_empty()
            || command.len() > 512
            || command.chars().any(char::is_control)
            || result
                .insert(language.to_owned(), command.to_owned())
                .is_some()
        {
            return Err(Error::InvalidLspSettings);
        }
    }
    Ok(result)
}

fn valid_remote_target(target: &str) -> bool {
    if target.is_empty() || target.len() > 255 {
        return false;
    }
    let valid_part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-:".contains(&byte))
    };
    match target.split_once('@') {
        Some((user, host)) => valid_part(user) && valid_part(host) && !user.contains(':'),
        None => valid_part(target),
    }
}

fn save_locale(path: &Path, value: &str) -> Result<(), Error> {
    let value = value.trim();
    if !value.is_empty()
        && (value.len() > 35
            || !value.split('-').all(|part| {
                !part.is_empty()
                    && part.len() <= 8
                    && part.bytes().all(|byte| byte.is_ascii_alphabetic())
            }))
    {
        return Err(Error::InvalidLocale);
    }
    let _ = gsh_config::load(path).map_err(Error::Config)?;
    let original = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::Io(error)),
    };
    let mut document = gsh_core::strip_bom(&original)
        .parse::<toml_edit::DocumentMut>()
        .map_err(Error::Document)?;
    if value.is_empty() {
        document.remove("locale");
    } else {
        document
            .as_table_mut()
            .insert("locale", toml_edit::value(value));
    }
    let contents = document.to_string();
    let _ = gsh_config::load::parse(path, &contents).map_err(Error::Config)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    write_atomic(path, &contents)
}

pub(super) fn write_atomic(path: &Path, contents: &str) -> Result<(), Error> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        if let Ok(metadata) = std::fs::metadata(path) {
            file.set_permissions(metadata.permissions())?;
        }
        file.write_all(contents.as_bytes())?;
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(Error::Io)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabling_mobile_preserves_other_settings_and_rejects_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "future = 'keep'\n[mobile]\nenabled = false\n").unwrap();
        let mut settings = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        settings.enable_mobile().unwrap();
        assert!(settings.current.mobile.enabled);
        assert!(gsh_config::load(&path).unwrap().mobile.enabled);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("future = 'keep'"));

        let invalid = "[mobile]\nenabled = 'invalid'\n";
        std::fs::write(&path, invalid).unwrap();
        assert!(settings.enable_mobile().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
        let broken = "[mobile\n";
        std::fs::write(&path, broken).unwrap();
        assert!(settings.enable_mobile().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    }

    #[test]
    fn remote_ssh_targets_reject_options_and_shell_syntax() {
        assert!(valid_remote_target("dev@build.example"));
        assert!(valid_remote_target("ssh-alias"));
        assert!(!valid_remote_target("-oProxyCommand=bad"));
        assert!(!valid_remote_target("dev@host;touch"));
        assert!(!valid_remote_target("dev@@host"));
    }

    #[test]
    fn locale_is_saved_and_invalid_input_does_not_write() {
        let dir = std::env::temp_dir().join(format!("gsh-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "futureKey = 'keep'\n[future]\nnested = 42\n").unwrap();
        save_locale(&path, "pt-BR").unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("futureKey = 'keep'"));
        assert!(saved.contains("nested = 42"));
        assert_eq!(
            gsh_config::load(&path).unwrap().locale.as_deref(),
            Some("pt-BR")
        );
        let original = std::fs::read(&path).unwrap();
        assert!(matches!(
            save_locale(&path, "pt BR"),
            Err(Error::InvalidLocale)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selected_theme_is_saved_applied_and_survives_reload() {
        use gsh_config::schema::AppThemeMode;
        let _guard = crate::theme::test_guard();
        let dir = std::env::temp_dir().join(format!("gsh-settings-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "futureKey = 'keep'\n").unwrap();
        let mut settings = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        let _ = settings.update(Message::ThemeSelected(AppThemeMode::Light));
        assert!(settings.saved && settings.error.is_none());
        assert_eq!(settings.theme_mode, AppThemeMode::Light);
        assert_eq!(crate::theme::active(), ThemeVariant::Light);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("futureKey = 'keep'"));

        crate::theme::set_active(ThemeVariant::Dark);
        let mut reloaded = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        reloaded.reload();
        assert_eq!(reloaded.theme_mode, AppThemeMode::Light);
        assert_eq!(crate::theme::active(), ThemeVariant::Light);

        let _ = reloaded.update(Message::ThemeSelected(AppThemeMode::System));
        assert!(reloaded.error.is_none());
        assert_eq!(reloaded.theme_mode, AppThemeMode::System);
        assert_eq!(
            gsh_config::load(&path).unwrap().theme_mode,
            AppThemeMode::System
        );

        crate::theme::set_active(ThemeVariant::Dark);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn changes_save_immediately_and_preserve_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("gsh-settings-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "futureKey = 'keep'\n").unwrap();
        let mut settings = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        let _ = settings.update(Message::LocaleChanged("es".into()));
        assert_eq!(
            crate::labels::settings_text("Configurações"),
            "Configuración"
        );
        assert_eq!(
            gsh_config::load(&path).unwrap().locale.as_deref(),
            Some("es")
        );
        let _ = settings.update(Message::Select(Section::Notifications));
        let _ = settings.update(Message::NotificationsChanged(false));
        assert!(!gsh_config::load(&path).unwrap().notifications_enabled);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("futureKey = 'keep'"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lsp_settings_round_trip_and_reject_malformed_entries() {
        let parsed = parse_lsp_map("rust = rust-analyzer\npython = pyright\n").unwrap();
        assert_eq!(
            parsed.get("rust").map(String::as_str),
            Some("rust-analyzer")
        );
        assert!(matches!(
            parse_lsp_map("bad entry"),
            Err(Error::InvalidLspSettings)
        ));
        assert!(matches!(
            parse_lsp_map("rust = a\nrust = b"),
            Err(Error::InvalidLspSettings)
        ));
        assert_eq!(parse_lsp_map(&format_lsp_map(&parsed)).unwrap(), parsed);
    }

    #[test]
    fn lsp_command_validation_requires_a_file_placeholder_for_formatters() {
        assert!(valid_lsp_settings("rust-analyzer", ""));
        assert!(valid_lsp_settings(
            "rust-analyzer",
            "prettier --write %FILE%"
        ));
        assert!(!valid_lsp_settings("rust-analyzer", "prettier --write"));
        assert!(!valid_lsp_settings(
            "rust-analyzer\n--bad",
            "prettier %FILE%"
        ));
        assert!(!valid_lsp_settings("rust-analyzer", &"x".repeat(1025)));
    }

    #[test]
    fn automation_and_toolbar_visibility_save_to_config() {
        let dir =
            std::env::temp_dir().join(format!("gsh-settings-features-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[future]\nkeep = true\n[features]\nother = 3\n").unwrap();
        let mut settings = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        let _ = settings.update(Message::AutomationHarnessChanged("Codex".into()));
        let _ = settings.update(Message::AutomationModelChanged("gpt-test".into()));
        let _ = settings.update(Message::FeatureVisibilityChanged(
            gsh_config::schema::AppFeature::Browser,
            false,
        ));
        let saved = gsh_config::load(&path).unwrap();
        assert_eq!(
            saved.automation.harness_id,
            Some(gsh_config::schema::HarnessKind::Codex)
        );
        assert_eq!(saved.automation.model(), Some("gpt-test"));
        assert!(!saved.shows_feature(gsh_config::schema::AppFeature::Browser));
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("keep = true"));
        assert!(contents.contains("other = 3"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn harness_discovery_preserves_a_configured_but_unavailable_harness() {
        let mut settings = Settings::default();
        settings.current.automation.harness_id = Some(gsh_config::schema::HarnessKind::ClaudeCode);
        settings.current.automation.model_id = Some(String::from("sonnet"));
        let _ = settings.update(Message::AutomationHarnessesDiscovered(Vec::new()));
        assert_eq!(
            settings.current.automation.harness_id,
            Some(gsh_config::schema::HarnessKind::ClaudeCode)
        );
        assert_eq!(
            settings.current.automation.model_id.as_deref(),
            Some("sonnet")
        );
    }

    #[test]
    fn gsh_controls_round_trip_config_fields() {
        let dir =
            std::env::temp_dir().join(format!("gsh-settings-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[future]\npreserve = true\n").unwrap();
        let mut settings = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        settings.interface_size = "22".to_owned();
        settings.current.interface_font = Some("Inter".to_owned());
        settings.current.code_font = Some("JetBrains Mono".to_owned());
        settings.current.code_size = 16.0;
        settings.current.terminal_font = Some("Menlo".to_owned());
        settings.current.terminal_size = Some(17.0);
        settings.current.terminal_font_weight = gsh_config::schema::TerminalFontWeight::SemiBold;
        settings.current.swap_side_panels = true;
        settings.current.pin_user_message = false;
        settings.section = Section::Appearance;
        let _ = controls::save(&path, &settings).unwrap();

        settings.current.show_gsh = false;
        settings.current.update_check_frequency = gsh_config::schema::UpdateCheckFrequency::Monthly;
        settings.current.editor.engine = gsh_config::schema::FileEditorEngine::Neovim;
        settings.section = Section::General;
        let _ = controls::save(&path, &settings).unwrap();

        settings.current.close_tab_on_shell_exit = true;
        settings.terminal_size = "17".to_owned();
        settings.section = Section::Terminal;
        let _ = controls::save(&path, &settings).unwrap();

        settings.current.farm.scenery = gsh_config::schema::FarmScenery::Office;
        settings.section = Section::Features;
        let _ = controls::save(&path, &settings).unwrap();

        settings.current.format_on_save = true;
        settings.current.lsp_commands.insert(
            "rust".into(),
            "rust-analyzer --log-file /tmp/rust-analyzer.log".into(),
        );
        settings
            .current
            .lsp_formatters
            .insert("rust".into(), "rustfmt --edition 2024 %FILE%".into());
        settings.section = Section::LanguageServers;
        let _ = controls::save(&path, &settings).unwrap();

        let config = gsh_config::load(&path).unwrap();
        assert_eq!(config.interface_size, 22.0);
        assert_eq!(config.interface_font.as_deref(), Some("Inter"));
        assert_eq!(config.code_font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(config.code_size, 16.0);
        assert_eq!(config.terminal_font.as_deref(), Some("Menlo"));
        assert_eq!(config.terminal_size, Some(17.0));
        assert_eq!(
            config.terminal_font_weight,
            gsh_config::schema::TerminalFontWeight::SemiBold
        );
        assert!(config.swap_side_panels);
        assert!(!config.pin_user_message);
        assert!(!config.show_gsh);
        assert_eq!(
            config.update_check_frequency,
            gsh_config::schema::UpdateCheckFrequency::Monthly
        );
        assert_eq!(
            config.editor.engine,
            gsh_config::schema::FileEditorEngine::Neovim
        );
        assert!(config.close_tab_on_shell_exit);
        assert_eq!(config.farm.scenery, gsh_config::schema::FarmScenery::Office);
        assert!(config.format_on_save);
        assert_eq!(
            config.lsp_commands.get("rust").map(String::as_str),
            Some("rust-analyzer --log-file /tmp/rust-analyzer.log")
        );
        assert_eq!(
            config.lsp_formatters.get("rust").map(String::as_str),
            Some("rustfmt --edition 2024 %FILE%")
        );
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("preserve = true"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shortcut_capture_persists_conflict_safe_binding_and_restore_uses_default() {
        let dir = std::env::temp_dir().join(format!("gsh-shortcut-capture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "").unwrap();
        let mut settings = Settings {
            path: Ok(path.clone()),
            ..Settings::default()
        };
        let _ = settings.update(Message::ShortcutCapture("newTerminal".to_owned()));
        let _ = settings.update(Message::ShortcutKey("Ctrl+Alt+Q".to_owned()));
        assert!(settings.shortcut_capture.is_none());
        assert!(!settings.shortcut_conflict);
        assert_eq!(
            gsh_config::load(&path)
                .unwrap()
                .shortcuts
                .get("newTerminal")
                .map(String::as_str),
            Some("Ctrl+Alt+Q")
        );

        let _ = settings.update(Message::ShortcutCapture("newTerminal".to_owned()));
        let _ = settings.update(Message::ShortcutKey("Ctrl+Shift+B".to_owned()));
        assert!(settings.shortcut_conflict);
        assert_eq!(
            gsh_config::load(&path)
                .unwrap()
                .shortcuts
                .get("newTerminal")
                .map(String::as_str),
            Some("Ctrl+Alt+Q")
        );

        let _ = settings.update(Message::ShortcutRestore("newTerminal".to_owned()));
        let config = gsh_config::load(&path).unwrap();
        assert!(!config.shortcuts.contains_key("newTerminal"));
        let entry = crate::app_menu_model::ENTRIES
            .iter()
            .find(|entry| entry.id == "newTerminal");
        assert_eq!(
            entry.and_then(|entry| crate::app_menu_model::binding(entry, &config.shortcuts)),
            Some("Ctrl+T")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
