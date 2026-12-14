use std::collections::BTreeMap;

use gpui::{Context, Window};

use super::{Page, PaletteSearch};
use crate::{
    client::Instance,
    keybindings::{GroupAction, InstanceAction, TabCommand},
    workspace::{GroupChoice, Workspace},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PickerTarget {
    Group(String),
    Instance {
        id: String,
        name: String,
        detail: String,
    },
    NewGroup,
}

impl PickerTarget {
    pub(super) fn label(&self) -> &str {
        match self {
            Self::Group(name) | Self::Instance { name, .. } => name,
            Self::NewGroup => "New Group…",
        }
    }

    pub(super) fn detail(&self) -> Option<&str> {
        match self {
            Self::Instance { detail, .. } => Some(detail),
            _ => None,
        }
    }

    pub(super) fn section(&self) -> &'static str {
        match self {
            Self::Instance { .. } => "Instances",
            _ => "Groups",
        }
    }

    pub(super) fn id(&self) -> String {
        match self {
            Self::Group(name) => format!("palette-group/{name}"),
            Self::Instance { id, .. } => format!("palette-instance/{id}"),
            Self::NewGroup => "palette-new-group-target".into(),
        }
    }

    pub(super) fn matches(&self, query: &str) -> bool {
        let label = self.label().to_lowercase();
        let detail = self.detail().unwrap_or_default().to_lowercase();
        query
            .split_whitespace()
            .all(|part| label.contains(part) || detail.contains(part))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InstanceCommand {
    Inspect,
    Copy,
    Memory,
}

impl InstanceCommand {
    pub(super) const ALL: [Self; 3] = [Self::Inspect, Self::Copy, Self::Memory];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Edit Instance",
            Self::Copy => "Copy Instance",
            Self::Memory => "Set Instance Memory",
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Inspect => "palette-inspect-instance",
            Self::Copy => "palette-copy-instance",
            Self::Memory => "palette-instance-memory",
        }
    }

    pub(super) fn keywords(self) -> &'static str {
        match self {
            Self::Inspect => "view overview edit settings logs console inspect",
            Self::Copy => "duplicate clone",
            Self::Memory => "java ram heap settings",
        }
    }
}

#[derive(Clone)]
pub(super) enum LibraryPicker {
    RenameGroup,
    DeleteGroup,
    MoveInstance,
    Destination(String),
    RemoveInstance,
    RenameInstance,
    DeleteInstance,
    Instance(InstanceCommand),
    CreateShortcut,
}

