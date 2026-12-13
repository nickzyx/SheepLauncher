use std::{collections::BTreeMap, path::Path, sync::Arc};

use gpui::{AnyElement, Context, Div, Entity, Window, div, prelude::*, px};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::macos;

use super::{
    Edits, Field, Group, PageSpec, Preferences, TextInput, color, editor, shell, translate,
};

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
                Field::Toggle(
                    "ShowGlobalGameTime",
                    "Show total time played across instances",
                    true,
                ),
                Field::Toggle(
                    "ShowGameTimeWithoutDays",
                    "Always show durations in hours",
                    false,
                ),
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

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JavaInstallation {
    id: String,
    #[serde(default)]
    removable: bool,
    path: String,
    version: String,
    major: u32,
    architecture: String,
    #[serde(rename = "is64Bit")]
    is_64_bit: bool,
}

#[derive(Deserialize)]
struct Installations {
    installations: Vec<JavaInstallation>,
}

#[derive(Clone, Deserialize)]
struct JavaDownload {
    id: String,
    name: String,
    version: String,
    #[serde(rename = "type")]
    package_type: String,
}

#[derive(Deserialize)]
struct Downloads {
    downloads: Vec<JavaDownload>,
}

const PROVIDERS: &[(&str, &str)] = &[
    ("net.minecraft.java", "Mojang"),
    ("net.adoptium.java", "Adoptium"),
    ("com.azul.java", "Azul Zulu"),
    ("com.ibm.java", "IBM Semeru Open"),
];

#[derive(Clone, Copy, Eq, PartialEq)]
enum PathTarget {
    Executable,
    Pinned(u32),
}

pub(super) struct RuntimePreferences {
    variable_name: Entity<TextInput>,
    variable_value: Entity<TextInput>,
    variable_editing: Option<String>,
    pinned_path: Entity<TextInput>,
    pinned_editing: Option<u32>,
    detected: Option<(PathTarget, Vec<JavaInstallation>)>,
    managed: Option<Vec<JavaInstallation>>,
    provider: Option<&'static str>,
    majors: Vec<u32>,
    download_major: Option<u32>,
    downloads: Vec<JavaDownload>,
    busy: bool,
}

impl RuntimePreferences {
    pub(super) fn new(cx: &mut Context<Preferences>) -> Self {
        Self {
            variable_name: super::input("", "Variable name", cx),
            variable_value: super::input("", "Variable value", cx),
            variable_editing: None,
            pinned_path: super::input("", "Pinned Java executable", cx),
            pinned_editing: None,
            detected: None,
            managed: None,
            provider: None,
            majors: Vec::new(),
            download_major: None,
            downloads: Vec::new(),
            busy: false,
        }
    }

