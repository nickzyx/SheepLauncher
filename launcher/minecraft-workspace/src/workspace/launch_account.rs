use gpui::{Context, FocusHandle};

use super::{Dialog, QuickPlay, Tab, Workspace};
use crate::{backend::ShortcutLaunch, client::Instance};

pub(super) struct LaunchAccountChoice {
    pub(super) instance_uuid: String,
    pub(super) profile_id: String,
    pub(super) remember: bool,
}

pub(super) struct LaunchAccountDialog {
    pub(super) focus: FocusHandle,
    pub(super) instance_name: String,
    pub(super) selected: Option<String>,
    pub(super) remember: bool,
    instance_id: String,
    instance_uuid: String,
    target: Option<QuickPlay>,
    source_pane: Option<u64>,
    shortcut: Option<ShortcutLaunch>,
}

impl LaunchAccountDialog {
    pub(super) fn new(
        instance: &Instance,
        target: Option<QuickPlay>,
        source_pane: Option<u64>,
        shortcut: Option<ShortcutLaunch>,
        cx: &Context<Workspace>,
    ) -> Self {
        Self {
            focus: cx.focus_handle(),
            instance_name: instance.name.clone(),
            selected: None,
            remember: false,
            instance_id: instance.id.clone(),
            instance_uuid: instance.uuid.clone(),
            target,
            source_pane,
            shortcut,
        }
    }

    pub(super) fn issue(&self, workspace: &Workspace) -> Option<&'static str> {
        if !workspace.instances.iter().any(|instance| {
            instance.id == self.instance_id
                && instance.uuid == self.instance_uuid
                && !instance.locked
                && instance.instance_account_id.is_none()
        }) || workspace.session_for(&self.instance_id).is_some()
            || self
                .source_pane
                .is_some_and(|pane| workspace.tabs.tab_id(&Tab::Library(pane)).is_none())
        {
            return Some(
                "The requested instance or its launch preferences changed. Close this dialog and launch again.",
            );
        }
        if workspace.active_account().is_some()
            || workspace.sheep.demo_selected
            || workspace.sheep.account_error.is_some()
        {
            return Some(
                "The launch account preferences changed. Close this dialog and launch again.",
            );
        }
        if self.selected.as_ref().is_some_and(|id| {
            !workspace
                .profiles()
                .iter()
                .any(|profile| profile.launch_eligible && &profile.id == id)
        }) {
            return Some(
                "The chosen Minecraft account is unavailable. Choose a signed-in account and retry.",
            );
        }
        None
    }

    pub(super) fn ready(&self, workspace: &Workspace) -> bool {
        self.selected.is_some() && self.issue(workspace).is_none()
    }
}

impl Workspace {
    pub(super) fn submit_launch_account(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::LaunchAccount(dialog)) = &self.dialog else {
            return;
        };
        if !dialog.ready(self) {
            return;
        }
        let Some(profile_id) = dialog.selected.clone() else {
            return;
        };
        let choice = LaunchAccountChoice {
            instance_uuid: dialog.instance_uuid.clone(),
            profile_id,
            remember: dialog.remember,
        };
        let id = dialog.instance_id.clone();
        let target = dialog.target.clone();
        let source_pane = dialog.source_pane;
        let shortcut = dialog.shortcut.clone();
        self.close_dialog(cx);
        let home = self.home;
        cx.defer(move |cx| {
            let _ = home.update(cx, |workspace, window, cx| {
                workspace.launch_with_options(
                    &id,
                    source_pane,
                    window.viewport_size(),
                    super::LaunchOptions {
                        target,
                        shortcut: shortcut.as_ref(),
                        restart_uuid: None,
                        account_choice: Some(&choice),
                    },
                    cx,
                );
            });
        });
    }
}
