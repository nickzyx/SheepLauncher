mod java_detection;

use std::{collections::BTreeMap, path::Path, sync::Arc};

use gpui::{
    AccessibleAction, AnyElement, ClipboardItem, Context, Div, Entity, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use serde_json::{Value, json};

use crate::{
    backend::{JavaInstallation, JavaInstallations},
    icons::glyph,
    macos,
    workspace::account_window::hint_below,
};

use crate::workspace::java_catalog::{self, Catalog, CatalogAction, CatalogView, InstallOperation};

use super::{
    Edits, Field, Group, Notification, PageSpec, Preferences, TextInput, color, editor, shell,
    translate,
};

const PLAYTIME_HOURS: &str = "Always show durations in hours";
const SHOW_TOTAL: &str = "Show total time played across instances";
const ENVIRONMENT: &str = "Environment Variables";
const JAVA_EXECUTABLE: &str = "Java Executable";
const PINNED_JAVA: &str = "Pinned Java Installations";
const GL_PATH: &str = "GLFW library path";
const AL_PATH: &str = "OpenAL library path";
const SDL_PATH: &str = "SDL library path";
const AUTO_DETECT: &str = "Auto-detect Java version";
const AUTO_DOWNLOAD: &str = "Auto-download Mojang Java";
const AUTO_UPDATE: &str = "Auto-update Mojang Java";

pub(super) static MINECRAFT_PAGE: PageSpec = PageSpec {
    label: "Minecraft",
    icon: "minecraft",
    sections: &[
        Group {
            label: "Game Window",
            fields: &[
                Field::Toggle("LaunchMaximized", "Start Minecraft maximized", false),
                Field::Number("MinecraftWinWidth", "Window width (pixels)", "854"),
                Field::Number("MinecraftWinHeight", "Window height (pixels)", "480"),
                Field::Custom("Maximized window compatibility"),
                Field::Toggle(
                    "CloseAfterLaunch",
                    "Hide the launcher when the game opens",
                    false,
                ),
                Field::Custom("Embedded game window visibility"),
                Field::Toggle(
                    "QuitAfterGameStop",
                    "Quit the launcher when the game closes",
                    false,
                ),
            ],
        },
        Group {
            label: "Console Window",
            fields: &[
                Field::Toggle(
                    "ShowConsole",
                    "Show the console when the game launches",
                    false,
                ),
                Field::Toggle(
                    "ShowConsoleOnError",
                    "Show the console when the game crashes",
                    true,
                ),
                Field::Toggle(
                    "AutoCloseConsole",
                    "Hide the console when the game quits",
                    false,
                ),
            ],
        },
        Group {
            label: "Game Time",
            fields: &[
                Field::Toggle("ShowGameTime", "Show time spent playing instances", true),
                Field::Toggle(
                    "RecordGameTime",
                    "Record time spent playing instances",
                    true,
                ),
                Field::Toggle("ShowGlobalGameTime", SHOW_TOTAL, true),
                Field::Toggle("ShowGameTimeWithoutDays", PLAYTIME_HOURS, false),
            ],
        },
        Group {
            label: "Legacy Versions",
            fields: &[Field::Toggle(
                "OnlineFixes",
                "Enable online fixes (experimental)",
                false,
            )],
        },
        Group {
            label: "Native Libraries",
            fields: &[
                Field::Toggle(
                    "UseNativeGLFW",
                    "Use the system installation of GLFW",
                    false,
                ),
                Field::Text("CustomGLFWPath", GL_PATH, ""),
                Field::Toggle(
                    "UseNativeOpenAL",
                    "Use the system installation of OpenAL",
                    false,
                ),
                Field::Text("CustomOpenALPath", AL_PATH, ""),
                Field::Toggle("UseNativeSDL", "Use the system installation of SDL", false),
                Field::Text("CustomSDLPath", SDL_PATH, ""),
            ],
        },
        Group {
            label: "Custom Commands",
            fields: &[
                Field::Text("PreLoadCommand", "Pre-load command", ""),
                Field::Text("PreLaunchCommand", "Pre-launch command", ""),
                Field::Text("WrapperCommand", "Wrapper command", ""),
                Field::Text("PostExitCommand", "Post-exit command", ""),
                Field::Toggle(
                    "LogPrePostOutput",
                    "Log command output in the console",
                    true,
                ),
            ],
        },
        Group {
            label: ENVIRONMENT,
            fields: &[Field::Text("Env", ENVIRONMENT, "{}")],
        },
    ],
};

pub(super) static JAVA_PAGE: PageSpec = PageSpec {
    label: "Java",
    icon: "java",
    sections: &[
        Group {
            label: "Java Installation",
            fields: &[
                Field::Text("JavaPath", JAVA_EXECUTABLE, ""),
                Field::Toggle("AutomaticJavaSwitch", AUTO_DETECT, false),
                Field::Toggle("AutomaticJavaDownload", AUTO_DOWNLOAD, false),
                Field::Toggle("AutomaticJavaUpdate", AUTO_UPDATE, false),
                Field::Toggle(
                    "IgnoreJavaCompatibility",
                    "Skip Java compatibility checks",
                    false,
                ),
                Field::Toggle(
                    "IgnoreJavaWizard",
                    "Skip Java setup prompt on startup",
                    false,
                ),
                Field::Custom("Test Java settings"),
            ],
        },
        Group {
            label: PINNED_JAVA,
            fields: &[Field::Text("PinnedJavaPaths", PINNED_JAVA, "{}")],
        },
        Group {
            label: "Memory",
            fields: &[
                Field::Number("MinMemAlloc", "Minimum memory usage (MiB)", "512"),
                Field::Number("MaxMemAlloc", "Maximum memory usage (MiB)", "4096"),
                Field::Toggle(
                    "LowMemWarning",
                    "Warn when there is not enough free memory",
                    true,
                ),
                Field::Custom("Memory allocation limits"),
            ],
        },
        Group {
            label: "Java Arguments",
            fields: &[Field::Text("JvmArgs", "JVM arguments", "")],
        },
        Group {
            label: "Managed Java Installations",
            fields: &[Field::Custom(
                "Download, remove and refresh managed Java installations",
            )],
        },
    ],
};

pub(super) static JAVA_DOWNLOAD_PAGE: PageSpec = PageSpec {
    label: "Download Java",
    icon: "download",
    sections: &[],
};

type StringMap = BTreeMap<String, String>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum PathTarget {
    Executable,
    Pinned(u32),
}

pub(super) struct RuntimePreferences {
    variable_name: Entity<TextInput>,
    variable_value: Entity<TextInput>,
    variable_editing: Option<String>,
    variable_adding: bool,
    confirm_clear: bool,
    pinned_path: Entity<TextInput>,
    pinned_editing: Option<(u32, gpui::Subscription)>,
    pinnable: Vec<u32>,
    pub(super) pending_pin: Option<u32>,
    pin_feedback: Option<u32>,
    java_test_result: Option<Value>,
    java_testing: bool,
    pub(super) pin_results: BTreeMap<String, bool>,
    detection_window: Option<gpui::WindowHandle<java_detection::JavaDetectionWindow>>,
    detection_opening: bool,
    managed: Option<Vec<JavaInstallation>>,
    catalog: Option<Catalog>,
    catalog_view: Option<CatalogView>,
    catalog_generation: u64,
    java_install: Option<InstallOperation>,
    busy: bool,
}

impl RuntimePreferences {
    pub(super) fn new(cx: &mut Context<Preferences>) -> Self {
        Self {
            variable_name: cx.new(|cx| {
                TextInput::new("", "Name", cx)
                    .inset()
                    .accessible_label("Variable name")
                    .accessible_id("launcher-env-name")
            }),
            variable_value: cx.new(|cx| {
                TextInput::new("", "Value", cx)
                    .inset()
                    .hide_accessible_value()
                    .accessible_label("Variable value")
                    .accessible_id("launcher-env-value")
            }),
            variable_editing: None,
            variable_adding: false,
            confirm_clear: false,
            pinned_path: cx.new(|cx| {
                TextInput::new("", "", cx)
                    .inset()
                    .accessible_label("Pinned Java executable")
                    .accessible_id("java-pin-path")
            }),
            pinned_editing: None,
            pinnable: Vec::new(),
            pending_pin: None,
            pin_feedback: None,
            java_test_result: None,
            java_testing: false,
            pin_results: BTreeMap::new(),
            detection_window: None,
            detection_opening: false,
            managed: None,
            catalog: None,
            catalog_view: None,
            catalog_generation: 0,
            java_install: None,
            busy: false,
        }
    }

    pub(super) fn installing_java(&self) -> bool {
        self.java_install.is_some()
    }

    pub(super) fn reset_backend(&mut self) {
        self.catalog_generation = self.catalog_generation.wrapping_add(1);
        self.pinned_editing = None;
        self.pin_feedback = None;
        self.java_test_result = None;
        self.java_testing = false;
        self.confirm_clear = false;
        self.busy = false;
        self.managed = None;
        self.catalog = None;
        self.java_install = None;
    }
}

fn number(value: &str, range: std::ops::RangeInclusive<u32>) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|value| range.contains(value))
}

