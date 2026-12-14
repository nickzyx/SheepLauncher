use std::{
    collections::BTreeMap,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use gpui::{
    AccessibleAction, AnyElement, Context, Div, Entity, PathPromptOptions, Role, Stateful, div,
    prelude::*,
};

use super::{
    Field, Group, PageSpec, Preferences, color, detail, editor, shell, translate, website,
};
use crate::workspace::input::TextInput;

const EDITOR: &str = "Text Editor";
const JPROFILER: &str = "JProfiler";
const VISUAL_VM: &str = "VisualVM";
const WORLD_TOOLS: &str = "World Tools";

pub(in crate::workspace::preferences) static TOOLS_PAGE: PageSpec = PageSpec {
    label: "Tools",
    icon: "external-tools",
    sections: &[
        Group {
            label: "Editors",
            fields: &[
                Field::Text("JsonEditor", EDITOR, ""),
                Field::Custom("Used to edit component JSON files."),
            ],
        },
        Group {
            label: "Profilers",
            fields: &[
                Field::Text("JProfilerPath", JPROFILER, ""),
                Field::Number("JProfilerPort", "JProfiler port", "42042"),
                Field::Text("JVisualVMPath", VISUAL_VM, ""),
            ],
        },
        Group {
            label: WORLD_TOOLS,
            fields: &[Field::Text("WorldTools", WORLD_TOOLS, "{}")],
        },
    ],
};

#[derive(Clone, Copy)]
enum ToolPath {
    Editor,
    JProfiler,
    VisualVM,
    WorldTool(usize),
}

impl ToolPath {
    fn setting(self) -> Option<&'static str> {
        match self {
            Self::Editor => Some("JsonEditor"),
            Self::JProfiler => Some("JProfilerPath"),
            Self::VisualVM => Some("JVisualVMPath"),
            Self::WorldTool(_) => None,
        }
    }

    fn prompt(self) -> &'static str {
        match self {
            Self::Editor => "Select the text editor executable",
            Self::JProfiler => "Select the JProfiler folder",
            Self::VisualVM => "Select the VisualVM executable",
            Self::WorldTool(_) => "Select the world tool executable",
        }
    }

    fn profiler(self) -> Option<&'static str> {
        match self {
            Self::JProfiler => Some("jprofiler"),
            _ => None,
        }
    }

    fn check_local(self, path: &Path) -> Result<(), &'static str> {
        if path.as_os_str().is_empty() {
            return Err("Enter a path first.");
        }
        match self {
            Self::VisualVM => {
                if executable(path)
                    && path
                        .file_name()
                        .and_then(|file| file.to_str())
                        .is_some_and(|name| name.contains("visualvm"))
                {
                    Ok(())
                } else {
                    Err("Choose the VisualVM executable.")
                }
            }
            Self::JProfiler => unreachable!(),
            Self::Editor | Self::WorldTool(_) => {
                if executable(path) {
                    Ok(())
                } else {
                    Err("The selected file must be executable.")
                }
            }
        }
    }
}

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

pub(super) fn resolve_editor(value: &str) -> Option<String> {
    let path = Path::new(value);
    if value.is_empty() || executable(path) || path.components().count() != 1 {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(path))
        .find(|path| executable(path))?
        .into_os_string()
        .into_string()
        .ok()
}

fn world_tool_command(path: &str) -> String {
    let program = if path
        .chars()
        .any(|character| character.is_whitespace() || matches!(character, '\'' | '"'))
    {
        format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        path.to_owned()
    };
    format!("{program} ${{WORLD_PATH}}")
}

struct WorldTool {
    id: usize,
    name: Entity<TextInput>,
    command: Entity<TextInput>,
    complete: bool,
}

#[derive(Default)]
pub(in crate::workspace::preferences) struct WorldTools {
    rows: Vec<WorldTool>,
    next_id: usize,
    problem: Option<&'static str>,
}

