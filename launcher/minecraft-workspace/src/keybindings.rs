use std::{collections::BTreeMap, fmt::Write};

use gpui::{Keystroke, Modifiers, OperatingSystem};
use serde::{Deserialize, Serialize};

pub const WORKSPACE_KEY_CONTEXT: &str = "Workspace && !TextInput";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneDirection {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub enum PaneAction {
    Split(PaneDirection),
    SplitAuto,
    Focus(PaneDirection),
    FocusNext,
    FocusPrevious,
    Back,
    Forward,
    Move(PaneDirection),
    MoveToNewTab,
    Resize(PaneDirection),
    Zoom,
    Close,
    CloseOthers,
    Balance,
}

struct Shortcut<A> {
    action: A,
    key: &'static str,
    label: &'static str,
    defaults: &'static [&'static str],
}

type PaneShortcut = Shortcut<PaneAction>;

const PANE_SHORTCUTS: &[PaneShortcut] = {
    use PaneAction::*;
    use PaneDirection::*;

    &[
        PaneShortcut::new(
            Split(Left),
            "split_pane_left",
            "Split Pane Left",
            &["cmd-shift-left"],
        ),
        PaneShortcut::new(
            Split(Right),
            "split_pane_right",
            "Split Pane Right",
            &["cmd-d", "cmd-shift-right"],
        ),
        PaneShortcut::new(
            Split(Up),
            "split_pane_up",
            "Split Pane Up",
            &["cmd-shift-up"],
        ),
        PaneShortcut::new(
            Split(Down),
            "split_pane_down",
            "Split Pane Down",
            &["cmd-shift-d", "cmd-shift-down"],
        ),
        PaneShortcut::new(
            SplitAuto,
            "split_pane_best_fit",
            "Split Pane Best Fit",
            &["cmd-enter"],
        ),
        PaneShortcut::new(
            Focus(Left),
            "focus_pane_left",
            "Focus Pane Left",
            &["alt-cmd-left"],
        ),
        PaneShortcut::new(
            Focus(Right),
            "focus_pane_right",
            "Focus Pane Right",
            &["alt-cmd-right"],
        ),
        PaneShortcut::new(Focus(Up), "focus_pane_up", "Focus Pane Up", &["alt-cmd-up"]),
        PaneShortcut::new(
            Focus(Down),
            "focus_pane_down",
            "Focus Pane Down",
            &["alt-cmd-down"],
        ),
        PaneShortcut::new(FocusNext, "focus_next_pane", "Focus Next Pane", &["cmd-]"]),
        PaneShortcut::new(
            FocusPrevious,
            "focus_previous_pane",
            "Focus Previous Pane",
            &["cmd-["],
        ),
        PaneShortcut::new(Back, "navigate_back", "Navigate Back", &["alt-cmd-["]),
        PaneShortcut::new(
            Forward,
            "navigate_forward",
            "Navigate Forward",
            &["alt-cmd-]"],
        ),
        PaneShortcut::new(
            Move(Left),
            "move_pane_left",
            "Move Pane Left",
            &["alt-cmd-shift-left"],
        ),
        PaneShortcut::new(
            Move(Right),
            "move_pane_right",
            "Move Pane Right",
            &["alt-cmd-shift-right"],
        ),
        PaneShortcut::new(
            Move(Up),
            "move_pane_up",
            "Move Pane Up",
            &["alt-cmd-shift-up"],
        ),
        PaneShortcut::new(
            Move(Down),
            "move_pane_down",
            "Move Pane Down",
            &["alt-cmd-shift-down"],
        ),
        PaneShortcut::new(
            MoveToNewTab,
            "move_pane_to_new_tab",
            "Move Pane to New Tab",
            &[],
        ),
        PaneShortcut::new(Resize(Left), "resize_pane_left", "Resize Pane Left", &[]),
        PaneShortcut::new(Resize(Right), "resize_pane_right", "Resize Pane Right", &[]),
        PaneShortcut::new(Resize(Up), "resize_pane_up", "Resize Pane Up", &[]),
        PaneShortcut::new(Resize(Down), "resize_pane_down", "Resize Pane Down", &[]),
        PaneShortcut::new(Zoom, "zoom_pane", "Zoom Pane", &["cmd-shift-enter"]),
        PaneShortcut::new(Close, "close_pane", "Close Pane", &["cmd-w"]),
        PaneShortcut::new(CloseOthers, "close_other_panes", "Close Other Panes", &[]),
        PaneShortcut::new(Balance, "balance_splits", "Balance Splits", &[]),
    ]
};

