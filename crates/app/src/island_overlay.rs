//! Processo separado da ilha. Windows recebe estilos nativos transparentes,
//! sempre no topo, de ferramenta e sem ativação; macOS/Linux usam transparência
//! e passthrough do iced, sujeitos ao compositor. Wayland layer-shell é outro
//! card; no macOS, a posição acima da barra de menus ainda precisa de validação.
use crate::island::{AgentIsland, IslandAgent, IslandAgentState, IslandMsg, PermissionAsk};
use gsh_ipc::{IslandSnapshot, SnapshotClient, SnapshotFrame};
use iced::{window, Element, Length, Point, Subscription, Task};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Centraliza e limita a ilha ao monitor escolhido; índice ausente recai no
/// monitor principal (primeiro informado), e monitor vazio recai em (0,0).
pub fn overlay_position(
    monitors: &[MonitorRect],
    selected: usize,
    offset: (i32, i32),
    size: (i32, i32),
) -> (i32, i32) {
    let monitor = monitors
        .get(selected)
        .or_else(|| monitors.first())
        .copied()
        .unwrap_or(MonitorRect {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        });
    let base_x = monitor
        .x
        .saturating_add((monitor.width.saturating_sub(size.0)) / 2);
    let base_y = monitor.y;
    let max_x = monitor
        .x
        .saturating_add(monitor.width.saturating_sub(size.0).max(0));
    let max_y = monitor
        .y
        .saturating_add(monitor.height.saturating_sub(size.1).max(0));
    (
        base_x.saturating_add(offset.0).clamp(monitor.x, max_x),
        base_y.saturating_add(offset.1).clamp(monitor.y, max_y),
    )
}

pub fn accepts_pointer(hovering_island: bool, dragging_file: bool) -> bool {
    hovering_island || dragging_file
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleAction {
    Keep,
    Spawn,
    Stop,
}

fn lifecycle_action(enabled: bool, running: bool) -> LifecycleAction {
    match (enabled, running) {
        (true, true) => LifecycleAction::Keep,
        (true, false) => LifecycleAction::Spawn,
        (false, true) => LifecycleAction::Stop,
        (false, false) => LifecycleAction::Keep,
    }
}

const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(7);

fn heartbeat_expired(last: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last) >= HEARTBEAT_TIMEOUT
}

/// Gerencia o subprocesso conforme a setting. O `Drop` encerra e aguarda o
/// filho para que desligar o app não deixe um overlay órfão.
#[derive(Default)]
pub struct OverlayProcess {
    child: Option<Child>,
    env_signature: Option<Vec<(String, String)>>,
}

impl OverlayProcess {
    pub fn reconcile(&mut self, enabled: bool, env: &[(&str, String)]) {
        let running = self
            .child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        let signature = env
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect::<Vec<_>>();
        if enabled && running && self.env_signature.as_ref() == Some(&signature) {
            return;
        }
        match lifecycle_action(enabled, running) {
            LifecycleAction::Keep if !enabled => return,
            LifecycleAction::Keep => self.stop(),
            LifecycleAction::Stop => {
                self.stop();
                return;
            }
            LifecycleAction::Spawn => self.stop(),
        }
        let Ok(executable) = std::env::current_exe() else {
            return;
        };
        let mut command = Command::new(executable);
        command
            .arg("--island-overlay")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (key, value) in env {
            command.env(key, value);
        }
        self.child = command.spawn().ok();
        if self.child.is_some() {
            self.env_signature = Some(signature);
        }
    }

    pub fn stop(&mut self) {
        self.env_signature = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for OverlayProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone)]
