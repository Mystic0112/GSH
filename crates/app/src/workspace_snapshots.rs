#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use iced::widget::{container, row, Space};
    use iced::{Alignment, Element, Fill, Settings, Size};
    use iced_test::simulator::Simulator;

    use crate::material::Material;
    use crate::{
        farm::FarmCounts, labels, material, pane_close_dialog, rail, theme, topbar,
        workspace_settings_dialog as dialog,
    };
    use gsh_core::workspace::{Workspace, WorkspaceList};

    #[test]
    #[ignore = "gera capturas dark/light do seletor de realms aberto e fechado em /tmp/gsh-realms-shots"]
    fn capture_realm_selector_dark_light_open_closed() {
        let directory = std::env::var_os("GSH_SHOTS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("gsh-realms-shots"));
        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
        std::fs::create_dir_all(&directory).expect("realm screenshot directory");
        let mut workspaces = rail::default_workspace_list();
        let _ = workspaces.open_folder("/tmp/realms-project");
        let mut simulator_settings = Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::font_body(),
            ..Default::default()
        };
        for material in [
            crate::material::Material::Solid,
            crate::material::Material::Glass,
        ] {
            crate::material::force_for_test(material);
            for (variant, iced_theme) in [
                (theme::ThemeVariant::Dark, iced::Theme::Dark),
                (theme::ThemeVariant::Light, iced::Theme::Light),
            ] {
                theme::set_active(variant);
                for (open, state) in [(false, "closed"), (true, "open")] {
                    let view = rail::view(
                        &workspaces,
                        |_| (),
                        rail::RailActions {
                            show_gsh: true,
                            keep_awake: rail::KeepAwakeStatus::default(),
                            update_version: None,
                            new_workspace_menu_open: false,
                            on_new_workspace_menu: |_| (),
                            on_toggle_keep_awake: (),
                            on_download_update: (),
                            on_dismiss_update: (),
                            on_settings: (),
                            workspace_menu_open: None,
                            on_workspace_menu: no_op,
                            realm_menu_open: open,
                            realm_manager_open: false,
                            realm_editor_open: false,
                            realm_name: "",
                            realm_is_rename: false,
                            realm_name_error: false,
                            pending_realm_delete: None,
                            on_realm_action: |_| (),
                        },
                    );
                    simulator_settings.default_font = theme::font_body();
                    let mut simulator = Simulator::with_size(
                        simulator_settings.clone(),
                        Size::new(252.0, 620.0),
                        view,
                    );
                    let material_name = if material == crate::material::Material::Glass {
                        "glass"
                    } else {
                        "solid"
                    };
                    let target = directory.join(format!(
                        "realms-{material_name}-{state}-{}.png",
                        if variant == theme::ThemeVariant::Dark {
                            "dark"
                        } else {
                            "light"
                        }
                    ));
                    let generated = target.with_file_name(format!(
                        "{}-tiny-skia.png",
                        target
                            .file_stem()
                            .and_then(|name| name.to_str())
                            .unwrap_or("realm")
                    ));
                    simulator
                        .snapshot(&iced_theme)
                        .expect("realm rail snapshot")
                        .matches_image(&target)
                        .expect("write realm screenshot");
                    std::fs::rename(generated, target).expect("rename realm screenshot");
                }
            }
        }
        crate::material::reset_for_test();
    }

    fn capture<'a, M: Clone + 'a>(name: &str, view: Element<'a, M>) {
        std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
        let settings = Settings {
            fonts: theme::EMBEDDED_FONTS
                .iter()
                .map(|font| (*font).into())
                .collect(),
            default_font: theme::font_body(),
            ..Default::default()
        };
        let mut simulator = Simulator::with_size(settings, Size::new(1024.0, 720.0), view);
        let target = std::env::temp_dir().join("gsh-shots").join(name);
        let generated = target.with_file_name(format!(
            "{}-tiny-skia.png",
            target
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("snapshot")
        ));
        std::fs::create_dir_all(target.parent().unwrap_or_else(|| Path::new("/tmp")))
            .expect("snapshot directory");
        let _ = std::fs::remove_file(&target);
        let _ = std::fs::remove_file(&generated);
        simulator
            .snapshot(&iced::Theme::Dark)
            .expect("snapshot render")
            .matches_image(&target)
            .expect("snapshot write");
        std::fs::rename(generated, target).expect("snapshot rename");
    }

    fn no_op(_: usize, _: rail::WorkspaceMenuAction) {}

    #[test]
    fn capture_workspace_settings_menu_close_and_avatar_snapshots() {
        theme::set_active(theme::ThemeVariant::Dark);
        let draft = dialog::Draft {
            id: Some("ws-1".into()),
            name: "GSH Desktop".into(),
            path: PathBuf::from("/home/helio/projetos/gsh"),
            color: 0xFF6E56CF,
            image: None,
        };
        let edit = pane_close_dialog::modal(dialog::view(&draft).map(|_| ()), (), ());
        capture("gsh-ws-dialog.png", edit);
        let mut create = draft.clone();
        create.id = None;
        create.name = "meu-projeto".into();
        create.path = PathBuf::from("/home/helio/projetos/meu-projeto");
        create.color = dialog::PALETTE.get(2).copied().unwrap_or_default();
        let new = pane_close_dialog::modal(dialog::view(&create).map(|_| ()), (), ());
        capture("gsh-ws-dialog-novo.png", new);

        let close = pane_close_dialog::confirm(
            labels::WORKSPACE_CLOSE_TITLE.to_owned(),
            labels::WORKSPACE_CLOSE_MESSAGE.to_owned(),
            labels::WORKSPACE_CLOSE_CONFIRM,
            (),
            (),
            (),
        );
        capture("gsh-ws-fechar.png", close);

        let avatar = PathBuf::from(
            "/home/heliodev/projetos/GSH-wt/ui3/crates/app/assets/branding/gsh_logo.png",
        );
        let workspaces = WorkspaceList::new(vec![
            Workspace::from_path("ws-1", "/workspace/azul").with_color(Some(0xFF2F6FF0)),
            Workspace::from_path("ws-2", "/workspace/verde")
                .with_color(Some(0xFF3FB868))
                .with_image_path(Some(avatar)),
            Workspace::from_path("ws-3", "/workspace/rosa").with_color(Some(0xFFD6409F)),
        ]);
        let menu = rail::view(
            &workspaces,
            |_| (),
            rail::RailActions {
                show_gsh: true,
                keep_awake: rail::KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: false,
                on_new_workspace_menu: |_| (),
                on_toggle_keep_awake: (),
                on_download_update: (),
                on_dismiss_update: (),
                on_settings: (),
                workspace_menu_open: Some(1),
                on_workspace_menu: no_op,
                realm_menu_open: false,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| (),
            },
        );
        capture("gsh-ws-menu.png", menu);
        let rail = rail::view(
            &workspaces,
            |_| (),
            rail::RailActions {
                show_gsh: true,
                keep_awake: rail::KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: false,
                on_new_workspace_menu: |_| (),
                on_toggle_keep_awake: (),
                on_download_update: (),
                on_dismiss_update: (),
                on_settings: (),
                workspace_menu_open: None,
                on_workspace_menu: no_op,
                realm_menu_open: false,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| (),
            },
        );
        capture("gsh-ws-rail-cores.png", rail);
        let plus = rail::view(
            &workspaces,
            |_| (),
            rail::RailActions {
                show_gsh: true,
                keep_awake: rail::KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: true,
                on_new_workspace_menu: |_| (),
                on_toggle_keep_awake: (),
                on_download_update: (),
                on_dismiss_update: (),
                on_settings: (),
                workspace_menu_open: None,
                on_workspace_menu: no_op,
                realm_menu_open: false,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| (),
            },
        );
        capture("gsh-plus-menu.png", plus);
    }

    #[test]
    fn capture_files_menu_and_viewer_snapshots() {
        theme::set_active(theme::ThemeVariant::Dark);
        let menu = crate::file_tree_context_menu::context_menu(
            Path::new("/workspace/src"),
            true,
            false,
            true,
            true,
        );
        capture("gsh-files-menu.png", menu);

        let source = "---\nname: agente-demo\ndescription: Revisa markdown.\ntags:\n  - rust\n  - ui\n---\n# Arquivo\n\nUma prévia Markdown com [link](https://example.com).";
        let frontmatter = crate::file_viewer_assets::split_frontmatter(source).unwrap();
        let markdown = iced::widget::markdown::Content::parse(&frontmatter.body);
        let viewer = crate::file_viewer_view::source_preview(
            Path::new("/workspace/agent.md"),
            Some(Path::new("/workspace")),
            source,
            Some(&markdown),
            None,
            true,
        );
        capture("gsh-files-viewer.png", viewer);
    }

    #[test]
    fn capture_file_find_quick_open_and_overview_ruler() {
        theme::set_active(theme::ThemeVariant::Dark);
        let mut editor = crate::editor_pane::EditorPane::new(
            PathBuf::from("/workspace/src/main.rs"),
            "fn main() {\n    let value = needle;\n    needle();\n}\n".to_owned(),
        );
        let _ = editor.update(crate::editor_pane::EditorMsg::FindOpen);
        let _ = editor.update(crate::editor_pane::EditorMsg::FindQuery(
            "needle".to_owned(),
        ));
        capture("gsh-files-find.png", editor.view().map(|_| ()));

        let mut finder = crate::file_finder_palette::State::from_files(
            PathBuf::from("/workspace"),
            vec![
                "src/main.rs".into(),
                "docs/readme.md".into(),
                "src/editor.rs".into(),
            ],
        );
        let generation = finder.generation.wrapping_add(1);
        let _ = finder.apply(crate::file_finder_palette::Action::Query("read".into()));
        let _ = finder.apply(crate::file_finder_palette::Action::DebouncedQuery(
            "read".into(),
            generation,
        ));
        capture(
            "gsh-files-quickopen.png",
            crate::file_finder_palette::view(&finder).map(|_| ()),
        );

        let ruler = iced::widget::canvas(crate::editor_overview_ruler::Ruler {
            line_count: 100,
            marks: vec![
                crate::editor_overview_ruler::Mark {
                    line: 12,
                    lane: 0,
                    color: theme::palette().accent,
                },
                crate::editor_overview_ruler::Mark {
                    line: 51,
                    lane: 0,
                    color: theme::palette().accent_text,
                },
                crate::editor_overview_ruler::Mark {
                    line: 85,
                    lane: 2,
                    color: theme::palette().error,
                },
            ],
            on_jump: |_| (),
        })
        .width(8)
        .height(Fill);
        let code = iced::widget::column![
            iced::widget::text(" 1  use std::path::Path;"),
            iced::widget::text(" 2  fn parse(input: &str) {"),
            iced::widget::text(" 3      let value = input;"),
            iced::widget::text(" 4  }"),
        ]
        .spacing(5);
        let ruler_view: Element<'_, ()> = row![
            container(code).width(Fill).padding(18),
            container(ruler).height(Fill).padding([18, 60]),
        ]
        .height(Fill)
        .into();
        capture("gsh-files-ruler.png", ruler_view);
    }

    #[test]
    fn capture_empty_rail_and_topbar_snapshots() {
        material::force_for_test(Material::Solid);
        theme::set_active(theme::ThemeVariant::Dark);

        let empty_workspaces = rail::default_workspace_list();
        let empty_rail = rail::view(
            &empty_workspaces,
            |_| (),
            rail::RailActions {
                show_gsh: true,
                keep_awake: rail::KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: false,
                on_new_workspace_menu: |_| (),
                on_toggle_keep_awake: (),
                on_download_update: (),
                on_dismiss_update: (),
                on_settings: (),
                workspace_menu_open: None,
                on_workspace_menu: no_op,
                realm_menu_open: false,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| (),
            },
        );
        capture("gsh-rail-vazio.png", empty_rail);

        let bar = topbar::view(
            topbar::TopbarProps {
                workspace_title: labels::WORKSPACE_GSH,
                rail_open: true,
                files_open: true,
                counts: FarmCounts {
                    working: 1,
                    waiting: 1,
                    idle: 2,
                },
                waiting_queue: Vec::new(),
                island_width: 0.0,
            },
            || Space::new().into(),
            topbar::TopbarActions {
                on_toggle_rail: (),
                on_toggle_files: None,
                on_chat: Some(()),
                on_farm: Some(()),
                on_browser: None,
                on_harness: Some(()),
                on_agent_graph: Some(()),
                on_localsend: Some(()),
                on_assistant: None,
                assistant_on: false,
                app_menus: Vec::new(),
                app_menu_open: false,
                on_toggle_app_menu: (),
                on_close_app_menu: (),
            },
        );
        let full_topbar: Element<'_, ()> = row![
            container(bar).width(Fill),
            topbar::window_controls((), (), ()),
        ]
        .align_y(Alignment::Center)
        .into();
        capture("gsh-topbar.png", full_topbar);
        material::reset_for_test();
    }
}