impl<A> Shortcut<A> {
    const fn new(
        action: A,
        key: &'static str,
        label: &'static str,
        defaults: &'static [&'static str],
    ) -> Self {
        Self {
            action,
            key,
            label,
            defaults,
        }
    }
}

impl PaneAction {
    pub fn all() -> impl Iterator<Item = Self> {
        PANE_SHORTCUTS.iter().map(|shortcut| shortcut.action)
    }

    fn shortcut(self) -> &'static PaneShortcut {
        PANE_SHORTCUTS
            .iter()
            .find(|shortcut| shortcut.action == self)
            .expect("every pane action must have a shortcut definition")
    }

    pub fn shortcut_name(self) -> &'static str {
        self.shortcut().key
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub enum GroupAction {
    Create,
    Rename,
    Delete,
    AddInstance,
    RemoveInstance,
}

const GROUP_SHORTCUTS: &[Shortcut<GroupAction>] = &[
    Shortcut::new(
        GroupAction::Create,
        "create_group",
        "Create Group",
        &["alt-cmd-g"],
    ),
    Shortcut::new(
        GroupAction::Rename,
        "rename_group",
        "Rename Group",
        &["alt-cmd-shift-g"],
    ),
    Shortcut::new(GroupAction::Delete, "delete_group", "Delete Group", &[]),
    Shortcut::new(
        GroupAction::AddInstance,
        "add_instance_to_group",
        "Move Instance to Group",
        &[],
    ),
    Shortcut::new(
        GroupAction::RemoveInstance,
        "remove_instance_from_group",
        "Remove Instance from Group",
        &[],
    ),
];

impl GroupAction {
    pub fn all() -> impl Iterator<Item = Self> {
        GROUP_SHORTCUTS.iter().map(|shortcut| shortcut.action)
    }

    fn shortcut(self) -> &'static Shortcut<Self> {
        GROUP_SHORTCUTS
            .iter()
            .find(|shortcut| shortcut.action == self)
            .expect("every group action must have a shortcut definition")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub enum InstanceAction {
    New,
    Delete,
    Rename,
    CreateShortcut,
}

const INSTANCE_SHORTCUTS: &[Shortcut<InstanceAction>] = &[
    Shortcut::new(InstanceAction::New, "create_instance", "New Instance", &[]),
    Shortcut::new(
        InstanceAction::Delete,
        "delete_instance",
        "Delete Instance",
        &[],
    ),
    Shortcut::new(
        InstanceAction::Rename,
        "rename_instance",
        "Rename Instance",
        &[],
    ),
    Shortcut::new(
        InstanceAction::CreateShortcut,
        "create_instance_shortcut",
        "Create Shortcut",
        &[],
    ),
];

impl InstanceAction {
    pub fn all() -> impl Iterator<Item = Self> {
        INSTANCE_SHORTCUTS.iter().map(|shortcut| shortcut.action)
    }

    fn shortcut(self) -> &'static Shortcut<Self> {
        INSTANCE_SHORTCUTS
            .iter()
            .find(|shortcut| shortcut.action == self)
            .expect("every instance action must have a shortcut definition")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabCommand {
    New,
    Rename,
    Close,
    Next,
    Previous,
    Palette,
    Settings,
    FocusTabBar,
    Quit,
    Pane(PaneAction),
    Group(GroupAction),
    Instance(InstanceAction),
}

impl TabCommand {
    const CORE: [Self; 9] = [
        Self::New,
        Self::Rename,
        Self::Close,
        Self::Next,
        Self::Previous,
        Self::Palette,
        Self::Settings,
        Self::FocusTabBar,
        Self::Quit,
    ];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::CORE
            .into_iter()
            .chain(PaneAction::all().map(Self::Pane))
            .chain(GroupAction::all().map(Self::Group))
            .chain(InstanceAction::all().map(Self::Instance))
    }

