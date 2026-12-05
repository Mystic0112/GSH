//! Persistência e lógica pura de lembretes, timers e gaveta de arquivos da
//! ilha (`island_state.json` + pasta `island_drawer/`).
//!
//! Salvo no diretório de dados do aplicativo (mesmo padrão de `gsh-telemetry` e
//! `layout_store`: `work.gorila.gshdesktop/island_state.json` no Linux/macOS e
//! `Gorila Software House/GSH Desktop/island_state.json` no Windows).

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Versão do formato persistido em disco.
pub const ISLAND_STATE_VERSION: u32 = 1;
/// Nome da subpasta de cópias da gaveta de arquivos no diretório de dados do app.
pub const DRAWER_DIR_NAME: &str = "island_drawer";
/// Limite máximo de tamanho por arquivo copiado para a gaveta (200 MB).
pub const MAX_DRAWER_FILE_BYTES: u64 = 200 * 1024 * 1024;
/// Milissegundos em um minuto.
pub const MS_PER_MINUTE: u64 = 60_000;
/// Milissegundos em um dia (24h).
pub const MS_PER_DAY: u64 = 86_400_000;
/// Milissegundos em uma semana (7 dias).
pub const MS_PER_WEEK: u64 = 7 * MS_PER_DAY;

fn default_version() -> u32 {
    ISLAND_STATE_VERSION
}

fn default_seq() -> u64 {
    1
}

fn default_true() -> bool {
    true
}

/// Erro tipado de leitura ou gravação do estado persistido da ilha.
#[derive(Debug, Error)]
pub enum IslandStoreError {
    #[error("cannot resolve application data directory")]
    NoDataDir,
    #[error("failed to access island state file {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to parse island state file {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to serialize island state: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Erro tipado ao copiar um arquivo para a gaveta da ilha.
#[derive(Debug, Error)]
pub enum DrawerImportError {
    #[error("cannot store a directory in the island drawer: {path}")]
    IsDirectory { path: PathBuf },
    #[error("source path is not a regular file: {path}")]
    NotAFile { path: PathBuf },
    #[error("file {name} exceeds the drawer limit ({size_bytes} > {max_bytes} bytes)")]
    TooLarge {
        name: String,
        size_bytes: u64,
        max_bytes: u64,
    },
    #[error("cannot determine file name for {path}")]
    InvalidFileName { path: PathBuf },
    #[error("stored file path is outside the island drawer: {path}")]
    InvalidStoredPath { path: PathBuf },
    #[error("failed to access {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Arquivo guardado (por cópia) na gaveta da ilha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawerFile {
    pub id: String,
    /// Nome original do arquivo exibido na lista da gaveta.
    pub name: String,
    /// Tamanho em bytes da cópia armazenada.
    pub size_bytes: u64,
    /// Instante em que o arquivo foi copiado para a gaveta (epoch UTC em ms).
    pub added_at_ms: u64,
    /// Caminho completo da cópia dentro de `<data>/island_drawer/`.
    pub stored_path: PathBuf,
}

fn sanitize_drawer_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = sanitized.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "arquivo".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Regra de repetição de um lembrete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReminderRepeat {
    #[default]
    None,
    Daily,
    Weekly,
}

/// Opções padronizadas de adiamento (snooze) de lembretes e avisos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnoozeDuration {
    Min5,
    Min10,
    Min30,
}

impl SnoozeDuration {
    pub const ALL: [Self; 3] = [Self::Min5, Self::Min10, Self::Min30];

    pub const fn minutes(self) -> u64 {
        match self {
            Self::Min5 => 5,
            Self::Min10 => 10,
            Self::Min30 => 30,
        }
    }

    pub const fn as_ms(self) -> u64 {
        self.minutes() * MS_PER_MINUTE
    }

    pub const fn as_secs(self) -> u64 {
        self.minutes() * 60
    }
}

/// Lembrete agendado na ilha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub text: String,
    /// Instante agendado (epoch UTC em milissegundos).
    pub due_at_ms: u64,
    #[serde(default)]
    pub repeat: ReminderRepeat,
    /// Se dispara aviso na hora agendada.
    #[serde(default = "default_true")]
    pub alarm: bool,
    /// Marcado quando um lembrete sem repetição é concluído.
    #[serde(default)]
    pub completed: bool,
    /// Último `due_at_ms` para o qual o alarme já disparou (evita duplicação no tick).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fired_for_due_ms: Option<u64>,
}

