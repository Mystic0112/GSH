use gsh_core::workspace::{RemoteLocation, Workspace, WorkspaceList, WorkspaceRef};
use serde::{Deserialize, Serialize};

use super::LayoutDoc;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct SystemWorkspace {
    id: String,
    name: String,
    git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_path: Option<std::path::PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remote: Option<RemoteLocation>,
    #[serde(default)]
    realm_id: String,
    index: usize,
    active: bool,
}

impl LayoutDoc {
    pub fn save_workspaces(&mut self, list: &WorkspaceList) {
        self.workspaces.clear();
        self.active_workspace = 0;
        self.workspace_names.clear();
        self.workspace_colors.clear();
        self.workspace_images.clear();
        self.workspace_realms.clear();
        self.system_workspaces.clear();
        self.realms = list.realms().to_vec();
        self.active_realm = list.active_realm_id().to_owned();
        for (index, workspace) in list.items().iter().enumerate() {
            let active = index == list.selected_index();
            if let Some(path) = &workspace.path {
                if active {
                    self.active_workspace = self.workspaces.len();
                }
                self.workspaces.push(path.clone());
                self.workspace_realms
                    .insert(path.clone(), workspace.realm_id.clone());
                self.workspace_names
                    .insert(path.clone(), workspace.name.clone());
                if let Some(color) = workspace.color {
                    self.workspace_colors.insert(path.clone(), color);
                }
                if let Some(image) = &workspace.image_path {
                    self.workspace_images.insert(path.clone(), image.clone());
                }
            } else {
                self.system_workspaces.push(SystemWorkspace {
                    id: workspace.id.clone(),
                    name: workspace.name.clone(),
                    git_branch: workspace.git_branch.clone(),
                    color: workspace.color,
                    image_path: workspace.image_path.clone(),
                    remote: workspace.remote.clone(),
                    realm_id: workspace.realm_id.clone(),
                    index,
                    active,
                });
            }
        }
    }