    pub fn game_shortcut_name(self) -> Option<&'static str> {
        Some(match self {
            Self::New => "new-tab",
            Self::Rename => "rename-tab",
            Self::Close => "close-tab",
            Self::Next => "next-tab",
            Self::Previous => "previous-tab",
            Self::Palette => "palette",
            Self::Settings => "settings",
            Self::Pane(action) => action.shortcut_name(),
            Self::Group(action) => action.shortcut().key,
            Self::Instance(action) => action.shortcut().key,
            Self::FocusTabBar | Self::Quit => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::New => "New Tab",
            Self::Rename => "Rename Tab",
            Self::Close => "Close Tab",
            Self::Next => "Show Next Tab",
            Self::Previous => "Show Previous Tab",
            Self::Palette => "Open Command Palette",
            Self::Settings => "Launcher Settings",
            Self::FocusTabBar => "Focus Tab Bar",
            Self::Quit => "Quit Minecraft Workspace",
            Self::Pane(action) => action.shortcut().label,
            Self::Group(action) => action.shortcut().label,
            Self::Instance(action) => action.shortcut().label,
        }
    }

    pub fn settings_key(self) -> &'static str {
        match self {
            Self::New => "new_tab",
            Self::Rename => "rename_tab",
            Self::Close => "close_tab",
            Self::Next => "next_tab",
            Self::Previous => "previous_tab",
            Self::Palette => "command_palette",
            Self::Settings => "launcher_settings",
            Self::FocusTabBar => "focus_tab_bar",
            Self::Quit => "quit",
            Self::Pane(action) => action.shortcut().key,
            Self::Group(action) => action.shortcut().key,
            Self::Instance(action) => action.shortcut().key,
        }
    }

    fn default_bindings(self) -> Vec<TabBinding> {
        let sources: &[&str] = match self {
            Self::New => &["cmd-t"],
            Self::Rename => &[],
            Self::Close => &["alt-cmd-w"],
            Self::Next => &["ctrl-tab"],
            Self::Previous => &["ctrl-shift-tab"],
            Self::Palette => &["cmd-shift-p"],
            Self::Settings => &["cmd-,"],
            Self::FocusTabBar => &["alt-cmd-m"],
            Self::Quit => &["cmd-q"],
            Self::Pane(action) => action.shortcut().defaults,
            Self::Group(action) => action.shortcut().defaults,
            Self::Instance(action) => action.shortcut().defaults,
        };
        sources
            .iter()
            .map(|source| TabBinding::from_keystroke(&Keystroke::parse(source).unwrap()).unwrap())
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct TabBinding {
    modifiers: Modifiers,
    key: String,
}

impl TabBinding {
    pub fn from_keystroke(stroke: &Keystroke) -> Result<Self, String> {
        let modifiers = stroke.modifiers;
        let key = stroke.key.as_str();
        let function_key = function_key_number(key).is_some();
        if !(modifiers.platform || modifiers.control || modifiers.alt || function_key) {
            return Err("Include Command, Control, or Option, or press a function key.".into());
        }

        let supported = matches!(
            key,
            "space"
                | "tab"
                | "enter"
                | "escape"
                | "backspace"
                | "delete"
                | "up"
                | "down"
                | "left"
                | "right"
                | "pageup"
                | "pagedown"
                | "home"
                | "end"
                | "insert"
        ) || function_key
            || {
                let mut chars = key.chars();
                chars.next().is_some_and(|ch| {
                    !ch.is_control()
                        && !ch.is_whitespace()
                        && !ch.is_ascii_uppercase()
                        && !('\u{f700}'..='\u{f8ff}').contains(&ch)
                }) && chars.next().is_none()
            };
        if modifiers.function || !supported {
            return Err("Choose a single supported key with modifiers.".into());
        }

        let binding = Self {
            modifiers,
            key: key.into(),
        };
        let reserved_for = match binding.gpui_binding().as_str() {
            "cmd-tab" | "cmd-shift-tab" => "the macOS app switcher",
            "cmd-space" | "alt-cmd-space" => "Spotlight",
            "cmd-a" => "Select All",
            "cmd-c" => "Copy",
            "cmd-v" => "Paste",
            "cmd-x" => "Cut",
            _ => return Ok(binding),
        };
        Err(format!(
            "{} is reserved for {reserved_for}.",
            binding.display()
        ))
    }

    pub fn gpui_binding(&self) -> String {
        self.keystroke().unparse(OperatingSystem::Mac)
    }

    pub fn display(&self) -> String {
        self.display_keys().concat()
    }

    pub fn display_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        for (held, glyph) in [
            (self.modifiers.control, '⌃'),
            (self.modifiers.alt, '⌥'),
            (self.modifiers.shift, '⇧'),
            (self.modifiers.platform, '⌘'),
        ] {
            if held {
                keys.push(glyph.to_string());
            }
        }
        let key = match self.key.as_str() {
            "space" => "Space",
            "tab" => "⇥",
            "enter" => "↩",
            "escape" => "⎋",
            "backspace" => "⌫",
            "delete" => "⌦",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            "home" => "↖",
            "end" => "↘",
            "pageup" => "⇞",
            "pagedown" => "⇟",
            "insert" => "Insert",
            _ => {
                keys.push(self.key.to_ascii_uppercase());
                return keys;
            }
        };
        keys.push(key.to_owned());
        keys
    }

    pub fn keystroke(&self) -> Keystroke {
        Keystroke {
            modifiers: self.modifiers,
            key: self.key.clone(),
            key_char: None,
        }
    }

    pub fn native_row(&self) -> String {
        let modifiers = u8::from(self.modifiers.platform)
            | (u8::from(self.modifiers.shift) << 1)
            | (u8::from(self.modifiers.alt) << 2)
            | (u8::from(self.modifiers.control) << 3);
        format!("{modifiers} {}", self.key)
    }
}

fn function_key_number(key: &str) -> Option<u8> {
    let number = key.strip_prefix('f')?;
    number
        .parse::<u8>()
        .ok()
        .filter(|value| (1..=35).contains(value) && value.to_string() == number)
}

impl TryFrom<String> for TabBinding {
    type Error = String;