impl Reminder {
    /// Calcula a próxima ocorrência após `after_ms` conforme a regra de repetição.
    pub fn next_occurrence_ms(&self, after_ms: u64) -> Option<u64> {
        let step = match self.repeat {
            ReminderRepeat::None => return None,
            ReminderRepeat::Daily => MS_PER_DAY,
            ReminderRepeat::Weekly => MS_PER_WEEK,
        };
        let mut next = self.due_at_ms.saturating_add(step);
        while next <= after_ms {
            let advanced = next.saturating_add(step);
            if advanced == next {
                break;
            }
            next = advanced;
        }
        Some(next)
    }

    /// Adia o lembrete por `duration` a partir de `now_ms`.
    pub fn snooze(&mut self, duration: SnoozeDuration, now_ms: u64) {
        self.due_at_ms = now_ms.saturating_add(duration.as_ms());
        self.completed = false;
        self.fired_for_due_ms = None;
    }

    /// Conclui a ocorrência atual: se tiver repetição, avança para a próxima;
    /// caso contrário, marca como concluído.
    pub fn complete(&mut self, now_ms: u64) {
        if let Some(next_ms) = self.next_occurrence_ms(now_ms) {
            self.due_at_ms = next_ms;
            self.completed = false;
            self.fired_for_due_ms = None;
        } else {
            self.completed = true;
        }
    }

    /// Indica se o lembrete deve disparar alarme em `now_ms`.
    pub fn is_due_for_alarm(&self, now_ms: u64) -> bool {
        !self.completed
            && self.alarm
            && self.due_at_ms <= now_ms
            && self.fired_for_due_ms != Some(self.due_at_ms)
    }
}

/// Estado de execução de um timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerStatus {
    Running,
    Paused,
    Finished,
}

/// Timer regressivo da ilha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IslandTimer {
    pub id: String,
    pub label: String,
    /// Duração total configurada em segundos.
    pub total_secs: u64,
    /// Segundos restantes no último tick ou ao pausar.
    pub remaining_secs: u64,
    /// Instante UTC (ms) em que o timer zera quando está `Running`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at_ms: Option<u64>,
    pub status: TimerStatus,
    /// Indica se o aviso de término já foi emitido.
    #[serde(default)]
    pub alert_fired: bool,
}

impl IslandTimer {
    /// Cria um novo timer já em execução a partir de `now_ms`.
    pub fn start_new(id: String, label: String, duration_secs: u64, now_ms: u64) -> Self {
        let clamped = duration_secs.max(1);
        let ends_at_ms = now_ms.saturating_add(clamped.saturating_mul(1_000));
        Self {
            id,
            label,
            total_secs: clamped,
            remaining_secs: clamped,
            ends_at_ms: Some(ends_at_ms),
            status: TimerStatus::Running,
            alert_fired: false,
        }
    }

    /// Segundos restantes em `now_ms`.
    pub fn remaining_at(&self, now_ms: u64) -> u64 {
        match self.status {
            TimerStatus::Running => match self.ends_at_ms {
                Some(ends_at) => ends_at.saturating_sub(now_ms).div_ceil(1_000),
                None => self.remaining_secs,
            },
            TimerStatus::Paused => self.remaining_secs,
            TimerStatus::Finished => 0,
        }
    }

    /// Pausa o timer em `now_ms`. Devolve `true` se houve alteração.
    pub fn pause(&mut self, now_ms: u64) -> bool {
        if self.status != TimerStatus::Running {
            return false;
        }
        let rem = self.remaining_at(now_ms);
        self.remaining_secs = rem;
        self.ends_at_ms = None;
        self.status = if rem == 0 {
            TimerStatus::Finished
        } else {
            TimerStatus::Paused
        };
        true
    }

    /// Retoma um timer pausado a partir de `now_ms`. Devolve `true` se houve alteração.
    pub fn resume(&mut self, now_ms: u64) -> bool {
        if self.status != TimerStatus::Paused || self.remaining_secs == 0 {
            return false;
        }
        self.ends_at_ms = Some(now_ms.saturating_add(self.remaining_secs.saturating_mul(1_000)));
        self.status = TimerStatus::Running;
        true
    }

    /// Adia/estende um timer por `duration` a partir de `now_ms`.
    pub fn snooze(&mut self, duration: SnoozeDuration, now_ms: u64) {
        let extra = duration.as_secs();
        self.total_secs = extra;
        self.remaining_secs = extra;
        self.ends_at_ms = Some(now_ms.saturating_add(duration.as_ms()));
        self.status = TimerStatus::Running;
        self.alert_fired = false;
    }