    pub(super) fn reset_backend(&mut self) {
        self.busy = false;
        self.detected = None;
        self.managed = None;
        self.provider = None;
        self.majors.clear();
        self.download_major = None;
        self.downloads.clear();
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
            "PinnedJavaPaths" => {
                if parse_map(value)?.iter().any(|(major, path)| {
                    number(major, 1..=u32::MAX).is_none() || path.contains(['\0', '\r', '\n'])
                }) {
                    return Err("Enter a valid Java executable path for each major version.".into());
                }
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
                "The launcher remains visible when Minecraft runs in an embedded window.",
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
        shell::setting_row()
            .child(translate(label))
            .child(if enabled {
                control.on_click(cx.listener(move |this, _, _, cx| {
                    if on && key == "AutomaticJavaSwitch" {
                        this.update_value("AutomaticJavaDownload", "false", cx);
                        this.runtime.detected = None;
                        this.runtime.pinned_editing = None;
                    }
                    if on && matches!(key, "AutomaticJavaSwitch" | "AutomaticJavaDownload") {
                        this.update_value("AutomaticJavaUpdate", "false", cx);
                    }
                    this.set(key, if on { "false" } else { "true" }, cx);
                }))
            } else {
                control.opacity(0.4).tab_stop(false).cursor_default()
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
        let empty = self.get("Env", cx);
        let variables = match parse_map(&empty) {
            Ok(variables) => variables,
            Err(error) => return runtime_notice(error),
        };
        let editing = self.runtime.variable_editing.is_some();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .py_2()
            .when(variables.is_empty(), |panel| {
                panel.child(runtime_notice("No custom environment variables"))
            })
            .children(
                variables
                    .into_iter()
                    .enumerate()
                    .map(|(index, (name, value))| {
                        let edit_name = name.clone();
                        shell::setting_row()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(name.clone())
                                    .child(runtime_notice(value.clone())),
                            )
                            .child(
                                editor::button(("edit-environment", index), "Edit", true).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.runtime.variable_editing = Some(edit_name.clone());
                                        this.runtime.variable_name.update(cx, |input, cx| {
                                            input.set_value(edit_name.clone(), cx)
                                        });
                                        this.runtime.variable_value.update(cx, |input, cx| {
                                            input.set_value(value.clone(), cx)
                                        });
                                        window.focus(
                                            &this.runtime.variable_name.read(cx).focus_handle(),
                                            cx,
                                        );
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                editor::button(("remove-environment", index), "Remove", true)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Ok(mut values) = parse_map(&this.get("Env", cx)) {
                                            values.remove(&name);
                                            if this.runtime.variable_editing.as_ref() == Some(&name)
                                            {
                                                this.clear_variable_editor(cx);
                                            }
                                            this.set("Env", &map_text(&values), cx);
                                        }
                                    })),
                            )
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child("Name")
                            .child(self.runtime.variable_name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child("Value")
                            .child(self.runtime.variable_value.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        editor::button(
                            "save-environment-variable",
                            if editing {
                                "Save Changes"
                            } else {
                                "Add Variable"
                            },
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.save_variable(cx))),
                    )
                    .when(editing, |row| {
                        row.child(
                            editor::button("cancel-environment-edit", "Cancel", true).on_click(
                                cx.listener(|this, _, _, cx| this.clear_variable_editor(cx)),
                            ),
                        )
                    }),
            )
    }

    fn clear_variable_editor(&mut self, cx: &mut Context<Self>) {
        self.runtime.variable_editing = None;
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

    fn java_path_actions(&self, target: PathTarget, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .gap_2()
            .child(
                editor::button("browse-prism-java", "Browse…", !self.runtime.busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.browse_java(target, cx))),
            )
            .child(
                editor::button("detect-prism-java", "Detect", self.runtime_ready())
                    .on_click(cx.listener(move |this, _, _, cx| this.detect_java(target, cx))),
            )
    }

    fn pinned_java_control(&self, cx: &Context<Self>) -> Div {
        if !self.runtime_flag("AutomaticJavaSwitch", cx) {
            return runtime_notice(
                "Enable Java auto-detection to pin installations by major version.",
            );
        }
        let paths = match parse_map(&self.get("PinnedJavaPaths", cx)) {
            Ok(paths) => paths,
            Err(error) => return runtime_notice(error),
        };
        let mut majors = vec![8, 17, 21, 25];
        majors.extend(paths.keys().filter_map(|major| major.parse::<u32>().ok()));
        majors.sort_unstable();
        majors.dedup();
        div()
            .flex()
            .flex_col()
            .py_2()
            .gap_2()
            .children(majors.into_iter().map(|major| {
                let path = paths.get(&major.to_string()).cloned().unwrap_or_default();
                let edit_path = path.clone();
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
                            row.child(div().min_w_0().flex_1().child(runtime_notice(
                                if path.is_empty() {
                                    "Automatic".into()
                                } else {
                                    path
                                },
                            )))
                            .child(
                                editor::button("edit-pinned-java", "Edit", true).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.runtime.pinned_editing = Some(major);
                                        this.runtime.detected = None;
                                        this.runtime.pinned_path.update(cx, |input, cx| {
                                            input.set_value(edit_path.clone(), cx)
                                        });
                                        window.focus(
                                            &this.runtime.pinned_path.read(cx).focus_handle(),
                                            cx,
                                        );
                                        cx.notify();
                                    }),
                                ),
                            )
                        },
                    ))
                    .when(editing, |row| {
                        row.child(self.runtime.pinned_path.clone())
                            .child(
                                self.java_path_actions(target, cx)
                                    .child(
                                        editor::button("save-pinned-java", "Save", true).on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.save_pinned_java(major, cx)
                                            }),
                                        ),
                                    )
                                    .child(
                                        editor::button("cancel-pinned-java", "Cancel", true)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.runtime.pinned_editing = None;
                                                this.runtime.detected = None;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(self.detected_java_control(target, cx))
                    })
            }))
    }

    fn save_pinned_java(&mut self, major: u32, cx: &mut Context<Self>) {
        let Ok(mut paths) = parse_map(&self.get("PinnedJavaPaths", cx)) else {
            return;
        };
        let value = self.runtime.pinned_path.read(cx).value().trim().to_owned();
        let mut warning = None;
        if value.is_empty() {
            paths.remove(&major.to_string());
        } else {
            if !self.pinned_executable_exists(Path::new(&value)) {
                warning = Some(format!(
                    "Java {major} could not be found at {value}. Instances can use automatic detection."
                ));
            }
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
        self.set("PinnedJavaPaths", &encoded, cx);
        if warning.is_some() {
            self.notice = warning;
            cx.notify();
        }
    }

    fn pinned_executable_exists(&self, path: &Path) -> bool {
        if path.is_absolute() {
            return executable_path(path).is_ok();
        }
        if self
            .sheep
            .as_ref()
            .is_some_and(|backend| executable_path(&backend.data_directory().join(path)).is_ok())
        {
            return true;
        }
        path.components().count() == 1
            && std::env::var_os("PATH").is_some_and(|search| {
                std::env::split_paths(&search)
                    .any(|directory| executable_path(&directory.join(path)).is_ok())
            })
    }

    fn browse_java(&self, target: PathTarget, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose the Java executable".into()),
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
                let mut found: Installations = decode(data)?;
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
                    .child(
                        editor::button("manage-java-download", "Download…", ready).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.load_download_majors(PROVIDERS[0].0, cx)
                            }),
                        ),
                    ),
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
            .when(self.runtime.provider.is_some(), |panel| {
                panel.child(self.download_java_control(cx))
            })
    }

    fn download_java_control(&self, cx: &Context<Self>) -> Div {
        let ready = self.runtime_ready();
        let provider = self.runtime.provider.unwrap_or(PROVIDERS[0].0);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(PROVIDERS.iter().copied().map(|(id, name)| {
                        editor::button(id, name, ready && id != provider).on_click(
                            cx.listener(move |this, _, _, cx| this.load_download_majors(id, cx)),
                        )
                    })),
            )
            .when(ready && self.runtime.majors.is_empty(), |panel| {
                panel.child(runtime_notice(
                    "No Java versions are available from this provider.",
                ))
            })
            .child(div().flex().flex_wrap().gap_2().children(
                self.runtime.majors.iter().copied().map(|major| {
                    editor::button(
                        ("java-download-major", major as usize),
                        format!("Java {major}"),
                        ready && self.runtime.download_major != Some(major),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.load_java_downloads(provider, major, cx)
                    }))
                }),
            ))
            .when_some(self.runtime.download_major, |panel, major| {
                panel
                    .when(ready && self.runtime.downloads.is_empty(), |panel| {
                        panel.child(runtime_notice("No builds are available for this Mac."))
                    })
                    .children(self.runtime.downloads.iter().cloned().enumerate().map(
                        |(index, download)| {
                            shell::setting_row()
                                .child(div().min_w_0().flex_1().child(download.name.clone()).child(
                                    runtime_notice(format!(
                                        "{} · {}",
                                        download.version, download.package_type
                                    )),
                                ))
                                .child(
                                    editor::button(
                                        ("install-java-download", index),
                                        "Install",
                                        ready,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.install_managed_java(
                                                provider,
                                                major,
                                                &download.id,
                                                cx,
                                            )
                                        },
                                    )),
                                )
                        },
                    ))
            })
            .child(
                editor::button("dismiss-java-download", "Done", ready).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.runtime.provider = None;
                        cx.notify();
                    },
                )),
            )
    }

    pub(super) fn reload_managed_java(&mut self, cx: &mut Context<Self>) {
        if self.java_downloader {
            self.runtime_request(
                "settings.java.installed",
                json!({}),
                "Looking for managed Java installations…",
                |this, data| {
                    this.runtime.managed = Some(decode::<Installations>(data)?.installations);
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
                                Some(decode::<Installations>(data)?.installations);
                            Ok(Some("Java installation removed.".into()))
                        },
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    fn load_download_majors(&mut self, provider: &'static str, cx: &mut Context<Self>) {
        if !self.runtime_ready() {
            return;
        }
        self.runtime.provider = Some(provider);
        self.runtime.majors.clear();
        self.runtime.download_major = None;
        self.runtime.downloads.clear();
        self.runtime_request(
            "settings.java.downloads",
            json!({"provider": provider}),
            "Loading Java versions…",
            |this, data| {
                let mut majors: Vec<u32> = decode(data["majors"].clone())?;
                majors.sort_unstable();
                majors.dedup();
                this.runtime.majors = majors;
                Ok(None)
            },
            cx,
        );
    }

    fn load_java_downloads(&mut self, provider: &'static str, major: u32, cx: &mut Context<Self>) {
        if !self.runtime_ready() {
            return;
        }
        self.runtime.download_major = Some(major);
        self.runtime.downloads.clear();
        self.runtime_request(
            "settings.java.downloads",
            json!({"provider": provider, "major": major}),
            "Loading Java downloads…",
            |this, data| {
                this.runtime.downloads = decode::<Downloads>(data)?.downloads;
                Ok(None)
            },
            cx,
        );
    }

    fn install_managed_java(
        &mut self,
        provider: &'static str,
        major: u32,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        self.runtime_request(
            "settings.java.download",
            json!({"provider": provider, "major": major, "id": id}),
            "Downloading and installing Java…",
            |this, data| {
                this.runtime.managed = Some(decode::<Installations>(data)?.installations);
                this.runtime.provider = None;
                this.java_runtimes = None;
                Ok(Some("Java installation completed.".into()))
            },
            cx,
        );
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
                    Ok(runtimes) => {
                        view.java_runtimes = Some(runtimes);
                        None
                    }
                    Err(error) => Some(error),
                };
                cx.notify();
            });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_limits_require_whole_values_and_order() {
        assert_eq!(memory_pair(" 512 ", "1048576"), Ok((512, 1_048_576)));
        assert_eq!(memory_pair("8", "8"), Ok((8, 8)));
        for (minimum, maximum) in [
            ("7", "512"),
            ("9", "8"),
            ("8", "1048577"),
            ("1.5", "32"),
            ("", "32"),
        ] {
            assert!(memory_pair(minimum, maximum).is_err());
        }
    }

    #[test]
    fn runtime_validation_keeps_empty_values_and_rejects_invalid_names() {
        let values = Edits::new();
        assert!(
            validate(
                &Edits::from([("Env", r#"{"JAVA_TOOL_OPTIONS":""}"#.into())]),
                &values
            )
            .is_ok()
        );
        assert!(
            validate(
                &Edits::from([("Env", r#"{"INVALID=NAME":"value"}"#.into())]),
                &values
            )
            .is_err()
        );
        assert!(
            validate(
                &Edits::from([("PinnedJavaPaths", r#"{"21":"/path to/java"}"#.into())]),
                &values
            )
            .is_ok()
        );
        assert!(
            validate(
                &Edits::from([("PinnedJavaPaths", r#"{"not a major":"java"}"#.into())]),
                &values
            )
            .is_err()
        );
        assert!(
            validate(
                &Edits::from([("MinecraftWinWidth", "65537".into())]),
                &values
            )
            .is_err()
        );
    }
}
