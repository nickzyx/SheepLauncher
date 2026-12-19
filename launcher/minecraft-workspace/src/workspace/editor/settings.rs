use super::navigation::muted;
use super::shell::{card_row, setting_row};
use super::*;
use crate::workspace::{preferences::shell as preferences_shell, scrollbar::Axis};
use gpui::{AccessibleAction, AnyElement, Toggled, relative};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

mod java_detection;
use java_detection::JavaDetection;
mod java_download;

type Key = &'static str;
type Object = Map<String, Value>;

fn setting_input_id(key: Key) -> Option<Key> {
    match key {
        "MinMemAlloc" => Some("instance-memory-minimum"),
        "MaxMemAlloc" => Some("instance-memory-maximum"),
        "MinecraftWinWidth" => Some("instance-window-width"),
        "MinecraftWinHeight" => Some("instance-window-height"),
        "JavaPath" => Some("instance-java-executable"),
        "JoinServerOnLaunchAddress" => Some("instance-quick-play-server-address"),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::workspace) enum Tab {
    #[default]
    Minecraft,
    Java,
}
use Tab::*;

impl Tab {
    pub(super) fn title(self) -> &'static str {
        match self {
            Minecraft => "Minecraft",
            Java => "Java",
        }
    }

    pub(super) fn matches(self, query: &str) -> bool {
        matches_label(self.title(), query)
            || GROUPS
                .iter()
                .any(|group| group.tab == self && group.matches(query))
    }
}

fn matches_label(label: &str, query: &str) -> bool {
    label.to_lowercase().contains(query) || translate(label).to_lowercase().contains(query)
}

struct Group {
    tab: Tab,
    key: Key,
    name: Key,
    hint: Key,
    fields: &'static [(Key, Key)],
}

impl Group {
    fn toggle_label(&self) -> Key {
        match self.key {
            "UseAccountForInstance" => "Use launcher account",
            "JoinServerOnLaunch" => "Enable Quick Play",
            "UseLatestMinecraftVersion" => "Update Minecraft on launch",
            "GlobalDataPacksEnabled" => "Enable global data packs",
            _ => "Override launcher settings",
        }
    }

    fn matches(&self, query: &str) -> bool {
        if matches!(query, "launch" | "advanced") {
            return matches!(
                (query, self.key),
                ("launch", "OverrideCommands") | ("advanced", "OverrideNativeWorkarounds")
            );
        }
        let aliases = match self.key {
            "OverrideJavaLocation" => "detect browse test java java test java runtime",
            "OverrideMemory" => "ram mib low memory warning java memory",
            "OverrideJavaArgs" => "jvm arguments additional arguments",
            "OverrideGameTime" => "play time",
            "JoinServerOnLaunch" => "destination multiplayer singleplayer",
            "UseLatestMinecraftVersion" => "releases include snapshots",
            "OverrideConsole" => "logging",
            "OverrideCommands" => "before loading before launch after exit command variables",
            "GlobalDataPacksEnabled" => "datapacks",
            _ => "",
        };
        aliases.contains(query)
            || matches_label(self.name, query)
            || matches_label(self.toggle_label(), query)
            || self
                .fields
                .iter()
                .any(|&(_, label)| matches_label(label, query))
    }
}

const GROUPS: &[Group] = &[
    Group {
        tab: Minecraft,
        key: "OverrideWindow",
        name: "Game Window",
        hint: "Window dimensions apply when launching into a single, unsplit tab and fit the available screen.",
        fields: &[
            ("LaunchMaximized", "Start Minecraft maximized"),
            ("MinecraftWinWidth", "Window width (pixels)"),
            ("MinecraftWinHeight", "Window height (pixels)"),
            ("CloseAfterLaunch", "Hide the launcher when the game opens"),
            (
                "QuitAfterGameStop",
                "Quit the launcher when the game closes",
            ),
        ],
    },
    Group {
        tab: Minecraft,
        key: "UseAccountForInstance",
        name: "Minecraft Account",
        hint: "",
        fields: &[("InstanceAccountId", "Account for this instance")],
    },
    Group {
        tab: Minecraft,
        key: "OverrideConsole",
        name: "Console Window",
        hint: "",
        fields: &[
            ("ShowConsole", "Show the console when the game launches"),
            (
                "ShowConsoleOnError",
                "Show the console when the game crashes",
            ),
            ("AutoCloseConsole", "Hide the console when the game quits"),
            ("LogPrePostOutput", "Log command output in the console"),
        ],
    },
    Group {
        tab: Minecraft,
        key: "OverrideGameTime",
        name: "Game Time",
        hint: "",
        fields: &[
            ("ShowGameTime", "Show time spent playing instances"),
            ("RecordGameTime", "Record time spent playing instances"),
            ("CountGameTime", "Include in total play time"),
        ],
    },
    Group {
        tab: Minecraft,
        key: "JoinServerOnLaunch",
        name: "Quick Play",
        hint: "Open a world or connect to a server when the game starts.",
        fields: &[
            ("JoinServerOnLaunchAddress", "Server address"),
            ("JoinWorldOnLaunch", "World folder"),
        ],
    },
    Group {
        tab: Minecraft,
        key: "UseLatestMinecraftVersion",
        name: "Minecraft Updates",
        hint: "Updates can make existing worlds and mods incompatible.",
        fields: &[("UseLatestMinecraftVersionType", "Channel")],
    },
    Group {
        tab: Minecraft,
        key: "OverrideModDownloadLoaders",
        name: "Mod Download Filters",
        hint: "Choose which loaders to include when filtering mods.",
        fields: &[("ModDownloadLoaders", "Loaders")],
    },
    Group {
        tab: Minecraft,
        key: "GlobalDataPacksEnabled",
        name: "Global Data Packs",
        hint: "Use a folder inside this instance’s game directory. Leave empty for datapacks.",
        fields: &[("GlobalDataPacksPath", "Data pack directory")],
    },
    Group {
        tab: Minecraft,
        key: "OverrideLegacySettings",
        name: "Legacy Versions",
        hint: "",
        fields: &[("OnlineFixes", "Enable online fixes (experimental)")],
    },
    Group {
        tab: Minecraft,
        key: "OverrideNativeWorkarounds",
        name: "Native Libraries",
        hint: "Leave the path empty to use the system library.",
        fields: &[
            ("UseNativeGLFW", "Use system GLFW"),
            ("CustomGLFWPath", "GLFW path"),
            ("UseNativeOpenAL", "Use system OpenAL"),
            ("CustomOpenALPath", "OpenAL path"),
            ("UseNativeSDL", "Use system SDL"),
            ("CustomSDLPath", "SDL path"),
        ],
    },
    Group {
        tab: Minecraft,
        key: "OverridePerformance",
        name: "Performance",
        hint: "",
        fields: &[
            ("EnableFeralGamemode", "Feral GameMode"),
            ("EnableMangoHud", "MangoHud"),
            ("UseDiscreteGpu", "Use discrete GPU"),
            ("UseZink", "Use Zink"),
        ],
    },
    Group {
        tab: Minecraft,
        key: "OverrideCommands",
        name: "Custom Commands",
        hint: "Only use commands you trust. They run with your permissions.",
        fields: &[
            ("PreLoadCommand", "Pre-load command"),
            ("PreLaunchCommand", "Pre-launch command"),
            ("WrapperCommand", "Wrapper command"),
            ("PostExitCommand", "Post-exit command"),
        ],
    },
    Group {
        tab: Minecraft,
        key: "OverrideEnv",
        name: "Environment Variables",
        hint: "These values are stored in the instance configuration.",
        fields: &[("Env", "Variables")],
    },
    Group {
        tab: Java,
        key: "OverrideJavaLocation",
        name: "Java Installation",
        hint: "Choose a Java executable for this instance.",
        fields: &[
            ("JavaPath", "Java executable"),
            ("IgnoreJavaCompatibility", "Skip Java compatibility checks"),
        ],
    },
    Group {
        tab: Java,
        key: "OverrideMemory",
        name: "Memory",
        hint: "Allocate memory for this instance in MiB.",
        fields: &[
            ("MinMemAlloc", "Minimum memory usage (MiB)"),
            ("MaxMemAlloc", "Maximum memory usage (MiB)"),
            ("LowMemWarning", "Warn when there is not enough free memory"),
        ],
    },
    Group {
        tab: Java,
        key: "OverrideJavaArgs",
        name: "Java Arguments",
        hint: "Memory limits are configured separately above.",
        fields: &[("JvmArgs", "JVM arguments")],
    },
];

