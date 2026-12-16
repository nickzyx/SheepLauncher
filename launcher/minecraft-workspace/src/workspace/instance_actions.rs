use super::{Restart as RestartState, Workspace, editor::Page};
use crate::client::Instance;
use gpui::{Context, Window};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InstanceAction {
    Launch,
    Profiler,
    LaunchOffline,
    Stop,
    Restart,
    Edit,
    Memory,
    Content,
    Notes,
    Worlds,
    Screenshots,
    Logs,
    ChangeIcon,
    Rename,
    ChangeGroup,
    MinecraftFolder,
    ModsFolder,
    ConfigFolder,
    InstanceFolder,
    Copy,
    Export,
    Shortcut,
    Delete,
}

impl Workspace {
    pub(super) fn request_game_stop(
        &mut self,
        id: &str,
        action: InstanceAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(instance) = self.instances.iter().find(|i| i.id == id) else {
            return;
        };
        if !matches!(action, InstanceAction::Stop | InstanceAction::Restart)
            || !self.instance_action_enabled(instance, action)
        {
            return;
        }
        let Some(session) = self.session_for(id) else {
            return;
        };
        if session.game.is_none() {
            let launch_id = session.backend_id.clone();
            if action == InstanceAction::Restart {
                self.restart_game(launch_id, window.viewport_size(), cx);
            } else {
                self.cancel_preparing_launch(launch_id, cx);
            }
            return;
        }
        window.activate_window();
        self.show_dialog(
            super::Dialog::StopGame {
                launch_id: session.backend_id.clone(),
                restart: (action == InstanceAction::Restart).then(|| window.viewport_size()),
                name: session.name.clone(),
            },
            cx,
        );
    }

    fn cancel_preparing_launch(&mut self, launch_id: String, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(session) = self.sessions.iter_mut().find(|session| {
            session.backend_id == launch_id
                && session.game.is_none()
                && !session.launch_stop_pending()
        }) else {
            return;
        };
        session.canceling_preparation = true;
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            if let Err(error) = backend
                .request("launch.cancel", serde_json::json!({"launchId": launch_id}))
                .await
            {
                let _ = workspace.update(cx, |workspace, cx| {
                    if let Some(session) = workspace
                        .sessions
                        .iter_mut()
                        .find(|session| session.backend_id == launch_id)
                    {
                        session.canceling_preparation = false;
                        workspace.notice = Some(format!("Could not cancel the launch. {error}"));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn restart_game(
        &mut self,
        launch_id: String,
        viewport: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(session) = self
            .sessions
            .iter_mut()
            .find(|session| session.backend_id == launch_id && session.can_restart())
        else {
            return;
        };
        let preparing = session.game.is_none();
        session.restart = RestartState::Requesting;
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let response = backend
                .request("launch.cancel", serde_json::json!({"launchId":launch_id}))
                .await;
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(session) = workspace
                    .sessions
                    .iter_mut()
                    .find(|s| s.backend_id == launch_id)
                else {
                    return;
                };
                match response {
                    Ok(_) => {
                        session.restart = RestartState::Accepted {
                            viewport,
                            preparing,
                        }
                    }
                    Err(error) => {
                        session.restart = RestartState::None;
                        let message = format!("Could not restart the instance. {error}");
                        if preparing {
                            workspace.notice = Some(message);
                        } else {
                            workspace.report_error(message, cx);
                        }
                    }
                }
                workspace.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn instance_action_label(&self, id: &str, action: InstanceAction) -> &'static str {
        use InstanceAction::*;
        match action {
            Launch if self.session_for(id).is_some() => "Show Game",
            Launch => "Launch",
            Profiler => "Launch Profiler…",
            LaunchOffline => "Launch Offline",
            Stop if self
                .session_for(id)
                .is_some_and(|session| session.game.is_none()) =>
            {
                "Cancel Launch"
            }
            Stop => "Stop Game",
            Restart
                if self
                    .session_for(id)
                    .is_some_and(|session| session.game.is_none()) =>
            {
                "Restart Launch"
            }
            Restart => "Restart Game",
            Edit => "Edit Instance",
            Memory => "Java Memory",
            Content => "Manage Mods",
            Notes => "Notes",
            Worlds => "Worlds Folder",
            Screenshots => "Screenshots Folder",
            Logs => "View Logs",
            ChangeIcon => "Change Icon",
            Rename => "Rename",
            ChangeGroup => "Change Group",
            MinecraftFolder => "Minecraft Folder",
            ModsFolder => "Mods Folder",
            ConfigFolder => "Config Folder",
            InstanceFolder => "Instance Folder",
            Copy => "Copy Instance",
            Export => "Export Instance…",
            Shortcut => "Create Shortcut",
            Delete => "Delete",
        }
    }

    pub(super) fn instance_action_enabled(
        &self,
        instance: &Instance,
        action: InstanceAction,
    ) -> bool {
        if self.busy || self.dialog.is_some() || self.palette.is_some() || self.launcher.is_none() {
            return false;
        }
        use InstanceAction::*;
        let session = self.session_for(&instance.id).is_some();
        match action {
            Stop | Restart => {
                self.sheep_backend().is_some()
                    && self.session_for(&instance.id).is_some_and(|session| {
                        if action == Restart {
                            session.can_restart()
                        } else {
                            !session.launch_stop_pending()
                        }
                    })
            }
            Launch => self.sheep_backend().is_some() && (session || !instance.locked),
            ChangeIcon | Edit | Content | Notes | Logs | MinecraftFolder | ModsFolder
            | ConfigFolder | InstanceFolder | Worlds | Screenshots => true,
            _ => self.sheep_backend().is_some() && !instance.locked && !session,
        }
    }

    pub(super) fn run_instance_action(
        &mut self,
        id: &str,
        action: InstanceAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(instance) = self.sidebar_instance().filter(|instance| instance.id == id) else {
            return;
        };
        if !self.instance_action_enabled(instance, action) {
            return;
        }
        use InstanceAction::*;
        match action {
            Profiler => self.open_profiler(id, cx),
            Launch => self.launch(id, window.viewport_size(), cx),
            LaunchOffline => self.open_offline_launch(instance.clone(), cx),
            Stop | Restart => self.request_game_stop(id, action, window, cx),
            Edit => self.open_instance_editor(id, window, cx),
            Content => self.open_editor(id, Some(Page::MODS), cx),
            Notes => self.open_editor(id, Some(Page::Notes), cx),
            Memory => self.open_edit(instance.clone(), cx),
            Worlds => self.open_instance_folder(id, Some("saves"), cx),
            Screenshots => self.open_instance_folder(id, Some("screenshots"), cx),
            Logs if self.session_for(id).is_some() => self.open_instance_console(id, cx),
            Logs => self.open_editor(id, Some(Page::Logs), cx),
            ChangeIcon => self.open_instance_icons(instance.clone(), cx),
            ChangeGroup => self.open_group_picker(id, cx),
            MinecraftFolder => self.open_instance_folder(id, Some(""), cx),
            ModsFolder => self.open_instance_folder(id, Some("mods"), cx),
            ConfigFolder => self.open_instance_folder(id, Some("config"), cx),
            InstanceFolder => self.open_instance_folder(id, None, cx),
            Rename => self.open_instance_rename(instance.clone(), cx),
            Copy => self.open_instance_copy(instance.clone(), cx),
            Export => self.open_instance_export(instance.id.clone(), instance.name.clone(), cx),
            Shortcut => self.open_instance_shortcut(instance.clone(), cx),
            Delete => self.open_instance_delete(instance.clone(), cx),
        }
    }
}