enum Message {
    Snapshot(IslandSnapshot),
    Heartbeat,
    Island(IslandMsg),
    HeartbeatTimeout,
    WindowPolicyChanged(WindowPolicy),
    FileDrag(bool),
    WindowOpened(window::Id),
    Noop,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
struct WindowPolicy {
    accepts_mouse: bool,
    hidden_fullscreen: bool,
    monitor_missing: bool,
}

fn window_policy(selected: MonitorRect, expanded: bool, file_drag: bool) -> WindowPolicy {
    let monitors = monitor_rects();
    let monitor_missing = !monitors.contains(&selected);
    let monitor = if monitor_missing {
        monitors.first().copied().unwrap_or(selected)
    } else {
        selected
    };
    WindowPolicy {
        accepts_mouse: accepts_pointer(
            cursor_in_island_region(monitor, expanded),
            file_drag || file_drag_active(monitor),
        ),
        hidden_fullscreen: foreground_covers_monitor(monitor),
        monitor_missing,
    }
}

struct Overlay {
    island: AgentIsland,
    snapshot: IslandSnapshot,
    window: Option<window::Id>,
    window_policy: WindowPolicy,
    file_drag_hovered: bool,
    selected_monitor: MonitorRect,
    last_heartbeat: Instant,
}

impl Overlay {
    fn boot() -> (Self, Task<Message>) {
        let island = AgentIsland::load_overlay_read_only(crate::agent_status::now_epoch_ms());
        let mut island = island;
        island.set_reduced_motion(
            crate::motion::reduce_motion()
                || std::env::var("GSH_ISLAND_REDUCED_MOTION").is_ok_and(|value| value == "true"),
        );
        island.set_only_when_active(
            std::env::var("GSH_ISLAND_ONLY_WHEN_ACTIVE").is_ok_and(|value| value == "true"),
        );
        let selected_monitor = selected_monitor_rect();
        (
            Self {
                island,
                snapshot: IslandSnapshot::default(),
                window: None,
                window_policy: WindowPolicy::default(),
                file_drag_hovered: false,
                selected_monitor,
                last_heartbeat: Instant::now(),
            },
            Task::none(),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Snapshot(snapshot) => {
                if self.snapshot == snapshot {
                    return Task::none();
                }
                let agents = snapshot.agents.iter().filter_map(snapshot_agent).collect();
                self.island.set_agents(agents);
                if let Ok(store) = serde_json::from_value::<gsh_config::IslandStateDoc>(
                    snapshot.island_store.clone(),
                ) {
                    self.island
                        .set_overlay_store(store, crate::agent_status::now_epoch_ms());
                }
                self.island.set_overlay_warnings(&snapshot.warnings);
                self.snapshot = snapshot;
                Task::none()
            }
            Message::Heartbeat => {
                self.last_heartbeat = Instant::now();
                Task::none()
            }
            Message::Island(message) => {
                let before = self.island.store_doc().clone();
                let mut tasks = Vec::new();
                match &message {
                    IslandMsg::RevealTab(tab_id) => {
                        tasks.push(send_overlay_command(gsh_ipc::SnapshotCommand::RevealTab {
                            tab_id: tab_id.clone(),
                        }))
                    }
                    IslandMsg::DecidePermission { ask_id, decision } => {
                        let decision = match decision {
                            crate::island::PermissionDecision::Allow => "allow",
                            crate::island::PermissionDecision::AllowAlways => "allowAlways",
                            crate::island::PermissionDecision::Deny => "deny",
                            crate::island::PermissionDecision::Pass => "pass",
                        };
                        tasks.push(send_overlay_command(
                            gsh_ipc::SnapshotCommand::DecidePermission {
                                ask_id: ask_id.clone(),
                                decision: decision.to_owned(),
                            },
                        ));
                    }
                    _ => {}
                }
                self.island.update(message);
                if *self.island.store_doc() != before {
                    if let (Ok(expected), Ok(store)) = (
                        serde_json::to_value(&before),
                        serde_json::to_value(self.island.store_doc()),
                    ) {
                        tasks.push(send_overlay_command(
                            gsh_ipc::SnapshotCommand::StoreChanged { expected, store },
                        ));
                    }
                }
                Task::batch(tasks)
            }
            Message::WindowOpened(id) => {
                self.window = Some(id);
                let mut tasks = vec![window::enable_mouse_passthrough(id)];
                tasks.push(
                    window::run(id, |native| {
                        apply_native_window_policy(native);
                    })
                    .map(|_| Message::Noop),
                );
                Task::batch(tasks)
            }
            Message::FileDrag(active) => {
                self.file_drag_hovered = active;
                Task::none()
            }
            Message::HeartbeatTimeout => self
                .window
                .filter(|_| heartbeat_expired(self.last_heartbeat, Instant::now()))
                .map_or_else(Task::none, window::close),
            Message::WindowPolicyChanged(policy) => self.update_window_policy(policy),
            Message::Noop => Task::none(),
        }
    }