fn command_variables() -> Stateful<Div> {
    let title = translate("Command variables");
    let variables = [
        ("instance-command-var-name", "$INST_NAME", "Instance name"),
        (
            "instance-command-var-id",
            "$INST_ID",
            "Instance ID (its folder name)",
        ),
        (
            "instance-command-var-dir",
            "$INST_DIR",
            "Absolute path to the instance folder",
        ),
        (
            "instance-command-var-mc-dir",
            "$INST_MC_DIR",
            "Absolute path to the Minecraft game folder",
        ),
        (
            "instance-command-var-java",
            "$INST_JAVA",
            "Java executable used for launch",
        ),
        (
            "instance-command-var-java-args",
            "$INST_JAVA_ARGS",
            "Space-separated Java arguments. Arguments that contain spaces may split incorrectly.",
        ),
    ];
    div()
        .id("instance-command-variables")
        .accessibility_id("instance-command-variables")
        .role(Role::Group)
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .gap_1()
        .child(title)
        .children(variables.into_iter().map(|(id, variable, description)| {
            let label = SharedString::from(format!("{variable} — {}", translate(description)));
            muted(label.clone())
                .id(id)
                .accessibility_id(id)
                .role(Role::Label)
                .aria_label(label)
        }))
}

#[derive(Deserialize)]
struct Loader {
    id: String,
    label: String,
}

#[derive(Deserialize)]
struct SavedProfile {
    id: String,
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    values: Object,
    defaults: Object,
    mod_loaders: Vec<Loader>,
    #[serde(default)]
    accounts: Vec<SavedProfile>,
    #[serde(default, rename = "systemMemoryMiB")]
    system_memory_mib: u64,
    capabilities: Value,
}