fn memory(value: &str) -> Option<u32> {
    number(value, 8..=1_048_576)
}

fn memory_pair(minimum: &str, maximum: &str) -> Result<(u32, u32), String> {
    let (Some(minimum), Some(maximum)) = (memory(minimum), memory(maximum)) else {
        return Err("Enter a whole number between 8 and 1048576 MiB for each memory limit.".into());
    };
    if minimum > maximum {
        return Err("Maximum memory must be greater than or equal to minimum memory.".into());
    }
    Ok((minimum, maximum))
}

fn parse_map(value: &str) -> Result<StringMap, String> {
    serde_json::from_str(value).map_err(|_| "Expected an object with text values.".into())
}

fn map_text(value: &StringMap) -> String {
    serde_json::to_string(value).expect("string maps serialize")
}

fn valid_variable_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['=', '\r', '\n', '\0'])
}

pub(super) fn validate(changes: &Edits, values: &Edits) -> Result<(), String> {
    if changes.contains_key("MinMemAlloc") || changes.contains_key("MaxMemAlloc") {
        memory_pair(&values["MinMemAlloc"], &values["MaxMemAlloc"])?;
    }
    for (&key, value) in changes {
        match key {
            "MinecraftWinWidth" | "MinecraftWinHeight" if number(value, 1..=65_536).is_none() => {
                return Err("Enter a whole number between 1 and 65536 pixels.".into());
            }
            "Env" => {
                let variables = parse_map(value)?;
                if variables.len() > 256 || value.len() > 64 * 1024 {
                    return Err("Use at most 256 environment variables and 64 KiB of text.".into());
                }
                if variables
                    .iter()
                    .any(|(name, value)| !valid_variable_name(name) || value.contains('\0'))
                {
                    return Err("Enter a valid environment variable name and value.".into());
                }
            }
            "PinnedJavaPaths"
                if parse_map(value)?.iter().any(|(major, path)| {
                    number(major, 1..=u32::MAX).is_none() || path.contains(['\0', '\r', '\n'])
                }) =>
            {
                return Err("Enter a valid Java executable path for each major version.".into());
            }
            _ => {}
        }
    }
    Ok(())
}

impl Preferences {
    pub(super) fn runtime_field_visible(&self, field: Field, cx: &Context<Self>) -> bool {
        match field.label() {
            AUTO_DOWNLOAD
            | AUTO_UPDATE
            | "Download, remove and refresh managed Java installations" => self.java_downloader,
            "Maximized window compatibility" => self.runtime_flag("LaunchMaximized", cx),
            "Embedded game window visibility" => self.runtime_flag("CloseAfterLaunch", cx),
            "Memory allocation limits" => self.memory_notice(cx).is_some(),
            _ => true,
        }
    }

    pub(super) fn runtime_control(
        &self,
        label: &'static str,
        _window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let control = match label {
            PLAYTIME_HOURS => {
                self.playtime_toggle("ShowGameTimeWithoutDays", "playtime-hours", label, cx)
            }
            SHOW_TOTAL => {
                self.playtime_toggle("ShowGlobalGameTime", "playtime-show-total", label, cx)
            }
            ENVIRONMENT => self.environment_control(cx),
            JAVA_EXECUTABLE => self.sheep_java_control(cx),
            PINNED_JAVA => self.pinned_java_control(cx),
            "Test Java settings" => {
                shell::setting_row()
                    .child(translate(label))
                    .child(runtime_button(
                        "test-prism-java",
                        "Test",
                        self.runtime_ready() && !self.java_busy && !self.runtime.java_testing,
                        |this, _, cx| this.test_java(cx),
                        cx,
                    ))
            }
            "Download, remove and refresh managed Java installations" => {
                self.managed_java_control(cx)
            }
            "Maximized window compatibility" => runtime_notice(
                "Embedded games use the pane dimensions. Maximizing applies to standalone game windows.",
            ),
            "Embedded game window visibility" => runtime_notice(
                "The game fills the workspace. Select Show Launcher to bring back its tabs and panels.",
            ),
            "Memory allocation limits" => runtime_notice(self.memory_notice(cx)?),
            AUTO_DETECT => self.automatic_java_toggle("AutomaticJavaSwitch", label, true, cx),
            AUTO_DOWNLOAD => self.automatic_java_toggle(
                "AutomaticJavaDownload",
                label,
                self.runtime_flag("AutomaticJavaSwitch", cx),
                cx,
            ),
            AUTO_UPDATE => self.automatic_java_toggle(
                "AutomaticJavaUpdate",
                label,
                self.runtime_flag("AutomaticJavaSwitch", cx)
                    && self.runtime_flag("AutomaticJavaDownload", cx),
                cx,
            ),
            GL_PATH => self.library_path("CustomGLFWPath", "UseNativeGLFW", label, cx),
            AL_PATH => self.library_path("CustomOpenALPath", "UseNativeOpenAL", label, cx),
            SDL_PATH => self.library_path("CustomSDLPath", "UseNativeSDL", label, cx),
            _ => return None,
        };
        Some(control.into_any_element())
    }

