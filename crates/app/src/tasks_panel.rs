//! Aba Tasks da lateral direita, seguindo o painel Flutter.

use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length, Padding};

use crate::{labels, tasks::{TaskDefinition, TaskRun}, theme};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message { Reload, Tick, CreateConfig, Start(String), Stop(String), Restart(String), SendKey(String, String) }

pub fn view(definitions: Vec<TaskDefinition>, runs: Vec<TaskRun>, error: Option<String>, has_config: bool) -> Element<'static, Message> {
    let header = row![
        text(labels::ICON_PLAY_ARROW).font(theme::FONT_ICON).size(14),
        text(labels::TASKS_SECTION).size(11),
        iced::widget::Space::new().width(Fill),
        button(text(labels::ICON_REFRESH).font(theme::FONT_ICON).size(14)).padding(5).on_press(Message::Reload)
    ].spacing(7).align_y(Alignment::Center);
    let mut body = column![container(header).height(34).padding(Padding::from([8, 12]))].spacing(4);
    if let Some(message) = error { body = body.push(text(message).size(11).color(theme::palette().error)); }
    if definitions.is_empty() {
        body = body.push(container(text(labels::TASKS_EMPTY).size(12).color(theme::palette().text3)).padding(12));
        if !has_config {
            body = body.push(button(text(labels::TASKS_CREATE_CONFIG).size(11)).padding([5, 9]).on_press(Message::CreateConfig));
        }
    } else {
        for task in &definitions {
            let active = runs.iter().find(|run| run.task_id == task.id).is_some_and(|run| matches!(run.status.as_str(), "running" | "stopping"));
            let active_run = runs.iter().find(|run| run.task_id == task.id && matches!(run.status.as_str(), "running" | "stopping"));
            let actions = if active {
                let run_id = active_run.map_or_else(String::new, |run| run.id.clone());
                let controls = row![
                    button(text(labels::TASKS_STOP).size(11)).padding([4, 8]).on_press(Message::Stop(run_id.clone())),
                    button(text(labels::TASKS_RESTART).size(11)).padding([4, 8]).on_press(Message::Restart(run_id.clone()))
                ].spacing(4);
                task.interactive_keys.iter().fold(controls, |controls, key| controls.push(button(text(key.label.clone()).size(10)).padding([4, 6]).on_press(Message::SendKey(run_id.clone(), key.key.clone()))))
            } else {
                row![button(text(labels::TASKS_RUN).size(11)).padding([4, 8]).on_press(Message::Start(task.id.clone()))]
            };
            body = body.push(container(row![
                column![text(task.label.clone()).size(12), text(format!("{} {}", task.command, task.args.join(" "))).size(10).font(theme::FONT_MONO).color(theme::palette().text3)].spacing(3).width(Fill),
                actions
            ].spacing(8).align_y(Alignment::Center)).padding(Padding::from([6, 10])));
        }
    }
    body = body.push(text(labels::TASKS_RECENT).size(11).color(theme::palette().text3));
    if runs.is_empty() { body = body.push(text(labels::TASKS_NO_RUNS).size(11).color(theme::palette().text3)); }
    for run in runs {
        let title = definitions.iter().find(|task| task.id == run.task_id).map(|task| task.label.clone()).unwrap_or_else(|| run.task_id.clone());
        let status = match run.status.as_str() { "running" => labels::TASKS_RUNNING, "success" => labels::TASKS_SUCCESS, "failed" => labels::TASKS_FAILED, "stopped" => labels::TASKS_STOPPED, _ => labels::TASKS_IDLE };
        body = body.push(column![text(format!("{title} · {status}")).size(11), text(run.output.clone()).size(10).font(theme::FONT_MONO)].spacing(3));
    }
    container(scrollable(body).height(Length::Fill)).width(Fill).height(Fill).into()
}