impl WorldTools {
    pub(in crate::workspace::preferences) fn error(&self) -> Option<&'static str> {
        self.problem
    }

    pub(in crate::workspace::preferences) fn new(
        value: &str,
        cx: &mut Context<Preferences>,
    ) -> Self {
        let mut tools = Self::default();
        if let Ok(entries) = serde_json::from_str::<BTreeMap<String, String>>(value) {
            for (name, command) in entries {
                tools.add(&name, &command, cx);
            }
        }
        tools
    }

    fn add(&mut self, name: &str, command: &str, cx: &mut Context<Preferences>) -> &WorldTool {
        let id = self.next_id;
        self.next_id += 1;
        let complete = !name.trim().is_empty() && !command.trim().is_empty();
        let name = world_tool_input(name, "Name", cx);
        let command = world_tool_input(command, "Command", cx);
        for field in [&name, &command] {
            cx.observe(field, |preferences, field, cx| {
                if !field.read(cx).is_composing() {
                    preferences.update_world_tools(cx);
                }
            })
            .detach();
        }
        self.rows.push(WorldTool {
            id,
            name,
            command,
            complete,
        });
        self.rows.last().unwrap()
    }

    fn entries(&self, cx: &Context<Preferences>) -> Result<BTreeMap<String, String>, &'static str> {
        let mut entries = BTreeMap::new();
        for row in &self.rows {
            let name = row.name.read(cx).value().trim();
            let command = row.command.read(cx).value().trim();
            if !row.complete && name.is_empty() && command.is_empty() {
                continue;
            }
            if name.is_empty() || command.is_empty() {
                return Err("Enter a name and command for each world tool.");
            }
            if entries
                .insert(name.to_owned(), command.to_owned())
                .is_some()
            {
                return Err("Each world tool needs a unique name.");
            }
        }
        Ok(entries)
    }
}

fn world_tool_input(
    value: &str,
    label: &'static str,
    cx: &mut Context<Preferences>,
) -> Entity<TextInput> {
    cx.new(|cx| {
        TextInput::new(value, label, cx)
            .inset()
            .accessible_label(label)
    })
}

pub(in crate::workspace::preferences) enum ProfilerCheck {
    Checking { _task: gpui::Task<()> },
    Valid,
    Error(String),
}

impl Preferences {
    pub(super) fn tools_control(
        &self,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if self.page.label != TOOLS_PAGE.label {
            return None;
        }
        let control = match label {
            EDITOR => self.tool_path_row(label, ToolPath::Editor, None, cx),
            JPROFILER => self.tool_path_row(
                label,
                ToolPath::JProfiler,
                Some((
                    "JProfiler Website",
                    "https://www.ej-technologies.com/products/jprofiler/overview.html",
                )),
                cx,
            ),
            VISUAL_VM => self.tool_path_row(
                label,
                ToolPath::VisualVM,
                Some(("VisualVM Website", "https://visualvm.github.io/")),
                cx,
            ),
            "Used to edit component JSON files." => detail(label),
            WORLD_TOOLS => self.world_tools_control(cx),
            _ => return None,
        };
        Some(control.into_any_element())
    }