    fn try_from(source: String) -> Result<Self, Self::Error> {
        let stroke = Keystroke::parse_with_os(&source, OperatingSystem::Mac)
            .map_err(|error| error.to_string())?;
        Self::from_keystroke(&stroke)
    }
}

impl From<TabBinding> for String {
    fn from(binding: TabBinding) -> Self {
        binding.gpui_binding()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct TabKeybindings(BTreeMap<&'static str, SavedBindings>);

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum SavedBindings {
    Single(Option<TabBinding>),
    Multiple(Vec<TabBinding>),
}

impl SavedBindings {
    fn as_slice(&self) -> &[TabBinding] {
        match self {
            Self::Single(binding) => binding.as_slice(),
            Self::Multiple(bindings) => bindings,
        }
    }
}

impl From<Vec<TabBinding>> for SavedBindings {
    fn from(mut bindings: Vec<TabBinding>) -> Self {
        if bindings.len() <= 1 {
            Self::Single(bindings.pop())
        } else {
            Self::Multiple(bindings)
        }
    }
}

impl<'de> Deserialize<'de> for TabKeybindings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut saved = BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
        let before_settings_shortcut = !saved.contains_key(TabCommand::Settings.settings_key());
        let before_pane_shortcuts =
            !PaneAction::all().any(|action| saved.contains_key(action.shortcut_name()));
        let mut bindings = Self(BTreeMap::new());
        for command in TabCommand::all() {
            let key = command.settings_key();
            let Some(value) = saved.remove(key) else {
                continue;
            };
            let mut binding =
                serde_json::from_value::<SavedBindings>(value).map_err(serde::de::Error::custom)?;
            if before_pane_shortcuts
                && command == TabCommand::Close
                && matches!(binding.as_slice(), [binding] if binding.gpui_binding() == "cmd-w")
            {
                continue;
            }
            if before_settings_shortcut
                && matches!(
                    command,
                    TabCommand::New | TabCommand::Close | TabCommand::Next | TabCommand::Previous
                )
                && binding.as_slice() == TabCommand::Settings.default_bindings()
            {
                binding = SavedBindings::Single(None);
            }
            bindings.0.insert(key, binding);
        }
        for command in TabCommand::all() {
            let key = command.settings_key();
            if !bindings.0.contains_key(key) {
                let defaults = command
                    .default_bindings()
                    .into_iter()
                    .filter(|binding| {
                        !bindings
                            .0
                            .values()
                            .any(|saved| saved.as_slice().contains(binding))
                    })
                    .collect::<Vec<_>>();
                bindings.0.insert(key, defaults.into());
            }
        }
        Ok(bindings)
    }
}

impl Default for TabKeybindings {
    fn default() -> Self {
        Self(
            TabCommand::all()
                .map(|command| (command.settings_key(), command.default_bindings().into()))
                .collect(),
        )
    }
}

impl TabKeybindings {
    pub fn binding(&self, command: TabCommand) -> Option<&TabBinding> {
        self.bindings(command).first()
    }

