//! Aba Tasks da lateral direita, seguindo o painel Flutter.

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length, Padding};
use std::path::PathBuf;

use crate::{
    labels,
    tasks::{TaskDefinition, TaskRun},
    theme,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Reload,
    Tick,
    CreateConfig,
    OpenComposeEngine(PathBuf),
    GenerateCompose(PathBuf, crate::task_discovery::ComposeEngine),
    CycleProfile(String),
    Start(String),
    Stop(String),
    Restart(String),
    SendKey(String, String),
}

pub fn view(
    definitions: Vec<TaskDefinition>,
    runs: Vec<TaskRun>,
    error: Option<String>,
    has_config: bool,
    compose_file: Option<PathBuf>,
    choose_engine_for: Option<&PathBuf>,
    profiles: &std::collections::BTreeMap<String, usize>,
) -> Element<'static, Message> {
    let header = row![
        text(labels::ICON_PLAY_ARROW)
            .font(theme::FONT_ICON)
            .size(crate::tokens::TypeRole::Px14.size()),
        text(labels::TASKS_SECTION).size(crate::tokens::TypeRole::Px11.size()),
        iced::widget::Space::new().width(Fill),
        button(
            text(labels::ICON_REFRESH)
                .font(theme::FONT_ICON)
                .size(crate::tokens::TypeRole::Px14.size())
        )
        .padding(5)
        .on_press(Message::Reload)
    ]
    .spacing(7)
    .align_y(Alignment::Center);
    let mut body = column![container(header).height(34).padding(Padding::from([8, 12]))].spacing(4);
    if let Some(message) = error {
        body = body.push(
            text(message)
                .size(crate::tokens::TypeRole::Px11.size())
                .color(theme::palette().error),
        );
    }
    if let Some(path) = compose_file {
        body = body.push(
            button(text(labels::TASKS_GENERATE_COMPOSE).size(crate::tokens::TypeRole::Px11.size()))
                .padding([5, 9])
                .on_press(Message::OpenComposeEngine(path.clone())),
        );
        if choose_engine_for == Some(&path) {
            body = body.push(
                text(labels::TASKS_COMPOSE_ENGINE)
                    .size(crate::tokens::TypeRole::Px11.size())
                    .color(theme::palette().text3),
            );
            body = body.push(
                column![
                    row![
                        button(
                            text(labels::TASKS_DOCKER_COMPOSE)
                                .size(crate::tokens::TypeRole::Px10.size())
                        )
                        .padding([4, 6])
                        .on_press(Message::GenerateCompose(
                            path.clone(),
                            crate::task_discovery::ComposeEngine::Docker
                        )),
                        button(
                            text(labels::TASKS_DOCKER_COMPOSE_LEGACY)
                                .size(crate::tokens::TypeRole::Px10.size())
                        )
                        .padding([4, 6])
                        .on_press(Message::GenerateCompose(
                            path.clone(),
                            crate::task_discovery::ComposeEngine::DockerLegacy
                        )),
                    ]
                    .spacing(4),
                    row![
                        button(
                            text(labels::TASKS_PODMAN_COMPOSE)
                                .size(crate::tokens::TypeRole::Px10.size())
                        )
                        .padding([4, 6])
                        .on_press(Message::GenerateCompose(
                            path.clone(),
                            crate::task_discovery::ComposeEngine::Podman
                        )),
                        button(
                            text(labels::TASKS_PODMAN_COMPOSE_LEGACY)
                                .size(crate::tokens::TypeRole::Px10.size())
                        )
                        .padding([4, 6])
                        .on_press(Message::GenerateCompose(
                            path,
                            crate::task_discovery::ComposeEngine::PodmanLegacy
                        )),
                    ]
                    .spacing(4),
                ]
                .spacing(4),
            );
        }
    }
    if definitions.is_empty() {
        body = body.push(
            container(
                text(labels::TASKS_EMPTY)
                    .size(crate::tokens::TypeRole::Px12.size())
                    .color(theme::palette().text3),
            )
            .padding(12),
        );
        if !has_config {
            body = body.push(
                button(
                    text(labels::TASKS_CREATE_CONFIG).size(crate::tokens::TypeRole::Px11.size()),
                )
                .padding([5, 9])
                .on_press(Message::CreateConfig),
            );
        }
    } else {
        for task in &definitions {
            let active = runs
                .iter()
                .find(|run| run.task_id == task.id)
                .is_some_and(|run| matches!(run.status.as_str(), "running" | "stopping"));
            let active_run = runs.iter().find(|run| {
                run.task_id == task.id && matches!(run.status.as_str(), "running" | "stopping")
            });
            let profile_index = profiles
                .get(&task.id)
                .copied()
                .unwrap_or(0)
                .min(task.profiles.len().saturating_sub(1));
            let profile_control = task
                .profiles
                .get(profile_index)
                .filter(|_| task.profiles.len() > 1)
                .map(|profile| {
                    button(
                        text(format!(
                            "{} · {}",
                            labels::TASKS_SWITCH_PROFILE,
                            profile.name
                        ))
                        .size(crate::tokens::TypeRole::Px10.size()),
                    )
                    .padding([4, 6])
                    .on_press(Message::CycleProfile(task.id.clone()))
                });
            let actions = if active {
                let run_id = active_run.map_or_else(String::new, |run| run.id.clone());
                let controls = row![
                    button(text(labels::TASKS_STOP).size(crate::tokens::TypeRole::Px11.size()))
                        .padding([4, 8])
                        .on_press(Message::Stop(run_id.clone())),
                    button(text(labels::TASKS_RESTART).size(crate::tokens::TypeRole::Px11.size()))
                        .padding([4, 8])
                        .on_press(Message::Restart(run_id.clone()))
                ]
                .spacing(4);
                let controls = task
                    .interactive_keys
                    .iter()
                    .fold(controls, |controls, key| {
                        controls.push(
                            button(
                                text(key.label.clone()).size(crate::tokens::TypeRole::Px10.size()),
                            )
                            .padding([4, 6])
                            .on_press(Message::SendKey(run_id.clone(), key.key.clone())),
                        )
                    });
                match profile_control {
                    Some(profile) => controls.push(profile),
                    None => controls,
                }
            } else {
                let mut controls = row![button(
                    text(labels::TASKS_RUN).size(crate::tokens::TypeRole::Px11.size())
                )
                .padding([4, 8])
                .on_press(Message::Start(task.id.clone()))];
                if let Some(profile) = profile_control {
                    controls = controls.push(profile);
                }
                controls
            };
            body = body.push(
                container(
                    row![
                        column![
                            text(task.label.clone()).size(crate::tokens::TypeRole::Px12.size()),
                            text(format!("{} {}", task.command, task.args.join(" ")))
                                .size(crate::tokens::TypeRole::Px10.size())
                                .font(theme::FONT_MONO)
                                .color(theme::palette().text3)
                        ]
                        .spacing(3)
                        .width(Fill),
                        actions
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6, 10])),
            );
        }
    }
    body = body.push(
        text(labels::TASKS_RECENT)
            .size(crate::tokens::TypeRole::Px11.size())
            .color(theme::palette().text3),
    );
    if runs.is_empty() {
        body = body.push(
            text(labels::TASKS_NO_RUNS)
                .size(crate::tokens::TypeRole::Px11.size())
                .color(theme::palette().text3),
        );
    }
    for run in runs {
        let title = definitions
            .iter()
            .find(|task| task.id == run.task_id)
            .map(|task| task.label.clone())
            .unwrap_or_else(|| run.task_id.clone());
        let status = match run.status.as_str() {
            "running" => labels::TASKS_RUNNING,
            "success" => labels::TASKS_SUCCESS,
            "failed" => labels::TASKS_FAILED,
            "stopped" => labels::TASKS_STOPPED,
            _ => labels::TASKS_IDLE,
        };
        body = body.push(
            column![
                text(format!("{title} · {status}")).size(crate::tokens::TypeRole::Px11.size()),
                text(run.output.clone())
                    .size(crate::tokens::TypeRole::Px10.size())
                    .font(theme::FONT_MONO)
            ]
            .spacing(3),
        );
    }
    container(scrollable(body).height(Length::Fill))
        .width(Fill)
        .height(Fill)
        .into()
}