impl LibraryPicker {
    pub(super) fn chip(&self) -> &'static str {
        match self {
            Self::RenameGroup => "Rename Group",
            Self::DeleteGroup => "Delete Group",
            Self::MoveInstance | Self::Destination(_) => {
                TabCommand::Group(GroupAction::AddInstance).label()
            }
            Self::RemoveInstance => "Remove from Group",
            Self::RenameInstance => TabCommand::Instance(InstanceAction::Rename).label(),
            Self::DeleteInstance => TabCommand::Instance(InstanceAction::Delete).label(),
            Self::Instance(command) => command.label(),
            Self::CreateShortcut => "Create Shortcut",
        }
    }

    pub(super) fn search_label(&self) -> &'static str {
        match self {
            Self::MoveInstance
            | Self::RemoveInstance
            | Self::RenameInstance
            | Self::DeleteInstance
            | Self::Instance(_)
            | Self::CreateShortcut => "Search instances",
            _ => "Search groups",
        }
    }

    pub(super) fn empty(&self, query: &str) -> &'static str {
        match (self, query.trim().is_empty()) {
            (Self::MoveInstance | Self::RenameInstance, true) => "Your library has no instances.",
            (Self::DeleteInstance, true) => "No stopped instances to delete.",
            (Self::Instance(_), true) => "No available instances.",
            (Self::CreateShortcut, true) => "Your library has no instances.",
            (Self::RemoveInstance, true) => "No instances belong to a group.",
            (
                Self::MoveInstance
                | Self::RemoveInstance
                | Self::RenameInstance
                | Self::DeleteInstance
                | Self::Instance(_)
                | Self::CreateShortcut,
                false,
            ) => "No matching instances",
            (_, true) => "No groups yet. Use Create Group to add one.",
            (_, false) => "No matching groups",
        }
    }

    pub(super) fn targets(
        &self,
        groups: &BTreeMap<String, bool>,
        instances: &[Instance],
        is_running: impl Fn(&str) -> bool,
    ) -> Vec<PickerTarget> {
        match self {
            Self::MoveInstance
            | Self::RemoveInstance
            | Self::RenameInstance
            | Self::DeleteInstance
            | Self::Instance(_)
            | Self::CreateShortcut => instances
                .iter()
                .filter(|instance| {
                    if matches!(self, Self::Instance(InstanceCommand::Inspect)) {
                        return true;
                    }
                    !instance.locked
                        && !is_running(&instance.id)
                        && (!matches!(self, Self::RemoveInstance) || instance.group.is_some())
                })
                .map(|instance| {
                    let group = instance.group.as_deref().unwrap_or("Ungrouped");
                    let detail = if instance.name == instance.id {
                        group.to_owned()
                    } else {
                        format!("{} · {group}", instance.id)
                    };
                    PickerTarget::Instance {
                        id: instance.id.clone(),
                        name: instance.name.clone(),
                        detail,
                    }
                })
                .collect(),
            Self::RenameGroup | Self::DeleteGroup | Self::Destination(_) => {
                let destination = matches!(self, Self::Destination(_));
                let current = if let Self::Destination(id) = self {
                    instances
                        .iter()
                        .find(|instance| &instance.id == id)
                        .and_then(|instance| instance.group.as_ref())
                } else {
                    None
                };
                let mut names: Vec<_> = groups
                    .keys()
                    .filter(|name| Some(*name) != current)
                    .collect();
                names.sort_by_cached_key(|name| name.to_lowercase());
                let mut targets: Vec<_> = names
                    .into_iter()
                    .cloned()
                    .map(PickerTarget::Group)
                    .collect();
                if destination {
                    targets.push(PickerTarget::NewGroup);
                }
                targets
            }
        }
    }
}

impl Workspace {
    pub(super) fn start_instance_picker(
        &mut self,
        command: InstanceCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_library_picker(LibraryPicker::Instance(command), window, cx);
    }

    pub(in crate::workspace) fn start_instance_command(
        &mut self,
        action: InstanceAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.launcher.is_none() || self.dialog.is_some() {
            return;
        }
        match action {
            InstanceAction::New if self.activate_creation_window(cx) => {
                self.dismiss_command_palette(window, cx)
            }
            InstanceAction::New => self.open_palette_form(window, cx, Self::open_palette_add),
            InstanceAction::Rename => {
                self.open_library_picker(LibraryPicker::RenameInstance, window, cx)
            }
            InstanceAction::Delete => {
                self.open_library_picker(LibraryPicker::DeleteInstance, window, cx)
            }
            InstanceAction::CreateShortcut if self.sheep_backend().is_some() => {
                self.open_library_picker(LibraryPicker::CreateShortcut, window, cx)
            }
            InstanceAction::CreateShortcut => {}
        }
    }

    pub(in crate::workspace) fn start_group_command(
        &mut self,
        action: GroupAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.launcher.is_none() || self.dialog.is_some() {
            return;
        }
        let step = match action {
            GroupAction::Create => {
                self.open_palette_form(window, cx, Self::open_create_group);
                return;
            }
            GroupAction::Rename => LibraryPicker::RenameGroup,
            GroupAction::Delete => LibraryPicker::DeleteGroup,
            GroupAction::AddInstance => LibraryPicker::MoveInstance,
            GroupAction::RemoveInstance => LibraryPicker::RemoveInstance,
        };
        self.open_library_picker(step, window, cx);
    }

