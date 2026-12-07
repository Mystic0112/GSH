//! Modelo de workspace do domínio (`Project` e `WorkspaceKind` em
//! `project.dart` do app Flutter).
//!
//! Puro, sem I/O e sem UI: deriva nome e inicial a partir do caminho da pasta
//! e mantém a lista em memória com seleção ativa.

use std::path::{Path, PathBuf};

use crate::tabs::basename;

mod layout;
mod model;

pub use self::RemoteWorkspaceLocation as RemoteLocation;
pub use layout::{PaneCreated, TabClosed, WorkspaceEditor, WorkspaceState};
pub use model::{WorkspaceError, Workspaces};

pub const DEFAULT_REALM_ID: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Realm {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub order: i64,
}

impl Realm {
    pub fn default_realm() -> Self {
        Self {
            id: DEFAULT_REALM_ID.into(),
            name: "Default".into(),
            created_at: 0,
            order: 0,
        }
    }
}

/// Natureza de um workspace no rail (`WorkspaceKind` em `project.dart`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceKind {
    /// Workspace ancorado numa pasta local do sistema de arquivos.
    Project,
    /// Workspace sintético sem pasta local obrigatória (ex.: terminal de sistema).
    SystemTerminal,
    /// Pasta hospedada remotamente, acessada por SSH e gsh-server.
    RemoteProject,
}

/// Endereço persistido de uma pasta workspace hospedada remotamente.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoteWorkspaceLocation {
    pub host_name: String,
    pub target: String,
    pub socket: String,
    pub path: String,
    #[serde(default = "default_remote_ssh_port")]
    pub port: u16,
    #[serde(default)]
    pub identity_file: Option<String>,
}

fn default_remote_ssh_port() -> u16 {
    22
}

/// A saved workspace is located by its folder, or by its system ID when it has no folder.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceRef {
    Project(PathBuf),
    System(String),
}

/// Um workspace exibido no rail lateral (`Project` em `project.dart`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub path: Option<PathBuf>,
    pub git_branch: Option<String>,
    /// Cor de fundo do avatar (ARGB).
    pub color: Option<u32>,
    /// Caminho da imagem do avatar.
    pub image_path: Option<PathBuf>,
    pub kind: WorkspaceKind,
    pub remote: Option<RemoteWorkspaceLocation>,
    pub realm_id: String,
}

impl Workspace {
    /// Cria um workspace sintético (sem pasta de projeto associada).
    pub fn system(
        id: impl Into<String>,
        name: impl Into<String>,
        git_branch: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            path: None,
            git_branch,
            color: None,
            image_path: None,
            kind: WorkspaceKind::SystemTerminal,
            remote: None,
            realm_id: DEFAULT_REALM_ID.into(),
        }
    }

    /// Cria um workspace de projeto a partir do caminho da pasta (`nome = basename(pasta)`).
    pub fn from_path(id: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        let path_buf = path.into();
        let name = folder_display_name(&path_buf);
        Self {
            id: id.into(),
            name,
            path: Some(path_buf),
            git_branch: None,
            color: None,
            image_path: None,
            kind: WorkspaceKind::Project,
            remote: None,
            realm_id: DEFAULT_REALM_ID.into(),
        }
    }

    /// Cria um workspace remoto persistente (o caminho pertence ao host).
    pub fn remote(
        id: impl Into<String>,
        name: impl Into<String>,
        location: RemoteWorkspaceLocation,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            path: None,
            git_branch: None,
            color: None,
            image_path: None,
            kind: WorkspaceKind::RemoteProject,
            remote: Some(location),
            realm_id: DEFAULT_REALM_ID.into(),
        }
    }

    /// Define ou atualiza a branch git associada ao workspace.
    pub fn with_branch(mut self, branch: impl Into<String>) -> Self {
        self.git_branch = Some(branch.into());
        self
    }

    /// Define o caminho da pasta associado ao workspace.
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn with_color(mut self, color: Option<u32>) -> Self {
        self.color = color;
        self
    }

    pub fn with_image_path(mut self, path: Option<PathBuf>) -> Self {
        self.image_path = path;
        self
    }

    pub fn reference(&self) -> WorkspaceRef {
        self.path.as_ref().map_or_else(
            || WorkspaceRef::System(self.id.clone()),
            |path| WorkspaceRef::Project(path.clone()),
        )
    }

    /// Inicial em maiúsculo para o avatar do rail (`Project.initial` no Flutter).
    pub fn initial(&self) -> String {
        self.name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }
}

