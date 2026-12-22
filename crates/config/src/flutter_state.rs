//! Leitura do estado do GSH Desktop Flutter (JsonStateStore).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::{ConfigError, JsonParseCause};
use crate::migrate::read_migration_file;

#[derive(Debug)]
pub struct FlutterState {
    pub workspaces: Vec<FlutterWorkspace>,
    pub active_workspace: usize,
    pub realms: Vec<FlutterRealm>,
    pub active_realm: String,
}

#[derive(Debug)]
pub struct FlutterWorkspace {
    pub path: PathBuf,
    pub name: Option<String>,
    pub realm_id: Option<String>,
    pub layout: Option<FlutterLayout>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlutterRealm {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlutterProject {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub realm_id: String,
    pub created_at: i64,
    pub order: i64,
}

#[derive(Debug, Deserialize)]
pub struct FlutterLayout {
    v: u32,
    pub tree: FlutterPane,
    pub focused: Option<String>,
    pub sessions: BTreeMap<String, FlutterTab>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum FlutterPane {
    Leaf {
        id: String,
        tabs: Vec<String>,
        active: String,
    },
    Split {
        dir: FlutterDirection,
        frac: f32,
        a: Box<FlutterPane>,
        b: Box<FlutterPane>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlutterDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FlutterTab {
    Terminal {
        cwd: Option<PathBuf>,
        sub: Option<PathBuf>,
        title: Option<String>,
        label: Option<String>,
    },
    #[serde(alias = "neovim", alias = "file_engine", alias = "notebook")]
    Viewer {
        path: PathBuf,
    },
    Chat {
        sid: Option<String>,
    },
    Redis {
        conn: String,
    },
    Mongo {
        conn: String,
        collection: String,
    },
    Farm,
    AgentGraph,
    Harness,
    #[serde(other)]
    Unsupported,
}

#[derive(Deserialize)]
struct Project {
    id: String,
    path: PathBuf,
    name: Option<String>,
    #[serde(rename = "realm")]
    realm_id: Option<String>,
    #[serde(rename = "createdAt", default)]
    created_at: i64,
    #[serde(default)]
    order: i64,
}

/// Candidatos são caminhos de settings, para compartilhar a busca da migração
/// existente. Cada importação usa os arquivos de uma única pasta state.
pub fn load(candidates: &[PathBuf]) -> Result<Option<FlutterState>, ConfigError> {
    for dir in candidates.iter().filter_map(|path| path.parent()) {
        if let Some(state) = load_dir(dir)? {
            return Ok(Some(state));
        }
    }
    Ok(None)
}

pub fn load_dir(dir: &Path) -> Result<Option<FlutterState>, ConfigError> {
    let project_path = dir.join("projects.json");
    let Some(projects) = read_store(&project_path)? else {
        return Ok(None);
    };
    let realms = read_store(&dir.join("realms.json"))?.unwrap_or_default();
    let active_realm = realms.get("__active__").and_then(Value::as_str);
    let selection_realm = active_realm
        .filter(|id| {
            *id == "default"
                || realms
                    .values()
                    .any(|entry| entry.get("id").and_then(Value::as_str) == Some(*id))
        })
        .unwrap_or("default");
    let legacy_selection = projects.get("__last_selected__").and_then(Value::as_str);
    let selected = projects
        .get(&format!("__last_selected__::{selection_realm}"))
        .and_then(Value::as_str)
        .or(legacy_selection);
    let mut entries = projects
        .values()
        .filter(|value| value.is_object())
        .map(|value| {
            serde_json::from_value::<Project>(value.clone())
                .map_err(|err| json_error(&project_path, err))
        })
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|p| (p.order, p.created_at));

    let layout_path = dir.join("layouts.json");
    let layouts = read_store(&layout_path)?.unwrap_or_default();
    let mut active_workspace = None;
    let mut first_in_active_realm = None;
    let mut first_default = None;
    let mut workspaces = Vec::new();
    let mut seen = HashSet::new();
    for project in entries {
        if !project.path.is_absolute() || !seen.insert(project.path.clone()) {
            continue;
        }
        let raw = layouts
            .get(&project.id)
            .or_else(|| project.path.to_str().and_then(|path| layouts.get(path)));
        let layout = raw
            .map(|value| decode_layout(&layout_path, value))
            .transpose()?
            .flatten();
        let project_realm = project.realm_id.as_deref().unwrap_or("default");
        if project_realm == selection_realm
            && (selected == Some(project.id.as_str())
                || selected.is_some_and(|s| Path::new(s) == project.path))
        {
            active_workspace = Some(workspaces.len());
        }
        if project_realm == selection_realm {
            first_in_active_realm.get_or_insert(workspaces.len());
        }
        if project_realm == "default" {
            first_default.get_or_insert(workspaces.len());
        }
        workspaces.push(FlutterWorkspace {
            path: project.path,
            name: project.name,
            realm_id: project.realm_id,
            layout,
        });
    }
    Ok((!workspaces.is_empty()).then_some(FlutterState {
        workspaces,
        active_workspace: active_workspace
            .or(first_in_active_realm)
            .or(first_default)
            .unwrap_or(0),
        realms: {
            let mut realms = realms
                .values()
                .filter_map(|entry| {
                    Some(FlutterRealm {
                        id: entry.get("id")?.as_str()?.to_owned(),
                        name: entry.get("name")?.as_str()?.to_owned(),
                        created_at: entry.get("createdAt").and_then(Value::as_i64).unwrap_or(0),
                        order: entry.get("order").and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect::<Vec<_>>();
            realms.sort_by_key(|realm| (realm.order, realm.created_at));
            if !realms.iter().any(|realm| realm.id == "default") {
                realms.push(FlutterRealm {
                    id: "default".into(),
                    name: "Default".into(),
                    created_at: 0,
                    order: 0,
                });
            }
            realms
        },
        active_realm: selection_realm.to_owned(),
    }))
}

/// Atualiza os stores Flutter no formato JsonStateStore, preservando campos não reconhecidos.
pub fn save_realms(
    candidates: &[PathBuf],
    realms: &[FlutterRealm],
    active_realm: &str,
    projects: &[FlutterProject],
) -> Result<(), ConfigError> {
    let Some(dir) = candidates
        .iter()
        .filter_map(|path| path.parent())
        .find(|dir| dir.join("projects.json").exists() || dir.join("realms.json").exists())
        .or_else(|| candidates.first().and_then(|path| path.parent()))
    else {
        return Ok(());
    };
    let realms_path = dir.join("realms.json");
    let mut realm_data = read_store(&realms_path)?.unwrap_or_default();
    realm_data.retain(|key, value| {
        if key == "__active__" {
            return true;
        }
        let Some(id) = value.get("id").and_then(Value::as_str) else {
            return true;
        };
        realms.iter().any(|realm| realm.id == id)
    });
    for realm in realms {
        realm_data.insert(realm.id.clone(), serde_json::json!({
            "id": realm.id, "name": realm.name, "createdAt": realm.created_at, "order": realm.order
        }));
    }
    realm_data.insert("__active__".into(), Value::String(active_realm.into()));
    write_store(&realms_path, realm_data)?;

    let projects_path = dir.join("projects.json");
    let Some(mut project_data) = read_store(&projects_path)? else {
        return Ok(());
    };
    let mut saved = HashSet::new();
    for value in project_data.values_mut() {
        if !value.is_object() {
            continue;
        }
        let Some(path) = value.get("path").and_then(Value::as_str) else {
            continue;
        };
        let project_path = Path::new(path);
        if let Some(project) = projects
            .iter()
            .find(|project| project.path.as_path() == project_path)
        {
            if let Some(object) = value.as_object_mut() {
                object.insert("realm".into(), Value::String(project.realm_id.clone()));
                object.insert("name".into(), Value::String(project.name.clone()));
            }
            saved.insert(project.path.clone());
        }
    }
    for project in projects
        .iter()
        .filter(|project| !saved.contains(&project.path))
    {
        let mut id = project.id.clone();
        if project_data.contains_key(&id) {
            id = format!("gsh-{id}");
        }
        if project_data.contains_key(&id) {
            continue;
        }
        project_data.insert(
            id,
            serde_json::json!({
                "id": project.id, "path": project.path, "name": project.name,
                "realm": project.realm_id, "createdAt": project.created_at, "order": project.order
            }),
        );
    }
    write_store(&projects_path, project_data)
}

fn write_store(path: &Path, data: Map<String, Value>) -> Result<(), ConfigError> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or_else(|| invalid(path, JsonParseCause::InvalidData))?;
    std::fs::create_dir_all(parent).map_err(|_| invalid(path, JsonParseCause::InvalidData))?;
    let temp = path.with_extension("json.tmp");
    let mut file =
        std::fs::File::create(&temp).map_err(|_| invalid(path, JsonParseCause::InvalidData))?;
    let value = serde_json::json!({"version": 1, "data": data});
    file.write_all(
        &serde_json::to_vec_pretty(&value)
            .map_err(|_| invalid(path, JsonParseCause::InvalidData))?,
    )
    .map_err(|_| invalid(path, JsonParseCause::InvalidData))?;
    file.sync_all()
        .map_err(|_| invalid(path, JsonParseCause::InvalidData))?;
    std::fs::rename(&temp, path).map_err(|_| invalid(path, JsonParseCause::InvalidData))
}

fn decode_layout(path: &Path, stored: &Value) -> Result<Option<FlutterLayout>, ConfigError> {
    let encoded = stored
        .as_str()
        .ok_or_else(|| invalid(path, JsonParseCause::InvalidData))?;
    let value: Value = serde_json::from_str(encoded).map_err(|err| json_error(path, err))?;
    // Flutter can persist a rail toggle before a workspace has a pane tree.
    if value.get("tree").is_none()
        && value
            .get("worktreesExpanded")
            .is_some_and(Value::is_boolean)
    {
        return Ok(None);
    }
    let layout: FlutterLayout =
        serde_json::from_value(value).map_err(|err| json_error(path, err))?;
    if layout.v != 1 {
        return Err(invalid(path, JsonParseCause::UnsupportedVersion));
    }
    Ok(Some(layout))
}

fn read_store(path: &Path) -> Result<Option<Map<String, Value>>, ConfigError> {
    let Some(text) = read_migration_file(path)? else {
        return Ok(None);
    };
    #[derive(Deserialize)]
    struct Store {
        version: u32,
        data: Map<String, Value>,
    }
    let store: Store =
        serde_json::from_str(gsh_core::strip_bom(&text)).map_err(|err| json_error(path, err))?;
    if store.version != 1 {
        return Err(invalid(path, JsonParseCause::UnsupportedVersion));
    }
    Ok(Some(store.data))
}

fn invalid(path: &Path, cause: JsonParseCause) -> ConfigError {
    ConfigError::JsonParse {
        path: path.to_owned(),
        line: None,
        column: None,
        cause,
    }
}

fn json_error(path: &Path, err: serde_json::Error) -> ConfigError {
    ConfigError::JsonParse {
        path: path.to_owned(),
        line: Some(err.line()).filter(|line| *line > 0),
        column: Some(err.column()).filter(|column| *column > 0),
        cause: JsonParseCause::from_category(err.classify()),
    }
}

#[cfg(test)]
mod realm_store_tests {
    use super::*;

    #[test]
    fn reads_and_writes_flutter_realms_and_project_memberships_without_dropping_unknown_fields() {
        let dir = std::env::temp_dir().join(format!("gsh-realms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("test state directory");
        // Caminho absoluto em qualquer plataforma (`/tmp/...` não é absoluto no Windows).
        let project_path = dir.join("project");
        let projects = serde_json::json!({"version":1,"data":{
            "project":{"id":"p1","path":project_path,"name":"Project","realm":"old","custom":42},
            "__last_selected__":"p1"
        }});
        let realms = serde_json::json!({"version":1,"data":{
            "default":{"id":"default","name":"Default","createdAt":0,"order":0,"custom":"keep"},
            "old":{"id":"old","name":"Old","createdAt":1,"order":1},
            "__active__":"old",
            "extension":"keep"
        }});
        std::fs::write(dir.join("projects.json"), projects.to_string()).expect("projects state");
        std::fs::write(dir.join("realms.json"), realms.to_string()).expect("realm state");
        let candidates = vec![dir.join("settings.json")];
        let state = load(&candidates)
            .expect("load state")
            .expect("state exists");
        assert_eq!(state.active_realm, "old");
        assert_eq!(state.workspaces[0].realm_id.as_deref(), Some("old"));
        let new_realms = vec![
            FlutterRealm {
                id: "default".into(),
                name: "Default".into(),
                created_at: 0,
                order: 0,
            },
            FlutterRealm {
                id: "team".into(),
                name: "Team".into(),
                created_at: 1,
                order: 1,
            },
        ];
        save_realms(
            &candidates,
            &new_realms,
            "default",
            &[
                FlutterProject {
                    id: "p1".into(),
                    path: project_path.clone(),
                    name: "Project".into(),
                    realm_id: "default".into(),
                    created_at: 0,
                    order: 0,
                },
                FlutterProject {
                    id: "ws-1".into(),
                    path: PathBuf::from("/tmp/new-project"),
                    name: "New".into(),
                    realm_id: "team".into(),
                    created_at: 1,
                    order: 1,
                },
            ],
        )
        .expect("save state");
        let stored_realms: Value =
            serde_json::from_slice(&std::fs::read(dir.join("realms.json")).expect("read realms"))
                .expect("valid realms");
        let stored_projects: Value = serde_json::from_slice(
            &std::fs::read(dir.join("projects.json")).expect("read projects"),
        )
        .expect("valid projects");
        assert_eq!(stored_realms["data"]["extension"], "keep");
        assert_eq!(stored_realms["data"]["__active__"], "default");
        assert!(stored_realms["data"]["old"].is_null());
        assert_eq!(stored_projects["data"]["project"]["realm"], "default");
        assert_eq!(stored_projects["data"]["project"]["custom"], 42);
        assert_eq!(stored_projects["data"]["ws-1"]["path"], "/tmp/new-project");
        assert_eq!(stored_projects["data"]["ws-1"]["realm"], "team");
        let _ = std::fs::remove_dir_all(dir);
    }
}