    fn open_library_picker(
        &mut self,
        step: LibraryPicker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.is_none() {
            self.open_command_palette(window, cx);
        }
        if let Some(palette) = &mut self.palette {
            palette
                .pages
                .push(PaletteSearch::new(Page::Picker(step), cx));
            window.focus(&palette.focus_handle(cx), cx);
            cx.notify();
        }
    }

    pub(super) fn activate_picker_target(
        &mut self,
        target: PickerTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.dialog.is_some() {
            return;
        }
        let Some(Page::Picker(step)) = self.palette.as_ref().map(|p| &p.search().page) else {
            return;
        };
        match (step.clone(), target) {
            (
                step @ (LibraryPicker::RenameInstance | LibraryPicker::DeleteInstance),
                PickerTarget::Instance { id, .. },
            ) => {
                let Some(instance) = self
                    .instances
                    .iter()
                    .find(|instance| instance.id == id)
                    .cloned()
                else {
                    return;
                };
                self.open_palette_form(window, cx, |this, cx| {
                    if matches!(step, LibraryPicker::RenameInstance) {
                        this.open_instance_rename(instance, cx);
                    } else {
                        this.open_instance_delete(instance, cx);
                    }
                });
            }
            (LibraryPicker::CreateShortcut, PickerTarget::Instance { id, .. }) => {
                if let Some(instance) = self
                    .instances
                    .iter()
                    .find(|instance| instance.id == id)
                    .cloned()
                {
                    self.open_palette_form(window, cx, |this, cx| {
                        this.open_instance_shortcut(instance, cx);
                    });
                }
            }
            (LibraryPicker::Instance(command), PickerTarget::Instance { id, .. }) => {
                let Some(instance) = self
                    .instances
                    .iter()
                    .find(|instance| instance.id == id)
                    .cloned()
                else {
                    return;
                };
                match command {
                    InstanceCommand::Inspect => {
                        self.dismiss_command_palette(window, cx);
                        self.open_instance_editor(&id, window, cx);
                    }
                    InstanceCommand::Copy => self.open_palette_form(window, cx, |this, cx| {
                        this.open_instance_copy(instance, cx)
                    }),
                    InstanceCommand::Memory => {
                        self.open_palette_form(window, cx, |this, cx| this.open_edit(instance, cx))
                    }
                }
            }
            (LibraryPicker::RenameGroup, PickerTarget::Group(name))
                if self.groups.contains_key(&name) =>
            {
                self.open_palette_form(window, cx, |this, cx| this.open_rename_group(&name, cx));
            }
            (LibraryPicker::DeleteGroup, PickerTarget::Group(name))
                if self.groups.contains_key(&name) =>
            {
                self.open_palette_form(window, cx, |this, cx| this.open_remove_group(&name, cx));
            }
            (LibraryPicker::MoveInstance, PickerTarget::Instance { id, .. })
                if self.instances.iter().any(|instance| instance.id == id) =>
            {
                self.open_library_picker(LibraryPicker::Destination(id), window, cx);
            }
            (LibraryPicker::Destination(id), PickerTarget::Group(name))
                if self.groups.contains_key(&name) =>
            {
                self.move_palette_instance(&id, GroupChoice::Existing(name), window, cx);
            }
            (LibraryPicker::Destination(id), PickerTarget::NewGroup)
                if self.instances.iter().any(|instance| instance.id == id) =>
            {
                self.open_palette_form(window, cx, |this, cx| {
                    this.open_group_picker(&id, cx);
                    this.select_group_choice(GroupChoice::New, cx);
                });
            }
            (LibraryPicker::RemoveInstance, PickerTarget::Instance { id, .. }) => {
                self.move_palette_instance(&id, GroupChoice::Ungrouped, window, cx);
            }
            _ => {}
        }
    }

    fn move_palette_instance(
        &mut self,
        id: &str,
        choice: GroupChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette_form(window, cx, |this, cx| {
            this.open_group_picker(id, cx);
            this.select_group_choice(choice, cx);
        });
        self.submit_dialog(cx);
    }
}
