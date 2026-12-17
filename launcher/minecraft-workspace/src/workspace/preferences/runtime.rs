use std::{collections::BTreeMap, path::Path, sync::Arc};

use gpui::{
    AccessibleAction, AnyElement, Context, Div, Entity, Role, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use serde_json::{Value, json};

use crate::{
    backend::{JavaInstallation, JavaInstallations},
    macos,
};

use crate::workspace::java_catalog::{self, Catalog, CatalogAction, InstallOperation};

use super::{
    Edits, Field, Group, PageSpec, Preferences, TextInput, color, editor, shell, translate,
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
                Field::Toggle("AutomaticJavaSwitch", AUTO_DETECT, false),
                Field::Toggle("AutomaticJavaDownload", AUTO_DOWNLOAD, false),
                Field::Toggle("AutomaticJavaUpdate", AUTO_UPDATE, false),
                Field::Text("JavaPath", JAVA_EXECUTABLE, ""),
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
    pinned_editing: Option<u32>,
    pinnable: Vec<u32>,
    pub(super) pending_pin: Option<u32>,
    pub(super) pin_results: BTreeMap<String, bool>,
    detected: Option<(PathTarget, Vec<JavaInstallation>)>,
    managed: Option<Vec<JavaInstallation>>,
    catalog: Option<Catalog>,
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
            pin_results: BTreeMap::new(),
            detected: None,
            managed: None,
            catalog: None,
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
        self.confirm_clear = false;
        self.busy = false;
        self.detected = None;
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
            "Test Java settings" => shell::setting_row().child(
                editor::button(
                    "test-prism-java",
                    "Test Settings",
                    self.runtime_ready() && !self.java_busy,
                )
                .on_click(cx.listener(|this, _, _, cx| this.test_java(cx))),
            ),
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
                this.runtime.detected = None;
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

    fn environment_control(&self, cx: &Context<Self>) -> Div {
        let text = self.get("Env", cx);
        let variables = match parse_map(&text) {
            Ok(variables) => variables,
            Err(error) => return div().child(runtime_status("launcher-env-status", error, true)),
        };
        let editing = self.runtime.variable_editing.is_some() || self.runtime.variable_adding;
        let changed = text != self.initial["Env"];
        let saving = changed && (self.global.saving || self.pending_save.is_some());
        let failed = changed && !saving && self.save_error.is_some();
        let ready = self.sheep.is_some() && !saving;
        let confirming = self.runtime.confirm_clear && !variables.is_empty();
        let status = if self.sheep.is_none() {
            Some("Environment variables unavailable.")
        } else if failed {
            Some("Could not save environment variables.")
        } else if saving {
            Some("Saving environment variables…")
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
                        this.notice = None;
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
                    |this, window, cx| {
                        this.clear_variable_editor(cx);
                        this.runtime.variable_adding = true;
                        window.focus(&this.runtime.variable_name.read(cx).focus_handle(), cx);
                        cx.notify();
                    },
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
        shell::environment_table(
            actions,
            status,
            rows.chain(self.runtime.variable_adding.then(|| {
                let remove_id = SharedString::from("launcher-env-remove-new");
                let remove = shell::action(
                    shell::environment_icon(remove_id.clone(), Remove, ready),
                    remove_id,
                    ready,
                    cx,
                    |this, _, cx| {
                        this.clear_variable_editor(cx);
                        this.notice = None;
                    },
                );
                row_editor("launcher-env-save-new".into(), remove)
            })),
        )
        .py_2()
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
                self.notice = Some(error);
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
            .runtime
            .pinned_editing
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
                let editing = self.runtime.pinned_editing == Some(major);
                div()
                    .id(("pinned-java-major", major as usize))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(shell::setting_row().child(format!("Java {major}")).when(
                        !editing,
                        |row| {
                            row.child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .child(self.pin_status(major, &path)),
                            )
                            .child(
                                runtime_button(
                                    format!("java-pin-edit/{major}"),
                                    "Edit",
                                    true,
                                    move |this, window, cx| {
                                        this.runtime.pinned_editing = Some(major);
                                        this.runtime.detected = None;
                                        this.runtime.pinned_path.update(cx, |input, cx| {
                                            input.set_value(path.clone(), cx)
                                        });
                                        window.focus(
                                            &this.runtime.pinned_path.read(cx).focus_handle(),
                                            cx,
                                        );
                                        cx.notify();
                                    },
                                    cx,
                                )
                                .aria_label(format!("Edit Java {major} pin")),
                            )
                        },
                    ))
                    .when(editing, |row| {
                        row.child(self.runtime.pinned_path.clone())
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(runtime_button(
                                        "java-pin-browse",
                                        "Browse…",
                                        !self.runtime.busy,
                                        move |this, _, cx| this.browse_java(target, cx),
                                        cx,
                                    ))
                                    .child(runtime_button(
                                        "java-pin-detect",
                                        "Detect",
                                        self.runtime_ready(),
                                        move |this, _, cx| this.detect_java(target, cx),
                                        cx,
                                    ))
                                    .child(runtime_button(
                                        "java-pin-save",
                                        "Save",
                                        true,
                                        move |this, _, cx| this.save_pinned_java(major, cx),
                                        cx,
                                    ))
                                    .child(runtime_button(
                                        "java-pin-cancel",
                                        "Cancel",
                                        true,
                                        |this, _, cx| {
                                            this.runtime.pinned_editing = None;
                                            this.runtime.detected = None;
                                            cx.notify();
                                        },
                                        cx,
                                    )),
                            )
                            .child(self.detected_java_control(target, cx))
                    })
            }))
    }

    fn pin_status(&self, major: u32, path: &str) -> Stateful<Div> {
        if self.runtime.pending_pin == Some(major) {
            if self.global.pin_save_failed {
                return runtime_status(
                    "java-pin-error",
                    format!("Could not confirm the Java {major} pin was saved. Retry saving."),
                    true,
                );
            }
            return runtime_status(format!("java-pin-saving/{major}"), "Saving…", false);
        }
        if path.is_empty() {
            return runtime_status(format!("java-pin-automatic/{major}"), "Automatic", false);
        }
        match self.runtime.pin_results.get(&major.to_string()) {
            Some(false) => runtime_status(
                format!("java-pin-missing/{major}"),
                format!(
                    "Java {major} could not be found at {path}. The pin was saved. Instances can use automatic detection."
                ),
                true,
            ),
            Some(true) => {
                runtime_status(format!("java-pin-resolved/{major}"), path.to_owned(), false)
                    .aria_label(format!("Java {major} executable found at {path}"))
            }
            None => runtime_status(format!("java-pin-value/{major}"), path.to_owned(), false),
        }
    }

    fn save_pinned_java(&mut self, major: u32, cx: &mut Context<Self>) {
        let Ok(mut paths) = parse_map(&self.get("PinnedJavaPaths", cx)) else {
            return;
        };
        let value = self.runtime.pinned_path.read(cx).value().trim().to_owned();
        if value.is_empty() {
            paths.remove(&major.to_string());
        } else {
            paths.insert(major.to_string(), value);
        }
        let encoded = map_text(&paths);
        if let Err(error) = validate(
            &Edits::from([("PinnedJavaPaths", encoded.clone())]),
            &self.values,
        ) {
            self.notice = Some(error);
            cx.notify();
            return;
        }
        self.runtime.pinned_editing = None;
        self.runtime.detected = None;
        self.runtime.pending_pin = Some(major);
        self.runtime.pin_results.clear();
        self.set("PinnedJavaPaths", &encoded, cx);
    }

    fn browse_java(&self, target: PathTarget, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            let result = picker.await;
            let _ = view.update(cx, |this, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        match executable_path(path) {
                            Ok(path) => this.apply_java_path(target, &path, cx),
                            Err(error) => {
                                this.notice = Some(error);
                                cx.notify();
                            }
                        }
                    }
                }
                Ok(Err(error)) => {
                    this.notice = Some(error.to_string());
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    fn apply_java_path(&mut self, target: PathTarget, path: &str, cx: &mut Context<Self>) {
        self.runtime.detected = None;
        match target {
            PathTarget::Executable => self.select_java(path.to_owned(), true, cx),
            PathTarget::Pinned(major) if self.runtime.pinned_editing == Some(major) => {
                self.runtime
                    .pinned_path
                    .update(cx, |input, cx| input.set_value(path.to_owned(), cx));
                cx.notify();
            }
            PathTarget::Pinned(_) => {}
        }
    }

    fn detect_java(&mut self, target: PathTarget, cx: &mut Context<Self>) {
        self.runtime_request(
            "settings.java.detect",
            json!({}),
            "Detecting Java installations…",
            move |this, data| {
                let mut found: JavaInstallations = decode(data)?;
                if let PathTarget::Pinned(major) = target {
                    found
                        .installations
                        .retain(|installation| installation.major == major);
                }
                this.runtime.detected = Some((target, found.installations));
                Ok(None)
            },
            cx,
        );
    }

    fn detected_java_control(&self, target: PathTarget, cx: &Context<Self>) -> Div {
        let Some((_, choices)) = self
            .runtime
            .detected
            .as_ref()
            .filter(|(active, _)| *active == target)
        else {
            return div();
        };
        div().flex().flex_col().gap_2()
            .when(choices.is_empty(), |panel| panel.child(runtime_notice("No matching Java installations were detected.")))
            .children(choices.iter().cloned().enumerate().map(|(index, java)| {
                let path = java.path.clone();
                shell::setting_row().child(java_installation_label(&java)).child(
                    editor::button(("select-detected-java", index), "Select", true).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.apply_java_path(target, &path, cx);
                            if !java.is_64_bit && memory(&this.get("MaxMemAlloc", cx)).is_some_and(|max| max > 2048) {
                                this.notice = Some("The selected 32-bit Java installation supports at most 2048 MiB of memory.".into());
                                cx.notify();
                            }
                        }),
                    ),
                )
            }))
            .child(
                editor::button("dismiss-java-detection", "Done", true).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.runtime.detected = None;
                        cx.notify();
                    }),
                ),
            )
    }

    fn test_java(&mut self, cx: &mut Context<Self>) {
        let path = self.get("JavaPath", cx);
        let (minimum, maximum) =
            match memory_pair(&self.get("MinMemAlloc", cx), &self.get("MaxMemAlloc", cx)) {
                Ok(limits) => limits,
                Err(error) => {
                    self.notice = Some(error);
                    cx.notify();
                    return;
                }
            };
        if path.trim().is_empty() {
            self.notice = Some("Select a Java executable before testing.".into());
            cx.notify();
            return;
        }
        let args = self.get("JvmArgs", cx).replace(['\r', '\n'], " ");
        self.runtime_request(
            "settings.java.test",
            json!({
                "javaPath": path, "jvmArgs": args,
                "minMemory": minimum, "maxMemory": maximum,
            }),
            "Testing Java settings…",
            |_, data| {
                let details = ["vendor", "version", "architecture", "warnings"]
                    .iter()
                    .filter_map(|key| data[key].as_str())
                    .filter(|value| !value.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                Ok(Some(format!("Java test passed · {details}")))
            },
            cx,
        );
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
                    .child(
                        editor::button("manage-java-refresh", "Refresh Installations", ready)
                            .on_click(cx.listener(|this, _, _, cx| this.reload_managed_java(cx))),
                    )
                    .child(java_catalog::action_button(
                        "manage-java-download",
                        "Download…",
                        ready && self.runtime.catalog.is_none(),
                        CatalogAction::Open,
                        Self::catalog_action,
                        cx,
                    )),
            )
            .when_some(self.runtime.managed.as_deref(), |panel, installed| {
                panel
                    .when(installed.is_empty(), |panel| {
                        panel.child(runtime_notice("No managed Java versions are installed."))
                    })
                    .children(installed.iter().cloned().enumerate().map(|(index, java)| {
                        shell::setting_row()
                            .child(java_installation_label(&java))
                            .child(
                                editor::button(
                                    ("remove-managed-java", index),
                                    "Remove…",
                                    ready && java.removable,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.confirm_remove_java(&java, window, cx)
                                    },
                                )),
                            )
                    }))
            })
            .when_some(self.runtime.java_install.as_ref(), |panel, operation| {
                panel.child(operation.render(Self::catalog_action, cx))
            })
            .when_some(self.runtime.catalog.as_ref(), |panel, catalog| {
                panel.child(catalog.render(ready, Self::catalog_action, cx))
            })
    }

    fn catalog_action(&mut self, action: CatalogAction, cx: &mut Context<Self>) {
        if matches!(action, CatalogAction::Abort) {
            self.abort_managed_download(cx);
            return;
        }
        if !self.runtime_ready() {
            return;
        }
        if matches!(action, CatalogAction::Open) && self.runtime.catalog.is_none() {
            self.runtime.catalog = Some(Catalog::default());
            self.load_download_catalog(None, None, false, cx);
            return;
        }
        let Some(catalog) = self.runtime.catalog.as_mut() else {
            return;
        };
        let (provider, major) = (catalog.provider(), catalog.major);
        match action {
            CatalogAction::Open | CatalogAction::Abort => {}
            CatalogAction::Provider(provider) => {
                self.load_download_catalog(Some(provider), None, false, cx)
            }
            CatalogAction::Major(major) => {
                self.load_download_catalog(provider, Some(major), false, cx)
            }
            CatalogAction::Refresh => self.load_download_catalog(provider, major, true, cx),
            CatalogAction::Recommended => {
                catalog.toggle_recommended();
                cx.notify();
            }
            CatalogAction::Install(id) => {
                if let (Some(provider), Some(major)) = (provider, major) {
                    self.install_managed_java(provider, major, &id, cx);
                }
            }
            CatalogAction::Close => {
                self.runtime.catalog = None;
                cx.notify();
            }
        }
    }

    pub(super) fn reload_managed_java(&mut self, cx: &mut Context<Self>) {
        if self.java_downloader {
            self.runtime_request(
                "settings.java.installed",
                json!({}),
                "Looking for managed Java installations…",
                |this, data| {
                    this.runtime.managed = Some(decode::<JavaInstallations>(data)?.installations);
                    Ok(None)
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
                        "Removing Java…",
                        |this, data| {
                            this.runtime.managed =
                                Some(decode::<JavaInstallations>(data)?.installations);
                            Ok(Some("Java installation removed.".into()))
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
        let query = catalog.query(provider, major, refresh);
        self.runtime.catalog_generation = self.runtime.catalog_generation.wrapping_add(1);
        let generation = self.runtime.catalog_generation;
        self.runtime.busy = true;
        self.notice = None;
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
                if let Some(catalog) = this.runtime.catalog.as_mut() {
                    catalog.complete(result);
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
        self.notice = None;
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
                this.notice = match result.and_then(|data| {
                    if data["canceled"] == true {
                        if let Some(catalog) = this.runtime.catalog.as_mut() {
                            catalog.set_install_notice(Some("Java download canceled."));
                        }
                        return Ok(None);
                    }
                    this.runtime.managed = Some(decode::<JavaInstallations>(data)?.installations);
                    this.runtime.catalog = None;
                    this.java_runtimes = None;
                    Ok(Some("Java installation completed.".into()))
                }) {
                    Ok(notice) => notice,
                    Err(error) => Some(error),
                };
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
                        this.notice = Some(error);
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
        status: &'static str,
        complete: impl FnOnce(&mut Self, Value) -> Result<Option<String>, String> + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.runtime.busy {
            return;
        }
        self.runtime.busy = true;
        self.notice = Some(status.into());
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
                this.notice = match result.and_then(|data| complete(this, data)) {
                    Ok(notice) => notice,
                    Err(error) => Some(error),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn sheep_java_control(&self, cx: &Context<Self>) -> Div {
        let configured = self.get("JavaPath", cx);
        let active = self.java_runtimes.as_ref().map_or_else(
            || {
                if self.java_busy {
                    "Loading…"
                } else if configured.is_empty() {
                    "Automatic"
                } else {
                    &configured
                }
            },
            |runtimes| {
                if runtimes.selected.is_empty() {
                    "Automatic"
                } else {
                    &runtimes.selected
                }
            },
        );
        let available = self.runtime_ready() && !self.java_busy;
        let enabled = available && self.java_runtimes.is_some();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .py_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(translate(JAVA_EXECUTABLE)),
            )
            .child(
                div()
                    .text_color(color("controls.secondary"))
                    .child(active.to_owned()),
            )
            .when_some(std::env::var_os("SHEEP_JAVA_PATH"), |panel, path| {
                panel.child(div().text_color(color("controls.secondary")).child(format!(
                    "SHEEP_JAVA_PATH override · {}",
                    path.to_string_lossy()
                )))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        editor::button("sheep-java-choice", "Choose…", enabled).on_click(
                            cx.listener(|this, _, window, cx| this.choose_sheep_java(window, cx)),
                        ),
                    )
                    .child(
                        editor::button("sheep-java-browse", "Browse…", available).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.browse_java(PathTarget::Executable, cx)
                            }),
                        ),
                    )
                    .child(
                        editor::button("prism-java-detect", "Detect", available).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.detect_java(PathTarget::Executable, cx)
                            }),
                        ),
                    )
                    .child(
                        editor::button("sheep-java-reload", "Refresh", available)
                            .on_click(cx.listener(|this, _, _, cx| this.load_sheep_java(cx))),
                    ),
            )
            .child(self.detected_java_control(PathTarget::Executable, cx))
    }

    pub(super) fn load_sheep_java(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.java_busy {
            return;
        }
        self.java_busy = true;
        self.notice = Some("Looking for Java runtimes…".into());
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
                view.notice = match result {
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

    fn choose_sheep_java(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(runtimes) = self.java_runtimes.as_ref() else {
            return;
        };
        if self.java_busy {
            return;
        }
        let mut paths = vec![String::new()];
        paths.extend(
            runtimes
                .paths
                .iter()
                .filter(|path| !path.is_empty())
                .cloned(),
        );
        if !paths.contains(&runtimes.selected) {
            paths.push(runtimes.selected.clone());
        }
        let choices = paths
            .iter()
            .map(|path| {
                (
                    if path.is_empty() {
                        "Automatic"
                    } else {
                        path.as_str()
                    },
                    true,
                )
            })
            .collect::<Vec<_>>();
        let checked = paths.iter().position(|path| path == &runtimes.selected);
        let Some(choice) =
            macos::show_checked_context_menu(window, window.mouse_position(), &choices, checked)
        else {
            return;
        };
        cx.spawn(async move |view, cx| {
            if let Ok(index) = choice.recv().await
                && let Some(path) = paths.get(index)
            {
                let _ = view.update(cx, |view, cx| view.select_java(path.clone(), false, cx));
            }
        })
        .detach();
    }

    fn select_java(&mut self, path: String, preserve_automatic: bool, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.java_busy || self.runtime.busy {
            return;
        }
        self.java_busy = true;
        self.notice = Some("Saving Java preference…".into());
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend
                .request(
                    "java.select",
                    json!({ "path": path, "preserveAutomatic": preserve_automatic }),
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
                    Err(error) => view.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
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