    fn update_window_policy(&mut self, policy: WindowPolicy) -> Task<Message> {
        let Some(id) = self.window else {
            return Task::none();
        };
        let before = self.window_policy;
        if policy == before {
            return Task::none();
        }
        self.window_policy = policy;
        let mut tasks = Vec::new();
        if policy.monitor_missing != before.monitor_missing {
            let position = if policy.monitor_missing {
                overlay_fallback_position(&monitor_rects())
            } else {
                overlay_window_position()
            };
            tasks.push(window::move_to(id, position));
        }
        if policy.accepts_mouse != before.accepts_mouse {
            tasks.push(if policy.accepts_mouse {
                window::disable_mouse_passthrough(id)
            } else {
                window::enable_mouse_passthrough(id)
            });
        }
        if policy.hidden_fullscreen != before.hidden_fullscreen {
            tasks.push(
                window::run(id, move |native| {
                    set_native_visible(native, !policy.hidden_fullscreen);
                })
                .map(|_| Message::Noop),
            );
        }
        Task::batch(tasks)
    }

    fn view(&self) -> Element<'_, Message> {
        let mut content = iced::widget::column![self.island.view_pill().map(Message::Island)]
            .align_x(iced::Alignment::Center);
        if self.island.is_panel_visible() {
            content = content.push(self.island.view_panel().map(Message::Island));
        }
        iced::widget::container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(iced::Color::TRANSPARENT)),
                ..Default::default()
            })
            .into()
    }

    fn subscription(&self) -> Subscription<Message> {
        let snapshots = Subscription::run(snapshot_stream);
        let events = window::events().filter_map(|(id, event)| match event {
            window::Event::Opened { .. } => Some(Message::WindowOpened(id)),
            window::Event::FileHovered(_) => Some(Message::FileDrag(true)),
            window::Event::FilesHoveredLeft => Some(Message::FileDrag(false)),
            _ => None,
        });
        let (pointer, heartbeat) = if self.window.is_some() {
            (
                Subscription::run_with(
                    (
                        self.selected_monitor,
                        self.island.is_panel_visible(),
                        self.file_drag_hovered,
                        self.window_policy,
                    ),
                    |&state| {
                        iced::futures::stream::unfold(
                            state,
                            |(monitor, expanded, drag, before)| async move {
                                loop {
                                    tokio::time::sleep(Duration::from_millis(100)).await;
                                    let policy = window_policy(monitor, expanded, drag);
                                    if policy != before {
                                        return Some((
                                            Message::WindowPolicyChanged(policy),
                                            (monitor, expanded, drag, policy),
                                        ));
                                    }
                                }
                            },
                        )
                    },
                ),
                crate::ui_wake::deadline(self.last_heartbeat + HEARTBEAT_TIMEOUT)
                    .map(|()| Message::HeartbeatTimeout),
            )
        } else {
            (Subscription::none(), Subscription::none())
        };
        Subscription::batch([
            snapshots,
            events,
            pointer,
            heartbeat,
            self.island.subscription().map(Message::Island),
        ])
    }
}