    /// Atualiza o estado para `now_ms` e devolve `true` se o timer acabou de
    /// vencer e deve disparar aviso.
    pub fn sync_at(&mut self, now_ms: u64) -> bool {
        if self.status == TimerStatus::Running {
            let rem = self.remaining_at(now_ms);
            self.remaining_secs = rem;
            if rem == 0 {
                self.status = TimerStatus::Finished;
                self.ends_at_ms = None;
            }
        }
        if self.status == TimerStatus::Finished && !self.alert_fired {
            self.alert_fired = true;
            true
        } else {
            false
        }
    }
}

/// Evento vencido pronto para virar aviso na ilha ou notificação do SO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueIslandEvent {
    Reminder(Reminder),
    Timer(IslandTimer),
}

/// Documento persistido de lembretes, timers e gaveta de arquivos da ilha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IslandStateDoc {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_seq")]
    pub next_reminder_seq: u64,
    #[serde(default = "default_seq")]
    pub next_timer_seq: u64,
    #[serde(default = "default_seq")]
    pub next_drawer_seq: u64,
    #[serde(default)]
    pub reminders: Vec<Reminder>,
    #[serde(default)]
    pub timers: Vec<IslandTimer>,
    #[serde(default)]
    pub drawer_files: Vec<DrawerFile>,
}

impl Default for IslandStateDoc {
    fn default() -> Self {
        Self {
            version: ISLAND_STATE_VERSION,
            next_reminder_seq: 1,
            next_timer_seq: 1,
            next_drawer_seq: 1,
            reminders: Vec::new(),
            timers: Vec::new(),
            drawer_files: Vec::new(),
        }
    }
}

