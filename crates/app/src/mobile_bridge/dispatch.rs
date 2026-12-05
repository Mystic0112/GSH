use gsh_ipc::{PendingCommand, SnapshotCommand};
use gsh_mobile::{Command, FrameSubscription, PermissionDecision, PlanDecision};
use iced::Task;
use serde_json::json;

use crate::{agent_status, labels, ChatId, ChatMsg, Msg, PaneTab, Shell};

use super::{hub, take_commands};

impl Shell {
    pub(crate) fn handle_mobile_cli(&mut self, command: PendingCommand, serve: bool) -> Task<Msg> {
        if !serve {
            let data = self.mobile.status(self.settings.current.mobile.enabled);
            let _ = command.reply.send(json!({"ok":true,"data":data}));
            return Task::none();
        }
        if !self.settings.current.mobile.enabled {
            if let Err(error) = self.settings.enable_mobile() {
                eprintln!("{}: {error:?}", labels::MOBILE_CONFIG_ERROR);
                let _ = command
                    .reply
                    .send(json!({"ok":false,"error":labels::MOBILE_CONFIG_ERROR}));
                return Task::none();
            }
        }
        self.mobile.retry_failed();
        let start = self.mobile.reconcile(!self.static_test_mode);
        Task::batch([start, self.mobile.pair(command)])
    }

    pub(crate) fn poll_mobile(&mut self) -> Vec<Task<Msg>> {
        let enabled = self.settings.current.mobile.enabled && !self.static_test_mode;
        let mut tasks = vec![self.mobile.reconcile(enabled)];
        for request in take_commands() {
            if !enabled || !request.is_connected() {
                continue;
            }
            match request.command {
                Command::PermissionDecision {
                    request_id,
                    decision,
                } => {
                    if let Some(id) = self.mobile_chat_id_for_request(&request_id) {
                        let always = decision == PermissionDecision::AlwaysAllow;
                        if always
                            && !self
                                .chats
                                .get(&id)
                                .is_some_and(|chat| chat.mobile_request_can_always(&request_id))
                        {
                            continue;
                        }
                        tasks.push(self.update(Msg::Chat(
                            id,
                            ChatMsg::PermissionAnswer {
                                request_id: request_id.clone(),
                                allow: decision != PermissionDecision::Deny,
                                always,
                            },
                        )));
                    } else {
                        let decision = match decision {
                            PermissionDecision::Approve => "allow",
                            PermissionDecision::Deny => "deny",
                            PermissionDecision::AlwaysAllow => "allowAlways",
                        };
                        self.apply_overlay_command(SnapshotCommand::DecidePermission {
                            ask_id: request_id.clone(),
                            decision: decision.to_owned(),
                        });
                    }
                    hub().clear_request(request_id);
                }
                Command::ChatMessage { agent_id, text } => {
                    if let Some(id) = chat_id(&agent_id) {
                        tasks.push(self.update(Msg::Chat(id, ChatMsg::InputChanged(text))));
                        tasks.push(self.update(Msg::Chat(id, ChatMsg::Send)));
                    }
                }
                Command::TerminalInput {
                    agent_id,
                    mut text,
                    enter,
                } => {
                    if enter {
                        text.push('\n');
                    }
                    if let Some(terminal) = agent_status::term_id_from_pane_id(&agent_id)
                        .and_then(|id| self.terminals.get_mut(&id))
                    {
                        let _ = terminal.send_text(&text);
                    }
                }
                Command::AnswerQuestion { request_id, answer } => {
                    if let Some(id) = self.mobile_chat_id_for_request(&request_id) {
                        if let Some(input) = self
                            .chats
                            .get(&id)
                            .and_then(|chat| chat.mobile_question_input(&request_id, &answer))
                        {
                            tasks.push(self.update(Msg::Chat(
                                id,
                                ChatMsg::AnswerQuestion {
                                    request_id: request_id.clone(),
                                    input,
                                },
                            )));
                            hub().clear_request(request_id);
                        }
                    }
                }
                Command::PlanDecision {
                    request_id,
                    decision,
                } => {
                    if let Some(id) = self.mobile_chat_id_for_request(&request_id) {
                        let approve = match decision {
                            PlanDecision::Approve => true,
                            PlanDecision::Adjust { text } => {
                                let feedback = text.trim();
                                let value = if feedback.is_empty() {
                                    labels::CHAT_PLAN_REFINE_DEFAULT
                                } else {
                                    feedback
                                };
                                tasks.push(self.update(Msg::Chat(
                                    id,
                                    ChatMsg::PlanFeedback {
                                        request_id: request_id.clone(),
                                        value: value.to_owned(),
                                    },
                                )));
                                false
                            }
                        };
                        tasks.push(self.update(Msg::Chat(
                            id,
                            ChatMsg::PlanDecision {
                                request_id: request_id.clone(),
                                approve,
                            },
                        )));
                        hub().clear_request(request_id);
                    }
                }
                Command::SubscribeFrames {
                    agent_id,
                    max_fps,
                    quality,
                } => {
                    if let Some(subscription) = request.frames {
                        tasks.extend(self.mobile_frame_task(
                            agent_id,
                            max_fps,
                            quality,
                            subscription,
                        ));
                    }
                }
                // The session handles both without dispatch to the desktop.
                Command::UnsubscribeFrames { .. } | Command::Ping { .. } => {}
            }
        }
        tasks
    }

    fn mobile_chat_id_for_request(&self, request_id: &str) -> Option<ChatId> {
        self.chats
            .iter()
            .find_map(|(id, chat)| chat.has_mobile_request(request_id).then_some(*id))
    }

    fn mobile_frame_task(
        &self,
        agent_id: String,
        max_fps: u8,
        quality: u8,
        subscription: FrameSubscription,
    ) -> Option<Task<Msg>> {
        let agent_exists = agent_status::term_id_from_pane_id(&agent_id)
            .is_some_and(|id| self.terminals.contains_key(&id))
            || chat_id(&agent_id).is_some_and(|id| self.chats.contains_key(&id));
        if !agent_exists || !subscription.is_active() {
            return None;
        }
        let fallback = self
            .panes
            .pane_of(&PaneTab::Browser)
            .map(|_| self.browser.page_name.clone());
        Some(Task::perform(
            async move {
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(error) = gsh_browser::stream_frames(
                        &agent_id,
                        fallback.as_deref(),
                        max_fps,
                        quality,
                        &subscription,
                    ) {
                        eprintln!("{}: {error}", labels::MOBILE_FRAME_ERROR);
                    }
                })
                .await;
            },
            |()| Msg::Noop,
        ))
    }
}

fn chat_id(agent_id: &str) -> Option<ChatId> {
    agent_id.strip_prefix('c')?.parse().ok()
}
