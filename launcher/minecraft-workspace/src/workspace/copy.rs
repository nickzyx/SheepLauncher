use gpui::{AppContext, Context, Entity, ScrollHandle, Subscription};
use serde_json::{Value, json};

use super::{Dialog, GroupChoice, Workspace, input::TextInput};
use crate::client::Instance;

pub(super) const CONTENT: [(&str, &str); 8] = [
    ("keepPlaytime", "Keep play time"),
    ("copySaves", "Copy saves"),
    ("copyGameOptions", "Copy game options"),
    ("copyResourcePacks", "Copy resource packs"),
    ("copyShaderPacks", "Copy shader packs"),
    ("copyServers", "Copy servers"),
    ("copyMods", "Copy mods"),
    ("copyScreenshots", "Copy screenshots"),
];
const SAVES: usize = 1;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum CopyMode {
    #[default]
    Files,
    Clone,
    SymbolicLinks,
    HardLinks,
}

impl CopyMode {
    pub(super) fn uses_links(self) -> bool {
        matches!(self, Self::SymbolicLinks | Self::HardLinks)
    }

    pub(super) fn supported(self, source: &Instance) -> bool {
        match self {
            Self::Files => true,
            Self::Clone => source.can_clone,
            Self::SymbolicLinks => source.can_link,
            Self::HardLinks => source.can_hard_link,
        }
    }
}

pub(super) struct CopyDialog {
    pub(super) source: Instance,
    pub(super) name: Entity<TextInput>,
    pub(super) group: GroupChoice,
    pub(super) new_group: Entity<TextInput>,
    pub(super) choosing_group: bool,
    pub(super) icon: Option<String>,
    pub(super) icon_scroll: ScrollHandle,
    pub(super) choosing_icon: bool,
    pub(super) content: [bool; CONTENT.len()],
    pub(super) mode: CopyMode,
    pub(super) protect_saves: bool,
    pub(super) recursive: bool,
    _inputs: [Subscription; 2],
}

impl CopyDialog {
    pub(super) fn all_contents(&self) -> bool {
        self.content.iter().all(|&selected| selected)
    }

    pub(super) fn including_saves(&self) -> bool {
        self.content[SAVES]
    }

    pub(super) fn protected_saves(&self) -> bool {
        self.mode.uses_links() && self.including_saves() && self.protect_saves
    }

    pub(super) fn requires_recursion(&self) -> bool {
        // Playtime is stored in instance.cfg and never affects link depth.
        self.mode == CopyMode::HardLinks
            || self.content[SAVES..].contains(&false)
            || self.protected_saves()
    }

    pub(super) fn ready(&self, cx: &Context<Workspace>) -> bool {
        !self.name.read(cx).value().trim().is_empty()
            && (self.group != GroupChoice::New
                || !self.new_group.read(cx).value().trim().is_empty())
    }

    fn parameters(&self, cx: &Context<Workspace>) -> Value {
        let group = match &self.group {
            GroupChoice::Ungrouped => "",
            GroupChoice::Existing(name) => name,
            GroupChoice::New => self.new_group.read(cx).value().trim(),
        };
        let mut options = json!({
            "useClone": self.mode == CopyMode::Clone,
            "useSymLinks": self.mode == CopyMode::SymbolicLinks,
            "useHardLinks": self.mode == CopyMode::HardLinks,
            "linkRecursively": self.mode.uses_links() && (self.recursive || self.requires_recursion()),
            "dontLinkSaves": self.protected_saves(),
        });
        for ((key, _), selected) in CONTENT.into_iter().zip(self.content) {
            options[key] = json!(selected);
        }
        let mut params = json!({
            "instanceId": self.source.id,
            "name": self.name.read(cx).value().trim(),
            "group": group,
            "options": options,
        });
        if let Some(icon) = &self.icon {
            params["icon"] = json!(icon);
        }
        params
    }
}

impl Workspace {
    pub(super) fn open_instance_copy(&mut self, source: Instance, cx: &mut Context<Self>) {
        if self.busy || source.locked || self.session_for(&source.id).is_some() {
            return;
        }

        let name = cx.new(|cx| {
            TextInput::new(format!("{} - Copy", source.name), "Instance name", cx)
                .accessible_label("Instance name")
        });
        let new_group =
            cx.new(|cx| TextInput::new("", "Group name", cx).accessible_label("Group name"));
        let inputs = [&name, &new_group].map(|input| {
            cx.observe(input, |workspace, _, cx| {
                workspace.dialog_error = None;
                cx.notify();
            })
        });
        let group = source
            .group
            .clone()
            .map_or(GroupChoice::Ungrouped, GroupChoice::Existing);
        self.show_dialog(
            Dialog::Copy(Box::new(CopyDialog {
                source,
                name,
                group,
                new_group,
                choosing_group: false,
                icon: None,
                icon_scroll: ScrollHandle::new(),
                choosing_icon: false,
                content: [true; CONTENT.len()],
                mode: CopyMode::default(),
                protect_saves: true,
                recursive: false,
                _inputs: inputs,
            })),
            cx,
        );
    }

    pub(super) fn submit_copy(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Copy(copy)) = &self.dialog else {
            return;
        };
        if !copy.ready(cx) {
            return;
        }
        if self.session_for(&copy.source.id).is_some() {
            self.report_error("Stop the instance before copying it.".into(), cx);
            return;
        }
        self.mutate_sheep("instances.copy", copy.parameters(cx), true, cx);
    }
}