impl IslandStateDoc {
    /// Garante que as sequências internas nunca colidam com IDs carregados do disco.
    fn normalize_sequences(&mut self) {
        let max_rem = self
            .reminders
            .iter()
            .filter_map(|r| r.id.strip_prefix("rem-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        if self.next_reminder_seq <= max_rem {
            self.next_reminder_seq = max_rem.saturating_add(1);
        }
        let max_timer = self
            .timers
            .iter()
            .filter_map(|t| t.id.strip_prefix("timer-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        if self.next_timer_seq <= max_timer {
            self.next_timer_seq = max_timer.saturating_add(1);
        }
        let max_drawer = self
            .drawer_files
            .iter()
            .filter_map(|f| f.id.strip_prefix("file-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        if self.next_drawer_seq <= max_drawer {
            self.next_drawer_seq = max_drawer.saturating_add(1);
        }
    }

    pub fn add_reminder(
        &mut self,
        text: String,
        due_at_ms: u64,
        repeat: ReminderRepeat,
        alarm: bool,
    ) -> Reminder {
        let id = format!("rem-{}", self.next_reminder_seq);
        self.next_reminder_seq = self.next_reminder_seq.saturating_add(1);
        let reminder = Reminder {
            id,
            text,
            due_at_ms,
            repeat,
            alarm,
            completed: false,
            fired_for_due_ms: None,
        };
        self.reminders.push(reminder.clone());
        self.sort_reminders();
        reminder
    }

    pub fn update_reminder(
        &mut self,
        id: &str,
        text: String,
        due_at_ms: u64,
        repeat: ReminderRepeat,
        alarm: bool,
    ) -> Option<Reminder> {
        let updated = {
            let item = self.reminders.iter_mut().find(|r| r.id == id)?;
            item.text = text;
            item.due_at_ms = due_at_ms;
            item.repeat = repeat;
            item.alarm = alarm;
            item.completed = false;
            item.fired_for_due_ms = None;
            item.clone()
        };
        self.sort_reminders();
        Some(updated)
    }

    pub fn remove_reminder(&mut self, id: &str) -> bool {
        let before = self.reminders.len();
        self.reminders.retain(|r| r.id != id);
        self.reminders.len() != before
    }

    pub fn snooze_reminder(
        &mut self,
        id: &str,
        duration: SnoozeDuration,
        now_ms: u64,
    ) -> Option<Reminder> {
        let updated = {
            let item = self.reminders.iter_mut().find(|r| r.id == id)?;
            item.snooze(duration, now_ms);
            item.clone()
        };
        self.sort_reminders();
        Some(updated)
    }

    pub fn complete_reminder(&mut self, id: &str, now_ms: u64) -> Option<Reminder> {
        let updated = {
            let item = self.reminders.iter_mut().find(|r| r.id == id)?;
            item.complete(now_ms);
            item.clone()
        };
        self.sort_reminders();
        Some(updated)
    }

    /// Próximo lembrete ativo (com alarme ligado) ordenado por horário.
    pub fn next_upcoming_reminder(&self) -> Option<&Reminder> {
        self.reminders
            .iter()
            .filter(|r| !r.completed && r.alarm)
            .min_by_key(|r| r.due_at_ms)
    }

    pub fn add_timer(&mut self, label: String, duration_secs: u64, now_ms: u64) -> IslandTimer {
        let id = format!("timer-{}", self.next_timer_seq);
        self.next_timer_seq = self.next_timer_seq.saturating_add(1);
        let timer = IslandTimer::start_new(id, label, duration_secs, now_ms);
        self.timers.push(timer.clone());
        timer
    }

    pub fn toggle_timer_pause(&mut self, id: &str, now_ms: u64) -> Option<IslandTimer> {
        let timer = self.timers.iter_mut().find(|t| t.id == id)?;
        let changed = match timer.status {
            TimerStatus::Running => timer.pause(now_ms),
            TimerStatus::Paused => timer.resume(now_ms),
            TimerStatus::Finished => false,
        };
        changed.then(|| timer.clone())
    }

    pub fn cancel_timer(&mut self, id: &str) -> bool {
        let before = self.timers.len();
        self.timers.retain(|t| t.id != id);
        self.timers.len() != before
    }

    pub fn snooze_timer(
        &mut self,
        id: &str,
        duration: SnoozeDuration,
        now_ms: u64,
    ) -> Option<IslandTimer> {
        let timer = self.timers.iter_mut().find(|t| t.id == id)?;
        timer.snooze(duration, now_ms);
        Some(timer.clone())
    }

    /// Timer principal exibido no chip da pílula: prioriza o timer `Running`
    /// com menor tempo restante; se nenhum estiver rodando, mostra o pausado.
    pub fn primary_timer(&self, now_ms: u64) -> Option<(&IslandTimer, u64)> {
        let running = self
            .timers
            .iter()
            .filter(|t| t.status == TimerStatus::Running)
            .map(|t| (t, t.remaining_at(now_ms)))
            .min_by_key(|(_, rem)| *rem);
        if running.is_some() {
            return running;
        }
        self.timers
            .iter()
            .filter(|t| t.status == TimerStatus::Paused)
            .map(|t| (t, t.remaining_secs))
            .min_by_key(|(_, rem)| *rem)
    }

    /// Avança timers e verifica lembretes vencidos em `now_ms`.
    /// Serve tanto para o tick de 1 s quanto para reconciliar itens vencidos
    /// enquanto o aplicativo estava fechado.
    pub fn collect_due_events(&mut self, now_ms: u64) -> Vec<DueIslandEvent> {
        let mut events = Vec::new();
        for timer in &mut self.timers {
            if timer.sync_at(now_ms) {
                events.push(DueIslandEvent::Timer(timer.clone()));
            }
        }
        for reminder in &mut self.reminders {
            if reminder.is_due_for_alarm(now_ms) {
                reminder.fired_for_due_ms = Some(reminder.due_at_ms);
                events.push(DueIslandEvent::Reminder(reminder.clone()));
            }
        }
        events
    }

    /// Copia `source` para dentro de `drawer_dir` (`<id>-<nome>`) sem alterar o
    /// arquivo original, respeitando o limite padrão de [`MAX_DRAWER_FILE_BYTES`].
    pub fn import_drawer_file(
        &mut self,
        source: &Path,
        drawer_dir: &Path,
        now_ms: u64,
    ) -> Result<DrawerFile, DrawerImportError> {
        self.import_drawer_file_with_limit(source, drawer_dir, now_ms, MAX_DRAWER_FILE_BYTES)
    }

    /// Variante de [`Self::import_drawer_file`] com limite configurável em bytes.
    pub fn import_drawer_file_with_limit(
        &mut self,
        source: &Path,
        drawer_dir: &Path,
        now_ms: u64,
        max_bytes: u64,
    ) -> Result<DrawerFile, DrawerImportError> {
        let meta = fs::metadata(source).map_err(|err| DrawerImportError::Io {
            path: source.to_owned(),
            source: err,
        })?;
        if meta.is_dir() {
            return Err(DrawerImportError::IsDirectory {
                path: source.to_owned(),
            });
        }
        if !meta.is_file() {
            return Err(DrawerImportError::NotAFile {
                path: source.to_owned(),
            });
        }
        let original_name = source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| DrawerImportError::InvalidFileName {
                path: source.to_owned(),
            })?;
        let reported_size = meta.len();
        if reported_size > max_bytes {
            return Err(DrawerImportError::TooLarge {
                name: original_name,
                size_bytes: reported_size,
                max_bytes,
            });
        }

        fs::create_dir_all(drawer_dir).map_err(|err| DrawerImportError::Io {
            path: drawer_dir.to_owned(),
            source: err,
        })?;

        let safe_name = sanitize_drawer_filename(&original_name);
        let mut id;
        let mut dest_path;
        loop {
            id = format!("file-{}", self.next_drawer_seq);
            self.next_drawer_seq = self.next_drawer_seq.saturating_add(1);
            dest_path = drawer_dir.join(format!("{id}-{safe_name}"));
            if !dest_path.exists() {
                break;
            }
        }

        let copied_bytes = {
            let src_file = fs::File::open(source).map_err(|err| DrawerImportError::Io {
                path: source.to_owned(),
                source: err,
            })?;
            let mut dst_file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest_path)
                .map_err(|err| DrawerImportError::Io {
                    path: dest_path.clone(),
                    source: err,
                })?;
            let mut limited = src_file.take(max_bytes.saturating_add(1));
            match io::copy(&mut limited, &mut dst_file) {
                Ok(n) if n > max_bytes => {
                    drop(dst_file);
                    let _ = fs::remove_file(&dest_path);
                    return Err(DrawerImportError::TooLarge {
                        name: original_name,
                        size_bytes: n,
                        max_bytes,
                    });
                }
                Ok(n) => {
                    if let Err(err) = dst_file.sync_all() {
                        drop(dst_file);
                        let _ = fs::remove_file(&dest_path);
                        return Err(DrawerImportError::Io {
                            path: dest_path,
                            source: err,
                        });
                    }
                    n
                }
                Err(err) => {
                    drop(dst_file);
                    let _ = fs::remove_file(&dest_path);
                    return Err(DrawerImportError::Io {
                        path: dest_path,
                        source: err,
                    });
                }
            }
        };

        let item = DrawerFile {
            id,
            name: original_name,
            size_bytes: copied_bytes,
            added_at_ms: now_ms,
            stored_path: dest_path,
        };
        self.drawer_files.insert(0, item.clone());
        Ok(item)
    }

    /// Busca um arquivo guardado na gaveta pelo ID.
    pub fn drawer_file(&self, id: &str) -> Option<&DrawerFile> {
        self.drawer_files.iter().find(|f| f.id == id)
    }

    /// Remove o registro da gaveta e apaga a cópia em disco (nunca toca no
    /// arquivo original).
    pub fn remove_drawer_file(
        &mut self,
        id: &str,
        drawer_dir: &Path,
    ) -> Result<Option<DrawerFile>, DrawerImportError> {
        let Some(pos) = self.drawer_files.iter().position(|f| f.id == id) else {
            return Ok(None);
        };
        let Some(file) = self.drawer_files.get(pos) else {
            return Ok(None);
        };
        let path = &file.stored_path;
        let valid_name = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(&format!("{id}-")));
        if path.parent() != Some(drawer_dir) || !valid_name {
            return Err(DrawerImportError::InvalidStoredPath {
                path: path.clone(),
            });
        }
        fs::remove_file(path).map_err(|source| DrawerImportError::Io {
            path: path.clone(),
            source,
        })?;
        Ok(Some(self.drawer_files.remove(pos)))
    }

