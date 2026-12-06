//! Caminho, leitura e a última configuração válida.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::ConfigError;
use crate::migrate::{migrate_if_needed, MigrationOutcome};
use crate::schema::Config;

/// Pasta do GSH na home (a mesma do `status.sock` e do `storage_root`).
const GSH_DIR: &str = ".gsh";
const FILE_NAME: &str = "config.toml";

/// `~/.gsh/config.toml`.
pub fn default_path() -> Result<PathBuf, ConfigError> {
    dirs::home_dir()
        .map(|home| home.join(GSH_DIR).join(FILE_NAME))
        .ok_or(ConfigError::NoHome)
}

/// Lê o arquivo. Ausente = padrões (o arquivo não é criado).
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    load_with_migration(path, None)
}

/// Lê o arquivo em `path`, rodando antes [`migrate_if_needed`] quando
/// `flutter_candidates` é `Some`. Com `None`, não tenta migrar.
pub fn load_with_migration(
    path: &Path,
    flutter_candidates: Option<&[PathBuf]>,
) -> Result<Config, ConfigError> {
    if let Some(candidates) = flutter_candidates {
        migrate_if_needed(path, candidates)?;
    }
    match fs::read_to_string(path) {
        Ok(text) => parse(path, &text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(source) => Err(ConfigError::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Decodifica o texto do arquivo; `path` só entra no erro.
pub fn parse(path: &Path, text: &str) -> Result<Config, ConfigError> {
    let text = gsh_core::strip_bom(text);
    let config: Config = toml::from_str(text).map_err(|e| {
        let (line, column) = e
            .span()
            .map(|span| line_column(text, span.start))
            .map_or((None, None), |(l, c)| (Some(l), Some(c)));
        ConfigError::Parse {
            path: path.to_owned(),
            line,
            column,
            cause: e.message().to_owned(),
        }
    })?;
    config
        .normalized()
        .map_err(|(key, value)| ConfigError::NonFinite {
            path: path.to_owned(),
            key,
            value,
        })
}

/// Linha e coluna (1-based, coluna em caracteres) do byte `offset`.
fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before.get(line_start..).map_or(0, |s| s.chars().count()) + 1;
    (line, column)
}

/// Estado do arquivo no disco que o polling compara. `None` = não existe.
/// O tamanho entra junto do mtime para pegar duas gravações no mesmo tick de
/// um sistema de arquivos de resolução grossa.
pub(crate) type Fingerprint = Option<(SystemTime, u64)>;

pub(crate) fn fingerprint(path: &Path) -> Fingerprint {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Configuração corrente de um arquivo. Recarga com erro mantém a última
/// válida.
pub struct ConfigStore {
    path: PathBuf,
    current: Config,
    seen: Fingerprint,
}

impl fmt::Debug for ConfigStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigStore")
            .field("path", &self.path)
            .field("current", &self.current)
            .field("seen", &self.seen)
            .finish()
    }
}

impl ConfigStore {
    /// Abre o arquivo em `path` sem migrar. Com arquivo inválido, o store fica
    /// com os padrões e o erro volta junto, para a UI avisar.
    pub fn open(path: impl Into<PathBuf>) -> (Self, Result<(), ConfigError>) {
        let (store, result) = Self::open_with_migration(path, None);
        (store, result.map(|_| ()))
    }

    /// Abre o arquivo em `path`, rodando antes [`migrate_if_needed`] quando
    /// `flutter_candidates` é `Some` (ou pulando a migração com `None`).
    /// Se a migração ou a leitura falhar, o store começa nos padrões e devolve
    /// o erro junto.
    pub fn open_with_migration(
        path: impl Into<PathBuf>,
        flutter_candidates: Option<&[PathBuf]>,
    ) -> (Self, Result<Option<MigrationOutcome>, ConfigError>) {
        let mut store = Self {
            path: path.into(),
            current: Config::default(),
            seen: None,
        };
        if let Some(candidates) = flutter_candidates {
            match migrate_if_needed(&store.path, candidates) {
                Ok(outcome) => {
                    let result = store.reload().map(|_| Some(outcome));
                    return (store, result);
                }
                Err(err) => return (store, Err(err)),
            }
        }
        let result = store.reload().map(|_| None);
        (store, result)
    }

    /// Relê o arquivo. `Ok` troca a configuração corrente; `Err` a mantém.
    pub fn reload(&mut self) -> Result<&Config, ConfigError> {
        // Stat antes de ler: se o arquivo mudar no meio, o próximo poll vê um
        // fingerprint diferente e relê.
        self.seen = fingerprint(&self.path);
        self.current = load(&self.path)?;
        Ok(&self.current)
    }

    pub fn current(&self) -> &Config {
        &self.current
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Fingerprint do arquivo na última leitura.
    pub(crate) fn seen(&self) -> Fingerprint {
        self.seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_column_is_one_based_and_counts_chars() {
        let text = "a = 1\nção = x\n";
        assert_eq!(line_column(text, 0), (1, 1));
        assert_eq!(line_column(text, 6), (2, 1));
        // "ção = " tem 6 caracteres e 8 bytes.
        assert_eq!(line_column(text, 6 + 8), (2, 7));
        // Offset fora do texto não estoura.
        assert_eq!(line_column(text, 999).0, 3);
    }

    #[test]
    fn default_path_ends_in_gsh_config_toml() {
        let path = default_path().unwrap();
        assert!(path.ends_with(Path::new(".gsh").join("config.toml")));
    }

    #[test]
    fn parse_error_display_carries_path_and_position() {
        let err = parse(Path::new("/x/config.toml"), "a = \n").unwrap_err();
        let shown = err.to_string();
        assert!(shown.starts_with("/x/config.toml:1:"), "{shown}");
    }
}
