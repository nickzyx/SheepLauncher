use super::{Workspace, editor::Page};
use crate::client::Instance;
use gpui::{Context, Window};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InstanceAction {
    Launch,
    Stop,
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
    pub(super) fn instance_action_label(&self, id: &str, action: InstanceAction) -> &'static str {
        use InstanceAction::*;
        match action {
            Launch if self.session_for(id).is_some() => "Show Game",
            Launch => "Launch",
            Stop if self
                .session_for(id)
                .is_some_and(|session| session.game.is_none()) =>
            {
                "Cancel Launch"
            }
            Stop => "Stop Game",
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
            Stop => session && self.sheep_backend().is_some(),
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
            Launch => self.launch(id, window.viewport_size(), cx),
            Stop => {
                if let Some(session) = self.session_for(id) {
                    if session.game.is_some() {
                        self.show_dialog(
                            super::Dialog::StopGame {
                                launch_id: session.backend_id.clone(),
                                name: session.name.clone(),
                            },
                            cx,
                        );
                    } else {
                        self.cancel_sheep_launch(&session.backend_id);
                    }
                }
            }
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
