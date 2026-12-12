use super::{Dialog, TextInput, Workspace};
use crate::backend::Release;
use gpui::{AppContext, Context, Entity, ScrollHandle, UniformListScrollHandle};

pub(super) const FILTERS: [(&str, &str); 6] = [
    ("release", "Releases"),
    ("snapshot", "Snapshots"),
    ("old_snapshot", "Old Snapshots"),
    ("old_beta", "Betas"),
    ("old_alpha", "Alphas"),
    ("experiment", "Experiments"),
];

pub(super) struct Creation {
    pub new_group: Entity<TextInput>,
    pub editing_group: bool,
    pub filters: [bool; 6],
    pub body_scroll: ScrollHandle,
    pub vanilla_scroll: UniformListScrollHandle,
}

impl Creation {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        Self {
            new_group: cx.new(|cx| TextInput::new("", "New group name", cx)),
            editing_group: false,
            filters: [true, false, false, false, false, false],
            body_scroll: ScrollHandle::new(),
            vanilla_scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn group(
        &self,
        selected: &Option<String>,
        cx: &Context<Workspace>,
    ) -> std::io::Result<Option<String>> {
        if self.editing_group {
            let name = self.new_group.read(cx).value().trim();
            if name.is_empty() {
                return Err(std::io::Error::other("Enter a group name."));
            }
            Ok(Some(name.to_owned()))
        } else {
            Ok(selected.clone())
        }
    }

    pub fn ready(&self, version: Option<&str>, cx: &Context<Workspace>) -> bool {
        version.is_some()
            && (!self.editing_group || !self.new_group.read(cx).value().trim().is_empty())
    }

    pub fn includes(&self, release: &Release) -> bool {
        // Older locally cached descriptors can omit the release type.
        FILTERS
            .iter()
            .position(|(kind, _)| *kind == release.kind)
            .map_or(self.filters[0], |i| self.filters[i])
    }

    pub fn correct_version(&self, available: &[Release], current: &mut Option<String>) {
        if available
            .iter()
            .any(|r| self.includes(r) && Some(&r.version) == current.as_ref())
        {
            return;
        }
        let mut shown = available.iter().filter(|r| self.includes(r));
        *current = shown
            .clone()
            .find(|r| r.recommended)
            .or_else(|| shown.next())
            .map(|r| r.version.clone());
    }
}

impl Workspace {
    pub(super) fn update_creation_name(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Add { name, version, .. }) = &self.dialog {
            let hint = version.clone().unwrap_or_default();
            name.update(cx, |input, cx| {
                input.set_hint(
                    if hint.is_empty() {
                        "Instance name".into()
                    } else {
                        hint
                    },
                    cx,
                )
            });
        }
    }

    pub(super) fn submit_creation(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Add {
            name,
            group,
            creation,
            version,
            ..
        }) = &self.dialog
        else {
            return;
        };
        let Some(version) = version.as_ref() else {
            return;
        };
        let typed = name.read(cx).value().trim();
        let name = if typed.is_empty() {
            version.clone()
        } else {
            typed.into()
        };
        let group = match creation.group(group, cx) {
            Ok(group) => group,
            Err(error) => {
                self.report_error(error.to_string(), cx);
                return;
            }
        };
        self.mutate_sheep(
            "instances.create",
            serde_json::json!({
                "name": name, "version": version, "group": group.unwrap_or_default(),
            }),
            true,
            cx,
        );
    }
}