    fn sort_reminders(&mut self) {
        self.reminders
            .sort_by_key(|r| (r.completed, r.due_at_ms, r.id.clone()));
    }
}

/// Pasta da gaveta de arquivos associada a um caminho de `island_state.json`.
pub fn drawer_dir_for_state_path(state_path: &Path) -> PathBuf {
    state_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(DRAWER_DIR_NAME)
}

/// Pasta padrão da gaveta de arquivos (`<data>/island_drawer`).
pub fn default_island_drawer_dir() -> Result<PathBuf, IslandStoreError> {
    default_island_state_path().map(|p| drawer_dir_for_state_path(&p))
}

/// Caminho padrão de `island_state.json` no diretório de dados do aplicativo.
pub fn default_island_state_path() -> Result<PathBuf, IslandStoreError> {
    if let Ok(override_path) = std::env::var("GSH_ISLAND_STATE_PATH") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    #[cfg(target_os = "linux")]
    let base = dirs::data_local_dir().map(|d| d.join("work.gorila.gshdesktop"));
    #[cfg(target_os = "macos")]
    let base = dirs::data_dir().map(|d| d.join("work.gorila.gshdesktop"));
    #[cfg(target_os = "windows")]
    let base = dirs::data_dir().map(|d| d.join("Gorila Software House").join("GSH Desktop"));
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let base = dirs::data_local_dir().map(|d| d.join("work.gorila.gshdesktop"));

    base.map(|dir| dir.join("island_state.json"))
        .ok_or(IslandStoreError::NoDataDir)
}

