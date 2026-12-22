use std::time::{Duration, Instant};

use gsh_core::status::TurnStatus;

use crate::{agent_status, PaneTab, RightTab, Shell};

const GRAPH_MESSAGE_PULSE_MS: u64 = 1_500;
const OUTPUT_ACTIVITY_WINDOW: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TimerNeeds {
    pub maintenance: Option<Duration>,
    pub layout_save: Option<Instant>,
    pub media: bool,
    pub tab_spinner: bool,
    pub search_spinner: bool,
    pub harness_spinner: bool,
    pub telemetry: bool,
    pub farm_transcripts: bool,
    /// De quanto em quanto a fazenda à vista pede o `Animate`: tick rápido com movimento,
    /// calmo só com ociosos e bichinhos, `None` com a aba escondida (ver `FarmPane::tick_every`).
    pub farm_animation: Option<Duration>,
    pub graph_pulse: bool,
    pub graph_animation: bool,
}

impl Shell {
    pub(crate) fn subscriptions_needed(&self) -> TimerNeeds {
        let models = self.panes.models();
        let active_tabs = || models.iter().filter_map(|model| model.active_tab());
        let visible_graphs = || {
            active_tabs().filter_map(|tab| match tab {
                PaneTab::AgentGraph(workspace) => Some(workspace),
                _ => None,
            })
        };
        let farm_visible = active_tabs().any(|tab| matches!(tab, PaneTab::Farm));
        let fast_maintenance = self.team.is_open()
            || self.settings.current.island.overlay
            || self.localsend_has_activity()
            || self.localsend_agent_preparation.is_some()
            || self.pending_localsend_agent.is_some()
            || self.settings.localsend.popup_open
            || (!self.static_test_mode && self.settings.current.mobile.enabled)
            || !self.external_waiters.is_empty()
            || !self.pending_agent_deliveries.is_empty()
            || !self.idle_waiters.is_empty();
        let slow_maintenance = self.island_snapshot_server.is_some()
            || self.mobile.has_listener()
            || !self.team_knocks.is_empty()
            || self.localsend_host.is_some()
            || self.localsend_stop_due.is_some()
            || !self.pending_permissions.is_empty()
            || !self.agent_graph_save_due.is_empty()
            || self.settings.claude.keep_awake_active();
        #[cfg(target_os = "linux")]
        let fast_maintenance =
            fast_maintenance || self.lsp.active() || self.remote_startup_reconnect_pending;
        #[cfg(target_os = "linux")]
        let slow_maintenance = slow_maintenance
            || self
                .settings
                .routines
                .routines()
                .iter()
                .any(|routine| routine.enabled)
            || self
                .settings
                .routines
                .runs()
                .iter()
                .any(|run| run.status == crate::scheduled_automations::RunStatus::Running);
        let now_ms = agent_status::now_epoch_ms();

        TimerNeeds {
            maintenance: if fast_maintenance {
                Some(Duration::from_millis(250))
            } else {
                slow_maintenance.then_some(Duration::from_secs(1))
            },
            layout_save: self.layout_save_due,
            media: self
                .media_players
                .values()
                .any(|player| player.status().playing),
            tab_spinner: self.any_tab_animating(),
            search_spinner: self.files_open
                && self.right_tab() == RightTab::Search
                && self.search.searching,
            harness_spinner: self.harness_spinner_visible(),
            telemetry: (self.files_open && self.right_tab() == RightTab::Telemetry)
                || active_tabs().any(|tab| matches!(tab, PaneTab::TelemetryCase { .. })),
            farm_transcripts: farm_visible
                || self.team.is_open()
                || self
                    .settings
                    .current
                    .shows_feature(gsh_config::schema::AppFeature::Farm),
            farm_animation: if farm_visible {
                self.farm.tick_every()
            } else {
                None
            },
            graph_pulse: visible_graphs().any(|workspace| {
                self.graph_has_working_agent(workspace)
                    || self.agent_graphs.get(workspace).is_some_and(|graph| {
                        graph
                            .externals()
                            .keys()
                            .any(|id| graph.external_working(id, now_ms))
                    })
            }),
            graph_animation: visible_graphs()
                .filter_map(|workspace| self.agent_graphs.get(workspace))
                .any(|graph| {
                    graph
                        .messages()
                        .iter()
                        .rev()
                        .any(|message| graph_pulse_progress(now_ms, message.sent_at_ms).is_some())
                }),
        }
    }

    pub(crate) fn harness_spinner_visible(&self) -> bool {
        self.harness.any_loading() && self.panes.models().into_iter().any(|model| {
            matches!(model.active_tab(), Some(PaneTab::Harness(workspace)) if self.harness.is_loading(workspace))
        })
    }

