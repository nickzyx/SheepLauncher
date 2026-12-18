mod account_window;
mod copy;
mod creation;
mod creation_window;
mod editor;
mod export;
mod input;
mod instance_actions;
mod instance_icons;
mod java_catalog;
mod launch_account;
mod notification;
mod open_request;
mod pack_drop;
mod pack_prompt;
mod palette;
mod panes;
mod preferences;
mod profiler;
mod remote_pack;
mod resource_target;
mod scrollbar;
mod sheep;
mod shortcut;
mod tab_icons;
mod table;
pub use preferences::OpenLauncherSettings;
mod tabs;
mod theme;
pub(crate) use theme::light_mode;
mod version_list;

#[derive(Clone)]
enum QuickPlay {
    World(String),
    Server(String),
}

#[derive(Default)]
struct LaunchOptions<'a> {
    offline_name: Option<String>,
    expected_uuid: Option<&'a str>,
    target: Option<QuickPlay>,
    restart: Option<&'a RestartLaunch>,
    shortcut: Option<&'a crate::backend::ShortcutLaunch>,
    account_choice: Option<&'a launch_account::LaunchAccountChoice>,
}

mod view;

pub use palette::{CloseTab, NewTab, NextTab, OpenCommandPalette, PreviousTab, RenameTab};

gpui::actions!(launcher, [FocusTabBar]);

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui::{
    AppContext, Context, Entity, FocusHandle, Keystroke, Pixels, PromptLevel, ScrollHandle, Size,
    Subscription, Task, Window, WindowHandle,
};

use crate::{
    client::{Instance, LauncherSettings, WorkspaceStore},
    keybindings::{TabBinding, TabCommand, TabKeybindings},
    launch::{self, RunningGame},
    macos::{self, TabSelection, TabTarget},
};

use input::TextInput;
use tabs::{Tab, Tabs};

const TAB_BAR_HEIGHT: f32 = 44.0;
const LAUNCHER_TITLE: &str = "Sheep Launcher";

#[derive(Clone, Copy)]
enum Restart {
    None,
    Requesting,
    Accepted {
        viewport: Size<Pixels>,
        preparing: bool,
    },
}

#[derive(Clone)]
struct LaunchPreparation {
    profile: Option<String>,
    target: Option<QuickPlay>,
}

struct RestartLaunch {
    id: String,
    uuid: String,
    key: PathBuf,
    viewport: Size<Pixels>,
    preparation: Option<LaunchPreparation>,
    replaced_tab: Option<Tab>,
}

struct Session {
    restart: Restart,
    canceling_preparation: bool,
    preparation: LaunchPreparation,
    deferred_start_error: Option<String>,
    temporary_offline: bool,
    uuid: String,
    id: String,
    key: PathBuf,
    name: String,
    game: Option<RunningGame>,
    backend_id: String,
    progress: Option<crate::backend::LaunchProgress>,
    replaced_tab: Option<Tab>,
    console: ConsoleBehavior,
    profiler_wait: Option<profiler::ProfilerWait>,
    hide_launcher_pending: bool,
    quit_after_game_stop: bool,
}

impl Session {
    fn launch_stop_pending(&self) -> bool {
        self.canceling_preparation || !matches!(self.restart, Restart::None)
    }

    fn can_restart(&self) -> bool {
        !self.temporary_offline && !self.launch_stop_pending()
    }

    fn restart_launch(&self, viewport: Size<Pixels>, preparing: bool) -> RestartLaunch {
        RestartLaunch {
            id: self.id.clone(),
            uuid: self.uuid.clone(),
            key: self.key.clone(),
            viewport,
            preparation: preparing.then(|| self.preparation.clone()),
            replaced_tab: self.replaced_tab.clone(),
        }
    }
}

#[derive(Clone, Copy)]
struct ConsoleBehavior {
    show_on_launch: bool,
    show_on_error: bool,
    close_on_exit: bool,
}

impl ConsoleBehavior {
    fn load(launcher: &WorkspaceStore, instance: &Instance) -> Self {
        let [show_on_launch, show_on_error, close_on_exit] =
            instance.console.unwrap_or_else(|| {
                let defaults = launcher.read_preferences().unwrap_or_default();
                let flag = |name, fallback| {
                    crate::client::setting(&defaults, name).map_or(fallback, |value| {
                        value.eq_ignore_ascii_case("true") || value == "1"
                    })
                };
                [
                    flag("ShowConsole", false),
                    flag("ShowConsoleOnError", true),
                    flag("AutoCloseConsole", false),
                ]
            });
        Self {
            show_on_launch,
            show_on_error,
            close_on_exit,
        }
    }
}

enum RenameFolder {
    DisplayNameOnly,
    Ask(bool),
    Always,
}

#[derive(Clone, PartialEq, Eq)]
enum GroupChoice {
    Ungrouped,
    Existing(String),
    New,
}

struct DownloadFailureDialog {
    name: String,
    failures: Vec<crate::backend::DownloadFailure>,
    url_scroll: Vec<ScrollHandle>,
    copied: Option<String>,
    focus: FocusHandle,
}

enum Dialog {
    LauncherError {
        message: String,
        retry: bool,
        focus: FocusHandle,
    },
    DownloadFailure(DownloadFailureDialog),
    RenameTab {
        tab: u64,
        name: Entity<TextInput>,
    },
    Add {
        creation: Box<creation::Creation>,
        name: Entity<TextInput>,
        group: Option<String>,
        from_group: bool,
        versions: Vec<crate::backend::Release>,
        version: Option<String>,
        loading: bool,
    },
    Icon(Box<instance_icons::IconDialog>),
    Edit {
        instance: Box<Instance>,
        minimum: Entity<TextInput>,
        maximum: Entity<TextInput>,
        override_memory: bool,
    },
    Rename {
        id: String,
        value: Entity<TextInput>,
        rename_folder: RenameFolder,
    },
    Copy(Box<copy::CopyDialog>),
    Export(export::ExportDialog),
    Shortcut(Box<shortcut::ShortcutDialog>),
    ResourceTarget(Box<resource_target::ResourceTarget>),
    OfflineLaunch {
        id: String,
        uuid: String,
        name: Entity<TextInput>,
    },
    LaunchRecovery {
        focus: FocusHandle,
        recovery: crate::backend::AccountRecovery,
        reason: String,
    },
    LaunchAccount(Box<launch_account::LaunchAccountDialog>),
    Profiler(profiler::ProfilerDialog),
    StopGame {
        restart: Option<Size<Pixels>>,
        launch_id: String,
        name: String,
    },
    Remove {
        id: String,
        name: String,
        permanent_token: Option<String>,
    },
    CreateGroup {
        name: Entity<TextInput>,
    },
    RenameGroup {
        old_name: String,
        name: Entity<TextInput>,
    },
    ChangeGroup {
        id: String,
        choice: GroupChoice,
        name: Entity<TextInput>,
    },
    RemoveGroup {
        name: String,
    },
}

impl Dialog {
    fn input(&self) -> Option<&Entity<TextInput>> {
        Some(match self {
            Self::OfflineLaunch { name, .. }
            | Self::Add { name, .. }
            | Self::RenameTab { name, .. }
            | Self::CreateGroup { name }
            | Self::RenameGroup { name, .. }
            | Self::ChangeGroup {
                choice: GroupChoice::New,
                name,
                ..
            } => name,
            Self::Rename { value, .. } => value,
            Self::Copy(copy) => &copy.name,
            Self::Shortcut(shortcut) if shortcut.created.is_none() => &shortcut.name,
            Self::ResourceTarget(dialog)
                if matches!(dialog.result, Some(Ok(_))) && !dialog.installed =>
            {
                &dialog.query
            }
            Self::Edit { minimum, .. } => minimum,
            _ => return None,
        })
    }