fn snapshot_agent(agent: &gsh_ipc::SnapshotAgent) -> Option<IslandAgent> {
    let state = match agent.state.as_str() {
        "askingPermission" => IslandAgentState::AskingPermission,
        "waiting" => IslandAgentState::Waiting,
        "working" => IslandAgentState::Working,
        "finished" => IslandAgentState::Finished,
        _ => return None,
    };
    if agent.tab_id.is_empty() {
        return None;
    }
    let mut value = IslandAgent::new(
        agent.tab_id.clone(),
        agent.title.clone(),
        agent.workspace.clone(),
        state,
    );
    if let Some(harness) = gsh_core::status::AgentHarness::from_wire(agent.harness.as_deref()) {
        value = value.with_harness(harness);
    }
    if let Some(ask) = &agent.ask {
        value = value.with_ask(PermissionAsk {
            id: ask.id.clone(),
            tool_name: ask.tool_name.clone(),
            input_summary: ask.input_summary.clone(),
            input: serde_json::Value::Null,
            always_rule: ask.always_rule.clone(),
        });
    }
    Some(value)
}

fn send_overlay_command(command: gsh_ipc::SnapshotCommand) -> Task<Message> {
    Task::perform(
        tokio::task::spawn_blocking(move || SnapshotClient::send_command(&command)),
        |result| {
            let _ = result;
            Message::Noop
        },
    )
}

fn snapshot_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(1, async move |output| {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let thread_stop = std::sync::Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut delay = std::time::Duration::from_millis(250);
            while !thread_stop.load(std::sync::atomic::Ordering::Acquire) {
                let mut sender = output.clone();
                let result = SnapshotClient::connect_and_read(|frame| match frame {
                    SnapshotFrame::Snapshot(snapshot) => {
                        let _ = sender.try_send(Message::Snapshot(snapshot));
                    }
                    SnapshotFrame::Heartbeat => {
                        let _ = sender.try_send(Message::Heartbeat);
                    }
                });
                if result.is_ok() {
                    delay = std::time::Duration::from_millis(250);
                }
                std::thread::sleep(delay);
                delay = delay
                    .saturating_mul(2)
                    .min(std::time::Duration::from_secs(8));
            }
        });
        let _stop_when_stream_drops = StopSnapshotStream(stop);
        std::future::pending::<()>().await;
    })
}