    pub fn bindings(&self, command: TabCommand) -> &[TabBinding] {
        self.0
            .get(command.settings_key())
            .map_or(&[], SavedBindings::as_slice)
    }

    pub fn display(&self, command: TabCommand) -> Option<String> {
        let bindings = self.bindings(command);
        (!bindings.is_empty()).then(|| {
            bindings
                .iter()
                .map(TabBinding::display)
                .collect::<Vec<_>>()
                .join(" / ")
        })
    }

    pub fn is_default(&self, command: TabCommand) -> bool {
        self.bindings(command) == command.default_bindings()
    }

    pub fn set(&mut self, command: TabCommand, binding: Option<TabBinding>) -> Result<(), String> {
        if let Some(binding) = &binding {
            self.validate_binding(command, binding)?;
        }
        self.0
            .insert(command.settings_key(), SavedBindings::Single(binding));
        Ok(())
    }

    pub(crate) fn update_at(
        &mut self,
        command: TabCommand,
        index: usize,
        binding: TabBinding,
        insert: bool,
    ) -> Result<(), String> {
        self.validate_binding(command, &binding)?;
        let mut bindings = self.bindings(command).to_vec();
        if bindings
            .iter()
            .enumerate()
            .any(|(existing_index, existing)| {
                (insert || existing_index != index) && existing == &binding
            })
        {
            return Err(format!(
                "{} is already assigned to this command.",
                binding.display()
            ));
        }
        if insert || bindings.is_empty() && index == 0 {
            bindings.insert(index.min(bindings.len()), binding);
        } else if let Some(existing) = bindings.get_mut(index) {
            *existing = binding;
        } else {
            return Err("This shortcut is no longer available.".into());
        }
        self.0.insert(command.settings_key(), bindings.into());
        Ok(())
    }

    pub fn reset(&mut self, command: TabCommand) -> Result<(), String> {
        let bindings = command.default_bindings();
        for binding in &bindings {
            self.validate_binding(command, binding)?;
        }
        self.0.insert(command.settings_key(), bindings.into());
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        for command in TabCommand::all() {
            for binding in self.bindings(command) {
                self.validate_binding(command, binding)?;
            }
        }
        Ok(())
    }

    fn validate_binding(&self, command: TabCommand, binding: &TabBinding) -> Result<(), String> {
        if command == TabCommand::FocusTabBar {
            match function_key_number(&binding.key) {
                Some(21..) => return Err("Focus Tab Bar supports function keys F1–F20.".into()),
                None if !(binding.modifiers.platform || binding.modifiers.control) => {
                    return Err(
                        "Include Command or Control for the global Focus Tab Bar shortcut.".into(),
                    );
                }
                _ => {}
            }
        }
        if let Some(other) = TabCommand::all()
            .find(|&other| other != command && self.bindings(other).contains(binding))
        {
            return Err(format!(
                "{} is already assigned to {}.",
                binding.display(),
                other.label()
            ));
        }
        Ok(())
    }

    pub fn native_config(&self) -> String {
        let mut contents = String::from("MW_SHORTCUTS_2\n");
        for command in TabCommand::all() {
            if let Some(name) = command.game_shortcut_name() {
                for binding in self.bindings(command) {
                    writeln!(contents, "{name} {}", binding.native_row()).unwrap();
                }
            }
        }
        contents
    }
}