fn input(
    label: Key,
    text: &str,
    placeholder: &str,
    id: Option<Key>,
    cx: &mut Context<Editor>,
) -> Entity<TextInput> {
    let input = cx.new(|cx| {
        let input = TextInput::new(text, placeholder, cx)
            .inset()
            .accessible_label(label);
        if let Some(id) = id {
            let input = input.accessible_id(id).accessible_label(translate(label));
            if id == "instance-env-value" {
                input.hide_accessible_value()
            } else {
                input
            }
        } else {
            input
        }
    });
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

#[derive(Default)]
pub(super) struct Settings {
    data: Snapshot,
    draft: Object,
    inputs: HashMap<Key, Entity<TextInput>>,
    env: Vec<(Entity<TextInput>, Entity<TextInput>)>,
    env_editing: Option<usize>,
    world: bool,
    java_detection: JavaDetection,
    java_download: java_download::InstanceJavaDownload,
    destinations: Vec<(String, String)>,
    destination_scroll: ScrollHandle,
    loading_destinations: Option<Task<()>>,
    destination_status: Option<String>,
    loading: bool,
    pub(super) saving: bool,
    testing: bool,
    notice: Option<String>,
    error: bool,
    scroll: SectionScroll,
    pending_reveal: Option<(Tab, String)>,
    open_choice: Option<usize>,
}

impl Settings {
    pub(super) fn new(_: &mut Context<Editor>) -> Self {
        Self::default()
    }

    fn install(&mut self, data: Snapshot, cx: &mut Context<Editor>) {
        self.open_choice = None;
        self.draft = data.values.clone();
        self.world = data.capabilities["quickPlaySingleplayer"] == true
            && data.values["JoinServerOnLaunchAddress"].as_str() == Some("")
            && data.values["JoinWorldOnLaunch"]
                .as_str()
                .is_some_and(|world| !world.is_empty());
        self.inputs.clear();
        self.close_destinations();
        for g in GROUPS {
            for &(key, label) in g.fields {
                if let Some(value) = self.draft.get(key)
                    && (value.is_number() || value.is_string())
                    && !matches!(
                        key,
                        "UseLatestMinecraftVersionType" | "InstanceAccountId" | "JoinWorldOnLaunch"
                    )
                {
                    let text = value
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.to_string());
                    self.inputs
                        .insert(key, input(label, &text, "", setting_input_id(key), cx));
                }
            }
        }
        self.env.clear();
        self.env_editing = None;
        if let Some(env) = self.draft.get("Env").and_then(Value::as_object) {
            for (key, value) in env {
                self.env.push((
                    input("Name", key, "Name", Some("instance-env-name"), cx),
                    input(
                        "Value",
                        value.as_str().unwrap_or(""),
                        "Value",
                        Some("instance-env-value"),
                        cx,
                    ),
                ));
            }
        }
        self.data = data;
        self.java_detection = JavaDetection::default();
        self.java_download = java_download::InstanceJavaDownload::default();
        if let Some((tab, query)) = self.pending_reveal.take() {
            self.reveal(tab, &query);
        }
    }

    fn world_supported(&self) -> bool {
        self.data.capabilities["quickPlaySingleplayer"] == true
    }

    fn close_destinations(&mut self) {
        self.destinations.clear();
        self.destination_scroll = ScrollHandle::new();
        self.loading_destinations = None;
        self.destination_status = None;
    }

    fn visible_groups(&self, tab: Tab) -> impl Iterator<Item = &'static Group> {
        GROUPS.iter().filter(move |g| {
            g.tab == tab
                && (g.key != "OverridePerformance" || self.data.capabilities["performance"] == true)
                && (g.key != "UseAccountForInstance"
                    || self.data.capabilities["accountSelection"] == true)
        })
    }

    fn reveal(&mut self, tab: Tab, query: &str) {
        let section = self
            .visible_groups(tab)
            .position(|group| group.matches(query));
        if let Some(index) = section {
            self.scroll.jump_to(index);
        }
    }

    fn enabled(&self, key: Key) -> bool {
        self.draft.get(key).and_then(Value::as_bool) == Some(true)
    }

    fn value(&self, key: Key, label: Key, cx: &Context<Editor>) -> Result<Value, String> {
        if key == "Env" {
            let mut map = Object::new();
            for (name, value) in &self.env {
                let k = name.read(cx).value().trim();
                let v = value.read(cx).value();
                if k.is_empty() && v.is_empty() {
                    continue;
                }
                if k.is_empty() || k.contains('=') || map.insert(k.into(), json!(v)).is_some() {
                    return Err("Each environment variable needs a unique name without '='.".into());
                }
            }
            return Ok(Value::Object(map));
        }
        if (key == "JoinWorldOnLaunch" && !self.world)
            || (key == "JoinServerOnLaunchAddress" && self.world)
        {
            return Ok(json!(""));
        }
        if let Some(field) = self.inputs.get(key) {
            let text = field.read(cx).value();
            if self.data.values[key].is_number() {
                return text
                    .trim()
                    .parse::<u32>()
                    .map(|n| json!(n))
                    .map_err(|_| format!("{label} must be a whole number."));
            }
            return Ok(json!(text));
        }
        Ok(self.draft[key].clone())
    }

    fn changes(&self, tab: Option<Tab>, cx: &Context<Editor>) -> Result<Object, String> {
        let mut delta = Object::new();
        for g in GROUPS.iter().filter(|g| tab.is_none_or(|tab| g.tab == tab)) {
            let Some(flag) = self.draft.get(g.key) else {
                continue;
            };
            let toggled = flag != &self.data.values[g.key];
            if toggled {
                delta.insert(g.key.into(), flag.clone());
            }
            if !self.enabled(g.key) {
                continue;
            }
            for &(key, label) in g.fields {
                if !self.data.values.contains_key(key)
                    || (key == "JoinWorldOnLaunch" && !self.world_supported())
                {
                    continue;
                }
                let value = self.value(key, label, cx)?;
                if toggled || value != self.data.values[key] {
                    delta.insert(key.into(), value);
                }
            }
        }
        Ok(delta)
    }

    pub(super) fn dirty(&self, cx: &Context<Editor>) -> bool {
        !self
            .changes(None, cx)
            .is_ok_and(|changes| changes.is_empty())
    }

    pub(super) fn tab_dirty(&self, tab: Tab, cx: &Context<Editor>) -> bool {
        !self
            .changes(Some(tab), cx)
            .is_ok_and(|changes| changes.is_empty())
    }

    fn message(&mut self, msg: impl Into<String>, error: bool) {
        self.notice = Some(msg.into());
        self.error = error;
    }

    fn memory_notice(&self, cx: &Context<Editor>) -> Option<impl IntoElement> {
        let read = |key| {
            self.inputs
                .get(key)?
                .read(cx)
                .value()
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|value| (8..=1_048_576).contains(value))
        };
        let maximum = read("MaxMemAlloc")?;
        let total = self.data.system_memory_mib;
        let (id, label, tone) = if total > 0 && maximum >= total {
            (
                "instance-memory-at-capacity",
                "Maximum memory allocation meets or exceeds your system memory capacity.",
                "window.danger",
            )
        } else if total > 0 && maximum * 10 > total.saturating_mul(9) {
            (
                "instance-memory-near-capacity",
                "Maximum memory allocation is close to your system memory capacity.",
                "window.warning",
            )
        } else if maximum < read("MinMemAlloc")? {
            (
                "instance-memory-reversed",
                "Maximum memory is below minimum memory.",
                "window.warning",
            )
        } else {
            return None;
        };
        let label = translate(label);
        Some(
            div()
                .id(id)
                .accessibility_id(id)
                .role(Role::Status)
                .aria_label(label.clone())
                .a11y_synthetic_children(|tree| {
                    tree.parent_node().set_live(accesskit::Live::Polite)
                })
                .py_1()
                .text_size(px(12.))
                .text_color(color(tone))
                .child(label),
        )
    }
}

impl Editor {
    pub(super) fn reset_settings_scroll(&mut self) {
        self.settings.open_choice = None;
        self.settings.scroll = SectionScroll::default();
        self.settings.pending_reveal = None;
    }

    pub(super) fn reveal_setting(&mut self, tab: Tab, query: &str) {
        self.reset_settings_scroll();
        if matches_label(tab.title(), query) {
            return;
        }
        if self.settings.loading || self.settings.data.values.is_empty() {
            self.settings.pending_reveal = Some((tab, query.to_owned()));
        }
        if !self.settings.data.values.is_empty() {
            self.settings.reveal(tab, query);
        }
    }