/// Extrai o nome de exibição da pasta (último segmento não vazio do caminho).
pub fn folder_display_name(path: &Path) -> String {
    if let Some(os_name) = path.file_name() {
        let name = os_name.to_string_lossy();
        if !name.is_empty() {
            return name.into_owned();
        }
    }
    let raw = path.to_string_lossy();
    let base = basename(&raw);
    if base.is_empty() {
        raw.into_owned()
    } else {
        base
    }
}

/// Coleção pura de workspaces com controle do item selecionado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceList {
    items: Vec<Workspace>,
    selected: usize,
    next_id: u64,
    realms: Vec<Realm>,
    active_realm_id: String,
}

impl WorkspaceList {
    /// Cria uma lista de workspaces a partir dos itens iniciais, selecionando o primeiro.
    pub fn new(items: Vec<Workspace>) -> Self {
        let next_id = u64::try_from(items.len()).unwrap_or(0).saturating_add(1);
        Self {
            items,
            selected: 0,
            next_id,
            realms: vec![Realm::default_realm()],
            active_realm_id: DEFAULT_REALM_ID.into(),
        }
    }

    /// Fatia com todos os workspaces registrados.
    pub fn items(&self) -> &[Workspace] {
        &self.items
    }

    pub fn realms(&self) -> &[Realm] {
        &self.realms
    }
    pub fn workspace_count_in_realm(&self, id: &str) -> usize {
        self.items
            .iter()
            .filter(|workspace| workspace.realm_id == id)
            .count()
    }
    pub fn active_realm_id(&self) -> &str {
        &self.active_realm_id
    }
    pub fn active_realm(&self) -> Option<&Realm> {
        self.realms
            .iter()
            .find(|realm| realm.id == self.active_realm_id)
    }
    pub fn visible_indices(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, workspace)| {
                (workspace.kind == WorkspaceKind::SystemTerminal
                    || workspace.realm_id == self.active_realm_id)
                    .then_some(index)
            })
            .collect()
    }
    pub fn set_active_realm(&mut self, id: &str) -> bool {
        if !self.realms.iter().any(|realm| realm.id == id) {
            return false;
        }
        self.active_realm_id = id.to_owned();
        if self.items.get(self.selected).is_none_or(|workspace| {
            workspace.kind != WorkspaceKind::SystemTerminal && workspace.realm_id != id
        }) {
            self.selected = self.visible_indices().first().copied().unwrap_or(0);
        }
        true
    }
    pub fn create_realm(&mut self, id: String, name: String) -> bool {
        let name = name.trim();
        if id.trim().is_empty()
            || name.is_empty()
            || name.chars().count() > 48
            || name.chars().any(char::is_control)
            || self
                .realms
                .iter()
                .any(|realm| realm.id == id || realm.name.eq_ignore_ascii_case(name))
        {
            return false;
        }
        self.realms.push(Realm {
            id,
            name: name.into(),
            created_at: 0,
            order: self.realms.len() as i64,
        });
        true
    }
    pub fn rename_realm(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 48
            || name.chars().any(char::is_control)
            || self
                .realms
                .iter()
                .any(|realm| realm.id != id && realm.name.eq_ignore_ascii_case(name))
        {
            return false;
        }
        let Some(realm) = self.realms.iter_mut().find(|realm| realm.id == id) else {
            return false;
        };
        realm.name = name.into();
        true
    }
    pub fn delete_realm(&mut self, id: &str) -> bool {
        if id == DEFAULT_REALM_ID || !self.realms.iter().any(|realm| realm.id == id) {
            return false;
        }
        for workspace in &mut self.items {
            if workspace.realm_id == id {
                workspace.realm_id = DEFAULT_REALM_ID.into();
            }
        }
        self.realms.retain(|realm| realm.id != id);
        if self.active_realm_id == id {
            self.active_realm_id = DEFAULT_REALM_ID.into();
            self.selected = self.visible_indices().first().copied().unwrap_or(0);
        }
        true
    }
    pub fn assign_workspace_realm(&mut self, index: usize, id: &str) -> bool {
        if !self.realms.iter().any(|realm| realm.id == id) {
            return false;
        }
        let Some(workspace) = self.items.get_mut(index) else {
            return false;
        };
        workspace.realm_id = id.into();
        let moved_selected_out =
            index == self.selected && workspace.realm_id != self.active_realm_id;
        if moved_selected_out {
            self.selected = self.visible_indices().first().copied().unwrap_or(0);
        }
        true
    }
    pub fn restore_realms(&mut self, realms: Vec<Realm>, active: &str) {
        self.realms = realms;
        if !self.realms.iter().any(|realm| realm.id == DEFAULT_REALM_ID) {
            self.realms.push(Realm::default_realm());
        }
        self.realms
            .sort_by_key(|realm| (realm.order, realm.created_at));
        for workspace in &mut self.items {
            if !self
                .realms
                .iter()
                .any(|realm| realm.id == workspace.realm_id)
            {
                workspace.realm_id = DEFAULT_REALM_ID.into();
            }
        }
        self.active_realm_id = if self.realms.iter().any(|realm| realm.id == active) {
            active.into()
        } else {
            DEFAULT_REALM_ID.into()
        };
        if self.items.get(self.selected).is_none_or(|workspace| {
            workspace.kind != WorkspaceKind::SystemTerminal
                && workspace.realm_id != self.active_realm_id
        }) {
            self.selected = self.visible_indices().first().copied().unwrap_or(0);
        }
    }

    /// Índice do workspace atualmente selecionado.
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// Workspace selecionado.
    pub fn active(&self) -> Option<&Workspace> {
        self.items.get(self.selected).filter(|workspace| {
            workspace.kind == WorkspaceKind::SystemTerminal
                || workspace.realm_id == self.active_realm_id
        })
    }

    /// Seleciona o workspace pelo índice, caso esteja dentro dos limites.
    pub fn select(&mut self, index: usize) -> Option<&Workspace> {
        let workspace = self.items.get(index)?;
        let realm_id = workspace.realm_id.clone();
        let is_system = workspace.kind == WorkspaceKind::SystemTerminal;
        if !is_system && realm_id != self.active_realm_id {
            let _ = self.set_active_realm(&realm_id);
        }
        self.selected = index;
        self.items.get(index)
    }

    /// Abre uma pasta como workspace: se já existir um workspace com o mesmo
    /// caminho, apenas o seleciona; senão cria um novo, adiciona ao final e o
    /// seleciona, retornando o índice selecionado.
    pub fn open_folder(&mut self, path: impl Into<PathBuf>) -> usize {
        let path_buf = path.into();
        if let Some(existing_idx) = self
            .items
            .iter()
            .position(|ws| ws.path.as_ref() == Some(&path_buf))
        {
            let _ = self.select(existing_idx);
            return existing_idx;
        }

        let id = format!("ws-{}", self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        let mut workspace = Workspace::from_path(id, path_buf);
        workspace.realm_id.clone_from(&self.active_realm_id);
        self.items.push(workspace);
        let new_idx = self.items.len().saturating_sub(1);
        let _ = self.select(new_idx);
        new_idx
    }

    /// Adiciona ou seleciona um workspace remoto identificado pelo host e pasta.
    pub fn open_remote(&mut self, workspace: Workspace) -> usize {
        if let Some(remote) = workspace.remote.as_ref() {
            if let Some(index) = self.items.iter().position(|item| {
                item.remote.as_ref().is_some_and(|existing| {
                    existing.target == remote.target
                        && existing.socket == remote.socket
                        && existing.path == remote.path
                })
            }) {
                let _ = self.select(index);
                return index;
            }
        }
        let mut workspace = workspace;
        workspace.realm_id.clone_from(&self.active_realm_id);
        self.items.push(workspace);
        let index = self.items.len().saturating_sub(1);
        let _ = self.select(index);
        index
    }

    /// Atualiza o nome visível de um item do rail. Nomes vazios são recusados.
    pub fn rename(&mut self, index: usize, name: &str) -> bool {
        let name = name.trim();
        let Some(workspace) = self.items.get_mut(index) else {
            return false;
        };
        if name.is_empty() {
            return false;
        }
        workspace.name = name.to_owned();
        true
    }

    /// Atualiza a aparência do avatar de um workspace.
    pub fn set_avatar(
        &mut self,
        index: usize,
        color: Option<u32>,
        image_path: Option<PathBuf>,
    ) -> bool {
        let Some(workspace) = self.items.get_mut(index) else {
            return false;
        };
        workspace.color = color;
        workspace.image_path = image_path;
        true
    }

    /// Remove um item sem tocar nos arquivos da pasta e mantém a seleção válida.
    pub fn remove(&mut self, index: usize) -> Option<Workspace> {
        if index >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(index);
        self.selected = match (self.items.len(), self.selected) {
            (0, _) => 0,
            (_, selected) if selected > index => selected - 1,
            (len, selected) if selected >= len => len - 1,
            (_, selected) => selected,
        };
        Some(removed)
    }
}
