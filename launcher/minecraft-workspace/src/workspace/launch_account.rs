use gpui::{AppContext, Context, FocusHandle};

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
    offline_name: Option<String>,
}

impl LaunchAccountDialog {
    pub(super) fn new(
        instance: &Instance,
        target: Option<QuickPlay>,
        source_pane: Option<u64>,
        shortcut: Option<ShortcutLaunch>,
        offline_name: Option<String>,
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
            offline_name,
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
        let offline_name = dialog.offline_name.clone();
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
                        offline_name,
                        shortcut: shortcut.as_ref(),
                        account_choice: Some(&choice),
                        ..Default::default()
                    },
                    cx,
                );
            });
        });
    }
}

impl Workspace {
    pub(super) fn prompt_launch_recovery(
        &mut self,
        recovery: crate::backend::AccountRecovery,
        reason: String,
        cx: &mut Context<Self>,
    ) {
        self.sheep.pending_recoveries.push_back((recovery, reason));
        self.show_pending_recovery(cx);
    }

    pub(super) fn show_pending_recovery(&mut self, cx: &mut Context<Self>) {
        if self.dialog.is_none()
            && self.palette.is_none()
            && !self.busy
            && !self.opening_accounts
            && let Some((recovery, reason)) = self.sheep.pending_recoveries.pop_front()
        {
            self.show_dialog(
                Dialog::LaunchRecovery {
                    focus: cx.focus_handle(),
                    recovery,
                    reason,
                },
                cx,
            );
        }
    }

    pub(super) fn open_offline_launch(&mut self, instance: Instance, cx: &mut Context<Self>) {
        let profile = match &instance.instance_account_id {
            Some(id) => self
                .profiles()
                .iter()
                .find(|account| account.id.eq_ignore_ascii_case(id)),
            None => self.active_account(),
        };
        if instance.instance_account_id.is_none() && self.sheep.demo_selected {
            self.prompt_launch_recovery(
                crate::backend::AccountRecovery::SignIn,
                "Launch Offline requires a licensed account. Select one in Accounts or sign in."
                    .into(),
                cx,
            );
            return;
        }
        let initial = profile.map_or("", |account| &account.name);
        let name = cx.new(|cx| {
            super::TextInput::new(initial, "Player name", cx)
                .accessible_id("launch-offline-name")
                .accessible_label("Offline player name")
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        self.show_dialog(
            Dialog::OfflineLaunch {
                id: instance.id,
                uuid: instance.uuid,
                name,
            },
            cx,
        );
    }

    pub(super) fn submit_offline_launch(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::OfflineLaunch { id, uuid, name }) = &self.dialog else {
            return;
        };
        let name = name.read(cx).value();
        if !super::account_window::offline::valid_name(name) {
            return;
        }
        let (id, uuid, name) = (id.clone(), uuid.clone(), name.to_owned());
        self.close_dialog(cx);
        let home = self.home;
        cx.defer(move |cx| {
            let _ =
                home.update(cx, |workspace, window, cx| {
                    if !workspace.instances.iter().any(|instance| {
                        instance.id == id && instance.uuid == uuid && !instance.locked
                    }) || workspace.session_for(&id).is_some()
                    {
                        workspace.report_error(
                            "The requested instance changed. Launch the instance again.".into(),
                            cx,
                        );
                        return;
                    }
                    workspace.launch_with_options(
                        &id,
                        None,
                        window.viewport_size(),
                        super::LaunchOptions {
                            offline_name: Some(name),
                            expected_uuid: Some(&uuid),
                            ..Default::default()
                        },
                        cx,
                    );
                });
        });
    }
}
