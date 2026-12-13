use gpui::{AppContext, Context, Entity, PathPromptOptions, ScrollHandle, Subscription};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Dialog, Workspace, input::TextInput};
use crate::client::Instance;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Destination {
    Desktop,
    Applications,
    Other,
}

impl Destination {
    fn key(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Applications => "applications",
            Self::Other => "other",
        }
    }

    pub(super) fn available(self, options: &ShortcutOptions) -> bool {
        match self {
            Self::Desktop => options.desktop,
            Self::Applications => options.applications,
            Self::Other => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum QuickPlayChoice {
    None,
    World,
    Server,
}

#[derive(Deserialize)]
pub(super) struct ShortcutOptions {
    desktop: bool,
    applications: bool,
    pub(super) worlds: Vec<ShortcutWorld>,
}

#[derive(Deserialize)]
pub(super) struct ShortcutWorld {
    pub(super) name: String,
    pub(super) folder: String,
}

#[derive(Deserialize)]
struct CreatedShortcut {
    path: String,
}

pub(super) struct ShortcutDialog {
    pub(super) instance_id: String,
    instance_name: String,
    pub(super) instance_icon: String,
    pub(super) name: Entity<TextInput>,
    pub(super) server: Entity<TextInput>,
    pub(super) options: Option<Result<ShortcutOptions, String>>,
    pub(super) destination: Destination,
    pub(super) directory: Option<String>,
    pub(super) choosing_directory: bool,
    pub(super) icon: Option<String>,
    pub(super) choosing_icon: bool,
    pub(super) icon_scroll: ScrollHandle,
    pub(super) quick_play: QuickPlayChoice,
    pub(super) world: Option<String>,
    pub(super) profile_id: Option<String>,
    pub(super) choosing_profile: bool,
    pub(super) created: Option<String>,
    _inputs: [Subscription; 2],
}

impl ShortcutDialog {
    pub(super) fn ready(&self, cx: &Context<Workspace>) -> bool {
        let Some(Ok(options)) = &self.options else {
            return false;
        };
        self.created.is_none()
            && !self.choosing_directory
            && self.destination.available(options)
            && (self.destination != Destination::Other || self.directory.is_some())
            && match self.quick_play {
                QuickPlayChoice::None => true,
                QuickPlayChoice::World => self.world.is_some(),
                QuickPlayChoice::Server => !self.server.read(cx).value().trim().is_empty(),
            }
    }

    fn suggested_name(&self, cx: &Context<Workspace>) -> String {
        let name = &self.instance_name;
        match self.quick_play {
            QuickPlayChoice::World => {
                let world = match &self.options {
                    Some(Ok(options)) => options
                        .worlds
                        .iter()
                        .find(|world| self.world.as_ref() == Some(&world.folder)),
                    _ => None,
                };
                world.map_or_else(|| name.clone(), |world| format!("{name} - {}", world.name))
            }
            QuickPlayChoice::Server => {
                let address = self.server.read(cx).value().trim();
                if address.is_empty() {
                    name.clone()
                } else {
                    format!("{name} - Server {address}")
                }
            }
            QuickPlayChoice::None => name.clone(),
        }
    }

    fn parameters(&self, cx: &Context<Workspace>) -> Value {
        let name = self.name.read(cx).value().trim();
        let name = if name.is_empty() {
            self.suggested_name(cx)
        } else {
            name.to_owned()
        };
        let mut params = json!({
            "instanceId": self.instance_id,
            "name": name,
            "destination": self.destination.key(),
        });
        if self.destination == Destination::Other {
            params["directory"] = json!(self.directory);
        }
        if let Some(icon) = &self.icon {
            params["icon"] = json!(icon);
        }
        match self.quick_play {
            QuickPlayChoice::None => {}
            QuickPlayChoice::World => {
                params["quickPlay"] = json!({ "type": "world", "value": self.world });
            }
            QuickPlayChoice::Server => {
                params["quickPlay"] = json!({
                    "type": "server",
                    "value": self.server.read(cx).value().trim(),
                });
            }
        }
        if let Some(profile) = &self.profile_id {
            params["profileId"] = json!(profile);
        }
        params
    }
}

impl Workspace {
    pub(super) fn open_instance_shortcut(&mut self, instance: Instance, cx: &mut Context<Self>) {
        if self.busy || self.sheep_backend().is_none() {
            return;
        }
        let name = cx.new(|cx| {
            TextInput::new("", instance.name.clone(), cx)
                .verbatim_placeholder()
                .accessible_label("Shortcut name")
                .accessible_id("shortcut-name")
        });
        let server = cx.new(|cx| {
            TextInput::new("", "Server address", cx)
                .accessible_label("Server address")
                .accessible_id("shortcut-server-address")
        });
        let inputs = [(&name, false), (&server, true)].map(|(input, is_server)| {
            let mut previous = input.read(cx).value().to_owned();
            cx.observe(input, move |workspace, input, cx| {
                let value = input.read(cx).value();
                if previous != value {
                    previous = value.to_owned();
                    workspace.dialog_error = None;
                    if is_server {
                        workspace.refresh_shortcut_suggestion(cx);
                    }
                    cx.notify();
                }
            })
        });
        self.show_dialog(
            Dialog::Shortcut(Box::new(ShortcutDialog {
                instance_id: instance.id,
                instance_name: instance.name,
                instance_icon: instance.icon_key,
                name,
                server,
                options: None,
                destination: Destination::Desktop,
                directory: None,
                choosing_directory: false,
                icon: None,
                choosing_icon: false,
                icon_scroll: ScrollHandle::new(),
                quick_play: QuickPlayChoice::None,
                world: None,
                profile_id: None,
                choosing_profile: false,
                created: None,
                _inputs: inputs,
            })),
            cx,
        );
        self.load_shortcut_options(cx);
    }

    pub(super) fn load_shortcut_options(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep_backend().cloned() else {
            return;
        };
        let Some(Dialog::Shortcut(shortcut)) = &mut self.dialog else {
            return;
        };
        let name = shortcut.name.clone();
        let instance_id = shortcut.instance_id.clone();
        shortcut.options = None;
        cx.notify();

        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request(
                    "instances.shortcutOptions",
                    json!({ "instanceId": instance_id }),
                )
                .await
                .and_then(|value| {
                    serde_json::from_value::<ShortcutOptions>(value)
                        .map_err(|_| "The launcher returned invalid shortcut options.".into())
                });
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(shortcut) = workspace.shortcut_dialog_for(&name) else {
                    return;
                };
                if let Ok(options) = &result {
                    if !shortcut.destination.available(options) {
                        shortcut.destination = if options.applications {
                            Destination::Applications
                        } else {
                            Destination::Other
                        };
                    }
                    shortcut.world = options.worlds.first().map(|world| world.folder.clone());
                }
                shortcut.options = Some(result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn select_shortcut_destination(
        &mut self,
        destination: Destination,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Shortcut(shortcut)) = &mut self.dialog else {
            return;
        };
        if self.busy
            || shortcut.choosing_directory
            || !matches!(&shortcut.options, Some(Ok(options)) if destination.available(options))
        {
            return;
        }
        shortcut.destination = destination;
        self.dialog_error = None;
        cx.notify();
        if destination == Destination::Other && shortcut.directory.is_none() {
            self.choose_shortcut_directory(cx);
        }
    }

    pub(super) fn choose_shortcut_directory(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Shortcut(shortcut)) = &mut self.dialog else {
            return;
        };
        if self.busy || shortcut.destination != Destination::Other || shortcut.choosing_directory {
            return;
        }
        let name = shortcut.name.clone();
        shortcut.choosing_directory = true;
        self.dialog_error = None;
        cx.notify();

        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a shortcut folder".into()),
        });
        cx.spawn(async move |workspace, cx| {
            let result = prompt.await;
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(shortcut) = workspace.shortcut_dialog_for(&name) else {
                    return;
                };
                shortcut.choosing_directory = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            if let Some(path) = path.to_str().filter(|_| path.is_absolute()) {
                                shortcut.directory = Some(path.to_owned());
                            } else {
                                workspace.dialog_error =
                                    Some("Choose a folder with an absolute UTF-8 path.".into());
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => workspace.dialog_error = Some("Couldn’t open the folder picker.".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn submit_shortcut(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Shortcut(shortcut)) = &self.dialog else {
            return;
        };
        if shortcut.created.is_some() {
            self.close_dialog(cx);
            return;
        }
        if !shortcut.ready(cx) {
            return;
        }
        if shortcut
            .profile_id
            .as_ref()
            .is_some_and(|id| !self.profiles().iter().any(|profile| &profile.id == id))
        {
            self.report_error(
                "Choose an account that is still saved in Sheep Launcher.".into(),
                cx,
            );
            return;
        }
        let Some(backend) = self.sheep_backend().cloned() else {
            self.report_error("The Sheep backend is unavailable.".into(), cx);
            return;
        };
        let params = shortcut.parameters(cx);
        let name = shortcut.name.clone();
        self.busy = true;
        self.dialog_error = None;
        cx.notify();

        cx.spawn(async move |workspace, cx| {
            let result = backend
                .request("instances.shortcut", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<CreatedShortcut>(value)
                        .map_err(|_| "The launcher returned an invalid shortcut location.".into())
                });
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(shortcut) = workspace.shortcut_dialog_for(&name) else {
                    return;
                };
                match result {
                    Ok(created) => {
                        shortcut.created = Some(created.path);
                        workspace.focus_dialog = true;
                    }
                    Err(error) => workspace.dialog_error = Some(error),
                }
                workspace.busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_shortcut_suggestion(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Shortcut(shortcut)) = &self.dialog {
            let suggestion = shortcut.suggested_name(cx);
            shortcut
                .name
                .update(cx, |input, cx| input.set_hint(suggestion, cx));
        }
    }

    fn shortcut_dialog_for(&mut self, name: &Entity<TextInput>) -> Option<&mut ShortcutDialog> {
        match &mut self.dialog {
            Some(Dialog::Shortcut(shortcut)) if shortcut.name == *name => Some(shortcut),
            _ => None,
        }
    }
}