struct StopSnapshotStream(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Drop for StopSnapshotStream {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

pub fn run_overlay() -> iced::Result {
    let theme_id = std::env::var("GSH_ISLAND_THEME_ID")
        .unwrap_or_else(|_| String::from(gsh_config::schema::DEFAULT_THEME_ID));
    let config = gsh_config::default_path()
        .ok()
        .and_then(|path| gsh_config::load(&path).ok());
    crate::motion::set_reduce_motion(
        config
            .as_ref()
            .is_some_and(|config| config.appearance.reduce_motion || config.island.reduced_motion),
    );
    let variant = config
        .as_ref()
        .map(|config| crate::theme::ThemeVariant::from_mode(config.theme_mode))
        .unwrap_or(crate::theme::ThemeVariant::Dark);
    let imported = dirs::home_dir()
        .and_then(|home| crate::settings::claude::themes::selected_theme_json(&home, &theme_id));
    if !crate::theme::set_theme_palette(&theme_id, imported.as_deref(), variant) {
        crate::theme::set_active(variant);
    }
    let scale = std::env::var("GSH_ISLAND_INTERFACE_SIZE")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(14.0)
        .clamp(10.0, 20.0)
        / 14.0;
    let mut app = iced::application(Overlay::boot, Overlay::update, Overlay::view)
        .subscription(Overlay::subscription)
        .scale_factor(move |_| scale)
        .window(window::Settings {
            size: iced::Size::new(900.0, 560.0),
            position: window::Position::Specific(overlay_window_position()),
            transparent: true,
            decorations: false,
            resizable: false,
            minimizable: false,
            closeable: false,
            visible: !cfg!(windows),
            level: window::Level::AlwaysOnTop,
            ..Default::default()
        })
        .style(|_, theme| iced::theme::Style {
            background_color: iced::Color::TRANSPARENT,
            text_color: theme.palette().text,
        });
    for font in crate::theme::EMBEDDED_FONTS {
        app = app.font(font);
    }
    app.run()
}

fn overlay_window_position() -> Point {
    let selected = std::env::var("GSH_ISLAND_MONITOR")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let offset_x = std::env::var("GSH_ISLAND_OFFSET_X")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    let offset_y = std::env::var("GSH_ISLAND_OFFSET_Y")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    let monitors = monitor_rects();
    let (x, y) = overlay_position(&monitors, selected, (offset_x, offset_y), (900, 560));
    Point::new(x as f32, y as f32)
}

fn overlay_fallback_position(monitors: &[MonitorRect]) -> Point {
    let x = std::env::var("GSH_ISLAND_OFFSET_X")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    let y = std::env::var("GSH_ISLAND_OFFSET_Y")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    let (x, y) = overlay_position(monitors, 0, (x, y), (900, 560));
    Point::new(x as f32, y as f32)
}

#[cfg(windows)]
fn overlay_origin(monitor: MonitorRect) -> (i32, i32) {
    let x = std::env::var("GSH_ISLAND_OFFSET_X")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    let y = std::env::var("GSH_ISLAND_OFFSET_Y")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    overlay_position(std::slice::from_ref(&monitor), 0, (x, y), (900, 560))
}

#[cfg(windows)]
fn monitor_rects() -> Vec<MonitorRect> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, MONITORINFO};
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    unsafe extern "system" fn collect(
        monitor: windows::Win32::Graphics::Gdi::HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let monitors = &mut *(data.0 as *mut Vec<(bool, MonitorRect)>);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let rect = info.rcMonitor;
            monitors.push((
                (info.dwFlags & MONITORINFOF_PRIMARY) != 0,
                MonitorRect {
                    x: rect.left,
                    y: rect.top,
                    width: rect.right.saturating_sub(rect.left),
                    height: rect.bottom.saturating_sub(rect.top),
                },
            ));
        }
        BOOL(1)
    }
    let mut collected: Vec<(bool, MonitorRect)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut collected) as isize),
        );
    }
    collected.sort_by_key(|(primary, _)| !*primary);
    let monitors = collected
        .into_iter()
        .map(|(_, rect)| rect)
        .collect::<Vec<_>>();
    if monitors.is_empty() {
        vec![MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }]
    } else {
        monitors
    }
}
#[cfg(not(windows))]
fn monitor_rects() -> Vec<MonitorRect> {
    vec![MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    }]
}

fn selected_monitor_rect() -> MonitorRect {
    let selected = std::env::var("GSH_ISLAND_MONITOR")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let monitors = monitor_rects();
    monitors
        .get(selected)
        .or_else(|| monitors.first())
        .copied()
        .unwrap_or(MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        })
}

#[cfg(windows)]
fn cursor_in_island_region(monitor: MonitorRect, expanded: bool) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    unsafe {
        if GetCursorPos(&mut point).is_err() {
            return false;
        }
    }
    let half_width = if expanded { 390 } else { 220 };
    let height = if expanded { 520 } else { 70 };
    let (left, top) = overlay_origin(monitor);
    point.x >= left + 450 - half_width
        && point.x <= left + 450 + half_width
        && point.y >= top
        && point.y <= top + height
}
#[cfg(not(windows))]
fn cursor_in_island_region(_: MonitorRect, _: bool) -> bool {
    false
}

#[cfg(windows)]
fn file_drag_active(monitor: MonitorRect) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return false;
    }
    let (left, top) = overlay_origin(monitor);
    let over_window =
        point.x >= left && point.x <= left + 900 && point.y >= top && point.y <= top + 560;
    over_window && unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 }
}
#[cfg(not(windows))]
fn file_drag_active(_: MonitorRect) -> bool {
    false
}