    pub(super) fn load_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings.loading
            || self.settings.saving
            || self.settings.java_download.installing()
            || self.settings.dirty(cx)
        {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.settings.loading = true;
        self.settings.notice = None;
        let id = self.instance.id.clone();
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("instances.settings", json!({"instanceId":id}))
                .await
                .and_then(|v| serde_json::from_value::<Snapshot>(v).map_err(|e| e.to_string()));
            let _ = view.update(cx, |e, cx| {
                e.settings.loading = false;
                if e.backend.as_ref().is_some_and(|b| Arc::ptr_eq(b, &backend)) {
                    match result {
                        Ok(data) => e.settings.install(data, cx),
                        Err(error) => e.settings.message(error, true),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_settings(&mut self, test: bool, cx: &mut Context<Self>) {
        if self.settings_locked() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let changes = match self.settings.changes(None, cx) {
            Ok(changes) => changes,
            Err(error) => {
                self.settings.message(error, true);
                cx.notify();
                return;
            }
        };
        if !test && changes.is_empty() {
            return;
        }
        if changes.contains_key("JoinServerOnLaunch")
            || changes.contains_key("JoinWorldOnLaunch")
            || changes.contains_key("JoinServerOnLaunchAddress")
        {
            let missing_target = if self.settings.world {
                self.settings.draft["JoinWorldOnLaunch"]
                    .as_str()
                    .is_none_or(str::is_empty)
            } else {
                self.settings.inputs["JoinServerOnLaunchAddress"]
                    .read(cx)
                    .value()
                    .trim()
                    .is_empty()
            };
            if self.settings.enabled("JoinServerOnLaunch") && missing_target {
                self.settings.message(
                    "Choose a saved world or enter a server address for Quick Play.",
                    true,
                );
                cx.notify();
                return;
            }
        }
        let id = self.instance.id.clone();
        self.settings.saving = !test;
        self.settings.testing = test;
        self.settings.notice = None;
        let method = if test {
            "java.test"
        } else {
            "instances.settings.update"
        };
        cx.spawn(async move |view, cx| {
            let result = backend
                .request(method, json!({"instanceId":id,"changes":changes}))
                .await;
            let _ = view.update(cx, |e, cx| {
                e.settings.saving = false;
                e.settings.testing = false;
                match result {
                    Ok(data) if test => {
                        let text = ["vendor", "version", "architecture", "warnings"]
                            .iter()
                            .filter_map(|k| data[*k].as_str())
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        e.settings
                            .message(format!("Java test passed · {text}"), false);
                    }
                    Ok(data) => match serde_json::from_value::<Snapshot>(data) {
                        Ok(data) => {
                            e.settings.install(data, cx);
                            e.settings.message("Instance settings saved.", false);
                            e.rediscover(cx);
                        }
                        Err(error) => e.settings.message(error.to_string(), true),
                    },
                    Err(error) => e.settings.message(error, true),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pick_setting_path(&self, key: Key, cx: &mut Context<Self>) {
        let folder = key == "GlobalDataPacksPath";
        let request = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |e, cx| {
            let result = request.await;
            let _ = e.update(cx, |e, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first()
                            && let Some(input) = e.settings.inputs.get(key)
                        {
                            let path=if folder {
                                match path.strip_prefix(&e.instance.game_root) {
                                    Ok(relative) if relative.components().next().is_some()=>relative,
                                    _=>{
                                        e.settings.message("Choose a folder inside this instance’s game directory.",true);
                                        cx.notify();
                                        return;
                                    }
                                }
                            }else{path.as_path()};
                            input.update(cx, |i, cx| i.set_value(path.display().to_string(), cx));
                        }
                    }
                    Ok(Err(error)) => e.settings.message(error.to_string(), true),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_destination(&mut self, cx: &mut Context<Self>) {
        if self.settings_locked() || self.settings.loading_destinations.is_some() {
            return;
        }
        if !self.settings.destinations.is_empty() {
            self.settings.close_destinations();
            cx.notify();
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let world = self.settings.world;
        let id = self.instance.id.clone();
        let section = if world { "worlds" } else { "servers" };
        self.settings.destination_status = None;
        self.settings.loading_destinations = Some(cx.spawn(async move |view, cx| {
            let result = backend
                .request(
                    "instances.content",
                    json!({"instanceId":id,"section":section}),
                )
                .await;
            let _ = view.update(cx, |editor, cx| {
                let settings = &mut editor.settings;
                settings.loading_destinations = None;
                match result {
                    Ok(data) => {
                        settings.destinations = data["items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|entry| {
                                let name = entry["name"].as_str()?;
                                let value = entry[if world { "id" } else { "address" }].as_str()?;
                                Some((name.into(), value.into()))
                            })
                            .collect();
                        if settings.destinations.is_empty() {
                            settings.destination_status = Some(
                                translate(if world {
                                    "No saved worlds in this instance."
                                } else {
                                    "No saved servers in this instance."
                                })
                                .to_string(),
                            );
                        }
                    }
                    Err(error) => settings.destination_status = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn choose_destination(&mut self, key: Key, value: &str, cx: &mut Context<Self>) {
        if self.settings_locked()
            || !self.settings.enabled("JoinServerOnLaunch")
            || self.settings.world != (key == "JoinWorldOnLaunch")
        {
            return;
        }
        if key == "JoinWorldOnLaunch" {
            self.settings.draft.insert(key.into(), json!(value));
        } else {
            self.settings.inputs[key].update(cx, |input, cx| input.set_value(value.to_owned(), cx));
        }
        self.settings.close_destinations();
        self.settings.notice = None;
        cx.notify();
    }

    fn quick_play_picker(&self, key: Key, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let world = key == "JoinWorldOnLaunch";
        let loading = s.loading_destinations.is_some();
        let enabled = !self.settings_locked() && !loading;
        let id = if world {
            "instance-quick-play-choose-world"
        } else {
            "instance-quick-play-choose-server"
        };
        let label = if world {
            "Choose World"
        } else {
            "Choose Server"
        };
        let editor = cx.weak_entity();
        let selected = if world {
            s.draft[key].as_str().unwrap_or("")
        } else {
            s.inputs[key].read(cx).value()
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(relative(0.60))
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(if world {
                        div()
                            .id("instance-quick-play-selected-world")
                            .accessibility_id("instance-quick-play-selected-world")
                            .role(Role::Label)
                            .aria_label(translate("World folder"))
                            .aria_value(selected.to_owned())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(if selected.is_empty() {
                                translate("No world selected")
                            } else {
                                SharedString::from(selected.to_owned())
                            })
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.settings_text_input(
                                key,
                                "Server address",
                                &s.inputs[key],
                                cx,
                            ))
                            .into_any_element()
                    })
                    .child(
                        button(id, label, enabled)
                            .accessibility_id(id)
                            .aria_expanded(!s.destinations.is_empty())
                            .when(!enabled, crate::workspace::view::disabled_control)
                            .when(enabled, |button| {
                                button
                                    .on_click(cx.listener(|e, _, _, cx| e.pick_destination(cx)))
                                    .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                                        let _ = editor.update(cx, Editor::pick_destination);
                                    })
                            }),
                    ),
            )
            .children(
                if loading {
                    Some(translate("Loading saved destinations…").to_string())
                } else {
                    s.destination_status.clone()
                }
                .map(|status| {
                    div()
                        .id("instance-quick-play-destination-status")
                        .accessibility_id("instance-quick-play-destination-status")
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .child(status)
                }),
            )
            .when(!s.destinations.is_empty(), |picker| {
                picker.child(
                    Axis::Vertical
                        .region(
                            "instance-quick-play-destination-list",
                            &s.destination_scroll,
                        )
                        .accessibility_id("instance-quick-play-destination-list")
                        .role(Role::ListBox)
                        .aria_label(translate(if world {
                            "Saved worlds"
                        } else {
                            "Saved servers"
                        }))
                        .max_h(px(168.))
                        .on_scroll(Axis::Vertical.contain_scroll(&s.destination_scroll))
                        .children(s.destinations.iter().enumerate().map(
                            |(index, (name, value))| {
                                let id = SharedString::from(format!(
                                    "instance-quick-play-destination-{index}"
                                ));
                                let label = if world || name == value {
                                    value.clone()
                                } else {
                                    format!("{name} · {value}")
                                };
                                let selected = selected == value;
                                let value = value.clone();
                                let action = move |e: &mut Self, cx: &mut Context<Self>| {
                                    e.choose_destination(key, &value, cx);
                                };
                                let click = action.clone();
                                let editor = cx.weak_entity();
                                button(id.clone(), label.clone(), enabled)
                                    .accessibility_id(id)
                                    .aria_label(label)
                                    .role(Role::ListBoxOption)
                                    .aria_selected(selected)
                                    .when(selected, |choice| {
                                        choice
                                            .bg(color("window.selection"))
                                            .border_color(color("window.accent"))
                                    })
                                    .when(!enabled, crate::workspace::view::disabled_control)
                                    .when(enabled, |choice| {
                                        choice
                                            .on_click(cx.listener(move |e, _, _, cx| click(e, cx)))
                                            .on_a11y_action(
                                                AccessibleAction::Click,
                                                move |_, _, cx| {
                                                    let _ =
                                                        editor.update(cx, |e, cx| action(e, cx));
                                                },
                                            )
                                    })
                            },
                        )),
                )
            })
    }

    pub(super) fn installing_instance_java(&self) -> bool {
        self.settings.java_download.installing()
    }

    fn settings_locked(&self) -> bool {
        !self.editable()
            || self.settings.loading
            || self.settings.saving
            || self.settings.testing
            || self.settings.java_download.installing()
    }

    fn setting_switch(&self, key: Key, label: Key, cx: &Context<Self>) -> Stateful<Div> {
        let on = self.settings.enabled(key);
        let (id, accessible_label) = match key {
            "OverrideMemory" => (Some("instance-memory-override"), label),
            "JoinServerOnLaunch" => (Some("instance-quick-play-enable"), label),
            "LowMemWarning" => (Some("instance-memory-low-warning"), label),
            "LaunchMaximized" => (Some("instance-window-maximized"), label),
            "OverrideJavaLocation" => (
                Some("instance-java-override"),
                "Override launcher Java installation",
            ),
            "OverrideWindow" => (
                Some("instance-window-override"),
                "Override launcher game window settings",
            ),
            "CloseAfterLaunch" => (Some("instance-hide-launcher"), label),
            _ => (None, label),
        };
        let control = shell::toggle(key, translate(accessible_label), on);
        let toggle = move |editor: &mut Self, cx: &mut Context<Self>| {
            if id.is_some() && editor.settings_locked() {
                return;
            }
            let on = editor.settings.enabled(key);
            editor.settings.draft.insert(key.into(), json!(!on));
            if key == "OverrideJavaLocation" {
                editor.settings.java_detection = JavaDetection::default();
                editor.settings.java_download = java_download::InstanceJavaDownload::default();
            }
            if key == "JoinServerOnLaunch" {
                editor.settings.close_destinations();
            }
            editor.settings.notice = None;
            cx.notify();
        };
        let Some(id) = id else {
            return control.on_click(cx.listener(move |editor, _, _, cx| toggle(editor, cx)));
        };
        let control = control.accessibility_id(id);
        if self.settings_locked() {
            return crate::workspace::view::disabled_control(control.tab_stop(false));
        }
        let editor = cx.weak_entity();
        control
            .on_click(cx.listener(move |editor, _, _, cx| toggle(editor, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                let _ = editor.update(cx, toggle);
            })
    }

    fn revert_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.loading
            || self.settings.saving
            || self.settings.testing
            || self.settings.java_download.installing()
        {
            return;
        }
        window.focus(&self.focus, cx);
        if self.settings.dirty(cx) {
            let snapshot = std::mem::take(&mut self.settings.data);
            self.settings.install(snapshot, cx);
            self.settings.notice = None;
            cx.notify();
        } else {
            self.load_settings(cx);
        }
    }

    fn setting_choice(
        &self,
        id: Key,
        label: Key,
        current: Key,
        options: &'static [(Key, Key)],
        select: fn(&mut Self, Key),
        cx: &Context<Self>,
    ) -> Div {
        use crate::workspace::view::add::{dropdown_menu, dropdown_trigger, menu_choice};

        let selected = options.iter().position(|&(value, _)| value == current);
        let value = selected.map_or(current, |index| options[index].1);
        let enabled = !self.settings_locked();
        let highlighted = self.settings.open_choice.filter(|_| enabled);
        let open = highlighted.is_some();
        let trigger = shell::dropdown_action(
            dropdown_trigger(id, translate(label), translate(value), open)
                .w(px(225.))
                .when(!enabled, |trigger| trigger.opacity(theme::DISABLED_OPACITY)),
            id,
            enabled,
            open,
            cx,
            move |editor, _, cx| {
                editor.settings.open_choice = if editor.settings.open_choice.is_some() {
                    None
                } else {
                    Some(selected.unwrap_or(0))
                };
                cx.notify();
            },
        )
        .on_key_down(
            cx.listener(move |editor, event: &gpui::KeyDownEvent, _, cx| {
                let Some(index) = highlighted else { return };
                editor.settings.open_choice = match event.keystroke.key.as_str() {
                    "escape" => None,
                    "up" => Some((index + options.len() - 1) % options.len()),
                    "down" => Some((index + 1) % options.len()),
                    "enter" | "return" | "space" => {
                        select(editor, options[index].0);
                        None
                    }
                    _ => return,
                };
                cx.stop_propagation();
                cx.notify();
            }),
        );
        let menu = highlighted.map(|highlighted| {
            div().child(
                div()
                    .id(format!("{id}-options"))
                    .accessibility_id(format!("{id}-options"))
                    .role(Role::RadioGroup)
                    .aria_label(translate(label))
                    .flex()
                    .flex_col()
                    .children(options.iter().enumerate().map(|(index, &(value, name))| {
                        let row_id = format!("{id}/{value}");
                        let row =
                            menu_choice(row_id.clone(), translate(name), Some(index) == selected)
                                .when(index == highlighted && Some(index) != selected, |row| {
                                    row.bg(color("window.hover"))
                                });
                        shell::dropdown_action(
                            row,
                            row_id,
                            true,
                            false,
                            cx,
                            move |editor, _, cx| {
                                editor.settings.open_choice = None;
                                select(editor, value);
                                cx.notify();
                            },
                        )
                    })),
            )
        });
        dropdown_menu(trigger, menu, 225., cx, |editor, cx| {
            editor.settings.open_choice = None;
            cx.notify();
        })
    }

    fn clear_environment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_locked()
            || self.settings.env.is_empty()
            || self.settings.draft["OverrideEnv"] != true
        {
            return;
        }
        window.focus(&self.focus, cx);
        self.settings.env.clear();
        self.settings.env_editing = None;
        self.settings.notice = None;
        cx.notify();
    }

    fn finish_environment_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.env_editing = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn env_rows(&self, cx: &Context<Self>) -> Div {
        let enabled = !self.settings_locked();
        let can_clear = enabled && !self.settings.env.is_empty();
        let rows = self
            .settings
            .env
            .iter()
            .enumerate()
            .map(|(i, (name, value))| {
                use preferences_shell::EnvironmentAction::{Edit, Remove, Save};
                let active = enabled && self.settings.env_editing == Some(i);
                let edit_id = SharedString::from(if active {
                    format!("instance-env-save/{i}")
                } else {
                    format!("instance-env-edit/{i}")
                });
                let remove_id = SharedString::from(format!("instance-env-remove/{i}"));
                let focus = name.clone();
                let actions = div()
                    .flex()
                    .gap_1()
                    .child(preferences_shell::action(
                        preferences_shell::environment_icon(
                            edit_id.clone(),
                            if active { Save } else { Edit },
                            enabled,
                        ),
                        edit_id,
                        enabled,
                        cx,
                        move |editor, window, cx| {
                            if active {
                                editor.finish_environment_edit(window, cx);
                            } else {
                                editor.settings.env_editing = Some(i);
                                window.focus(&focus.read(cx).focus_handle(), cx);
                                cx.notify();
                            }
                        },
                    ))
                    .child(preferences_shell::action(
                        preferences_shell::environment_icon(remove_id.clone(), Remove, enabled),
                        remove_id,
                        enabled,
                        cx,
                        move |editor, window, cx| {
                            if editor.settings.env_editing == Some(i) {
                                window.focus(&editor.focus, cx);
                            }
                            editor.settings.env.remove(i);
                            editor.settings.env_editing =
                                editor.settings.env_editing.and_then(|index| {
                                    (index != i).then(|| index - usize::from(index > i))
                                });
                            cx.notify();
                        },
                    ));
                if active {
                    return preferences_shell::environment_row(
                        name.clone(),
                        value.clone(),
                        actions,
                    )
                    .on_key_down(cx.listener(
                        |editor, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "return") {
                                editor.finish_environment_edit(window, cx);
                                cx.stop_propagation();
                            }
                        },
                    ));
                }
                preferences_shell::environment_row(
                    preferences_shell::environment_cell(name.read(cx).value().to_owned()),
                    preferences_shell::environment_cell(preferences_shell::environment_value(
                        format!("instance-env-row-value/{i}"),
                        value.read(cx).value().to_owned(),
                    )),
                    actions,
                )
            });
        let actions = div()
            .flex()
            .justify_end()
            .gap_2()
            .child(preferences_shell::action(
                button("env-add", "Add Variable", enabled),
                "instance-environment-add",
                enabled,
                cx,
                Self::add_environment_variable,
            ))
            .child(preferences_shell::action(
                button("env-clear", "Clear All", can_clear),
                "instance-environment-clear",
                can_clear,
                cx,
                Self::clear_environment,
            ));
        let empty = self.settings.env.is_empty().then(|| {
            preferences_shell::empty_environment_row(
                "instance-env-edit-empty",
                enabled,
                cx,
                Self::add_environment_variable,
            )
        });
        preferences_shell::environment_table(
            "instance-env",
            cx,
            "Value",
            actions,
            None,
            rows.chain(empty),
        )
        .w_full()
    }

    fn add_environment_variable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = input("Name", "", "Name", Some("instance-env-name"), cx);
        let value = input("Value", "", "Value", Some("instance-env-value"), cx);
        window.focus(&name.read(cx).focus_handle(), cx);
        self.settings.env_editing = Some(self.settings.env.len());
        self.settings.env.push((name, value));
        cx.notify();
    }

    fn settings_text_input(
        &self,
        key: Key,
        label: Key,
        field: &Entity<TextInput>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(id) = setting_input_id(key).filter(|_| self.settings_locked()) else {
            return field.clone().into_any_element();
        };
        let value = field.read(cx).value().to_owned();
        crate::workspace::view::disabled_control(
            div()
                .id(id)
                .accessibility_id(id)
                .role(Role::TextInput)
                .aria_label(translate(label))
                .aria_value(value.clone())
                .h(px(29.))
                .px_2()
                .flex()
                .items_center()
                .child(value),
        )
        .into_any_element()
    }

    fn setting_field(&self, key: Key, label: Key, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let row = setting_row().child(div().min_w_0().child(translate(label)));
        match key {
            "Env" => self.env_rows(cx),
            "JoinWorldOnLaunch" | "JoinServerOnLaunchAddress" => {
                row.child(self.quick_play_picker(key, cx))
            }
            "ModDownloadLoaders" => div().flex().flex_wrap().gap_2().children(
                s.data.mod_loaders.iter().enumerate().map(|(index, l)| {
                    let id = l.id.clone();
                    let selected = s.draft[key]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == &id));
                    button(("loader-filter", index), l.label.clone(), true)
                        .aria_selected(selected)
                        .when(selected, |b| {
                            b.bg(color("window.selection"))
                                .border_color(color("window.accent"))
                        })
                        .on_click(cx.listener(move |e, _, _, cx| {
                            if let Some(choices) =
                                e.settings.draft.get_mut(key).and_then(Value::as_array_mut)
                            {
                                if selected {
                                    choices.retain(|v| v != &id)
                                } else {
                                    choices.push(json!(id))
                                }
                            }
                            cx.notify();
                        }))
                }),
            ),
            "UseLatestMinecraftVersionType" => row.child(self.setting_choice(
                key,
                label,
                if s.draft[key] == "release" {
                    "release"
                } else {
                    "any"
                },
                &[("release", "Releases"), ("any", "Include snapshots")],
                |editor, value| {
                    editor
                        .settings
                        .draft
                        .insert("UseLatestMinecraftVersionType".into(), json!(value));
                },
                cx,
            )),
            "MinecraftWinWidth" | "MinecraftWinHeight" => {
                let Some(field) = s.inputs.get(key) else {
                    return div();
                };
                let fallback = s.draft[key].to_string();
                row.child(
                    crate::workspace::preferences::shell::NumberStepper {
                        id: setting_input_id(key).expect("window dimension input ID"),
                        label,
                        value: field.read(cx).value(),
                        fallback: s.draft[key].as_str().unwrap_or(&fallback),
                        bounds: crate::workspace::preferences::shell::WINDOW_DIMENSION_BOUNDS,
                        step: 1,
                        editable: !self.settings_locked(),
                    }
                    .render(
                        self.settings_text_input(key, label, field, cx),
                        cx,
                        move |editor, value, cx| {
                            if !editor.settings_locked() {
                                editor.settings.inputs[key]
                                    .update(cx, |input, cx| input.set_value(value.to_string(), cx));
                            }
                        },
                    ),
                )
            }
            _ if s.draft[key].is_boolean() => row.child(self.setting_switch(key, label, cx)),
            _ => {
                let Some(field) = s.inputs.get(key) else {
                    return div();
                };
                let field = self.settings_text_input(key, label, field, cx);
                let browse = key.ends_with("Path");
                let runtime = key == "JavaPath";
                let control = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w(relative(0.60))
                    .min_w_0()
                    .child(div().min_w_0().flex_1().child(field))
                    .when(runtime, |r| {
                        r.child(self.detect_java_button(cx))
                            .child(Self::java_action(
                                "instance-java-browse",
                                "Browse…",
                                !self.settings_locked(),
                                |editor, cx| editor.pick_setting_path("JavaPath", cx),
                                cx,
                            ))
                    })
                    .when(browse && !runtime, |r| {
                        r.child(
                            button(SharedString::from(format!("pick-{key}")), "Browse…", true)
                                .on_click(
                                    cx.listener(move |e, _, _, cx| e.pick_setting_path(key, cx)),
                                ),
                        )
                    });
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(row.child(control))
                    .when(runtime, |d| d.child(self.java_detection_panel(cx)))
                    .when(
                        runtime && s.data.capabilities["javaDownloader"] == true,
                        |d| d.child(self.java_download_panel(cx)),
                    )
            }
        }
    }

    fn account_settings(&self, cx: &Context<Self>) -> Div {
        let settings = &self.settings;
        let enabled = self.editable() && !settings.loading && !settings.saving && !settings.testing;
        let pinned = settings
            .enabled("UseAccountForInstance")
            .then(|| settings.draft["InstanceAccountId"].as_str().unwrap_or(""));
        let unavailable = pinned.is_some_and(|id| {
            !settings
                .data
                .accounts
                .iter()
                .any(|account| account.id == id)
        });
        let mut choices = shell::card()
            .id("instance-account-selection")
            .accessibility_id("instance-account-selection")
            .role(Role::RadioGroup)
            .aria_label(translate("Account for this instance"))
            .child(card_row(false).child(self.account_option(
                "instance-account-default".into(),
                translate("Use launcher account"),
                None,
                pinned.is_none(),
                enabled,
                cx,
            )));
        for (index, account) in settings.data.accounts.iter().enumerate() {
            choices = choices.child(card_row(true).child(self.account_option(
                format!("instance-account-profile/{index}").into(),
                account.name.clone().into(),
                Some(account.id.clone()),
                pinned == Some(account.id.as_str()),
                enabled,
                cx,
            )));
        }
        let unavailable_label = translate(
            "The saved account is unavailable. Choose another account or use the launcher account.",
        );
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title("Minecraft Account"))
            .when(unavailable, |section| {
                section.child(
                    muted(unavailable_label.clone())
                        .id("instance-account-unavailable")
                        .accessibility_id("instance-account-unavailable")
                        .role(Role::Alert)
                        .aria_label(unavailable_label)
                        .a11y_synthetic_children(|tree| {
                            tree.parent_node().set_live(accesskit::Live::Assertive)
                        }),
                )
            })
            .child(choices)
    }

    fn account_option(
        &self,
        id: SharedString,
        label: SharedString,
        account: Option<String>,
        checked: bool,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let row = div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::RadioButton)
            .aria_label(label.clone())
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_center()
            .min_h(px(28.))
            .gap_2()
            .px_2()
            .rounded(px(5.))
            .border_1()
            .border_color(gpui::transparent_black())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .size(px(14.))
                    .rounded_full()
                    .border_1()
                    .border_color(color(if checked {
                        "window.accent"
                    } else {
                        "window.border"
                    }))
                    .when(checked, |dot| {
                        dot.child(div().size(px(6.)).rounded_full().bg(color("window.accent")))
                    }),
            )
            .child(div().min_w_0().truncate().child(label));
        if !enabled {
            return crate::workspace::view::disabled_control(
                row.opacity(crate::workspace::theme::DISABLED_OPACITY),
            );
        }
        let activate = move |editor: &mut Self, cx: &mut Context<Self>| {
            let settings = &mut editor.settings;
            if settings.loading || settings.saving || settings.testing {
                return;
            }
            settings
                .draft
                .insert("UseAccountForInstance".into(), json!(account.is_some()));
            settings.draft.insert(
                "InstanceAccountId".into(),
                json!(account.as_deref().unwrap_or("")),
            );
            settings.notice = None;
            cx.notify();
        };
        let click = activate.clone();
        let editor = cx.weak_entity();
        row.focusable()
            .tab_stop(true)
            .cursor_pointer()
            .hover(|row| row.bg(color("window.hover")))
            .focus_visible(|row| row.border_color(color("window.accent")))
            .on_click(cx.listener(move |editor, _, _, cx| click(editor, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                let _ = editor.update(cx, |editor, cx| activate(editor, cx));
            })
    }

    fn quick_play_kind(&self, world: bool, cx: &Context<Self>) -> Stateful<Div> {
        let (id, label) = if world {
            ("instance-quick-play-world", "World")
        } else {
            ("instance-quick-play-server", "Server")
        };
        let selected = self.settings.world == world;
        let enabled = !self.settings_locked();
        let editor = cx.weak_entity();
        let select = move |e: &mut Self, cx: &mut Context<Self>| {
            if !e.settings_locked() && e.settings.world != world {
                e.settings.world = world;
                e.settings.close_destinations();
                e.settings.notice = None;
                cx.notify();
            }
        };
        button(id, label, enabled)
            .accessibility_id(id)
            .role(Role::RadioButton)
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .when(selected, |choice| {
                choice
                    .bg(color("window.selection"))
                    .border_color(color("window.accent"))
            })
            .when(!enabled, crate::workspace::view::disabled_control)
            .when(enabled, |choice| {
                choice
                    .on_click(cx.listener(move |e, _, _, cx| select(e, cx)))
                    .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                        let _ = editor.update(cx, select);
                    })
            })
    }

    fn settings_group(&self, g: &'static Group, cx: &Context<Self>) -> Div {
        if g.key == "UseAccountForInstance" {
            return self.account_settings(cx);
        }
        let s = &self.settings;
        let on = s.enabled(g.key);
        let toggle = s.data.values.contains_key(g.key);
        let def = |k: &str| s.data.defaults.get(k);
        let summary = match g.key {
            "OverrideMemory" => format!(
                "{}–{} MiB",
                s.data.defaults["MinMemAlloc"], s.data.defaults["MaxMemAlloc"]
            ),
            "OverrideJavaLocation" => def("JavaPath")
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .unwrap_or("Automatic selection")
                .to_owned(),
            _ => String::new(),
        };
        let info = if !on && g.key.starts_with("Override") {
            if summary.is_empty() {
                "Using launcher defaults".into()
            } else {
                format!("Launcher default · {summary}")
            }
        } else {
            g.hint.to_owned()
        };
        let label = g.toggle_label();
        let rows = shell::card()
            .child(
                card_row(false).child(
                    setting_row()
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(translate(label))
                                .when(!info.is_empty(), |d| d.child(muted(info))),
                        )
                        .when(toggle, |row| {
                            row.child(self.setting_switch(g.key, label, cx))
                        }),
                ),
            )
            .when(on, |card| {
                card.when(g.key == "JoinServerOnLaunch" && s.world_supported(), |card| {
                    card.child(card_row(true).child(
                        setting_row().child(translate("Destination")).child(
                            div()
                                .flex()
                                .gap_2()
                                .children([
                                    self.quick_play_kind(false, cx),
                                    self.quick_play_kind(true, cx),
                                ]),
                        ),
                    ))
                })
                .children(g.fields.iter().filter_map(|&(key, label)| {
                    let cap = &s.data.capabilities;
                    let visible = match key {
                        "JoinWorldOnLaunch" => s.world_supported() && s.world,
                        "JoinServerOnLaunchAddress" => !s.world,
                        "EnableFeralGamemode" => cap["gameMode"] == true,
                        "EnableMangoHud" => cap["mangoHud"] == true,
                        "CustomGLFWPath" => s.enabled("UseNativeGLFW"),
                        "CustomOpenALPath" => s.enabled("UseNativeOpenAL"),
                        "CustomSDLPath" => s.enabled("UseNativeSDL"),
                        _ => true,
                    };
                    let show_maximized_warning = key == "LaunchMaximized"
                        && s.enabled("LaunchMaximized")
                        && s.data.capabilities["legacyWindowMaximize"] != true;
                    (visible && s.draft.contains_key(key)).then(|| {
                        card_row(true)
                            .child(self.setting_field(key, label, cx))
                            .when(show_maximized_warning, |row| {
                                let warning = translate("This Minecraft version approximates maximized mode using the available screen size.");
                                row.child(
                                    muted(warning.clone())
                                        .id("instance-window-maximized-warning")
                                        .accessibility_id("instance-window-maximized-warning")
                                        .role(Role::Status)
                                        .aria_label(warning)
                                        .a11y_synthetic_children(|tree| {
                                            tree.parent_node().set_live(accesskit::Live::Polite);
                                        }),
                                )
                            })
                    })
                }))
                .when(g.key == "OverrideMemory", |card| {
                    card.when_some(s.memory_notice(cx), |card, notice| {
                        card.child(card_row(true).child(notice))
                    })
                })
            })
            .when(g.key == "OverrideCommands", |card| {
                card.child(card_row(true).child(command_variables()))
            });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(g.name))
            .child(rows)
    }

    pub(super) fn section_menu(&self, tab: Tab, cx: &Context<Self>) -> Stateful<Div> {
        button(
            "instance-sections",
            "Sections…",
            !self.settings.data.values.is_empty(),
        )
        .on_click(
            cx.listener(move |editor, event: &gpui::ClickEvent, window, cx| {
                let labels: Vec<_> = editor
                    .settings
                    .visible_groups(tab)
                    .map(|group| translate(group.name))
                    .collect();
                let items: Vec<_> = labels.iter().map(|label| (label.as_ref(), true)).collect();
                let selected = active_section_index(&editor.settings.scroll);
                if let Some(reply) = macos::show_checked_context_menu(
                    window,
                    event.position(),
                    &items,
                    Some(selected),
                ) {
                    cx.spawn(async move |editor, cx| {
                        if let Ok(index) = reply.recv().await {
                            let _ = editor.update(cx, |editor, cx| {
                                if editor.page == Page::Settings(tab) {
                                    editor.settings.scroll.jump_to(index);
                                    cx.notify();
                                }
                            });
                        }
                    })
                    .detach();
                }
            }),
        )
    }

    fn global_settings_link(&self, tab: Tab, cx: &Context<Self>) -> Stateful<Div> {
        let home = self.home;
        let open = move |cx: &mut gpui::App| {
            cx.defer(move |cx| {
                let _ = home.update(cx, |workspace, _, cx| {
                    workspace.open_preferences_at(Some(tab), cx);
                });
            });
        };
        button("global-settings", "Open Global Settings", true)
            .accessibility_id("instance-open-global-settings")
            .on_click(cx.listener(move |_, _, _, cx| open(cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| open(cx))
    }

    pub(super) fn settings_panel(&self, tab: Tab, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let dirty = s.dirty(cx);
        let busy = s.loading || s.saving || s.testing || s.java_download.installing();
        let loaded = !s.data.values.is_empty();
        let can_apply = loaded && self.editable() && !busy;
        let can_save = dirty && can_apply;
        let content = section_scroll("instance-settings-sections", &s.scroll)
            .when(!loaded, |d| {
                let label = if s.loading {
                    "Loading instance settings…"
                } else {
                    "Settings unavailable"
                };
                d.child(
                    muted(label)
                        .id("instance-settings-state")
                        .accessibility_id("instance-settings-state")
                        .role(Role::Status)
                        .aria_label(label),
                )
            })
            .when(loaded, |d| {
                d.children(
                    s.visible_groups(tab)
                        .map(|group| self.settings_group(group, cx)),
                )
            })
            .when(s.loading || s.saving || s.testing, |d| {
                d.opacity(crate::workspace::theme::DISABLED_OPACITY)
                    .capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(with_scrollbar(
                "instance-settings-scrollbar",
                &s.scroll.handle,
                super::shell::with_header_fade(content, color("window.settingsBackground")),
            ))
            .when_some(s.notice.as_ref(), |d, text| {
                d.child(
                    div()
                        .id("settings-feedback")
                        .accessibility_id("settings-feedback")
                        .role(if s.error { Role::Alert } else { Role::Status })
                        .aria_label(text.clone())
                        .a11y_synthetic_children({
                            let error = s.error;
                            move |tree| {
                                tree.parent_node().set_live(if error {
                                    accesskit::Live::Assertive
                                } else {
                                    accesskit::Live::Polite
                                })
                            }
                        })
                        .max_h(px(72.))
                        .overflow_y_scroll()
                        .px_4()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(color(if s.error {
                            "window.danger"
                        } else {
                            "window.success"
                        }))
                        .child(text.clone()),
                )
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .border_t_1()
                    .border_color(color("controls.divider"))
                    .px_5()
                    .py_3()
                    .child(self.global_settings_link(tab, cx))
                    .when(tab == Java, |d| {
                        d.child(
                            button(
                                "test-java",
                                if s.testing { "Testing…" } else { "Test Java" },
                                can_apply,
                            )
                            .accessibility_id("test-java")
                            .when(!can_apply, crate::workspace::view::disabled_control)
                            .when(can_apply, |button| {
                                let editor = cx.weak_entity();
                                button
                                    .on_click(cx.listener(|e, _, window, cx| {
                                        window.focus(&e.focus, cx);
                                        e.apply_settings(true, cx);
                                    }))
                                    .on_a11y_action(
                                        AccessibleAction::Click,
                                        move |_, window, cx| {
                                            let _ = editor.update(cx, |e, cx| {
                                                window.focus(&e.focus, cx);
                                                e.apply_settings(true, cx);
                                            });
                                        },
                                    )
                            }),
                        )
                    })
                    .when(dirty, |d| d.child(muted("Unsaved changes")))
                    .child(
                        button(
                            "revert-settings",
                            if dirty { "Revert" } else { "Reload" },
                            !busy,
                        )
                        .accessibility_id("revert-settings")
                        .ml_auto()
                        .when(busy, crate::workspace::view::disabled_control)
                        .when(!busy, |button| {
                            let editor = cx.weak_entity();
                            button
                                .on_click(cx.listener(|e, _, window, cx| {
                                    e.revert_settings(window, cx);
                                }))
                                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                                    let _ =
                                        editor.update(cx, |e, cx| e.revert_settings(window, cx));
                                })
                        }),
                    )
                    .child(
                        primary(
                            "save-settings",
                            if s.saving {
                                "Saving…"
                            } else {
                                "Save Changes"
                            },
                            can_save,
                        )
                        .accessibility_id("save-settings")
                        .when(!can_save, crate::workspace::view::disabled_control)
                        .when(can_save, |button| {
                            let editor = cx.weak_entity();
                            button
                                .on_click(cx.listener(|e, _, window, cx| {
                                    window.focus(&e.focus, cx);
                                    e.apply_settings(false, cx)
                                }))
                                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                                    let _ = editor.update(cx, |editor, cx| {
                                        window.focus(&editor.focus, cx);
                                        editor.apply_settings(false, cx);
                                    });
                                })
                        }),
                    ),
            )
    }
}