    fn tool_path_row(
        &self,
        label: &'static str,
        tool: ToolPath,
        link: Option<(&'static str, &'static str)>,
        cx: &Context<Self>,
    ) -> Div {
        let key = tool.setting().unwrap();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                shell::setting_row().child(translate(label)).child(
                    div()
                        .w(gpui::relative(0.72))
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(self.inputs[key].clone()))
                        .when_some(tool.profiler(), |row, id| {
                            let enabled = self.sheep.is_some()
                                && !matches!(
                                    self.profiler_checks.get(key),
                                    Some(ProfilerCheck::Checking { .. })
                                );
                            row.child(profiler_button(
                                format!("{id}-browse"),
                                "Browse",
                                enabled,
                                move |this, cx| this.browse_tool(tool, cx),
                                cx,
                            ))
                            .child(profiler_button(
                                format!("{id}-check"),
                                "Check",
                                enabled,
                                move |this, cx| this.check_profiler(tool, id, None, cx),
                                cx,
                            ))
                        })
                        .when(tool.profiler().is_none(), |row| {
                            row.child(editor::button((key, 0u32), "Browse", true).on_click(
                                cx.listener(move |this, _, _, cx| this.browse_tool(tool, cx)),
                            ))
                            .when(link.is_some(), |row| {
                                row.child(editor::button((key, 1u32), "Check", true).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.notice = Some(
                                            match tool.check_local(Path::new(&this.get(key, cx))) {
                                                Ok(()) => {
                                                    format!("{} setup is valid.", translate(label))
                                                }
                                                Err(error) => translate(error).to_string(),
                                            },
                                        );
                                        cx.notify();
                                    }),
                                ))
                            })
                        }),
                ),
            )
            .when_some(tool.profiler(), |row, id| {
                row.when_some(self.profiler_checks.get(key), |row, check| {
                    let (suffix, message, role) = match check {
                        ProfilerCheck::Checking { .. } => {
                            ("checking", format!("Checking {label}…"), Role::Status)
                        }
                        ProfilerCheck::Valid => (
                            "valid",
                            format!("{} setup is valid.", translate(label)),
                            Role::Status,
                        ),
                        ProfilerCheck::Error(message) => ("error", message.clone(), Role::Alert),
                    };
                    let status = gpui::SharedString::from(format!("{id}-{suffix}"));
                    row.child(
                        div()
                            .id(status.clone())
                            .accessibility_id(status)
                            .role(role)
                            .aria_label(message.clone())
                            .a11y_synthetic_children(|tree| {
                                tree.parent_node().set_live(accesskit::Live::Polite)
                            })
                            .text_size(gpui::px(12.))
                            .text_color(color(if role == Role::Alert {
                                "window.danger"
                            } else {
                                "controls.secondary"
                            }))
                            .child(message),
                    )
                })
            })
            .when_some(link, |row, (label, url)| {
                row.child(div().flex().justify_end().child(website(label, url, cx)))
            })
    }

    fn check_profiler(
        &mut self,
        tool: ToolPath,
        id: &'static str,
        selected: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        let key = tool.setting().unwrap();
        let original = self.get(key, cx);
        let params = serde_json::json!({
            "profiler": id,
            "path": selected.as_ref().unwrap_or(&original),
            "browse": selected.is_some(),
        });
        let task = cx.spawn(async move |view, cx| {
            let result = backend
                .request("settings.profiler.check", params)
                .await
                .and_then(|value| {
                    value["path"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or("Invalid profiler check reply.".into())
                });
            let _ = view.update(cx, |this, cx| {
                this.profiler_checks.remove(key);
                if this.get(key, cx) == original {
                    let check = match result {
                        Ok(path) => {
                            if selected.is_some() {
                                this.set(key, &path, cx);
                            }
                            ProfilerCheck::Valid
                        }
                        Err(error) => ProfilerCheck::Error(error),
                    };
                    this.profiler_checks.insert(key, check);
                }
                cx.notify();
            });
        });
        self.profiler_checks
            .insert(key, ProfilerCheck::Checking { _task: task });
        cx.notify();
    }

    fn world_tools_control(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(detail("Launch custom tools from the instance Worlds menu. Use ${WORLD_PATH} in the command to pass the world path."))
            .children(self.world_tools.rows.iter().map(|row| {
                let id = row.id;
                shell::card_row(true)
                    .id(("world-tool", id))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(shell::setting_row().child(translate("Name")).child(
                        div().w(gpui::relative(0.72)).min_w_0().child(row.name.clone()),
                    ))
                    .child(shell::setting_row().child(translate("Command")).child(
                        div().w(gpui::relative(0.72)).min_w_0().child(row.command.clone()),
                    ))
                    .child(div().flex().justify_end().gap_2()
                        .child(editor::button("browse-world-tool", "Browse", true).on_click(cx.listener(
                            move |this, _, _, cx| this.browse_tool(ToolPath::WorldTool(id), cx),
                        )))
                        .child(editor::button("remove-world-tool", "Remove", true).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.world_tools.rows.retain(|row| row.id != id);
                                this.update_world_tools(cx);
                            },
                        ))),
                    )
            }))
            .when_some(self.world_tools.error(), |panel, problem| {
                panel.child(detail(problem).text_color(color("controls.link")))
            })
            .child(div().flex().justify_end().child(
                editor::button("add-world-tool", "Add", true).on_click(cx.listener(
                    |this, _, window, cx| {
                        let row = this.world_tools.add("", "", cx);
                        window.focus(&row.name.read(cx).focus_handle(), cx);
                        cx.notify();
                    },
                )),
            ))
    }

    fn browse_tool(&mut self, tool: ToolPath, cx: &mut Context<Self>) {
        let directories = matches!(tool, ToolPath::JProfiler);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some(translate(tool.prompt())),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt.await;
            let _ = view.update(cx, |this, cx| match result {
                Ok(Ok(Some(mut paths))) => {
                    if let Some(path) = paths.pop() {
                        this.use_tool_path(tool, path, cx);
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

    fn use_tool_path(&mut self, tool: ToolPath, path: PathBuf, cx: &mut Context<Self>) {
        let Some(value) = path.to_str() else {
            self.notice = Some("The selected path must be valid UTF-8.".into());
            cx.notify();
            return;
        };
        if let Some(id) = tool.profiler() {
            self.check_profiler(tool, id, Some(value.to_owned()), cx);
            return;
        }
        if let Err(error) = tool.check_local(&path) {
            self.notice = Some(translate(error).to_string());
            cx.notify();
            return;
        }
        if let ToolPath::WorldTool(id) = tool {
            let Some(row) = self.world_tools.rows.iter().find(|row| row.id == id) else {
                return;
            };
            if row.name.read(cx).value().trim().is_empty()
                && let Some(name) = path.file_stem().and_then(|name| name.to_str())
            {
                row.name
                    .update(cx, |field, cx| field.set_value(name.to_owned(), cx));
            }
            row.command.update(cx, |field, cx| {
                field.set_value(world_tool_command(value), cx)
            });
            self.notice = None;
            self.update_world_tools(cx);
        } else if let Some(key) = tool.setting() {
            self.set(key, value, cx);
        }
    }

    fn update_world_tools(&mut self, cx: &mut Context<Self>) {
        let entries = match self.world_tools.entries(cx) {
            Ok(entries) => entries,
            Err(problem) => {
                self.world_tools.problem = Some(problem);
                cx.notify();
                return;
            }
        };
        self.world_tools.problem = None;
        for row in &mut self.world_tools.rows {
            row.complete = !row.name.read(cx).value().trim().is_empty();
        }
        if serde_json::from_str::<BTreeMap<String, String>>(&self.values["WorldTools"])
            .is_ok_and(|current| current == entries)
        {
            cx.notify();
            return;
        }
        if let Ok(encoded) = serde_json::to_string(&entries) {
            self.update_value("WorldTools", &encoded, cx);
            self.pending_save = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(350))
                    .await;
                let _ = view.update(cx, |prefs, cx| prefs.autosave(cx));
            }));
        }
        cx.notify();
    }
}

fn profiler_button(
    id: String,
    label: &'static str,
    enabled: bool,
    action: impl Fn(&mut Preferences, &mut Context<Preferences>) + Clone + 'static,
    cx: &Context<Preferences>,
) -> Stateful<Div> {
    let id = gpui::SharedString::from(id);
    let control = editor::button(id.clone(), label, enabled).accessibility_id(id);
    if !enabled {
        return crate::workspace::view::disabled_control(control);
    }
    let click = action.clone();
    let view = cx.weak_entity();
    control
        .on_click(cx.listener(move |this, _, _, cx| click(this, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| action(this, cx));
        })
}