#[cfg(windows)]
fn foreground_covers_monitor(monitor: MonitorRect) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return false;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return false;
    }
    rect.left <= monitor.x
        && rect.top <= monitor.y
        && rect.right >= monitor.x.saturating_add(monitor.width)
        && rect.bottom >= monitor.y.saturating_add(monitor.height)
}
#[cfg(not(windows))]
fn foreground_covers_monitor(_: MonitorRect) -> bool {
    false
}

#[cfg(windows)]
fn apply_native_window_policy<T: raw_window_handle::HasWindowHandle + ?Sized>(native: &T) {
    use raw_window_handle::RawWindowHandle;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    let Ok(handle) = native.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            style
                | WS_EX_NOACTIVATE.0 as isize
                | WS_EX_TOOLWINDOW.0 as isize
                | WS_EX_LAYERED.0 as isize,
        );
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}
#[cfg(not(windows))]
fn apply_native_window_policy<T: raw_window_handle::HasWindowHandle + ?Sized>(_: &T) {}

#[cfg(windows)]
fn set_native_visible<T: raw_window_handle::HasWindowHandle + ?Sized>(native: &T, visible: bool) {
    use raw_window_handle::RawWindowHandle;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};
    let Ok(handle) = native.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    unsafe {
        let _ = ShowWindow(
            HWND(handle.hwnd.get() as *mut _),
            if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
        );
    }
}
#[cfg(not(windows))]
fn set_native_visible<T: raw_window_handle::HasWindowHandle + ?Sized>(_: &T, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_centers_offsets_clamps_and_falls_back() {
        let monitors = [
            MonitorRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            MonitorRect {
                x: 1920,
                y: 0,
                width: 1280,
                height: 720,
            },
        ];
        assert_eq!(
            overlay_position(&monitors, 1, (99_999, -50), (900, 560)),
            (2300, 0)
        );
        assert_eq!(overlay_position(&monitors, 8, (0, 0), (900, 560)), (510, 0));
    }

    #[test]
    fn passthrough_accepts_hover_or_external_file_drag() {
        assert!(!accepts_pointer(false, false));
        assert!(accepts_pointer(true, false));
        assert!(accepts_pointer(false, true));
    }

    #[test]
    fn snapshot_parse_rejects_unknown_agent_state() {
        let json = r#"{"agents":[{"tabId":"t1","title":"Agent","workspace":"Repo","state":"working"},{"tabId":"t2","state":"surprise"}]}"#;
        let snapshot = serde_json::from_str::<IslandSnapshot>(json).unwrap();
        assert_eq!(snapshot.agents.iter().filter_map(snapshot_agent).count(), 1);
    }

    #[test]
    fn setting_controls_fake_process_lifecycle() {
        #[derive(Default)]
        struct FakeProcess {
            running: bool,
            starts: usize,
            stops: usize,
        }
        impl FakeProcess {
            fn reconcile(&mut self, enabled: bool) {
                match lifecycle_action(enabled, self.running) {
                    LifecycleAction::Keep => {}
                    LifecycleAction::Spawn => {
                        self.running = true;
                        self.starts += 1;
                    }
                    LifecycleAction::Stop => {
                        self.running = false;
                        self.stops += 1;
                    }
                }
            }
        }
        let mut fake = FakeProcess::default();
        fake.reconcile(false);
        fake.reconcile(true);
        fake.reconcile(true);
        fake.reconcile(false);
        assert_eq!((fake.starts, fake.stops, fake.running), (1, 1, false));
    }

    #[test]
    fn heartbeat_timeout_detects_dead_parent() {
        let now = std::time::Instant::now();
        assert!(!heartbeat_expired(
            now,
            now + std::time::Duration::from_secs(6)
        ));
        assert!(heartbeat_expired(
            now,
            now + std::time::Duration::from_secs(8)
        ));
    }
}