    fn graph_has_working_agent(&self, workspace: &std::path::Path) -> bool {
        let folder = workspace
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        self.panes
            .models()
            .iter()
            .flat_map(|model| model.tabs())
            .any(|tab| match tab {
                PaneTab::Terminal(id) if self.terminals.contains_key(id) => {
                    let record = self
                        .status_runtime
                        .pane_record(&agent_status::pane_id_for_term(*id));
                    if let Some(record) = record.filter(|record| record.harness().is_some()) {
                        return record.status() == TurnStatus::Working;
                    }
                    self.active_harnesses.contains_key(id) && self.terminal_output_recent(*id)
                }
                PaneTab::Chat(id) => self
                    .chats
                    .get(id)
                    .is_some_and(|chat| chat.folder_label() == folder && chat.is_busy()),
                _ => false,
            })
    }

    pub(crate) fn terminal_output_recent(&self, id: crate::TermId) -> bool {
        self.output_activity
            .get(&id)
            .is_some_and(|at| at.elapsed() < OUTPUT_ACTIVITY_WINDOW)
    }
}

pub(crate) fn graph_pulse_progress(now_ms: u64, sent_at_ms: u64) -> Option<f32> {
    let age = now_ms.saturating_sub(sent_at_ms);
    (age < GRAPH_MESSAGE_PULSE_MS).then(|| age as f32 / GRAPH_MESSAGE_PULSE_MS as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::test_shell;

    #[test]
    fn idle_terminal_has_no_optional_timers() {
        let mut shell = test_shell();
        shell
            .git
            .set_repo(Some(std::path::PathBuf::from("workspace")));
        assert_eq!(
            shell.subscriptions_needed(),
            TimerNeeds {
                maintenance: None,
                layout_save: None,
                media: false,
                tab_spinner: false,
                search_spinner: false,
                harness_spinner: false,
                telemetry: false,
                farm_transcripts: true,
                farm_animation: None,
                graph_pulse: false,
                graph_animation: false,
            }
        );
    }

    #[test]
    fn farm_animation_ticks_fast_only_with_motion_and_never_hidden() {
        use crate::farm::{AgentInput, AgentState, Message};
        let agent = |state| {
            vec![AgentInput {
                pane_id: "t1".into(),
                name: "t1".into(),
                state,
            }]
        };
        let mut shell = test_shell();
        shell
            .farm
            .update(Message::Resized(iced::Size::new(1100.0, 700.0)));
        // aba escondida: nenhum tick, mesmo com o cenário montado e gente trabalhando
        shell.farm.sync_agents(agent(AgentState::Working));
        assert_eq!(shell.subscriptions_needed().farm_animation, None);

        shell.panes.focused_model_mut().open_farm();
        // alguém trabalhando (ou esperando você): tick rápido
        assert_eq!(
            shell.subscriptions_needed().farm_animation,
            Some(Duration::from_millis(50))
        );
        shell.farm.sync_agents(agent(AgentState::Waiting));
        assert_eq!(
            shell.subscriptions_needed().farm_animation,
            Some(Duration::from_millis(50))
        );
        // só ociosos e bichinhos: o tick calmo de antes
        shell.farm.sync_agents(agent(AgentState::Idle));
        assert_eq!(
            shell.subscriptions_needed().farm_animation,
            Some(Duration::from_millis(140))
        );
    }

    #[test]
    fn graph_pulse_requires_visible_graph_and_recent_terminal_activity() {
        let mut shell = test_shell();
        let now = Instant::now();
        shell.active_harnesses.insert(1, "antigravity");
        shell.output_activity.insert(1, now);
        assert!(!shell.subscriptions_needed().graph_pulse);

        shell
            .panes
            .focused_model_mut()
            .open_agent_graph(std::path::Path::new("workspace"));
        assert!(shell.subscriptions_needed().graph_pulse);

        shell
            .output_activity
            .insert(1, now - OUTPUT_ACTIVITY_WINDOW);
        assert!(!shell.subscriptions_needed().graph_pulse);
    }

    #[test]
    fn enabled_mobile_requests_maintenance_in_an_idle_shell() {
        let mut shell = test_shell();
        shell.static_test_mode = false;
        shell.settings.current.mobile.enabled = true;
        assert_eq!(
            shell.subscriptions_needed().maintenance,
            Some(Duration::from_millis(250))
        );
    }

    #[test]
    fn layout_and_search_wake_only_while_needed() {
        let mut shell = test_shell();
        let due = Instant::now() + Duration::from_millis(500);
        shell.layout_save_due = Some(due);
        shell.right_tab = RightTab::Search;
        shell.files_open = true;
        shell.search.searching = true;
        assert_eq!(shell.subscriptions_needed().layout_save, Some(due));
        assert!(shell.subscriptions_needed().search_spinner);

        shell.files_open = false;
        assert!(!shell.subscriptions_needed().search_spinner);
    }

    #[test]
    fn cable_pulse_expires_at_its_deadline() {
        assert_eq!(graph_pulse_progress(2_000, 2_000), Some(0.0));
        assert_eq!(graph_pulse_progress(2_000, 1_250), Some(0.5));
        assert_eq!(graph_pulse_progress(2_000, 500), None);
    }
}