/// Lê o arquivo persistido da ilha. Arquivo ausente retorna documento vazio.
pub fn load_island_state(path: &Path) -> Result<IslandStateDoc, IslandStoreError> {
    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(IslandStateDoc::default());
        }
        Err(source) => {
            return Err(IslandStoreError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    let mut doc: IslandStateDoc =
        serde_json::from_str(&raw).map_err(|source| IslandStoreError::Parse {
            path: path.to_owned(),
            source,
        })?;
    doc.version = ISLAND_STATE_VERSION;
    doc.normalize_sequences();
    doc.sort_reminders();
    Ok(doc)
}

/// Persiste o documento de forma atômica (arquivo temporário + `rename`).
pub fn save_island_state(path: &Path, doc: &IslandStateDoc) -> Result<(), IslandStoreError> {
    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    let payload = serde_json::to_vec_pretty(doc)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| IslandStoreError::Io {
            path: parent.to_owned(),
            source,
        })?;
    }
    let temp_path = path.with_extension(format!(
        "json.tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let write_res = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(&payload)?;
        file.sync_all()?;
        fs::rename(&temp_path, path)
    })();
    if let Err(source) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(IslandStoreError::Io {
            path: path.to_owned(),
            source,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeticao_diaria_semanal_e_snooze_calculam_proxima_ocorrencia() {
        let base_ms: u64 = 1_767_261_600_000; // 2026-01-01 10:00:00 UTC

        // Sem repetição -> None e concluir marca completed.
        let mut once = Reminder {
            id: "rem-1".into(),
            text: "Reunião".into(),
            due_at_ms: base_ms,
            repeat: ReminderRepeat::None,
            alarm: true,
            completed: false,
            fired_for_due_ms: Some(base_ms),
        };
        assert_eq!(once.next_occurrence_ms(base_ms), None);
        once.complete(base_ms);
        assert!(once.completed);

        // Repetição diária -> +1 dia; se passou vários dias, pula para o próximo futuro.
        let mut daily = Reminder {
            id: "rem-2".into(),
            text: "Standup".into(),
            due_at_ms: base_ms,
            repeat: ReminderRepeat::Daily,
            alarm: true,
            completed: false,
            fired_for_due_ms: Some(base_ms),
        };
        assert_eq!(
            daily.next_occurrence_ms(base_ms),
            Some(base_ms + MS_PER_DAY)
        );
        // 3 dias e meio depois -> pula 4 dias.
        assert_eq!(
            daily.next_occurrence_ms(base_ms + 3 * MS_PER_DAY + 3_600_000),
            Some(base_ms + 4 * MS_PER_DAY)
        );
        daily.complete(base_ms);
        assert!(!daily.completed);
        assert_eq!(daily.due_at_ms, base_ms + MS_PER_DAY);
        assert_eq!(daily.fired_for_due_ms, None);

        // Repetição semanal -> +7 dias.
        let mut weekly = Reminder {
            id: "rem-3".into(),
            text: "Planejamento".into(),
            due_at_ms: base_ms,
            repeat: ReminderRepeat::Weekly,
            alarm: true,
            completed: false,
            fired_for_due_ms: Some(base_ms),
        };
        assert_eq!(
            weekly.next_occurrence_ms(base_ms),
            Some(base_ms + MS_PER_WEEK)
        );
        weekly.complete(base_ms);
        assert!(!weekly.completed);
        assert_eq!(weekly.due_at_ms, base_ms + MS_PER_WEEK);

        // Snooze 5 / 10 / 30 min.
        let now_ms = base_ms + 30_000;
        for (dur, expected_mins) in [
            (SnoozeDuration::Min5, 5),
            (SnoozeDuration::Min10, 10),
            (SnoozeDuration::Min30, 30),
        ] {
            let mut rem = Reminder {
                id: "rem-s".into(),
                text: "Beber água".into(),
                due_at_ms: base_ms,
                repeat: ReminderRepeat::None,
                alarm: true,
                completed: false,
                fired_for_due_ms: Some(base_ms),
            };
            rem.snooze(dur, now_ms);
            assert_eq!(rem.due_at_ms, now_ms + expected_mins * MS_PER_MINUTE);
            assert_eq!(rem.fired_for_due_ms, None);
            assert!(!rem.completed);
        }
    }

    #[test]
    fn contagem_do_timer_pausa_retomada_e_disparo() {
        let mut doc = IslandStateDoc::default();
        let t0 = 1_767_261_600_000;
        let timer = doc.add_timer("Pomodoro".into(), 10, t0);
        assert_eq!(timer.remaining_at(t0), 10);
        assert_eq!(timer.remaining_at(t0 + 4_000), 6);

        // Pausa aos 4s: restam 6s congelados mesmo o tempo passando.
        let paused = doc.toggle_timer_pause(&timer.id, t0 + 4_000).unwrap();
        assert_eq!(paused.status, TimerStatus::Paused);
        assert_eq!(paused.remaining_secs, 6);
        assert_eq!(paused.remaining_at(t0 + 20_000), 6);
        assert!(doc.collect_due_events(t0 + 20_000).is_empty());

        // Retoma em t0 + 20s: precisa zerar em t0 + 26s.
        let resumed = doc.toggle_timer_pause(&timer.id, t0 + 20_000).unwrap();
        assert_eq!(resumed.status, TimerStatus::Running);
        assert_eq!(resumed.remaining_at(t0 + 25_000), 1);
        assert!(doc.collect_due_events(t0 + 25_000).is_empty());

        // Ao zerar em t0 + 26s, dispara exatamente uma vez.
        let due = doc.collect_due_events(t0 + 26_000);
        assert_eq!(due.len(), 1);
        assert!(matches!(&due[0], DueIslandEvent::Timer(t) if t.id == timer.id && t.status == TimerStatus::Finished));
        assert!(doc.collect_due_events(t0 + 27_000).is_empty());
    }

    #[test]
    fn persistencia_round_trip_e_timers_vencidos_viram_aviso_ao_abrir() {
        let dir = std::env::temp_dir().join(format!(
            "gsh-island-store-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("island_state.json");

        // Arquivo inexistente -> documento vazio sem erro.
        assert_eq!(load_island_state(&path).unwrap(), IslandStateDoc::default());

        let t0 = 1_767_261_600_000;
        let mut doc = IslandStateDoc::default();
        let rem = doc.add_reminder(
            "Deploy".into(),
            t0 + 60_000,
            ReminderRepeat::Daily,
            true,
        );
        let expired_timer = doc.add_timer("Café".into(), 30, t0);
        let active_timer = doc.add_timer("Build".into(), 300, t0);
        save_island_state(&path, &doc).unwrap();

        // Reabre 2 minutos depois (app ficou fechado durante o vencimento).
        let mut reopened = load_island_state(&path).unwrap();
        assert_eq!(reopened.reminders.len(), 1);
        assert_eq!(reopened.reminders[0].id, rem.id);
        assert_eq!(reopened.timers.len(), 2);

        let reopen_ms = t0 + 120_000;
        let due = reopened.collect_due_events(reopen_ms);
        assert_eq!(due.len(), 2);
        assert!(due
            .iter()
            .any(|ev| matches!(ev, DueIslandEvent::Timer(t) if t.id == expired_timer.id)));
        assert!(due
            .iter()
            .any(|ev| matches!(ev, DueIslandEvent::Reminder(r) if r.id == rem.id)));

        // O segundo timer (300s) segue rodando com ~180s restantes.
        let still_running = reopened
            .timers
            .iter()
            .find(|t| t.id == active_timer.id)
            .unwrap();
        assert_eq!(still_running.status, TimerStatus::Running);
        assert_eq!(still_running.remaining_at(reopen_ms), 180);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copia_da_gaveta_preserva_conteudo_e_nao_altera_original() {
        let dir = std::env::temp_dir().join(format!(
            "gsh-island-drawer-copy-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let original = dir.join("relatorio.txt");
        let original_bytes = b"conteudo original intacto\nlinha 2\n";
        fs::write(&original, original_bytes).unwrap();

        let drawer_dir = dir.join(DRAWER_DIR_NAME);
        let mut doc = IslandStateDoc::default();
        let t0 = 1_767_261_600_000;
        let item = doc.import_drawer_file(&original, &drawer_dir, t0).unwrap();

        assert_eq!(item.name, "relatorio.txt");
        assert_eq!(item.size_bytes, original_bytes.len() as u64);
        assert_eq!(item.added_at_ms, t0);
        assert_ne!(item.stored_path, original);
        assert!(item.stored_path.starts_with(&drawer_dir));
        assert_eq!(fs::read(&item.stored_path).unwrap(), original_bytes);
        assert_eq!(fs::read(&original).unwrap(), original_bytes);

        // Alterar o original depois da cópia não altera a cópia guardada.
        fs::write(&original, b"alterado depois").unwrap();
        assert_eq!(fs::read(&item.stored_path).unwrap(), original_bytes);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nomes_duplicados_na_gaveta_nao_sobrescrevem() {
        let dir = std::env::temp_dir().join(format!(
            "gsh-island-drawer-dup-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let src_a = dir.join("a");
        let src_b = dir.join("b");
        fs::create_dir_all(&src_a).unwrap();
        fs::create_dir_all(&src_b).unwrap();

        let file_a = src_a.join("notas.md");
        let file_b = src_b.join("notas.md");
        fs::write(&file_a, b"primeira versao").unwrap();
        fs::write(&file_b, b"segunda versao").unwrap();

        let drawer_dir = dir.join(DRAWER_DIR_NAME);
        let mut doc = IslandStateDoc::default();
        let first = doc.import_drawer_file(&file_a, &drawer_dir, 1_000).unwrap();
        let second = doc.import_drawer_file(&file_b, &drawer_dir, 2_000).unwrap();

        assert_ne!(first.id, second.id);
        assert_ne!(first.stored_path, second.stored_path);
        assert_eq!(doc.drawer_files.len(), 2);
        assert_eq!(fs::read(&first.stored_path).unwrap(), b"primeira versao");
        assert_eq!(fs::read(&second.stored_path).unwrap(), b"segunda versao");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gaveta_recusa_diretorio_e_arquivo_acima_do_limite() {
        let dir = std::env::temp_dir().join(format!(
            "gsh-island-drawer-limits-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let sub_dir = dir.join("pasta_qualquer");
        fs::create_dir_all(&sub_dir).unwrap();

        let big_file = dir.join("grande.bin");
        fs::write(&big_file, vec![0xAB_u8; 64]).unwrap();

        let drawer_dir = dir.join(DRAWER_DIR_NAME);
        let mut doc = IslandStateDoc::default();

        // Diretório é recusado.
        let dir_err = doc
            .import_drawer_file(&sub_dir, &drawer_dir, 1_000)
            .unwrap_err();
        assert!(matches!(dir_err, DrawerImportError::IsDirectory { .. }));
        assert!(doc.drawer_files.is_empty());

        // Arquivo acima do limite é recusado e não deixa sobra no disco.
        let size_err = doc
            .import_drawer_file_with_limit(&big_file, &drawer_dir, 2_000, 32)
            .unwrap_err();
        assert!(matches!(
            size_err,
            DrawerImportError::TooLarge {
                size_bytes: 64,
                max_bytes: 32,
                ..
            }
        ));
        assert!(doc.drawer_files.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gaveta_persiste_round_trip_e_remover_apaga_copia() {
        let dir = std::env::temp_dir().join(format!(
            "gsh-island-drawer-rt-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let state_path = dir.join("island_state.json");
        let drawer_dir = drawer_dir_for_state_path(&state_path);
        let original = dir.join("diagrama.png");
        fs::write(&original, b"PNGDATA").unwrap();

        let mut doc = IslandStateDoc::default();
        let saved = doc
            .import_drawer_file(&original, &drawer_dir, 1_767_261_600_000)
            .unwrap();
        save_island_state(&state_path, &doc).unwrap();

        let mut reopened = load_island_state(&state_path).unwrap();
        assert_eq!(reopened.drawer_files.len(), 1);
        assert_eq!(reopened.drawer_files[0], saved);
        assert!(reopened.drawer_files[0].stored_path.exists());

        // Novo import após reload não colide no ID nem sobrescreve.
        let second = reopened
            .import_drawer_file(&original, &drawer_dir, 1_767_261_605_000)
            .unwrap();
        assert_ne!(second.id, saved.id);
        assert_ne!(second.stored_path, saved.stored_path);

        // Remover apaga a cópia em disco e preserva o arquivo original.
        let removed = reopened
            .remove_drawer_file(&saved.id, &drawer_dir)
            .unwrap()
            .unwrap();
        assert!(!removed.stored_path.exists());
        assert!(original.exists());
        assert_eq!(reopened.drawer_files.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