    pub fn restore_workspaces(&self) -> WorkspaceList {
        let mut workspaces: Vec<_> = self
            .workspaces
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let mut workspace = Workspace::from_path(format!("ws-{}", index + 1), path);
                if let Some(name) = self.workspace_names.get(path) {
                    workspace.name.clone_from(name);
                }
                workspace.color = self.workspace_colors.get(path).copied();
                workspace.image_path = self.workspace_images.get(path).cloned();
                workspace.realm_id = self
                    .workspace_realms
                    .get(path)
                    .cloned()
                    .unwrap_or_else(|| gsh_core::workspace::DEFAULT_REALM_ID.into());
                workspace
            })
            .collect();
        let mut active_id = workspaces
            .get(self.active_workspace)
            .map(|workspace| workspace.id.clone());
        for system in &self.system_workspaces {
            // The workspace list reserves "ws-" IDs for local projects.
            if system.id.is_empty()
                || system.id.starts_with("ws-")
                || workspaces.iter().any(|workspace| workspace.id == system.id)
            {
                continue;
            }
            let index = system.index.min(workspaces.len());
            let mut workspace = system.remote.clone().map_or_else(
                || Workspace::system(&system.id, &system.name, system.git_branch.clone()),
                |remote| Workspace::remote(&system.id, &system.name, remote),
            );
            workspace = workspace
                .with_color(system.color)
                .with_image_path(system.image_path.clone());
            workspace.realm_id = if system.realm_id.is_empty() {
                gsh_core::workspace::DEFAULT_REALM_ID.into()
            } else {
                system.realm_id.clone()
            };
            workspaces.insert(index, workspace);
            if system.active {
                active_id = Some(system.id.clone());
            }
        }
        let active = active_id
            .and_then(|id| workspaces.iter().position(|workspace| workspace.id == id))
            .unwrap_or(0);
        let mut list = WorkspaceList::new(workspaces);
        let _ = list.select(active);
        list.restore_realms(self.realms.clone(), &self.active_realm);
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_workspace_groups_are_ignored_and_session_references_survive() {
        let temp = tempfile::tempdir().unwrap();
        let first_path = temp.path().join("first");
        let second_path = temp.path().join("second");
        let first = Workspace::from_path("ws-1", &first_path);
        let system = Workspace::system("system", "Terminal", None);
        let chat_context = SessionContext {
            workspace: Some(first.reference()),
        };
        let terminal_context = SessionContext {
            workspace: Some(system.reference()),
        };
        let mut list = WorkspaceList::new(vec![
            first,
            system,
            Workspace::from_path("ws-2", &second_path),
        ]);
        let _ = list.select(1);
        let mut doc = crate::pane_tree::PaneTree::default().snapshot();
        doc.save_workspaces(&list);
        doc.chat_sessions.push((7, "existing-session".into()));
        doc.chat_contexts.insert(7, chat_context.clone());
        doc.terminal_contexts.insert(1, terminal_context.clone());

        let clean = serde_json::to_value(doc).unwrap();
        let mut legacy = clean.clone();
        legacy["workspace_realms"] =
            serde_json::json!({(first_path.to_string_lossy().into_owned()): "Trabalho"});
        legacy["active_channel"] = serde_json::json!("Trabalho");
        legacy["channel_state"] = serde_json::json!({"active": "work", "channels": []});
        legacy["system_workspaces"][0]["realm"] = serde_json::json!("Pessoal");
        legacy["chat_contexts"]["7"]["channel"] = serde_json::json!("work");
        legacy["terminal_contexts"]["1"]["channel"] = serde_json::json!("personal");

        let decoded: LayoutDoc = serde_json::from_value(legacy).unwrap();
        let mut restored = decoded.restore_workspaces();
        assert_eq!(restored.items(), list.items());
        assert_eq!(restored.active(), list.active());
        assert_eq!(
            restored.select(2).and_then(|ws| ws.path.as_deref()),
            Some(second_path.as_path())
        );
        assert_eq!(decoded.chat_contexts.get(&7), Some(&chat_context));
        assert_eq!(decoded.terminal_contexts.get(&1), Some(&terminal_context));
        let mut reencoded = serde_json::to_value(decoded).unwrap();
        reencoded
            .as_object_mut()
            .unwrap()
            .remove("workspace_realms");
        let mut expected = clean;
        expected.as_object_mut().unwrap().remove("workspace_realms");
        assert_eq!(reencoded, expected);
    }

    #[test]
    fn workspace_avatar_metadata_survives_layout_roundtrip_and_old_layout_defaults() {
        let path = std::path::PathBuf::from("/tmp/avatar-project");
        let workspace = Workspace::from_path("ws-1", &path)
            .with_color(Some(0xFF2F6FF0))
            .with_image_path(Some("/tmp/avatar.webp".into()));
        let list = WorkspaceList::new(vec![workspace]);
        let mut doc = crate::pane_tree::PaneTree::default().snapshot();
        doc.save_workspaces(&list);
        let encoded = serde_json::to_vec(&doc).expect("layout serializes");
        let doc: crate::layout_store::LayoutDoc =
            serde_json::from_slice(&encoded).expect("layout reloads");
        let restored = doc.restore_workspaces();
        let restored = restored.items().first().expect("workspace restored");
        assert_eq!(restored.color, Some(0xFF2F6FF0));
        assert_eq!(
            restored.image_path.as_deref(),
            Some(std::path::Path::new("/tmp/avatar.webp"))
        );

        let old = serde_json::to_value(crate::pane_tree::PaneTree::default().snapshot())
            .expect("serialize layout");
        let mut old = old;
        old.as_object_mut()
            .expect("layout object")
            .remove("workspace_colors");
        old.as_object_mut()
            .expect("layout object")
            .remove("workspace_images");
        let parsed: crate::layout_store::LayoutDoc =
            serde_json::from_value(old).expect("old layout loads");
        assert!(parsed.workspace_colors.is_empty());
        assert!(parsed.workspace_images.is_empty());
    }

    #[test]
    fn remote_workspace_host_and_folder_survive_layout_roundtrip() {
        let workspace = Workspace::remote(
            "remote-1",
            "Projeto remoto",
            RemoteLocation {
                host_name: "Servidor de build".into(),
                target: "dev@example.test".into(),
                socket: "/home/dev/.gsh/run/gsh-server.sock".into(),
                path: "/srv/projetos/app".into(),
                port: 2202,
                identity_file: Some("/home/dev/.ssh/workspace_key".into()),
            },
        );
        let mut list = WorkspaceList::new(vec![
            Workspace::system("gsh", "GSH Desktop", None),
            workspace,
        ]);
        let _ = list.select(1);
        let mut doc = crate::pane_tree::PaneTree::default().snapshot();
        doc.save_workspaces(&list);
        let encoded = serde_json::to_vec(&doc).expect("layout serializes");
        let decoded: LayoutDoc = serde_json::from_slice(&encoded).expect("layout loads");
        let restored = decoded.restore_workspaces();
        let remote = restored.items().get(1).expect("remote workspace restored");
        assert_eq!(
            remote.kind,
            gsh_core::workspace::WorkspaceKind::RemoteProject
        );
        assert_eq!(
            remote.remote.as_ref().map(|location| location.port),
            Some(2202)
        );
        assert_eq!(
            remote
                .remote
                .as_ref()
                .and_then(|location| location.identity_file.as_deref()),
            Some("/home/dev/.ssh/workspace_key")
        );
        assert_eq!(
            remote
                .remote
                .as_ref()
                .map(|location| location.path.as_str()),
            Some("/srv/projetos/app")
        );
        assert_eq!(
            remote
                .remote
                .as_ref()
                .map(|location| location.target.as_str()),
            Some("dev@example.test")
        );
    }
}
