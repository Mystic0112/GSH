use super::super::*;
use crate::material::{self, Material};
use iced::Size;
use iced_test::simulator::Simulator;

fn capture(name: &str, size: Size, view: Element<'_, Msg>, snapshot_theme: iced::Theme) {
    use std::path::PathBuf;

    let settings = iced::Settings {
        fonts: theme::EMBEDDED_FONTS
            .iter()
            .map(|font| (*font).into())
            .collect(),
        default_font: theme::font_body(),
        ..Default::default()
    };
    let mut simulator = Simulator::with_size(settings, size, view);
    let directory = std::env::var_os("GSH_SHOTS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("gsh-shots"));
    std::fs::create_dir_all(&directory).expect("snapshot directory");
    let target = directory.join(format!("{name}.png"));
    let generated = directory.join(format!("{name}-tiny-skia.png"));
    simulator
        .snapshot(&snapshot_theme)
        .expect("snapshot render")
        .matches_image(&target)
        .expect("snapshot write");
    std::fs::rename(generated, target).expect("rename snapshot");
}

#[test]
#[ignore = "gera capturas da POC Liquid Glass para revisão visual"]
fn capture_liquid_glass_snapshots() {
    std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
    for (variant, suffix, snapshot_theme) in [
        (theme::ThemeVariant::Dark, "dark", iced::Theme::Dark),
        (theme::ThemeVariant::Light, "light", iced::Theme::Light),
    ] {
        theme::set_active(variant);
        material::force_for_test(Material::Glass);
        for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
            let shell = super::test_shell();
            capture(
                &format!("gsh-glass-shell-{suffix}-{}", width as u32),
                Size::new(width, height),
                shell.view(),
                snapshot_theme.clone(),
            );
        }

        let mut shell = super::test_shell();
        shell.realm_menu_open = true;
        capture(
            &format!("gsh-glass-shell-realms-{suffix}"),
            Size::new(1280.0, 720.0),
            shell.view(),
            snapshot_theme.clone(),
        );

        let shell = super::test_shell();
        let rail = rail::view(
            &shell.workspaces,
            |_| Msg::ToggleRail,
            rail::RailActions {
                show_gsh: shell.settings.current.show_gsh,
                keep_awake: rail::KeepAwakeStatus::default(),
                update_version: None,
                new_workspace_menu_open: false,
                on_new_workspace_menu: |_| Msg::ToggleRail,
                on_toggle_keep_awake: Msg::ToggleRail,
                on_download_update: Msg::ToggleRail,
                on_dismiss_update: Msg::ToggleRail,
                on_settings: Msg::ToggleRail,
                workspace_menu_open: None,
                on_workspace_menu: |_, _| Msg::ToggleRail,
                realm_menu_open: false,
                realm_manager_open: false,
                realm_editor_open: false,
                realm_name: "",
                realm_is_rename: false,
                realm_name_error: false,
                pending_realm_delete: None,
                on_realm_action: |_| Msg::ToggleRail,
            },
        );
        capture(
            &format!("gsh-glass-rail-{suffix}"),
            Size::new(theme::RAIL_WIDTH, 720.0),
            rail,
            snapshot_theme.clone(),
        );

        let topbar = topbar::view(
            TopbarProps {
                workspace_title: labels::WORKSPACE_GSH,
                rail_open: true,
                files_open: false,
                counts: farm::FarmCounts::default(),
                waiting_queue: Vec::new(),
                island_width: 0.0,
            },
            || Space::new().into(),
            topbar::TopbarActions {
                on_toggle_rail: Msg::ToggleRail,
                on_toggle_files: None,
                on_chat: None,
                on_farm: None,
                on_browser: None,
                on_harness: None,
                on_agent_graph: None,
                on_localsend: None,
                on_assistant: None,
                assistant_on: false,
                app_menus: Vec::new(),
                app_menu_open: false,
                on_toggle_app_menu: Msg::ToggleRail,
                on_close_app_menu: Msg::ToggleRail,
            },
        );
        let topbar = iced::widget::row![
            iced::widget::container(topbar).width(Fill),
            topbar::window_controls(
                Msg::WindowMinimize,
                Msg::WindowToggleMaximize,
                Msg::WindowCloseButton,
            ),
        ]
        .align_y(iced::Alignment::Center);
        capture(
            &format!("gsh-glass-topbar-{suffix}"),
            Size::new(1280.0, theme::TOPBAR_HEIGHT),
            topbar.into(),
            snapshot_theme.clone(),
        );
    }
    material::reset_for_test();
}