    fn input_focus(&self, cx: &Context<Workspace>) -> Option<FocusHandle> {
        if let Self::DownloadFailure(dialog) = self {
            return Some(dialog.focus.clone());
        }
        if let Self::LaunchRecovery { focus, .. } | Self::LauncherError { focus, .. } = self {
            return Some(focus.clone());
        }
        if let Self::LaunchAccount(dialog) = self {
            return Some(dialog.focus.clone());
        }
        if let Self::Profiler(dialog) = self {
            return Some(dialog.focus.clone());
        }
        if let Self::Icon(dialog) = self {
            return Some(dialog.focus.clone());
        }
        if let Self::Export(dialog) = self {
            return Some(dialog.focus.clone());
        }
        self.input().map(|input| input.read(cx).focus_handle())
    }
}

#[derive(Clone, Copy)]
struct TabStripDrag {
    outside: bool,
    over_pane: bool,
    source: u64,
    target: u64,
    grab: gpui::Point<Pixels>,
    width: Pixels,
}

pub struct Workspace {
    game_only: Option<u32>,
    accounts_window: Option<WindowHandle<account_window::AccountsWindow>>,
    opening_accounts: bool,
    creation_window: Option<creation_window::Draft>,
    pending_pack_drops: VecDeque<PathBuf>,
    pack_drop_errors: Vec<String>,
    preferences: Option<WindowHandle<preferences::Preferences>>,
    opening_preferences: bool,
    editors: std::collections::HashMap<String, Option<gpui::WindowHandle<editor::Editor>>>,
    console_window_requests: std::collections::HashMap<String, editor::ConsoleWindowRequest>,
    home: WindowHandle<Self>,
    focus: FocusHandle,
    tab_bar_focus: FocusHandle,
    palette: Option<palette::CommandPalette>,
    window_background: Option<gpui::WindowBackgroundAppearance>,
    presented_backdrops: Vec<u32>,
    fullscreen_chrome: Option<(bool, f32)>,
    #[cfg(target_os = "macos")]
    native_titlebar_hidden: bool,
    focus_dialog: bool,
    selection: io::Result<TabSelection>,
    sessions: Vec<Session>,
    tabs: Tabs,
    hovered_tab: Option<u64>,
    tooltip: Option<view::Tooltip>,
    tab_press: Option<(u64, gpui::Point<Pixels>)>,
    tab_drag: Option<TabStripDrag>,
    tab_preview: Option<(u64, Entity<view::DraggedTabPill>)>,
    tab_landing: Option<(u64, gpui::Point<Pixels>)>,
    tab_close_pending: bool,
    pane_size: [f32; 2],
    dragging_divider: Option<panes::PaneDrag>,
    hovered_game: Option<u32>,
    _pane_focus: Option<Task<()>>,
    tab_scroll_handle: ScrollHandle,
    selected_instances: HashMap<u64, String>,
    _frontend_lock: std::fs::File,
    open_requests: async_channel::Receiver<crate::backend::OpenRequest>,
    pending_imports: std::collections::VecDeque<String>,
    sidebar_scroll: ScrollHandle,
    game_sidebar_open: bool,
    library_scrolls: RefCell<HashMap<u64, ScrollHandle>>,
    library_keyboard: RefCell<HashMap<u64, view::LibraryKeyboard>>,
    library_menu: Option<view::LibraryMenu>,
    launcher: Option<WorkspaceStore>,
    sheep: sheep::Connection,
    instances: Vec<Instance>,
    groups: std::collections::BTreeMap<String, bool>,
    ungrouped_collapsed: bool,
    global_play_time: Option<String>,
    edit_instance_on_double_click: bool,
    pending_errors: VecDeque<String>,
    settings: LauncherSettings,
    busy: bool,
    dialog: Option<Dialog>,
    dialog_error: Option<String>,
    _refresh: Task<()>,
    _game_shortcuts: Option<Task<()>>,
    _shortcut_recorder: Subscription,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.cancel_pane_resize();
        if let Some(backend) = self.sheep_backend() {
            backend.disconnect();
        }
        macos::register_tabs_hotkey(None);
    }
}