    fn playtime_toggle(
        &self,
        key: &'static str,
        id: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let on = self.runtime_flag(key, cx);
        let toggle = move |this: &mut Self, cx: &mut Context<Self>| {
            this.set(key, if on { "false" } else { "true" }, cx);
        };
        let view = cx.weak_entity();
        shell::setting_row().child(translate(label)).child(
            shell::toggle(key, translate(label), on)
                .accessibility_id(id)
                .on_click(cx.listener(move |this, _, _, cx| toggle(this, cx)))
                .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                    let _ = view.update(cx, toggle);
                }),
        )
    }

    fn runtime_flag(&self, key: &'static str, cx: &Context<Self>) -> bool {
        let value = self.get(key, cx);
        value.eq_ignore_ascii_case("true") || value == "1"
    }

    fn runtime_ready(&self) -> bool {
        self.sheep.is_some() && !self.runtime.busy
    }

    fn memory_notice(&self, cx: &Context<Self>) -> Option<&'static str> {
        let max = memory(&self.get("MaxMemAlloc", cx))? as u64;
        let min = memory(&self.get("MinMemAlloc", cx))? as u64;
        if max < min {
            Some("Maximum memory is below minimum memory.")
        } else if self.system_memory_mib == 0 {
            None
        } else if max >= self.system_memory_mib {
            Some("Maximum memory allocation meets or exceeds your system memory capacity.")
        } else if max * 10 > self.system_memory_mib * 9 {
            Some("Maximum memory allocation is close to your system memory capacity.")
        } else {
            None
        }
    }

    fn automatic_java_toggle(
        &self,
        key: &'static str,
        label: &'static str,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Div {
        let on = self.runtime_flag(key, cx);
        let control = shell::toggle(key, translate(label), on);
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if on && key == "AutomaticJavaSwitch" {
                this.update_value("AutomaticJavaDownload", "false", cx);
                this.runtime.pinned_editing = None;
            }
            if on && matches!(key, "AutomaticJavaSwitch" | "AutomaticJavaDownload") {
                this.update_value("AutomaticJavaUpdate", "false", cx);
            }
            this.set(key, if on { "false" } else { "true" }, cx);
        };
        shell::setting_row()
            .child(translate(label))
            .child(if key == "AutomaticJavaSwitch" {
                runtime_action(control, "java-pin-auto-detect", enabled, toggle, cx)
            } else if enabled {
                control.on_click(cx.listener(move |this, _, window, cx| toggle(this, window, cx)))
            } else {
                control
                    .opacity(crate::workspace::theme::DISABLED_OPACITY)
                    .tab_stop(false)
                    .cursor_default()
            })
    }

    fn library_path(
        &self,
        key: &'static str,
        gate: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let entry = div().w(gpui::relative(0.6)).min_w_0();
        let field = if self.runtime_flag(gate, cx) {
            entry.child(self.inputs[key].clone())
        } else {
            entry.child(runtime_notice(self.get(key, cx)))
        };
        shell::setting_row().child(translate(label)).child(field)
    }

    fn environment_saving(&self, value: &str) -> bool {
        value != self.initial["Env"] && (self.global.saving || self.pending_save.is_some())
    }

    pub(super) fn runtime_notifications(&self, cx: &Context<Self>) -> [Option<Notification>; 2] {
        let saving = self.sheep.is_some() && self.environment_saving(&self.get("Env", cx));
        let java_result = self.runtime.java_test_result.as_ref().filter(|tested| {
            self.java_test_parameters(cx)
                .as_ref()
                .is_ok_and(|current| current == *tested)
        });
        [
            saving.then(|| {
                Notification::status(
                    "launcher-env-saving",
                    translate("Saving environment variables…"),
                )
            }),
            java_result
                .map(|_| Notification::status("java-test-result", translate("Java test passed!"))),
        ]
    }

    fn environment_control(&self, cx: &Context<Self>) -> Div {
        let text = self.get("Env", cx);
        let variables = match parse_map(&text) {
            Ok(variables) => variables,
            Err(error) => return div().child(runtime_status("launcher-env-status", error, true)),
        };
        let editing = self.runtime.variable_editing.is_some() || self.runtime.variable_adding;
        let changed = text != self.initial["Env"];
        let saving = self.environment_saving(&text);
        let failed = changed && !saving && self.save_error.is_some();
        let ready = self.sheep.is_some() && !saving;
        let confirming = self.runtime.confirm_clear && !variables.is_empty();
        let status = if self.sheep.is_none() {
            Some("Environment variables unavailable.")
        } else if failed {
            Some("Could not save environment variables.")
        } else if confirming {
            Some("Clear all custom environment variables?")
        } else {
            None
        }
        .map(|text| runtime_status("launcher-env-status", text, failed || self.sheep.is_none()));
        if confirming {
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .py_2()
                .children(status)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(runtime_button(
                            "launcher-env-clear-cancel",
                            "Cancel",
                            true,
                            |this, _, cx| {
                                this.runtime.confirm_clear = false;
                                cx.notify();
                            },
                            cx,
                        ))
                        .child(runtime_button(
                            "launcher-env-clear-confirm",
                            "Clear All",
                            ready,
                            move |this, _, cx| {
                                if this.runtime.confirm_clear
                                    && this.get("Env", cx) == text
                                    && this.sheep.is_some()
                                {
                                    this.clear_variable_editor(cx);
                                    this.set("Env", "{}", cx);
                                }
                            },
                            cx,
                        )),
                );
        }
        use shell::EnvironmentAction::{Edit, Remove, Save};
        let row_editor = |save_id: SharedString, remove: Stateful<Div>| {
            shell::environment_row(
                self.runtime.variable_name.clone(),
                self.runtime.variable_value.clone(),
                div()
                    .flex()
                    .gap_1()
                    .child(shell::action(
                        shell::environment_icon(save_id.clone(), Save, ready),
                        save_id,
                        ready,
                        cx,
                        |this, _, cx| this.save_variable(cx),
                    ))
                    .child(remove),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "enter" | "return" => this.save_variable(cx),
                    "escape" => {
                        this.clear_variable_editor(cx);
                        this.operation_error = None;
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
        };
        let actions_ready = ready && !editing;
        let rows = variables.iter().enumerate().map(|(index, (name, value))| {
            let active = self.runtime.variable_editing.as_ref() == Some(name);
            let edit_name = name.clone();
            let remove_name = name.clone();
            let remove_id = SharedString::from(format!("launcher-env-remove-{index}"));
            let can_remove = actions_ready || (active && ready);
            let remove = shell::action(
                shell::environment_icon(remove_id.clone(), Remove, can_remove),
                remove_id,
                can_remove,
                cx,
                move |this, _, cx| {
                    if let Ok(mut values) = parse_map(&this.get("Env", cx)) {
                        values.remove(&remove_name);
                        if this.runtime.variable_editing.as_ref() == Some(&remove_name) {
                            this.clear_variable_editor(cx);
                        }
                        this.set("Env", &map_text(&values), cx);
                    }
                },
            );
            if active {
                return row_editor(format!("launcher-env-save-{index}").into(), remove);
            }
            let edit_id = SharedString::from(format!("launcher-env-edit-{index}"));
            let edit_value = value.clone();
            shell::environment_row(
                shell::environment_cell(name.clone()),
                shell::environment_cell(shell::environment_value(
                    format!("launcher-env-row-value/{index}"),
                    value.clone(),
                )),
                div()
                    .flex()
                    .gap_1()
                    .child(shell::action(
                        shell::environment_icon(edit_id.clone(), Edit, actions_ready),
                        edit_id,
                        actions_ready,
                        cx,
                        move |this, window, cx| {
                            this.runtime.variable_editing = Some(edit_name.clone());
                            this.runtime
                                .variable_name
                                .update(cx, |input, cx| input.set_value(edit_name.clone(), cx));
                            this.runtime
                                .variable_value
                                .update(cx, |input, cx| input.set_value(edit_value.clone(), cx));
                            window.focus(&this.runtime.variable_name.read(cx).focus_handle(), cx);
                            cx.notify();
                        },
                    ))
                    .child(remove),
            )
        });
        let actions = div()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .child(
                runtime_button(
                    "launcher-env-add",
                    "Add Variable",
                    actions_ready,
                    Self::add_environment_variable,
                    cx,
                )
                .flex_none(),
            )
            .child(
                runtime_button(
                    "launcher-env-clear",
                    "Clear All",
                    actions_ready && !variables.is_empty(),
                    |this, _, cx| {
                        this.runtime.confirm_clear = true;
                        cx.notify();
                    },
                    cx,
                )
                .flex_none(),
            );
        let empty = (variables.is_empty() && !editing).then(|| {
            shell::empty_environment_row(
                "launcher-env-edit-empty",
                actions_ready,
                cx,
                Self::add_environment_variable,
            )
        });
        shell::environment_table(
            "launcher-env",
            cx,
            "Value",
            actions,
            status,
            rows.chain(empty)
                .chain(self.runtime.variable_adding.then(|| {
                    let remove_id = SharedString::from("launcher-env-remove-new");
                    let remove = shell::action(
                        shell::environment_icon(remove_id.clone(), Remove, ready),
                        remove_id,
                        ready,
                        cx,
                        |this, _, cx| {
                            this.clear_variable_editor(cx);
                            this.operation_error = None;
                        },
                    );
                    row_editor("launcher-env-save-new".into(), remove)
                })),
        )
        .py_2()
    }

    fn add_environment_variable(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.clear_variable_editor(cx);
        self.runtime.variable_adding = true;
        window.focus(&self.runtime.variable_name.read(cx).focus_handle(), cx);
        cx.notify();
    }

    fn clear_variable_editor(&mut self, cx: &mut Context<Self>) {
        self.runtime.confirm_clear = false;
        self.runtime.variable_editing = None;
        self.runtime.variable_adding = false;
        self.runtime
            .variable_name
            .update(cx, |input, cx| input.set_value(String::new(), cx));
        self.runtime
            .variable_value
            .update(cx, |input, cx| input.set_value(String::new(), cx));
        cx.notify();
    }

    fn save_variable(&mut self, cx: &mut Context<Self>) {
        let name = self
            .runtime
            .variable_name
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let value = self.runtime.variable_value.read(cx).value().to_owned();
        let result = parse_map(&self.get("Env", cx)).and_then(|mut values| {
            if !valid_variable_name(&name) || value.contains('\0') {
                return Err("Enter a valid environment variable name and value.".into());
            }
            if let Some(previous) = &self.runtime.variable_editing {
                values.remove(previous);
            }
            if values.contains_key(&name) {
                return Err(format!(
                    "An environment variable named {name} already exists."
                ));
            }
            values.insert(name, value);
            let encoded = map_text(&values);
            validate(&Edits::from([("Env", encoded.clone())]), &self.values)?;
            Ok(encoded)
        });
        match result {
            Ok(encoded) => {
                self.clear_variable_editor(cx);
                self.set("Env", &encoded, cx);
            }
            Err(error) => {
                self.operation_error = Some(error);
                cx.notify();
            }
        }
    }

    fn pinned_java_control(&self, cx: &Context<Self>) -> Div {
        if !self.runtime_flag("AutomaticJavaSwitch", cx) {
            return div().child(runtime_status(
                "java-pin-disabled",
                "Enable Java auto-detection to pin installations by major version.",
                false,
            ));
        }
        let paths = match parse_map(&self.get("PinnedJavaPaths", cx)) {
            Ok(paths) => paths,
            Err(error) => return div().child(runtime_status("java-pin-error", error, true)),
        };
        if self.runtime.pinnable.is_empty() || self.sheep.is_none() {
            return div().child(if self.java_busy {
                runtime_status("java-pin-loading", "Loading Java versions…", false)
            } else {
                runtime_status("java-pin-error", "Could not load Java versions.", true)
            });
        }
        let editing = self
            .edited_java_major()
            .filter(|major| !self.runtime.pinnable.contains(major));
        let rows = self.runtime.pinnable.iter().copied().chain(editing);
        div()
            .flex()
            .flex_col()
            .py_2()
            .gap_2()
            .children(rows.map(|major| {
                let path = paths.get(&major.to_string()).cloned().unwrap_or_default();
                let target = PathTarget::Pinned(major);
                let editing = self.edited_java_major() == Some(major);
                let can_edit = self.can_edit_java_pin(major)
                    && (self.runtime.pending_pin != Some(major) || self.global.pin_save_failed);
                let value = if editing {
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.runtime.pinned_path.clone())
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            let key = &event.keystroke;
                            let modifiers = gpui::Modifiers {
                                shift: false,
                                ..key.modifiers
                            };
                            if modifiers.modified() {
                                return;
                            }
                            match key.key.as_str() {
                                "tab" => {
                                    if key.modifiers.shift {
                                        window.focus_prev(cx);
                                    } else {
                                        window.focus_next(cx);
                                    }
                                    window.prevent_default();
                                    this.finish_java_pin_edit(cx);
                                }
                                "enter" | "return" if !key.modifiers.shift => {
                                    this.finish_java_pin_edit(cx)
                                }
                                "escape" if !key.modifiers.shift => {
                                    this.runtime.pinned_editing = None;
                                    cx.notify();
                                }
                                _ => return,
                            }
                            cx.stop_propagation();
                        }))
                        .into_any_element()
                } else {
                    let id = format!("java-pin-edit/{major}");
                    let path = path.clone();
                    shell::dropdown_action(
                        self.java_path_name(id.clone(), &path)
                            .role(Role::Button)
                            .aria_label(format!("Edit Java {major} pin"))
                            .cursor_pointer(),
                        id,
                        can_edit,
                        false,
                        cx,
                        move |this: &mut Self, window, cx| {
                            this.edit_java_pin(major, &path, window, cx);
                        },
                    )
                    .into_any_element()
                };
                div()
                    .id(("pinned-java-major", major as usize))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        shell::setting_row()
                            .child(div().min_w_0().child(format!("Java {major}")))
                            .child(
                                java_path_controls()
                                    .child(Self::java_reset_slot(
                                        target,
                                        !path.is_empty(),
                                        can_edit && self.runtime_ready() && !self.java_busy,
                                        cx,
                                    ))
                                    .child(
                                        if path.is_empty()
                                            && !editing
                                            && self.runtime.pending_pin != Some(major)
                                        {
                                            div()
                                                .id(("java-pin-automatic", major as usize))
                                                .accessibility_id(format!(
                                                    "java-pin-automatic/{major}"
                                                ))
                                                .role(Role::Group)
                                                .aria_label(translate("Automatic"))
                                                .flex_1()
                                                .min_w_0()
                                                .child(value)
                                                .into_any_element()
                                        } else {
                                            value
                                        },
                                    )
                                    .children(Self::java_path_buttons(
                                        target,
                                        can_edit && self.runtime_ready() && !self.java_busy,
                                        cx,
                                    )),
                            ),
                    )
            }))
    }

    pub(super) fn java_pin_feedback(&self, cx: &Context<Self>) -> Option<Notification> {
        let major = self.runtime.pin_feedback?;
        if self.runtime.pending_pin == Some(major) {
            return self.global.pin_save_failed.then(|| {
                Notification::new(
                    "java-pin-error",
                    format!("Could not confirm the Java {major} pin was saved. Retry saving."),
                )
            });
        }
        if self.runtime.pin_results.get(&major.to_string()) != Some(&false) {
            return None;
        }
        let path = parse_map(&self.get("PinnedJavaPaths", cx))
            .ok()?
            .remove(&major.to_string())?;
        Some(Notification::new(
            format!("java-pin-missing/{major}"),
            format!(
                "Java {major} could not be found at {path}. The pin was saved. Instances can use automatic detection."
            ),
        ))
    }

    pub(super) fn finish_java_pin_edit(&mut self, cx: &mut Context<Self>) {
        let Some((major, _)) = self.runtime.pinned_editing.take() else {
            return;
        };
        let value = self.runtime.pinned_path.read(cx).value().trim().to_owned();
        self.set_java_pin(major, &value, cx);
        cx.notify();
    }

    fn set_java_pin(&mut self, major: u32, value: &str, cx: &mut Context<Self>) {
        let Ok(mut paths) = parse_map(&self.get("PinnedJavaPaths", cx)) else {
            return;
        };
        if value.is_empty()
            && !paths.contains_key(&major.to_string())
            && !self.global.pin_save_failed
        {
            self.runtime.pinned_editing = None;
            cx.notify();
            return;
        }
        if value.is_empty() {
            paths.remove(&major.to_string());
        } else {
            paths.insert(major.to_string(), value.to_owned());
        }
        let encoded = map_text(&paths);
        if let Err(error) = validate(
            &Edits::from([("PinnedJavaPaths", encoded.clone())]),
            &self.values,
        ) {
            self.operation_error = Some(error);
            cx.notify();
            return;
        }
        if let Some(previous) = self.java_pin_feedback(cx) {
            self.dismissed_status.retain(|status| *status != previous);
        }
        self.runtime.pinned_editing = None;
        self.runtime.pending_pin = Some(major);
        self.runtime.pin_feedback = Some(major);
        self.runtime.pin_results.remove(&major.to_string());
        self.set("PinnedJavaPaths", &encoded, cx);
    }

    fn browse_java(&mut self, target: PathTarget, window: &Window, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        let value = match target {
            PathTarget::Executable => self.get("JavaPath", cx),
            PathTarget::Pinned(major) if self.edited_java_major() == Some(major) => {
                self.runtime.pinned_path.read(cx).value().to_owned()
            }
            PathTarget::Pinned(major) => parse_map(&self.get("PinnedJavaPaths", cx))
                .ok()
                .and_then(|mut pins| pins.remove(&major.to_string()))
                .unwrap_or_default(),
        };
        let configured = super::general::expand_home(&value);
        let configured = if configured.is_absolute() {
            configured
        } else {
            backend.data_directory().join(configured)
        };
        let start = configured
            .ancestors()
            .find(|path| path.is_dir())
            .unwrap_or(Path::new("/"));
        let picker = match macos::pick_files_in(window, start, false) {
            Ok(picker) => picker,
            Err(error) => {
                self.operation_error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        cx.spawn(async move |view, cx| {
            let Ok(paths) = picker.recv().await else {
                return;
            };
            let Some(path) = paths.first() else {
                return;
            };
            let _ = view.update(cx, |this, cx| {
                if !this
                    .sheep
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &backend))
                    || !this.java_detection_target_available(target)
                {
                    return;
                }
                match executable_path(path) {
                    Ok(path) => this.apply_java_path(target, &path, cx),
                    Err(error) => {
                        this.operation_error = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn apply_java_path(&mut self, target: PathTarget, path: &str, cx: &mut Context<Self>) {
        match target {
            PathTarget::Executable => self.select_java(path.to_owned(), cx),
            PathTarget::Pinned(major) if self.java_detection_target_available(target) => {
                self.set_java_pin(major, path, cx);
            }
            PathTarget::Pinned(_) => {}
        }
    }

    fn edited_java_major(&self) -> Option<u32> {
        self.runtime
            .pinned_editing
            .as_ref()
            .map(|(major, _)| *major)
    }

    fn can_edit_java_pin(&self, major: u32) -> bool {
        self.edited_java_major()
            .is_none_or(|active| active == major)
    }

    fn edit_java_pin(
        &mut self,
        major: u32,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_java_pin(major) {
            return;
        }
        self.runtime
            .pinned_path
            .update(cx, |input, cx| input.set_value(path.to_owned(), cx));
        let focus = self.runtime.pinned_path.read(cx).focus_handle();
        let blur = cx.on_blur(&focus, window, |this, _, cx| this.finish_java_pin_edit(cx));
        self.runtime.pinned_editing = Some((major, blur));
        window.focus(&focus, cx);
        cx.notify();
    }

    fn java_test_parameters(&self, cx: &Context<Self>) -> Result<Value, String> {
        let path = self.get("JavaPath", cx);
        let (minimum, maximum) =
            memory_pair(&self.get("MinMemAlloc", cx), &self.get("MaxMemAlloc", cx))?;
        if path.trim().is_empty() {
            return Err("Select a Java executable before testing.".into());
        }
        let args = self.get("JvmArgs", cx).replace(['\r', '\n'], " ");
        Ok(json!({
            "javaPath": path, "jvmArgs": args,
            "minMemory": minimum, "maxMemory": maximum,
        }))
    }

    fn test_java(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.runtime.java_testing {
            return;
        }
        self.runtime.java_test_result = None;
        self.dismissed_status
            .retain(|status| status.id != "java-test-result");
        let parameters = match self.java_test_parameters(cx) {
            Ok(parameters) => parameters,
            Err(error) => {
                self.operation_error = Some(error);
                cx.notify();
                return;
            }
        };
        self.runtime.java_testing = true;
        self.operation_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("settings.java.test", parameters.clone())
                .await;
            let _ = view.update(cx, |this, cx| {
                if !this
                    .sheep
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                this.runtime.java_testing = false;
                match result {
                    Ok(_) => this.runtime.java_test_result = Some(parameters),
                    Err(error) => this.operation_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn managed_java_control(&self, cx: &Context<Self>) -> Div {
        let ready = self.runtime_ready();
        div()
            .flex()
            .flex_col()
            .py_2()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(shell::action(
                        editor::button("manage-java-refresh", "Refresh Installations", ready),
                        "manage-java-refresh",
                        ready,
                        cx,
                        |this, _, cx| this.reload_managed_java(cx),
                    ))
                    .child(java_catalog::action_button(
                        "manage-java-download",
                        "Download…",
                        ready || self.runtime.catalog.is_some(),
                        CatalogAction::Open,
                        Self::catalog_action,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px_3()
                    .child(shell::card_row(false).child(managed_java_row(
                        translate("Version"),
                        translate("Architecture"),
                        translate("Path"),
                    )))
                    .when_some(self.runtime.managed.as_deref(), |table, installed| {
                        table
                            .when(installed.is_empty(), |table| {
                                table.child(shell::card_row(true).child(runtime_notice(translate(
                                    "No managed Java versions are installed.",
                                ))))
                            })
                            .children(installed.iter().cloned().enumerate().map(|(index, java)| {
                                let enabled = ready && java.removable;
                                let remove_id: SharedString =
                                    format!("remove-managed-java/{index}").into();
                                let name = Path::new(&java.path)
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or(&java.path);
                                let path = shell::folder_path(
                                    format!("managed-java-path/{index}"),
                                    &java.path,
                                    name,
                                );
                                let copy_id: SharedString =
                                    format!("copy-managed-java-path/{index}").into();
                                let copy_label = translate("Copy Path");
                                let clipboard_path = java.path.clone();
                                let copy = shell::action(
                                    editor::button(copy_id.clone(), "", true)
                                        .size(px(30.))
                                        .px_0()
                                        .aria_label(copy_label.clone())
                                        .child(
                                            glyph("copy", color("window.mutedText").into())
                                                .size(px(14.)),
                                        ),
                                    copy_id,
                                    true,
                                    cx,
                                    move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            clipboard_path.clone(),
                                        ));
                                    },
                                );
                                shell::card_row(true).child(managed_java_row(
                                    shell::environment_cell(java.version.clone()),
                                    shell::environment_cell(java.architecture.clone()),
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap_2()
                                        .child(path)
                                        .child(hint_below(copy, copy_label))
                                        .child(shell::action(
                                            editor::button(remove_id.clone(), "Remove…", enabled),
                                            remove_id,
                                            enabled,
                                            cx,
                                            move |this, window, cx| {
                                                this.confirm_remove_java(&java, window, cx)
                                            },
                                        )),
                                ))
                            }))
                    }),
            )
    }

    pub(super) fn java_download_view(&self, cx: &Context<Self>) -> Option<Div> {
        if self.page.label != JAVA_DOWNLOAD_PAGE.label {
            return None;
        }
        let catalog = self.runtime.catalog.as_ref()?;
        let view = self.runtime.catalog_view.as_ref()?;
        Some(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap_2()
                .p_4()
                .child(view.render(catalog, self.runtime_ready(), Self::catalog_action, cx))
                .when_some(self.runtime.java_install.as_ref(), |panel, operation| {
                    panel.child(operation.render(Self::catalog_action, cx))
                }),
        )
    }

    fn catalog_action(&mut self, action: CatalogAction, cx: &mut Context<Self>) {
        if matches!(action, CatalogAction::Abort) {
            self.abort_managed_download(cx);
            return;
        }
        if matches!(action, CatalogAction::Open)
            && (self.runtime_ready() || self.runtime.catalog.is_some())
        {
            self.select(&JAVA_DOWNLOAD_PAGE, None, cx);
            if self.runtime.catalog.is_none() {
                self.runtime.catalog = Some(Catalog::default());
                self.runtime.catalog_view = Some(CatalogView::new(cx));
                self.load_download_catalog(None, None, false, cx);
            }
            return;
        }
        if !self.runtime_ready() {
            return;
        }
        let Some(catalog) = self.runtime.catalog.as_mut() else {
            return;
        };
        let (provider, major) = (catalog.provider(), catalog.major);
        match action {
            CatalogAction::Open | CatalogAction::Abort | CatalogAction::Close => {}
            CatalogAction::Provider(provider) => {
                self.load_download_catalog(Some(provider), major, false, cx)
            }
            CatalogAction::Major(major) => {
                self.load_download_catalog(provider, Some(major), false, cx)
            }
            CatalogAction::Refresh => self.load_download_catalog(provider, major, true, cx),
            CatalogAction::Recommended => {
                catalog.toggle_recommended();
                if catalog.major != major
                    && let Some(view) = self.runtime.catalog_view.as_mut()
                {
                    view.select(None);
                }
                cx.notify();
            }
            CatalogAction::Select(id) => {
                if let Some(view) = self.runtime.catalog_view.as_mut() {
                    view.select(Some(id));
                    cx.notify();
                }
            }
            CatalogAction::Install(id) => {
                if let (Some(provider), Some(major)) = (provider, major) {
                    self.install_managed_java(provider, major, &id, cx);
                }
            }
        }
    }

    pub(super) fn reload_managed_java(&mut self, cx: &mut Context<Self>) {
        if self.java_downloader {
            self.runtime_request(
                "settings.java.installed",
                json!({}),
                |this, data| {
                    this.runtime.managed = Some(decode::<JavaInstallations>(data)?.installations);
                    Ok(())
                },
                cx,
            );
        }
    }

    pub(super) fn load_managed_java_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.page.label == JAVA_PAGE.label && self.runtime.managed.is_none() {
            self.reload_managed_java(cx);
        }
    }

    fn confirm_remove_java(
        &mut self,
        java: &JavaInstallation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prompt = window.prompt(
            gpui::PromptLevel::Warning,
            "Remove this Java installation?",
            Some(&java.path),
            &["Cancel", "Remove"],
            cx,
        );
        let id = java.id.clone();
        cx.spawn(async move |view, cx| {
            if prompt.await == Ok(1) {
                let _ = view.update(cx, |this, cx| {
                    this.runtime_request(
                        "settings.java.remove",
                        json!({"id": id}),
                        |this, data| {
                            this.runtime.managed =
                                Some(decode::<JavaInstallations>(data)?.installations);
                            Ok(())
                        },
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    fn load_download_catalog(
        &mut self,
        provider: Option<String>,
        major: Option<u32>,
        refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let (Some(backend), Some(catalog)) = (self.sheep.clone(), self.runtime.catalog.as_mut())
        else {
            return;
        };
        let query = catalog.query(provider, major, refresh, true);
        self.runtime.catalog_generation = self.runtime.catalog_generation.wrapping_add(1);
        let generation = self.runtime.catalog_generation;
        self.runtime.busy = true;
        self.operation_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = java_catalog::load_catalog(&backend, query, None).await;
            let _ = view.update(cx, |this, cx| {
                if this.runtime.catalog_generation != generation {
                    return;
                }
                if !this
                    .sheep
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                this.runtime.busy = false;
                if let Ok(data) = &result
                    && let Some(majors) = &data.pinnable
                {
                    this.runtime.pinnable.clone_from(majors);
                }
                if let Some(view) = this.runtime.catalog_view.as_mut() {
                    view.select(None);
                }
                if let Some(catalog) = this.runtime.catalog.as_mut() {
                    catalog.complete(result, true);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_managed_java(
        &mut self,
        provider: String,
        major: u32,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        let operation = InstallOperation::new();
        let params =
            json!({"provider": provider, "major": major, "id": id, "operationId": operation.id});
        let operation_id = operation.id.clone();
        self.runtime.java_install = Some(operation);
        self.runtime.busy = true;
        self.operation_error = None;
        if let Some(catalog) = self.runtime.catalog.as_mut() {
            catalog.set_install_notice(None);
        }
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend.request("settings.java.download", params).await;
            let _ = view.update(cx, |this, cx| {
                if !this
                    .sheep
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                if !this
                    .runtime
                    .java_install
                    .as_ref()
                    .is_some_and(|active| active.id == operation_id)
                {
                    return;
                }
                this.runtime.busy = false;
                this.runtime.java_install = None;
                this.operation_error = result
                    .and_then(|data| {
                        if data["canceled"] == true {
                            if let Some(catalog) = this.runtime.catalog.as_mut() {
                                catalog.set_install_notice(Some("Java download canceled."));
                            }
                            return Ok(());
                        }
                        this.runtime.managed =
                            Some(decode::<JavaInstallations>(data)?.installations);
                        if let Some(view) = this.runtime.catalog_view.as_mut() {
                            view.select(None);
                        }
                        if this.page.label == JAVA_DOWNLOAD_PAGE.label {
                            this.select(&JAVA_PAGE, None, cx);
                        }
                        this.java_runtimes = None;
                        Ok(())
                    })
                    .err();
                cx.notify();
            });
        })
        .detach();
    }

    fn abort_managed_download(&mut self, cx: &mut Context<Self>) {
        let (Some(backend), Some(operation)) =
            (self.sheep.clone(), self.runtime.java_install.as_mut())
        else {
            return;
        };
        let Some(id) = operation.begin_cancel() else {
            return;
        };
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("settings.java.download.cancel", json!({"operationId": id}))
                .await;
            if let Err(error) = result {
                let _ = view.update(cx, |this, cx| {
                    if this
                        .runtime
                        .java_install
                        .as_mut()
                        .is_some_and(|operation| operation.cancel_failed(&id))
                    {
                        this.operation_error = Some(error);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn runtime_request(
        &mut self,
        method: &'static str,
        params: Value,
        complete: impl FnOnce(&mut Self, Value) -> Result<(), String> + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.runtime.busy {
            return;
        }
        self.runtime.busy = true;
        self.operation_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend.request(method, params).await;
            let _ = view.update(cx, |this, cx| {
                if !this
                    .sheep
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                this.runtime.busy = false;
                this.operation_error = result.and_then(|data| complete(this, data)).err();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn sheep_java_control(&self, cx: &Context<Self>) -> Div {
        let configured = self.get("JavaPath", cx);
        let active = self.java_runtimes.as_ref().map_or_else(
            || configured.as_str(),
            |runtimes| runtimes.selected.as_str(),
        );
        let available = self.runtime_ready() && !self.java_busy;
        div()
            .child(
                shell::setting_row()
                    .child(div().min_w_0().child(translate(JAVA_EXECUTABLE)))
                    .child(
                        java_path_controls()
                            .child(Self::java_reset_slot(
                                PathTarget::Executable,
                                !configured.is_empty() || !active.is_empty(),
                                available,
                                cx,
                            ))
                            .child(if active.is_empty() && self.java_busy {
                                let loading = translate("Loading…");
                                shell::folder_path("java-executable-path", &loading, &loading)
                            } else {
                                self.java_path_name("java-executable-path", active)
                            })
                            .children(Self::java_path_buttons(
                                PathTarget::Executable,
                                available,
                                cx,
                            )),
                    ),
            )
            .when_some(std::env::var_os("SHEEP_JAVA_PATH"), |panel, path| {
                panel.child(div().text_color(color("controls.secondary")).child(format!(
                    "SHEEP_JAVA_PATH override · {}",
                    path.to_string_lossy()
                )))
            })
    }

    fn java_path_name(&self, id: impl Into<SharedString>, path: &str) -> Stateful<Div> {
        if path.is_empty() {
            let automatic = translate("Automatic");
            return shell::folder_path(id, &automatic, &automatic);
        }
        if path.contains('/') {
            return self.folder_name(id, path);
        }
        if let Some(executable) = std::env::var_os("PATH").and_then(|search| {
            std::env::split_paths(&search)
                .filter(|directory| directory.is_absolute())
                .find_map(|directory| executable_path(&directory.join(path)).ok())
        }) {
            return self.folder_name(id, &executable);
        }
        shell::folder_path(id, path, path)
    }

    fn java_reset_slot(
        target: PathTarget,
        visible: bool,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Div {
        div().size(px(30.)).flex_none().when(visible, |slot| {
            slot.child(Self::java_reset_button(target, enabled, cx))
        })
    }

    fn java_reset_button(target: PathTarget, enabled: bool, cx: &Context<Self>) -> Stateful<Div> {
        let id: SharedString = match target {
            PathTarget::Executable => "java-executable/reset".into(),
            PathTarget::Pinned(major) => format!("java-pin/{major}/reset").into(),
        };
        let label = translate("Reset to Automatic");
        let button = editor::button(id.clone(), "", enabled)
            .size(px(30.))
            .px_0()
            .aria_label(label.clone())
            .child(glyph("undo-2", color("window.mutedText").into()).size(px(14.)));
        hint_below(
            shell::dropdown_action(
                button,
                id,
                enabled,
                false,
                cx,
                move |this: &mut Self, _, cx| {
                    if !this.runtime_ready()
                        || this.java_busy
                        || !this.java_detection_target_available(target)
                    {
                        return;
                    }
                    match target {
                        PathTarget::Executable => this.select_java(String::new(), cx),
                        PathTarget::Pinned(major) => this.set_java_pin(major, "", cx),
                    }
                },
            ),
            label,
        )
    }

    fn java_path_buttons(
        target: PathTarget,
        enabled: bool,
        cx: &Context<Self>,
    ) -> [Stateful<Div>; 2] {
        let id = match target {
            PathTarget::Executable => "java-executable".to_owned(),
            PathTarget::Pinned(major) => format!("java-pin/{major}"),
        };
        let browse: SharedString = format!("{id}/browse").into();
        let detect: SharedString = format!("{id}/detect").into();
        [
            shell::dropdown_action(
                editor::button(browse.clone(), "Browse", enabled)
                    .w(px(super::general::FOLDER_BUTTON_WIDTH))
                    .px_1(),
                browse,
                enabled,
                false,
                cx,
                move |this: &mut Self, window, cx| this.browse_java(target, window, cx),
            ),
            shell::dropdown_action(
                editor::button(detect.clone(), "Detect", enabled)
                    .w(px(super::general::FOLDER_BUTTON_WIDTH))
                    .px_1(),
                detect,
                enabled,
                false,
                cx,
                move |this: &mut Self, window, cx| this.open_java_detection(target, window, cx),
            ),
        ]
    }

    pub(super) fn load_sheep_java(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.java_busy {
            return;
        }
        self.java_busy = true;
        self.operation_error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend.java().await;
            let needs_metadata = result
                .as_ref()
                .is_ok_and(|runtimes| !runtimes.metadata_loaded);
            let _ = view.update(cx, |view, cx| {
                if !view
                    .sheep
                    .as_ref()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                view.java_busy = false;
                view.operation_error = match result {
                    Ok(mut runtimes) => {
                        view.runtime.pinnable = std::mem::take(&mut runtimes.pinnable);
                        view.java_runtimes = Some(runtimes);
                        None
                    }
                    Err(error) => Some(error),
                };
                cx.notify();
            });
            if needs_metadata
                && let Ok(data) = backend.request("settings.java.pinnable", json!({})).await
                && let Ok(majors) = decode::<Vec<u32>>(data["pinnable"].clone())
            {
                let _ = view.update(cx, |view, cx| {
                    if view
                        .sheep
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &backend))
                    {
                        view.runtime.pinnable = majors;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn select_java(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.java_busy || self.runtime.busy {
            return;
        }
        self.java_busy = true;
        self.operation_error = None;
        self.runtime.java_test_result = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend
                .request(
                    "java.select",
                    json!({ "path": path, "preserveAutomatic": true }),
                )
                .await;
            let _ = view.update(cx, |view, cx| {
                if !view
                    .sheep
                    .as_ref()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                view.java_busy = false;
                match result {
                    Ok(_) => {
                        view.load_global_settings(cx);
                        view.load_sheep_java(cx);
                    }
                    Err(error) => view.operation_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn java_path_controls() -> Div {
    div()
        .w(gpui::relative(0.70))
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
}

fn runtime_action(
    control: Stateful<Div>,
    id: impl Into<SharedString>,
    enabled: bool,
    action: impl Fn(&mut Preferences, &mut Window, &mut Context<Preferences>) + Clone + 'static,
    cx: &Context<Preferences>,
) -> Stateful<Div> {
    let control = control.accessibility_id(id.into());
    if !enabled {
        return crate::workspace::view::disabled_control(control);
    }
    let click = action.clone();
    let view = cx.weak_entity();
    control
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = view.update(cx, |this, cx| action(this, window, cx));
        })
}

fn runtime_button(
    id: impl Into<SharedString>,
    label: &'static str,
    enabled: bool,
    action: impl Fn(&mut Preferences, &mut Window, &mut Context<Preferences>) + Clone + 'static,
    cx: &Context<Preferences>,
) -> Stateful<Div> {
    let id = id.into();
    runtime_action(
        editor::button(id.clone(), label, enabled),
        id,
        enabled,
        action,
        cx,
    )
}

fn runtime_status(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    warning: bool,
) -> Stateful<Div> {
    let id = id.into();
    let text = text.into();
    runtime_notice(text.clone())
        .id(id.clone())
        .accessibility_id(id)
        .role(if warning { Role::Alert } else { Role::Status })
        .aria_label(text)
        .when(warning, |notice| notice.text_color(color("window.warning")))
        .a11y_synthetic_children(move |tree| {
            tree.parent_node().set_live(if warning {
                accesskit::Live::Assertive
            } else {
                accesskit::Live::Polite
            })
        })
}

fn executable_path(path: &Path) -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;

    let metadata = path.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err("Choose an executable Java binary.".into());
    }
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "The Java path must be valid UTF-8.".into())
}

fn runtime_notice(message: impl Into<gpui::SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.))
        .text_color(color("controls.secondary"))
        .child(message.into())
}

fn managed_java_row(
    version: impl IntoElement,
    architecture: impl IntoElement,
    path: impl IntoElement,
) -> Div {
    let column = || div().w(gpui::relative(0.21)).flex_none().min_w_0();
    shell::setting_row()
        .gap_2()
        .child(column().truncate().child(version))
        .child(column().truncate().child(architecture))
        .child(div().flex().flex_1().min_w_0().child(path))
}

fn java_installation_label(installation: &JavaInstallation) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .child(format!(
            "Java {} · {}",
            installation.version, installation.architecture
        ))
        .child(runtime_notice(installation.path.clone()))
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}