impl Workspace {
    pub fn new(
        window: &Window,
        owner: std::fs::File,
        invocation: crate::backend::Invocation,
        open_requests: async_channel::Receiver<crate::backend::OpenRequest>,
        cx: &mut Context<Self>,
    ) -> Self {
        macos::bind_overview_window(window);
        #[cfg(target_os = "macos")]
        macos::accept_library_url_drops(window, cx);
        cx.observe_self(Self::advance_pack_drop).detach();
        let refresh = cx.spawn(async move |workspace, cx| {
            let mut last_session_check = Instant::now();
            let mut interval = Duration::from_millis(400);
            loop {
                cx.background_executor().timer(interval).await;
                let Ok(next_interval) = workspace.update(cx, |workspace, cx| {
                    let chrome = macos::fullscreen_chrome(TAB_BAR_HEIGHT);
                    if chrome != workspace.fullscreen_chrome {
                        workspace.fullscreen_chrome = chrome;
                        cx.notify();
                    }
                    if last_session_check.elapsed() >= Duration::from_millis(400) {
                        last_session_check = Instant::now();
                        workspace.refresh(cx);
                    }
                    let watch_games = workspace.tabs.has_split()
                        && workspace.game_only.is_none()
                        && !workspace.tabs.is_zoomed()
                        && !workspace.game_overlay_open()
                        && workspace
                            .selection
                            .as_ref()
                            .is_ok_and(|s| s.has_visible_games());
                    let hovered = watch_games.then(macos::hovered_game_pane).flatten();
                    if hovered != workspace.hovered_game {
                        workspace.hovered_game = hovered;
                        cx.notify();
                    }
                    Duration::from_millis(if chrome.is_some() || watch_games {
                        30
                    } else {
                        400
                    })
                }) else {
                    break;
                };
                interval = next_interval;
            }
        });

        let pane_focus = macos::PaneFocus::listen().ok().map(|events| {
            cx.spawn(async move |workspace, cx| {
                while let Some(pid) = events.receive().await {
                    if workspace
                        .update(cx, |workspace, cx| {
                            if macos::frontmost_pid() == pid {
                                workspace.reflect_game_focus(pid, cx);
                                if workspace
                                    .selection
                                    .as_ref()
                                    .is_ok_and(|selection| selection.has_visible_games())
                                {
                                    cx.notify();
                                }
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
        let (game_shortcuts, shortcut_error) = match macos::GameShortcuts::listen() {
            Ok(shortcuts) => {
                let task = cx.spawn_in(window, async move |workspace, cx| {
                    while let Some(shortcut) = shortcuts.receive().await {
                        let updated = cx.update(|window, app| {
                            workspace.update(app, |workspace, cx| {
                                workspace.game_shortcut(shortcut, window, cx)
                            })
                        });
                        if !matches!(updated, Ok(Ok(()))) {
                            break;
                        }
                    }
                });
                (Some(task), None)
            }
            Err(error) => (None, Some(format!("Game shortcuts unavailable: {error}"))),
        };
        let root = cx.weak_entity();
        let host = window.window_handle();
        let shortcut_recorder = cx.intercept_keystrokes(move |event, window, app| {
            if window.window_handle() != host {
                return;
            }
            if let Some(root) = root.upgrade()
                && root.read(app).handles_palette_shortcut(&event.keystroke)
            {
                root.update(app, |workspace, cx| {
                    workspace.intercept_palette_shortcut(&event.keystroke, window, cx)
                });
            }
        });
        let root = cx.weak_entity();
        gpui::App::on_action(cx, move |_: &OpenLauncherSettings, app| {
            let root = root.clone();
            app.defer(move |app| {
                let _ = root.update(app, |workspace, cx| workspace.open_preferences(cx));
            });
        });
        let mut workspace = Self {
            game_only: None,
            accounts_window: None,
            opening_accounts: false,
            creation_window: None,
            pending_pack_drops: VecDeque::new(),
            pack_drop_errors: Vec::new(),
            preferences: None,
            opening_preferences: false,
            editors: Default::default(),
            console_window_requests: Default::default(),
            home: host.downcast::<Self>().expect("library window"),
            focus: cx.focus_handle(),
            tab_bar_focus: cx.focus_handle(),
            palette: None,
            window_background: None,
            presented_backdrops: Vec::new(),
            fullscreen_chrome: None,
            #[cfg(target_os = "macos")]
            native_titlebar_hidden: false,
            focus_dialog: false,
            selection: TabSelection::new(),
            sessions: Vec::new(),
            tabs: Tabs::new(),
            hovered_tab: None,
            tooltip: None,
            tab_press: None,
            tab_drag: None,
            tab_preview: None,
            tab_landing: None,
            tab_close_pending: false,
            pane_size: [1., 1.],
            dragging_divider: None,
            hovered_game: None,
            _pane_focus: pane_focus,
            tab_scroll_handle: ScrollHandle::new(),
            selected_instances: HashMap::new(),
            _frontend_lock: owner,
            open_requests,
            pending_imports: Default::default(),
            sidebar_scroll: ScrollHandle::new(),
            game_sidebar_open: false,
            library_scrolls: RefCell::default(),
            library_keyboard: RefCell::default(),
            library_menu: None,
            launcher: None,
            sheep: sheep::Connection::default(),
            instances: Vec::new(),
            groups: Default::default(),
            ungrouped_collapsed: false,
            global_play_time: None,
            edit_instance_on_double_click: false,
            pending_errors: shortcut_error.into_iter().collect(),
            settings: LauncherSettings::default(),
            busy: false,
            dialog: None,
            dialog_error: None,
            _refresh: refresh,
            _game_shortcuts: game_shortcuts,
            _shortcut_recorder: shortcut_recorder,
        };
        workspace.sheep.data_override = invocation.data;
        workspace.receive_open_request(invocation.request, cx);
        workspace.open_library(cx);
        workspace.apply_shortcuts(cx);
        workspace
    }

    fn game_shortcut(
        &mut self,
        shortcut: macos::GameShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab_close_pending {
            return;
        }
        if matches!(shortcut, macos::GameShortcut::FocusTabBar) {
            if self.editing_palette_shortcut()
                && let Some(binding) = self.settings.keybindings.binding(TabCommand::FocusTabBar)
            {
                self.record_global_palette_shortcut(&binding.keystroke(), window, cx);
            } else if self.dialog.is_none() {
                self.run_command(TabCommand::FocusTabBar, window, cx);
            }
            return;
        }
        self.reflect_game_focus(macos::frontmost_pid(), cx);
        let game = self
            .selected_session()
            .and_then(|session| session.game.as_ref());
        if self.palette.is_some()
            || self.dialog.is_some()
            || game.map(RunningGame::id) != Some(macos::frontmost_pid())
        {
            return;
        }
        self.handle_shortcut(shortcut, window, cx);
        if self.game_overlay_open()
            || self
                .selected_session()
                .is_none_or(|session| session.game.is_none())
        {
            cx.activate(true);
            window.activate_window();
        }
    }

    fn has_open_editors(&self, cx: &gpui::App) -> bool {
        self.editors
            .values()
            .any(|handle| handle.is_none_or(|window| window.read(cx).is_ok()))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.show_pending_recovery(cx);
        while let Ok(request) = self.open_requests.try_recv() {
            self.receive_open_request(request, cx);
        }
        self.handle_resource_open(cx);
        self.refresh_preparing_restarts(cx);
        if self.game_overlay_open() && self.presented_backdrops != self.game_backdrops() {
            cx.notify();
        }
        let mut exited = Vec::new();
        let mut restarts = Vec::new();
        let mut consoles = Vec::new();
        let mut quit_after_game_stop = false;
        let restart_blocked = self.restart_blocked();
        self.sessions.retain_mut(|session| {
            let Some(game) = &mut session.game else {
                return true;
            };
            if matches!(session.restart, Restart::Requesting) {
                return true;
            }
            if matches!(
                session.restart,
                Restart::Accepted {
                    preparing: true,
                    ..
                }
            ) && restart_blocked
                && self.tabs.tab_id(&Tab::Game(session.key.clone())).is_some()
            {
                return true;
            }
            let (message, failed) = match game.result.take() {
                None => return true,
                Some(Ok(0)) => (format!("{} closed.", session.name), false),
                Some(Ok(code)) if code < 0 => (
                    format!(
                        "{} stopped by signal {}. Check its logs.",
                        session.name,
                        code.unsigned_abs()
                    ),
                    true,
                ),
                Some(Ok(code)) => (
                    format!("{} exited with code {code}. Check its logs.", session.name),
                    true,
                ),
                Some(Err(error)) => (format!("{} stopped. {error}", session.name), true),
            };
            launch::console::report(&session.key, &message);
            if let Ok(selection) = &self.selection {
                selection.forget_game(game.id());
            }
            if let Restart::Accepted {
                viewport,
                preparing,
            } = session.restart
            {
                restarts.push(session.restart_launch(viewport, preparing));
            } else {
                consoles.push((session.id.clone(), session.console, failed));
                quit_after_game_stop = session.quit_after_game_stop && !failed;
            }
            if matches!(session.restart, Restart::None) {
                exited.push(Tab::Game(session.key.clone()));
            }
            false
        });
        if exited.is_empty() && restarts.is_empty() {
            self.refresh_game_only(cx);
            return;
        }
        if let Some(Dialog::StopGame { launch_id, .. }) = &self.dialog
            && !self.sessions.iter().any(|s| &s.backend_id == launch_id)
        {
            self.close_dialog(cx);
        }
        self.discover_sheep(cx);
        let previous = self.tabs.selected().clone();
        let visible_exit = exited
            .iter()
            .any(|tab| self.tabs.tab_id(tab) == self.tabs.tab_id(&previous));
        for tab in exited {
            self.tabs.remove(&tab);
        }
        if visible_exit {
            self.cancel_pane_resize();
            self.publish_selection_with_activation(self.tabs.selected() != &previous);
        }
        for (id, behavior, failed) in consoles {
            if failed && behavior.show_on_error {
                self.open_instance_console(&id, cx);
            } else if !failed && behavior.close_on_exit {
                self.close_instance_console(&id, cx);
            }
        }
        let restarting = !restarts.is_empty();
        for restart in restarts {
            self.relaunch(restart, cx);
        }
        if !restarting
            && quit_after_game_stop
            && self.sessions.is_empty()
            && !self.busy
            && self.dialog.is_none()
            && !self.has_open_editors(cx)
            && !self.opening_preferences
            && self
                .preferences
                .is_none_or(|window| window.read(cx).is_err())
            && self
                .accounts_window
                .is_none_or(|window| window.read(cx).is_err())
        {
            cx.quit();
        }
        cx.notify();
    }

    fn refresh_preparing_restarts(&mut self, cx: &mut Context<Self>) {
        let blocked = self.restart_blocked();
        let ready = self
            .sessions
            .iter_mut()
            .filter(|session| {
                session.deferred_start_error.is_some()
                    && match session.restart {
                        Restart::Requesting => false,
                        Restart::Accepted { .. } => {
                            !blocked || self.tabs.tab_id(&Tab::Game(session.key.clone())).is_none()
                        }
                        Restart::None => true,
                    }
            })
            .filter_map(|session| {
                session
                    .deferred_start_error
                    .take()
                    .map(|error| (session.key.clone(), error))
            })
            .collect::<Vec<_>>();
        for (key, error) in ready {
            self.finish_start(&key, Err(error), cx);
        }
    }

    fn restart_blocked(&self) -> bool {
        self.busy || self.dialog.is_some() || self.palette.is_some()
    }

    fn relaunch(&mut self, restart: RestartLaunch, cx: &mut Context<Self>) {
        let tab = Tab::Game(restart.key.clone());
        if restart.preparation.is_some() && self.tabs.tab_id(&tab).is_none() {
            return;
        }
        if !self.restart_blocked()
            && self.instances.iter().any(|instance| {
                instance.id == restart.id
                    && instance.uuid == restart.uuid
                    && instance.path == restart.key
            })
        {
            self.tabs.select(tab.clone());
            self.launch_with_options(
                &restart.id,
                None,
                restart.viewport,
                LaunchOptions {
                    target: restart
                        .preparation
                        .as_ref()
                        .and_then(|launch| launch.target.clone()),
                    restart: Some(&restart),
                    ..Default::default()
                },
                cx,
            );
        } else if self.sheep_backend().is_some() {
            self.report_error(
                "Could not restart the instance. Launch it again when ready.".into(),
                cx,
            );
        }
        if self.session_for(&restart.id).is_none() {
            self.tabs.launch_failed(&tab, restart.replaced_tab);
            self.publish_selection();
        }
    }

    fn refresh_game_only(&mut self, cx: &mut Context<Self>) {
        if self.game_overlay_open() || self.game_only.is_some() {
            return;
        }
        let Tab::Game(key) = self.tabs.selected() else {
            return;
        };
        let Some(session) = self.sessions.iter_mut().find(|session| &session.key == key) else {
            return;
        };
        let Some(pid) = session.game.as_ref().map(RunningGame::id) else {
            return;
        };
        if session.hide_launcher_pending
            && !session.launch_stop_pending()
            && self
                .selection
                .as_ref()
                .is_ok_and(|selection| selection.has_presented_pane(pid))
        {
            session.hide_launcher_pending = false;
            self.game_only = Some(pid);
            self.hovered_game = None;
            self.tooltip = None;
            self.publish_game_layout(macos::frontmost_pid() == pid);
            cx.notify();
        }
    }

    fn selected_session(&self) -> Option<&Session> {
        self.pane_session(self.tabs.selected())
    }

    fn game_backdrops(&self) -> Vec<u32> {
        let Ok(selection) = &self.selection else {
            return Vec::new();
        };
        if !self.game_overlay_open() {
            return self
                .presented_backdrops
                .iter()
                .copied()
                .filter(|pid| selection.awaiting_front(*pid))
                .collect();
        }
        self.visible_games()
            .into_iter()
            .map(|(pid, _)| pid)
            .filter(|pid| {
                self.presented_backdrops.contains(pid) || selection.has_presented_pane(*pid)
            })
            .collect()
    }

    fn tab_title(&self, tab: &Tab) -> &str {
        match tab {
            Tab::Library(_) => LAUNCHER_TITLE,
            Tab::Game(key) => self
                .sessions
                .iter()
                .find(|session| &session.key == key)
                .map_or("Minecraft", |session| &session.name),
        }
    }

    fn display_tab_title(&self, tab: &Tab) -> String {
        self.tabs
            .custom_title(tab)
            .unwrap_or_else(|| self.tab_title(tab))
            .to_owned()
    }

    fn open_tab_rename(&mut self, cx: &mut Context<Self>) {
        let selected = self.tabs.selected();
        let tab = self
            .tabs
            .tab_id(selected)
            .expect("selected tab is in the tab strip");
        let title = self.display_tab_title(selected);
        let name = cx.new(|cx| TextInput::new("", title, cx).verbatim_placeholder());
        self.show_dialog(Dialog::RenameTab { tab, name }, cx);
    }

    fn publish_selection(&mut self) {
        self.publish_selection_with_activation(true);
    }

    fn publish_launcher_focus(&mut self) {
        self.publish_selection_with_activation(false);
    }

    fn publish_selection_with_activation(&mut self, activate_game: bool) {
        if let Some(index) = self.tabs.iter().position(|tab| tab == self.tabs.selected()) {
            self.tab_scroll_handle.scroll_to_item(index);
        }
        self.publish_game_layout(activate_game);
    }

    fn publish_game_layout(&mut self, activate_game: bool) {
        let pid = self
            .selected_session()
            .and_then(|session| session.game.as_ref())
            .map(RunningGame::id);
        let overlay = self.game_overlay_open();
        if self.game_only != pid || overlay {
            self.game_only = None;
        }
        if activate_game && pid.is_some() {
            self.tooltip = None;
        }
        let panes = self.visible_games();
        let result = self
            .selection
            .as_mut()
            .map_err(|error| error.to_string())
            .and_then(|selection| {
                selection
                    .select_layout(pid, &panes, overlay, activate_game)
                    .map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            if !overlay && activate_game && pid.is_some() {
                self.pending_errors
                    .push_back(format!("Couldn’t switch the game tab: {error}"));
            }
        } else if let Some(pid) = pid
            && !overlay
            && activate_game
        {
            macos::yield_to_game(pid);
        }
    }

    fn focus_tab_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.game_only = None;
        if let Tab::Game(key) = self.tabs.selected()
            && let Some(session) = self.sessions.iter_mut().find(|session| &session.key == key)
        {
            session.hide_launcher_pending = false;
        }
        self.publish_launcher_focus();
        macos::focus_tabs();
        window.focus(&self.tab_bar_focus, cx);
        cx.notify();
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tabs.select(tab) {
            self.tab_selected(cx);
        }
    }

    fn tab_selected(&mut self, cx: &mut Context<Self>) {
        self.cancel_pane_resize();
        self.hovered_tab = None;
        if matches!(self.tabs.selected(), Tab::Library(_)) && !self.busy {
            self.load_library(cx);
        }
        if self.tab_drag.is_some() {
            self.publish_game_layout(false);
        } else {
            self.publish_selection();
        }
        cx.notify();
    }

    fn open_library_tab(&mut self, cx: &mut Context<Self>) {
        let tab = self.tabs.add_library();
        self.select_tab(tab, cx);
    }

    fn next_tab(&mut self, cx: &mut Context<Self>) {
        self.tabs.cycle(true);
        self.tab_selected(cx);
    }

    fn previous_tab(&mut self, cx: &mut Context<Self>) {
        self.tabs.cycle(false);
        self.tab_selected(cx);
    }

    fn remove_workspace_tab(&mut self, id: u64) -> bool {
        let Some(tab) = self.tabs.tab_by_id(id).cloned() else {
            return false;
        };
        for member in self
            .tabs
            .tab_members(&tab)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>()
        {
            self.detach_session(&member);
        }
        self.tabs.remove_tab(&tab)
    }

    fn detach_session(&mut self, pane: &Tab) {
        let Tab::Game(key) = pane else {
            return;
        };
        let Some(session) = self.sessions.iter_mut().find(|session| &session.key == key) else {
            return;
        };
        session.replaced_tab = None;
        if session.game.is_none() && !session.launch_stop_pending() {
            let id = session.backend_id.clone();
            self.cancel_sheep_launch(&id);
        }
    }

    fn cancel_sheep_launch(&self, launch_id: &str) {
        if let Some(backend) = self.sheep_backend() {
            backend.cancel(launch_id);
        }
    }

    fn request_close_tab(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_close_pending {
            return;
        }
        let Some(tab) = self.tabs.tab_by_id(id) else {
            return;
        };
        if !self
            .tabs
            .tab_members(tab)
            .iter()
            .any(|pane| matches!(pane, Tab::Game(_)))
        {
            if self.remove_workspace_tab(id) {
                self.publish_selection();
            }
            cx.notify();
            return;
        }

        let title = format!("Close tab “{}”?", self.display_tab_title(tab));
        let detail = if self.tabs.tab_members(tab).iter().any(|pane| {
            self.pane_session(pane)
                .is_some_and(|session| session.game.is_none())
        }) {
            "Pending launches will be cancelled. Running Minecraft sessions will continue in the background."
        } else {
            "Minecraft sessions in this tab will keep running in the background."
        };
        let resume_game = self
            .selected_session()
            .and_then(|session| session.game.as_ref())
            .is_some_and(|game| game.id() == macos::frontmost_pid());
        self.tab_close_pending = true;
        self.publish_launcher_focus();
        cx.activate(true);
        window.activate_window();
        let reply = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(detail),
            &["Cancel", "Close Tab"],
            cx,
        );
        cx.spawn(async move |workspace, cx| {
            let confirmed = reply.await == Ok(1);
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.tab_close_pending = false;
                let selection_changed = confirmed && workspace.remove_workspace_tab(id);
                workspace.publish_selection_with_activation(selection_changed || resume_game);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn launch(&mut self, id: &str, viewport: Size<Pixels>, cx: &mut Context<Self>) {
        self.launch_target(id, None, None, viewport, cx);
    }

    fn launch_target(
        &mut self,
        id: &str,
        target: Option<QuickPlay>,
        source_pane: Option<u64>,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.launch_with_options(
            id,
            source_pane,
            viewport,
            LaunchOptions {
                target,
                ..Default::default()
            },
            cx,
        );
    }

    fn launch_with_options(
        &mut self,
        id: &str,
        source_pane: Option<u64>,
        viewport: Size<Pixels>,
        options: LaunchOptions<'_>,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if self.sheep_backend().is_none() {
            self.report_error("The Sheep backend is unavailable.".into(), cx);
            return;
        }
        let Some(launcher) = self.launcher.clone() else {
            return;
        };
        let Some(instance) = self.instances.iter().find(|instance| instance.id == id) else {
            return;
        };
        let LaunchOptions {
            shortcut,
            account_choice,
            restart,
            ..
        } = options;
        if let Some(choice) = account_choice
            && (instance.uuid != choice.instance_uuid
                || instance.locked
                || self.session_for(id).is_some()
                || source_pane.is_some_and(|pane| self.tabs.tab_id(&Tab::Library(pane)).is_none()))
        {
            self.report_error(
                "The requested instance changed. Launch the instance again.".into(),
                cx,
            );
            return;
        }
        let key = instance.path.clone();
        let game_tab = Tab::Game(key.clone());
        if let Some(session) = self.sessions.iter_mut().find(|session| session.key == key) {
            if let Some(library) = self.tabs.open_game(game_tab, source_pane)
                && session.game.is_none()
            {
                session.replaced_tab = Some(library);
            }
            self.tab_selected(cx);
            return;
        }
        if let Some(error) = self.sheep.account_error.clone() {
            self.report_error(error, cx);
            return;
        }
        let restart_preparation = restart.and_then(|restart| restart.preparation.as_ref());
        if restart_preparation.is_some_and(|launch| launch.profile.is_none())
            && (self.active_account().is_some()
                || instance.instance_account_id.is_some()
                || !self.sheep.demo_selected)
        {
            self.report_error(
                "The launch account preferences have changed. Launch the instance again.".into(),
                cx,
            );
            return;
        }
        let pinned = restart_preparation
            .and_then(|launch| launch.profile.as_deref())
            .or_else(|| shortcut.and_then(|shortcut| shortcut.profile.as_deref()))
            .or(instance.instance_account_id.as_deref());
        if pinned.is_none()
            && account_choice.is_none()
            && self.active_account().is_none()
            && !self.sheep.demo_selected
        {
            if self.dialog.is_none() && self.palette.is_none() {
                if !self
                    .profiles()
                    .iter()
                    .any(|profile| profile.launch_eligible)
                {
                    self.prompt_launch_recovery(
                        crate::backend::AccountRecovery::SignIn,
                        "No signed-in account is available to play Minecraft: Java Edition.".into(),
                        cx,
                    );
                    return;
                }
                let dialog = launch_account::LaunchAccountDialog::new(
                    instance,
                    options.target,
                    source_pane,
                    shortcut.cloned(),
                    options.offline_name,
                    cx,
                );
                self.show_dialog(Dialog::LaunchAccount(Box::new(dialog)), cx);
            } else if shortcut.is_some() {
                let message =
                    "Close the open dialog or command palette, then open the shortcut again.";
                if self.dialog.is_some() {
                    self.report_error(message.into(), cx);
                } else {
                    let home = self.home;
                    cx.defer(move |cx| {
                        if let Ok(reply) = home.update(cx, |_, window, cx| {
                            window.prompt(
                                PromptLevel::Warning,
                                "Shortcut needs an account",
                                Some(message),
                                &["OK"],
                                cx,
                            )
                        }) {
                            cx.spawn(async move |_| {
                                let _ = reply.await;
                            })
                            .detach();
                        }
                    });
                }
            }
            return;
        }
        let window_id = macos::overview_window_id();
        let Ok(selection) = &self.selection else {
            self.pending_errors
                .push_back("Couldn’t initialize the game tab controls.".into());
            cx.notify();
            return;
        };
        if window_id == 0 || !macos::track_overview_geometry(selection.path(), TAB_BAR_HEIGHT) {
            self.pending_errors
                .push_back("Couldn’t track the launcher’s native window.".into());
            cx.notify();
            return;
        }

        let viewport = if !instance.locked
            && self.sessions.is_empty()
            && self.tabs.iter().count() == 1
            && self.tabs.tab_members(self.tabs.selected()).len() == 1
        {
            if instance.launch_maximized {
                macos::fit_overview_content(None).unwrap_or(viewport)
            } else if let Some(preferred) = instance.window_size {
                macos::fit_overview_content(Some(self.preferred_viewport_size(preferred)))
                    .unwrap_or(viewport)
            } else {
                viewport
            }
        } else {
            viewport
        };
        let [mut width, height] = Self::pane_area(
            viewport,
            self.fullscreen_chrome.map_or(0., |(_, inset)| inset),
        );
        if self.game_sidebar_open {
            width -= Self::sidebar_extent(width);
        }
        let [width, height] = panes::layout_size([width, height]);
        let rect = self
            .tabs
            .layout(width, height)
            .rect(self.tabs.selected())
            .expect("the focused pane is visible");
        let [game_width, game_height] = panes::game_size(rect, [width, height]);
        let tab = TabTarget {
            window_id,
            top_inset: f64::from(TAB_BAR_HEIGHT),
            width: game_width.max(64.) as u32,
            height: game_height.max(64.) as u32,
            selection_path: selection.path().to_owned(),
        };
        let id = id.to_owned();
        let name = instance.name.clone();
        let console = ConsoleBehavior::load(&launcher, instance);
        let pinned = pinned.or(account_choice.map(|choice| choice.profile_id.as_str()));
        let backend_id = self.sheep.next_launch();
        let replaced_tab = self
            .tabs
            .open_game(game_tab, source_pane)
            .or_else(|| restart.and_then(|restart| restart.replaced_tab.clone()));
        self.sessions.push(Session {
            restart: Restart::None,
            canceling_preparation: false,
            preparation: LaunchPreparation {
                target: options.target.clone(),
                profile: pinned
                    .or_else(|| self.active_account().map(|account| account.id.as_str()))
                    .map(str::to_owned),
            },
            deferred_start_error: None,
            temporary_offline: options.offline_name.is_some(),
            uuid: instance.uuid.clone(),
            id: id.clone(),
            key: key.clone(),
            name,
            game: None,
            backend_id: backend_id.clone(),
            progress: None,
            replaced_tab,
            console,
            profiler_wait: None,
            hide_launcher_pending: false,
            quit_after_game_stop: false,
        });
        self.tab_selected(cx);
        let editor_open = self
            .editors
            .get(&id)
            .and_then(Option::as_ref)
            .is_some_and(|editor| editor.read(cx).is_ok());
        launch::console::begin(&key, editor_open);
        if console.show_on_launch {
            let id = id.clone();
            cx.spawn(async move |workspace, cx| {
                _ = workspace.update(cx, |workspace, cx| {
                    if workspace.session_for(&id).is_some() {
                        workspace.open_instance_console(&id, cx);
                    }
                });
            })
            .detach();
        }

        self.start_sheep_game(&backend_id, &id, &key, &tab, options, cx);
    }

    fn finish_start(
        &mut self,
        key: &Path,
        result: Result<RunningGame, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.sessions.iter().position(|session| session.key == key) else {
            return;
        };
        let game_tab = Tab::Game(key.to_owned());
        let selected = self.tabs.selected() == &game_tab;
        match result {
            Ok(game) => {
                let session = &mut self.sessions[index];
                session.game = Some(game);
                session.progress = None;
                session.profiler_wait = None;
                session.replaced_tab = None;
                if self.sheep.refresh_after_launch {
                    self.discover_sheep(cx);
                }
            }
            Err(error) => {
                match self.sessions[index].restart {
                    Restart::Requesting => {
                        self.sessions[index].deferred_start_error = Some(error);
                        return;
                    }
                    Restart::Accepted {
                        viewport,
                        preparing,
                    } => {
                        if self.restart_blocked() && self.tabs.tab_id(&game_tab).is_some() {
                            self.sessions[index].deferred_start_error = Some(error);
                            return;
                        }
                        let session = self.sessions.remove(index);
                        self.relaunch(session.restart_launch(viewport, preparing), cx);
                        cx.notify();
                        return;
                    }
                    Restart::None => {}
                }
                let session = self.sessions.remove(index);
                launch::console::report(&session.key, &error);
                if self.tabs.tab_id(&game_tab) == self.tabs.tab_id(self.tabs.selected()) {
                    self.cancel_pane_resize();
                }
                self.tabs.launch_failed(&game_tab, session.replaced_tab);
                if session.console.show_on_error {
                    self.open_instance_console(&session.id, cx);
                }
            }
        }
        let pending = self
            .selection
            .as_ref()
            .is_ok_and(|selection| selection.pending_game_focus())
            && macos::frontmost_pid() == std::process::id();
        self.publish_selection_with_activation(selected || pending);
        cx.notify();
    }

    fn apply_shortcuts(&mut self, cx: &mut Context<Self>) {
        let bindings = &self.settings.keybindings;
        if let Err(error) = crate::configure_shortcuts(bindings, cx) {
            self.pending_errors.push_back(error);
        }
        if let Ok(selection) = &self.selection
            && let Err(error) = selection.publish_keybindings(&bindings.native_config())
        {
            self.pending_errors
                .push_back(format!("Couldn’t update game shortcuts: {error}"));
        }
    }

    fn load_library(&mut self, cx: &mut Context<Self>) {
        self.discover_sheep(cx);
    }

    fn play_time_label(&self, instance: &Instance) -> Option<String> {
        (instance.show_time && instance.play_time > 0).then(|| instance.play_time_label.clone())
    }

    fn session_for(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
    }

    fn show_dialog(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.dialog = Some(dialog);
        self.sheep.archive_cancelled = false;
        if self.game_overlay_open() {
            self.publish_launcher_focus();
        }
        self.focus_dialog = true;
        self.dialog_error = None;
        cx.notify();
    }

    fn close_dialog(&mut self, cx: &mut Context<Self>) {
        if matches!(self.dialog, Some(Dialog::Add { .. })) && self.creation_window.is_none() {
            if self.busy && self.archive_can_cancel_extraction() {
                self.cancel_archive_extraction(cx);
                return;
            }
            self.cancel_archive_download();
        }
        if !self.busy {
            let was_overlay = self.game_overlay_open();
            let finished_palette = self.has_palette_form();
            if finished_palette {
                self.palette = None;
            }
            self.dialog = None;
            if finished_palette {
                self.publish_selection();
            } else if was_overlay {
                self.publish_launcher_focus();
            }
            self.focus_dialog = true;
            self.dialog_error = None;
            cx.notify();
        }
    }

    fn open_add(&mut self, cx: &mut Context<Self>) {
        self.open_add_to_group(None, cx);
    }

    fn open_add_in_group(&mut self, name: &str, cx: &mut Context<Self>) {
        self.open_add_to_group(Some(name.to_owned()), cx);
    }

    fn open_add_to_group(&mut self, group: Option<String>, cx: &mut Context<Self>) {
        if self.activate_creation_window(cx)
            || self.busy
            || self.dialog.is_some()
            || self.sheep_backend().is_none()
        {
            return;
        }
        let dialog = Self::creation_form(group, cx);
        self.present_creation_window(dialog, cx);
        self.load_creation_options(cx);
    }

    fn open_palette_add(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.sheep_backend().is_none() || self.creation_window.is_some() {
            return;
        }
        let dialog = Self::creation_form(None, cx);
        self.show_dialog(dialog, cx);
        self.load_creation_options(cx);
    }

    fn creation_form(group: Option<String>, cx: &mut Context<Self>) -> Dialog {
        let name = cx.new(|cx| {
            TextInput::new("", "Instance name", cx)
                .accessible_label("Instance name")
                .accessible_id("creation-instance-name")
        });
        let creation = Box::new(creation::Creation::new(cx));
        Dialog::Add {
            creation,
            name,
            from_group: group.is_some(),
            group,
            versions: Vec::new(),
            version: None,
            loading: false,
        }
    }

    fn load_creation_options(&mut self, cx: &mut Context<Self>) {
        self.load_instance_versions(false, cx);
        self.load_creation_template(cx);
        self.load_creation_roots(cx);
    }

    fn load_instance_versions(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            self.creation_error("The Sheep backend is unavailable.".into(), cx);
            return;
        };
        if self.busy {
            return;
        }
        let Some(Dialog::Add {
            name,
            loading,
            creation,
            ..
        }) = self.creation_dialog_mut()
        else {
            return;
        };
        if *loading {
            return;
        }
        let name = name.clone();
        *loading = true;
        creation.catalog_refresh = None;
        self.clear_creation_error();
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = backend.versions(refresh).await;
            _ = workspace.update(cx, |this, cx| {
                let Some(Dialog::Add {
                    versions,
                    version,
                    loading,
                    name: current_name,
                    creation,
                    ..
                }) = this.creation_dialog_mut()
                else {
                    return;
                };
                if !*loading || *current_name != name {
                    return;
                }
                *loading = false;
                match result {
                    Ok(available) => {
                        creation.correct_version(&available.versions, version);
                        creation.loaders = available.loaders;
                        *versions = available.versions;
                        if refresh {
                            creation.catalog_refresh = Some(Ok(()));
                        }
                    }
                    Err(_) if creation.source == "import" => {}
                    Err(error) if refresh => creation.catalog_refresh = Some(Err(error)),
                    Err(error) => this.creation_error(error, cx),
                }
                this.update_creation_name(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn open_edit(&mut self, instance: Instance, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let minimum =
            cx.new(|cx| TextInput::new(instance.min_mib.unwrap_or(512).to_string(), "", cx));
        let maximum =
            cx.new(|cx| TextInput::new(instance.max_mib.unwrap_or(4096).to_string(), "", cx));
        self.show_dialog(
            Dialog::Edit {
                override_memory: instance.max_mib.is_some(),
                instance: Box::new(instance),
                minimum,
                maximum,
            },
            cx,
        );
    }

    fn open_instance_rename(&mut self, instance: Instance, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let mode = self
            .workspace_store()
            .and_then(|store| store.read_preferences().ok())
            .and_then(|settings| crate::client::setting(&settings, "InstRenamingMode"));
        let rename_folder = match mode.as_deref() {
            Some("MetadataOnly") => RenameFolder::DisplayNameOnly,
            Some("PhysicalDir") => RenameFolder::Always,
            _ => RenameFolder::Ask(false),
        };
        let value = cx.new(|cx| {
            TextInput::new(instance.name, "Name", cx)
                .accessible_label("Name")
                .accessible_id("rename-instance-name")
        });
        self.show_dialog(
            Dialog::Rename {
                id: instance.id,
                value,
                rename_folder,
            },
            cx,
        );
    }

    fn open_instance_delete(&mut self, instance: Instance, cx: &mut Context<Self>) {
        if self.session_for(&instance.id).is_some() {
            return;
        }
        self.show_dialog(
            Dialog::Remove {
                id: instance.id,
                name: instance.name,
                permanent_token: None,
            },
            cx,
        );
    }

    fn open_create_group(&mut self, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            TextInput::new("", "Group name", cx)
                .accessible_id("new-group-name")
                .accessible_label("Group name")
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        self.show_dialog(Dialog::CreateGroup { name }, cx);
    }

    fn open_rename_group(&mut self, name: &str, cx: &mut Context<Self>) {
        if name.is_empty() || !self.groups.contains_key(name) {
            return;
        }
        let old_name = name.to_owned();
        let name =
            cx.new(|cx| TextInput::new(name, "Group name", cx).accessible_label("Group name"));
        self.show_dialog(Dialog::RenameGroup { old_name, name }, cx);
    }

    fn open_group_picker(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(instance) = self.instances.iter().find(|instance| instance.id == id) else {
            return;
        };
        let choice = instance
            .group
            .clone()
            .map_or(GroupChoice::Ungrouped, GroupChoice::Existing);
        let name =
            cx.new(|cx| TextInput::new("", "Group name", cx).accessible_label("New group name"));
        self.show_dialog(
            Dialog::ChangeGroup {
                id: id.to_owned(),
                choice,
                name,
            },
            cx,
        );
    }

    fn open_remove_group(&mut self, name: &str, cx: &mut Context<Self>) {
        self.show_dialog(
            Dialog::RemoveGroup {
                name: name.to_owned(),
            },
            cx,
        );
    }

    fn select_group_choice(&mut self, selection: GroupChoice, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(Dialog::ChangeGroup { choice, .. }) = &mut self.dialog
        {
            self.focus_dialog = selection == GroupChoice::New;
            *choice = selection;
            self.dialog_error = None;
            cx.notify();
        }
    }

    fn submit_dialog(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match &self.dialog {
            Some(Dialog::RenameTab { tab, name }) => {
                let title = name.read(cx).value().trim();
                self.tabs
                    .set_title(*tab, (!title.is_empty()).then(|| title.to_owned()));
                self.close_dialog(cx);
            }
            Some(Dialog::Add { .. }) => self.submit_creation(cx),
            Some(Dialog::Edit {
                instance,
                minimum,
                maximum,
                override_memory,
            }) => {
                let id = instance.id.clone();
                let memory = if *override_memory {
                    match (
                        minimum.read(cx).value().trim().parse::<u32>(),
                        maximum.read(cx).value().trim().parse::<u32>(),
                    ) {
                        (Ok(minimum), Ok(maximum)) => Some((minimum, maximum)),
                        _ => {
                            self.report_error("Enter memory limits in whole megabytes.".into(), cx);
                            return;
                        }
                    }
                } else {
                    None
                };
                self.mutate_sheep("instances.memory", serde_json::json!({
                    "instanceId": id, "minMiB": memory.map(|v| v.0), "maxMiB": memory.map(|v| v.1)
                }), false, cx);
            }
            Some(Dialog::Copy(_)) => self.submit_copy(cx),
            Some(Dialog::Export(_)) => self.submit_export(cx),
            Some(Dialog::Shortcut(_)) => self.submit_shortcut(cx),
            Some(Dialog::ResourceTarget(_)) => self.submit_resource_target(cx),
            Some(Dialog::OfflineLaunch { .. }) => self.submit_offline_launch(cx),
            Some(Dialog::LaunchRecovery { recovery, .. }) => {
                let recovery = recovery.clone();
                self.close_dialog(cx);
                self.open_accounts_for_login(Some(recovery), cx);
            }
            Some(Dialog::LaunchAccount(_)) => self.submit_launch_account(cx),
            Some(Dialog::Rename {
                id,
                value,
                rename_folder,
            }) => {
                let rename_folder = matches!(
                    rename_folder,
                    RenameFolder::Always | RenameFolder::Ask(true)
                );
                if rename_folder && self.editors.contains_key(id) {
                    self.report_error(
                        "Close the instance editor before renaming its folder.".into(),
                        cx,
                    );
                    return;
                }
                self.mutate_sheep(
                    "instances.rename",
                    serde_json::json!({
                        "instanceId": id,
                        "name": value.read(cx).value().trim(),
                        "renameFolder": rename_folder,
                    }),
                    false,
                    cx,
                );
            }
            Some(Dialog::CreateGroup { name }) => {
                if name.read(cx).value().trim().is_empty() {
                    return;
                }
                self.mutate_sheep(
                    "groups.create",
                    serde_json::json!({"name": name.read(cx).value().trim()}),
                    false,
                    cx,
                );
            }
            Some(Dialog::RenameGroup { old_name, name }) => {
                self.mutate_sheep(
                    "groups.rename",
                    serde_json::json!({"name": old_name, "newName": name.read(cx).value().trim()}),
                    false,
                    cx,
                );
            }
            Some(Dialog::ChangeGroup {
                id, choice, name, ..
            }) => {
                let id = id.clone();
                let group = match choice {
                    GroupChoice::Ungrouped => String::new(),
                    GroupChoice::Existing(name) => name.clone(),
                    GroupChoice::New => {
                        let name = name.read(cx).value();
                        if name.trim().is_empty() {
                            self.report_error("Enter a group name.".into(), cx);
                            return;
                        }
                        name.to_owned()
                    }
                };
                self.assign_sheep_group(&id, group.trim(), cx);
            }
            Some(Dialog::RemoveGroup { name }) => {
                self.mutate_sheep(
                    "groups.remove",
                    serde_json::json!({"name": name}),
                    false,
                    cx,
                );
            }
            Some(Dialog::StopGame {
                launch_id, restart, ..
            }) => {
                let (launch_id, restart) = (launch_id.clone(), *restart);
                self.close_dialog(cx);
                if let Some(viewport) = restart {
                    self.restart_game(launch_id, viewport, cx);
                } else if self.sessions.iter().any(|session| {
                    session.backend_id == launch_id
                        && session.game.is_some()
                        && matches!(session.restart, Restart::None)
                }) {
                    self.cancel_sheep_launch(&launch_id);
                }
            }
            Some(Dialog::Remove {
                id,
                permanent_token,
                ..
            }) => {
                if self.session_for(id).is_some() {
                    self.report_error("Stop the instance before removing it.".into(), cx);
                    return;
                }
                let mut params = serde_json::json!({"instanceId": id});
                if let Some(token) = permanent_token {
                    params["permanentToken"] = serde_json::json!(token);
                }
                self.mutate_sheep("instances.remove", params, false, cx);
            }
            Some(Dialog::LauncherError { retry, .. }) => {
                let retry = *retry;
                self.close_dialog(cx);
                if retry {
                    self.open_library(cx);
                }
            }
            Some(Dialog::Icon(_) | Dialog::DownloadFailure(_)) => self.close_dialog(cx),
            Some(Dialog::Profiler(_)) => self.submit_profiler(cx),
            None => {}
        }
    }

    fn show_pending_error(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.game_overlay_open()
            || self.creation_window.is_some()
            || self.library_menu.is_some()
        {
            return;
        }
        let message = self.pending_errors.pop_front().or_else(|| {
            if self.pending_pack_drops.is_empty() && !self.pack_drop_errors.is_empty() {
                Some(std::mem::take(&mut self.pack_drop_errors).join("\n"))
            } else {
                None
            }
        });
        if let Some(message) = message {
            self.show_dialog(
                Dialog::LauncherError {
                    message,
                    retry: self.sheep_backend().is_none(),
                    focus: cx.focus_handle(),
                },
                cx,
            );
        }
    }

    fn report_error(&mut self, error: String, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            self.dialog_error = Some(error);
        } else {
            self.pending_errors.push_back(error);
        }
        cx.notify();
    }

    fn change_tab_keybinding(
        &mut self,
        command: TabCommand,
        stroke: Option<&Keystroke>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut bindings = self.settings.keybindings.clone();
        bindings.set(command, stroke.map(TabBinding::from_keystroke).transpose()?)?;
        self.save_tab_keybindings(bindings, cx)
    }

    fn record_tab_keybinding(
        &mut self,
        command: TabCommand,
        index: usize,
        stroke: &Keystroke,
        insert: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if command == TabCommand::FocusTabBar {
            return self.change_tab_keybinding(command, Some(stroke), cx);
        }
        let mut bindings = self.settings.keybindings.clone();
        bindings.update_at(command, index, TabBinding::from_keystroke(stroke)?, insert)?;
        self.save_tab_keybindings(bindings, cx)
    }

    fn reset_tab_keybinding(
        &mut self,
        command: TabCommand,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut bindings = self.settings.keybindings.clone();
        bindings.reset(command)?;
        self.save_tab_keybindings(bindings, cx)
    }

    fn save_tab_keybindings(
        &mut self,
        bindings: TabKeybindings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let launcher = self
            .workspace_store()
            .ok_or("Launcher settings are unavailable.")?;
        let focus_changed = self.settings.keybindings.binding(TabCommand::FocusTabBar)
            != bindings.binding(TabCommand::FocusTabBar);
        if focus_changed {
            crate::configure_focus_shortcut(&bindings)?;
        }
        if let Err(error) = launcher.save_keybindings(&bindings) {
            if focus_changed
                && let Err(restore_error) =
                    crate::configure_focus_shortcut(&self.settings.keybindings)
            {
                macos::register_tabs_hotkey(None);
                return Err(format!("Couldn’t save shortcuts: {error}. {restore_error}"));
            }
            return Err(format!("Couldn’t save shortcuts: {error}"));
        }
        crate::configure_launcher_shortcuts(&bindings, cx);
        self.settings.keybindings = bindings;
        if let Ok(selection) = &self.selection {
            selection
                .publish_keybindings(&self.settings.keybindings.native_config())
                .map_err(|error| {
                    format!("Saved shortcuts, but couldn’t update the running games: {error}")
                })?;
        }
        Ok(())
    }

    fn open_instance_folder(&mut self, id: &str, part: Option<&str>, cx: &mut Context<Self>) {
        let path = self
            .instances
            .iter()
            .find(|instance| instance.id == id)
            .map(|instance| match part {
                None => instance.path.clone(),
                Some(part) => instance.game_root.join(part),
            })
            .filter(|path| path.is_absolute())
            .ok_or("This instance folder is unavailable.");
        match path {
            Ok(path) => self.open_folder(&path, cx),
            Err(error) => self.report_error(error.to_string(), cx),
        }
    }

    fn open_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !path.is_dir() {
            self.report_error(
                format!("This folder doesn’t exist yet: {}", path.display()),
                cx,
            );
            return;
        }
        let path = path.to_owned();
        let task = cx
            .background_executor()
            .spawn(async move { open_folder_in_finder(&path) });
        cx.spawn(async move |workspace, cx| {
            if let Err(error) = task.await {
                _ = workspace.update(cx, |this, cx| this.report_error(error, cx));
            }
        })
        .detach();
    }
}

fn open_folder_in_finder(path: &Path) -> Result<(), String> {
    let output = Command::new("/usr/bin/open").arg(path).output();
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!(
            "Couldn’t open {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Err(format!("Couldn’t open {}: {error}", path.display())),
    }
}

impl crate::backend::Account {
    fn display_name(&self) -> String {
        if self.offline {
            format!("{} ({})", self.name, preferences::translate("Offline"))
        } else {
            self.name.clone()
        }
    }
}
