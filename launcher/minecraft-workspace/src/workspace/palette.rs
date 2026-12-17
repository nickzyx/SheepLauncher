mod create;
mod form;
mod picker;

use crate::workspace::theme::{self, color, number};
use create::{ChoiceKind, CreateOption};
use form::PaletteForm;
use gpui::{
    AccessibleAction, AnyElement, AppContext, Context, Div, Entity, FocusHandle, FontWeight,
    KeyDownEvent, Keystroke, Role, ScrollHandle, ScrollStrategy, Stateful, Subscription,
    UniformListScrollHandle, Window, div, prelude::*, px,
};
use picker::{InstanceCommand, LibraryPicker, PickerTarget};

use crate::{
    icons::{glyph, inherited_glyph},
    keybindings::{GroupAction, InstanceAction, PaneAction, PaneDirection, TabCommand},
    macos::GameShortcut,
};

use super::{Dialog, Workspace, input::TextInput};

gpui::actions!(
    launcher,
    [
        OpenCommandPalette,
        NewTab,
        RenameTab,
        CloseTab,
        NextTab,
        PreviousTab
    ]
);

pub(super) struct CommandPalette {
    pages: Vec<PaletteSearch>,
    editor_focus: FocusHandle,
    editor: Option<KeybindingEditor>,
    form: Option<PaletteForm>,
}

enum Page {
    Commands,
    Shortcuts,
    Picker(LibraryPicker),
    CreateChoice(ChoiceKind),
}

struct PaletteSearch {
    page: Page,
    input: Entity<TextInput>,
    query: String,
    selected: usize,
    scroll: ScrollHandle,
    versions_scroll: Option<UniformListScrollHandle>,
    _observe_query: Subscription,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PaletteItem {
    ChangeShortcut,
    Command(TabCommand),
    InstanceCommand(InstanceCommand),
    Target(PickerTarget),
    CreateOption(CreateOption),
}

impl PaletteItem {
    fn label(&self) -> &str {
        match self {
            Self::Target(target) => target.label(),
            Self::CreateOption(option) => option.label(),
            Self::ChangeShortcut => "Change Shortcut…",
            Self::Command(command) => command.label(),
            Self::InstanceCommand(command) => command.label(),
        }
    }

    fn id(&self) -> String {
        match self {
            Self::Target(target) => return target.id(),
            Self::CreateOption(option) => return option.id(),
            Self::InstanceCommand(command) => command.id(),
            Self::ChangeShortcut => "palette-change-shortcut",
            Self::Command(command) => match command {
                TabCommand::New => "palette-new-tab",
                TabCommand::Rename => "palette-rename-tab",
                TabCommand::Close => "palette-close-tab",
                TabCommand::Next => "palette-next-tab",
                TabCommand::Previous => "palette-previous-tab",
                TabCommand::Palette => "palette-palette",
                TabCommand::Settings => "palette-settings",
                TabCommand::FocusTabBar => "palette-focus-tab-bar",
                TabCommand::Quit => "palette-quit",
                TabCommand::Pane(_) | TabCommand::Group(_) | TabCommand::Instance(_) => {
                    command.settings_key()
                }
            },
        }
        .to_owned()
    }

    fn command(&self) -> Option<TabCommand> {
        match self {
            Self::ChangeShortcut
            | Self::InstanceCommand(_)
            | Self::Target(_)
            | Self::CreateOption(_) => None,
            Self::Command(command) => Some(*command),
        }
    }

    fn split_icon(&self) -> Option<&'static str> {
        match self.command()? {
            TabCommand::Pane(PaneAction::Split(PaneDirection::Left | PaneDirection::Right)) => {
                Some("split-horizontal")
            }
            TabCommand::Pane(PaneAction::Split(PaneDirection::Up | PaneDirection::Down)) => {
                Some("split-vertical")
            }
            TabCommand::Pane(PaneAction::SplitAuto) => Some("pane-layout"),
            _ => None,
        }
    }

    fn matches(&self, query: &str) -> bool {
        let keywords = match self {
            Self::Target(target) => return target.matches(query),
            Self::CreateOption(_) => "",
            Self::InstanceCommand(command) => command.keywords(),
            Self::Command(TabCommand::Group(action)) => match action {
                GroupAction::Create => "new add folder folders groups",
                GroupAction::Rename => "edit name folder folders groups",
                GroupAction::Delete => "remove folder folders groups",
                GroupAction::AddInstance => "add assign membership folder folders groups instances",
                GroupAction::RemoveInstance => {
                    "ungroup detach membership folder folders groups instances"
                }
            },
            Self::Command(TabCommand::Instance(action)) => match action {
                InstanceAction::New => "create minecraft",
                InstanceAction::Rename => "edit name",
                InstanceAction::Delete => "remove trash",
                InstanceAction::CreateShortcut => "desktop launcher application quick play",
            },
            Self::ChangeShortcut => {
                "change edit configure keyboard shortcuts keybindings keybinds hotkeys remap keys"
            }
            Self::Command(TabCommand::New) => "create open library",
            Self::Command(TabCommand::Close) => "active current",
            Self::Command(TabCommand::Rename) => "edit title restore default",
            Self::Command(TabCommand::Next) => "cycle forward",
            Self::Command(TabCommand::Previous) => "cycle backward",
            Self::Command(TabCommand::Palette) => "open search commands",
            Self::Command(TabCommand::Settings) => "open launcher preferences configuration",
            Self::Command(TabCommand::FocusTabBar) => "activate window navigation",
            Self::Command(TabCommand::Quit) => "exit application",
            Self::Command(TabCommand::Pane(action)) => match action {
                PaneAction::Split(_) | PaneAction::SplitAuto => "new divide library",
                PaneAction::Focus(_) | PaneAction::FocusNext | PaneAction::FocusPrevious => {
                    "navigate select switch"
                }
                PaneAction::Back | PaneAction::Forward => "pane navigation history",
                PaneAction::Move(_) | PaneAction::MoveToNewTab => "rearrange swap",
                PaneAction::Resize(_) => "divider shrink grow",
                PaneAction::Zoom => "maximize restore",
                PaneAction::Close | PaneAction::CloseOthers => "remove",
                PaneAction::Balance => "pane equalize resize",
            },
        };
        let label = self.label().to_lowercase();
        query
            .split_whitespace()
            .all(|term| label.contains(term) || keywords.contains(term))
    }

    fn group(&self, shortcuts: bool) -> &'static str {
        match self {
            Self::Command(TabCommand::Pane(_)) => "Panes",
            Self::Command(TabCommand::Group(_)) => "Groups",
            Self::Command(TabCommand::Instance(_)) | Self::InstanceCommand(_) => "Instances",
            Self::Target(target) => target.section(),
            Self::CreateOption(_) => "Options",
            _ if !shortcuts => "Commands",
            Self::Command(
                TabCommand::New
                | TabCommand::Rename
                | TabCommand::Close
                | TabCommand::Next
                | TabCommand::Previous,
            ) => "Tabs",
            _ => "App",
        }
    }
}

const COMMANDS: &[PaletteItem] = &[
    PaletteItem::Command(TabCommand::New),
    PaletteItem::Command(TabCommand::Rename),
    PaletteItem::Command(TabCommand::Close),
    PaletteItem::Command(TabCommand::Next),
    PaletteItem::Command(TabCommand::Previous),
    PaletteItem::Command(TabCommand::Settings),
    PaletteItem::ChangeShortcut,
];

fn results(shortcuts: bool, query: &str) -> Vec<PaletteItem> {
    if shortcuts {
        TabCommand::all()
            .map(PaletteItem::Command)
            .filter(|item| item.matches(query))
            .collect()
    } else {
        COMMANDS
            .iter()
            .cloned()
            .chain(
                InstanceAction::all()
                    .map(|action| PaletteItem::Command(TabCommand::Instance(action))),
            )
            .chain(
                InstanceCommand::ALL
                    .into_iter()
                    .map(PaletteItem::InstanceCommand),
            )
            .chain(GroupAction::all().map(|action| PaletteItem::Command(TabCommand::Group(action))))
            .chain(PaneAction::all().map(|action| PaletteItem::Command(TabCommand::Pane(action))))
            .filter(|item| item.matches(query))
            .collect()
    }
}

impl PaletteSearch {
    fn scroll_to_selected(&self) {
        if let Some(scroll) = &self.versions_scroll {
            scroll.scroll_to_item(self.selected, ScrollStrategy::Nearest);
        } else {
            self.scroll.scroll_to_item(self.selected);
        }
    }

    fn new(page: Page, cx: &mut Context<Workspace>) -> Self {
        let version_page = matches!(page, Page::CreateChoice(ChoiceKind::Version));
        let label = match &page {
            Page::Commands => "Search commands",
            Page::Shortcuts => "Search actions",
            Page::Picker(step) => step.search_label(),
            Page::CreateChoice(kind) => kind.search_label(),
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", format!("{label}…"), cx);
            input.present_in_palette(label);
            match &page {
                Page::Commands => input.accessible_id("palette-command-search"),
                Page::CreateChoice(ChoiceKind::Version) => {
                    input.accessible_id("palette-creation-version-search")
                }
                _ => input,
            }
        });
        let observe_query = cx.observe(&input, move |workspace, input, cx| {
            let Some(palette) = &mut workspace.palette else {
                return;
            };
            let search = palette.search_mut();
            if search.input != input {
                return;
            }
            let query = input.read(cx).value().to_lowercase();
            if search.query != query {
                search.query = query;
                search.selected = 0;
                search.scroll.scroll_to_top_of_item(0);
                if let Some(scroll) = &search.versions_scroll {
                    scroll.scroll_to_item(0, ScrollStrategy::Top);
                }
                cx.notify();
            }
        });
        Self {
            versions_scroll: version_page.then(UniformListScrollHandle::new),
            page,
            input,
            query: String::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            _observe_query: observe_query,
        }
    }
}

struct KeybindingEditor {
    command: TabCommand,
    restore_selected: bool,
    held_key: Option<String>,
    error: Option<String>,
}

impl CommandPalette {
    pub(super) fn focus_handle(&self, cx: &Context<Workspace>) -> FocusHandle {
        if self.editor.is_some() {
            self.editor_focus.clone()
        } else {
            self.search().input.read(cx).focus_handle()
        }
    }

    fn search(&self) -> &PaletteSearch {
        self.pages.last().expect("palette has a root page")
    }

    fn search_mut(&mut self) -> &mut PaletteSearch {
        self.pages.last_mut().expect("palette has a root page")
    }
}

impl Workspace {
    fn palette_results(&self, search: &PaletteSearch) -> Vec<PaletteItem> {
        match &search.page {
            Page::Commands => results(false, &search.query),
            Page::Shortcuts => results(true, &search.query),
            Page::CreateChoice(ChoiceKind::Version) => self
                .creation_versions()
                .iter()
                .filter(|release| release.matches_filter(&search.query))
                .map(|release| {
                    PaletteItem::CreateOption(CreateOption::Version(release.version.clone()))
                })
                .collect(),
            Page::CreateChoice(kind) => self
                .palette_create_options(kind)
                .0
                .into_iter()
                .map(PaletteItem::CreateOption)
                .filter(|option| option.matches(&search.query))
                .collect(),
            Page::Picker(step) => step
                .targets(&self.groups, &self.instances, |id| {
                    self.session_for(id).is_some()
                })
                .into_iter()
                .map(PaletteItem::Target)
                .filter(|item| item.matches(&search.query))
                .collect(),
        }
    }

    fn selected_palette_item(&self) -> Option<PaletteItem> {
        let search = self.palette.as_ref()?.search();
        self.palette_results(search)
            .into_iter()
            .nth(search.selected)
    }

    pub(super) fn handle_shortcut(
        &mut self,
        shortcut: GameShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() {
            if matches!(shortcut, GameShortcut::Palette) && self.has_palette_form() {
                self.dismiss_command_palette(window, cx);
            }
            return;
        }
        let command = match shortcut {
            GameShortcut::Settings => {
                self.open_preferences(cx);
                return;
            }
            GameShortcut::Palette => {
                self.open_command_palette(window, cx);
                return;
            }
            GameShortcut::NewTab => TabCommand::New,
            GameShortcut::RenameTab => TabCommand::Rename,
            GameShortcut::CloseTab => TabCommand::Close,
            GameShortcut::NextTab => TabCommand::Next,
            GameShortcut::PreviousTab => TabCommand::Previous,
            GameShortcut::FocusTabBar => TabCommand::FocusTabBar,
            GameShortcut::Pane(action) => TabCommand::Pane(action),
            GameShortcut::Group(action) => TabCommand::Group(action),
            GameShortcut::Instance(action) => TabCommand::Instance(action),
        };
        self.run_command(command, window, cx);
    }

    pub(super) fn handle_pane_action(
        &mut self,
        action: PaneAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_none() {
            self.run_command(TabCommand::Pane(action), window, cx);
        }
    }

    pub(super) fn open_keyboard_shortcut(
        &mut self,
        command: TabCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() {
            return;
        }
        if self.palette.is_none() {
            self.open_command_palette(window, cx);
        }
        if let Some(palette) = &mut self.palette {
            if !matches!(palette.search().page, Page::Shortcuts) {
                palette.pages.push(PaletteSearch::new(Page::Shortcuts, cx));
            }
            self.edit_command_binding(command, window, cx);
        }
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.dismiss_command_palette(window, cx);
            return;
        }

        let palette = CommandPalette {
            pages: vec![PaletteSearch::new(Page::Commands, cx)],
            editor_focus: cx.focus_handle(),
            editor: None,
            form: None,
        };
        window.focus(&palette.focus_handle(cx), cx);
        self.palette = Some(palette);
        self.publish_selection();
        cx.notify();
    }

    fn take_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.has_palette_form() {
            if self.busy {
                return false;
            }
            self.dialog = None;
            self.dialog_error = None;
        }
        if self.palette.take().is_none() {
            return false;
        }
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    fn dismiss_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.take_command_palette(window, cx) {
            self.publish_selection();
        }
    }

    pub(super) fn has_palette_form(&self) -> bool {
        self.palette
            .as_ref()
            .is_some_and(|palette| palette.form.is_some())
    }

    pub(super) fn palette_focus(&self, cx: &Context<Self>) -> Option<FocusHandle> {
        let palette = self.palette.as_ref()?;
        if palette.form.is_some() && !matches!(palette.search().page, Page::CreateChoice(_)) {
            Some(
                self.dialog
                    .as_ref()
                    .and_then(|dialog| match dialog {
                        Dialog::Edit {
                            override_memory: false,
                            ..
                        } => None,
                        _ => dialog.input_focus(cx),
                    })
                    .unwrap_or_else(|| palette.editor_focus.clone()),
            )
        } else {
            Some(palette.focus_handle(cx))
        }
    }

    fn open_palette_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        open: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        if self.busy || self.dialog.is_some() {
            return;
        }
        if self.palette.is_none() {
            self.open_command_palette(window, cx);
        }
        open(self, cx);
        let Some(dialog) = &self.dialog else { return };
        let mut form = PaletteForm::default();
        if let Some(input) = dialog.input().cloned() {
            let label = match dialog {
                Dialog::Add { .. } | Dialog::Rename { .. } | Dialog::Copy(_) => "Instance name",
                Dialog::Shortcut(_) => "Shortcut name",
                Dialog::RenameTab { .. } => "Tab title",
                Dialog::Edit { .. } => "Minimum memory (MiB)",
                _ => "Group name",
            };
            input.update(cx, |input, cx| {
                input.present_in_palette(label);
                cx.notify();
            });
            let mut previous = input.read(cx).value().to_owned();
            form._observe_input = Some(cx.observe(&input, move |workspace, input, cx| {
                let value = input.read(cx).value();
                if value != previous {
                    previous.clear();
                    previous.push_str(value);
                    workspace.dialog_error = None;
                    cx.notify();
                }
            }));
        }
        self.palette.as_mut().expect("palette is open").form = Some(form);
        if let Some(focus) = self.palette_focus(cx) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn push_palette_create_choice(
        &mut self,
        kind: ChoiceKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (options, current) = self.palette_create_options(&kind);
        let Some(palette) = &mut self.palette else {
            return;
        };
        let mut search = PaletteSearch::new(Page::CreateChoice(kind), cx);
        if let Some(index) = options
            .iter()
            .position(|option| Some(option) == current.as_ref())
        {
            search.selected = index;
            search.scroll_to_selected();
        }
        palette.pages.push(search);
        window.focus(&palette.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn run_command(
        &mut self,
        command: TabCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(
            command,
            TabCommand::Rename | TabCommand::Group(_) | TabCommand::Instance(_)
        ) {
            self.take_command_palette(window, cx);
        }
        match command {
            TabCommand::New => self.open_library_tab(cx),
            TabCommand::Rename => self.open_palette_form(window, cx, Self::open_tab_rename),
            TabCommand::Close => {
                if let Some(id) = self.tabs.tab_id(self.tabs.selected()) {
                    self.request_close_tab(id, window, cx);
                }
            }
            TabCommand::Next => self.next_tab(cx),
            TabCommand::Previous => self.previous_tab(cx),
            TabCommand::Settings => {
                self.publish_launcher_focus();
                self.open_preferences(cx);
            }
            TabCommand::Palette => self.open_command_palette(window, cx),
            TabCommand::FocusTabBar => self.focus_tab_bar(window, cx),
            TabCommand::Quit => cx.quit(),
            TabCommand::Pane(action) => self.pane_action(action, window, cx),
            TabCommand::Group(action) => self.start_group_command(action, window, cx),
            TabCommand::Instance(action) => self.start_instance_command(action, window, cx),
        }
    }

    fn activate_palette_item(
        &mut self,
        item: PaletteItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(palette) = &mut self.palette else {
            return;
        };
        match item {
            PaletteItem::ChangeShortcut => {
                palette.pages.push(PaletteSearch::new(Page::Shortcuts, cx));
                window.focus(&palette.focus_handle(cx), cx);
                cx.notify();
            }
            PaletteItem::Target(target) => self.activate_picker_target(target, window, cx),
            PaletteItem::InstanceCommand(command) => {
                self.start_instance_picker(command, window, cx)
            }
            PaletteItem::CreateOption(option) => {
                self.select_palette_create_option(&option, window, cx)
            }
            PaletteItem::Command(command) if matches!(palette.search().page, Page::Shortcuts) => {
                self.edit_command_binding(command, window, cx)
            }
            PaletteItem::Command(command) => self.run_command(command, window, cx),
        }
    }

    fn palette_archive_import(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::Add { creation, .. })
            if creation.source == super::creation::archive_import::SOURCE)
    }

    fn palette_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_palette_form() {
            if self.busy && !(self.palette_archive_import() && self.cancel_archive_download()) {
                if self.palette_archive_import() {
                    self.cancel_archive_extraction(cx);
                }
                return;
            }
            let palette = self.palette.as_mut().expect("palette is open");
            if matches!(palette.search().page, Page::CreateChoice(_)) {
                palette.pages.pop();
                if let Some(focus) = self.palette_focus(cx) {
                    window.focus(&focus, cx);
                }
                cx.notify();
                return;
            }
            self.dialog = None;
            self.dialog_error = None;
            palette.form = None;
            window.focus(&palette.focus_handle(cx), cx);
            cx.notify();
            return;
        }
        let Some(palette) = &mut self.palette else {
            return;
        };
        if palette.editor.take().is_none() {
            if palette.pages.len() == 1 {
                self.dismiss_command_palette(window, cx);
                return;
            }
            palette.pages.pop();
        }

        window.focus(&palette.focus_handle(cx), cx);
        cx.notify();
    }

    fn edit_command_binding(
        &mut self,
        command: TabCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(palette) = &mut self.palette else {
            return;
        };
        palette.editor = Some(KeybindingEditor {
            command,
            restore_selected: self.settings.keybindings.binding(command).is_none(),
            held_key: None,
            error: None,
        });
        window.focus(&palette.editor_focus, cx);
        cx.notify();
    }

    pub(super) fn editing_palette_shortcut(&self) -> bool {
        self.palette
            .as_ref()
            .is_some_and(|palette| palette.editor.is_some())
    }

    pub(super) fn handles_palette_shortcut(&self, stroke: &Keystroke) -> bool {
        self.palette.is_some()
            && !self.has_palette_form()
            && (self.editing_palette_shortcut()
                || (stroke.key == "enter" && stroke.modifiers == gpui::Modifiers::command()))
    }

    pub(super) fn intercept_palette_shortcut(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing_palette_shortcut() {
            self.record_palette_shortcut(stroke, window, cx);
        } else if let Some(command) = self.selected_palette_item().and_then(|item| item.command()) {
            self.edit_command_binding(command, window, cx);
            if let Some(editor) = self
                .palette
                .as_mut()
                .and_then(|palette| palette.editor.as_mut())
            {
                editor.held_key = Some(stroke.key.clone());
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn record_global_palette_shortcut(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self
            .palette
            .as_mut()
            .and_then(|palette| palette.editor.as_mut())
        {
            editor.held_key = None;
        }
        self.record_palette_shortcut(stroke, window, cx);
        if let Some(editor) = self
            .palette
            .as_mut()
            .and_then(|palette| palette.editor.as_mut())
        {
            editor.held_key = None;
        }
    }

    pub(super) fn record_palette_shortcut(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(palette) = &mut self.palette else {
            return;
        };
        let Some(editor) = &mut palette.editor else {
            return;
        };
        if stroke.is_modifier_key() || editor.held_key.as_ref() == Some(&stroke.key) {
            return;
        }
        editor.held_key = Some(stroke.key.clone());
        let command = editor.command;
        if !stroke.modifiers.modified() {
            match stroke.key.as_str() {
                "escape" => {
                    self.palette_back(window, cx);
                    return;
                }
                "enter" => {
                    let restore = editor.restore_selected;
                    self.update_edited_binding(None, restore, cx);
                    return;
                }
                "backspace" | "delete" => {
                    self.update_edited_binding(None, false, cx);
                    return;
                }
                _ => {}
            }
        }
        let modifiers = stroke.modifiers;
        if matches!(stroke.key.as_str(), "tab" | "up" | "down")
            && !(modifiers.platform || modifiers.control || modifiers.alt || modifiers.function)
        {
            if self.settings.keybindings.binding(command).is_some()
                && !self.settings.keybindings.is_default(command)
            {
                editor.restore_selected = !editor.restore_selected;
                cx.notify();
            }
            return;
        }
        self.update_edited_binding(Some(stroke), false, cx);
    }

    fn update_edited_binding(
        &mut self,
        stroke: Option<&Keystroke>,
        restore: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self
            .palette
            .as_ref()
            .and_then(|palette| palette.editor.as_ref())
        else {
            return;
        };
        let command = editor.command;
        let result = if restore {
            self.reset_tab_keybinding(command, cx)
        } else {
            self.change_tab_keybinding(command, stroke, cx)
        };

        if let Some(editor) = self
            .palette
            .as_mut()
            .and_then(|palette| palette.editor.as_mut())
        {
            editor.error = result.err();
            editor.restore_selected = self.settings.keybindings.binding(command).is_none();
        }
        cx.notify();
    }

    pub(super) fn command_palette_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(palette) = &self.palette else {
            return;
        };
        if palette.form.is_some() && !matches!(palette.search().page, Page::CreateChoice(_)) {
            self.palette_form_key(event, window, cx);
            return;
        }
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        if event.is_held && matches!(stroke.key.as_str(), "escape" | "enter") {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        match stroke.key.as_str() {
            "escape" => self.palette_back(window, cx),
            "enter" if !modifiers.modified() => {
                if let Some(item) = self.selected_palette_item() {
                    self.activate_palette_item(item, window, cx);
                }
            }
            "up" | "down" | "tab"
                if !(modifiers.platform
                    || modifiers.control
                    || modifiers.alt
                    || modifiers.function) =>
            {
                let count = self.palette_results(palette.search()).len();
                if count > 0 {
                    let backward = stroke.key == "up" || (stroke.key == "tab" && modifiers.shift);
                    let search = self.palette.as_mut().expect("palette is open").search_mut();
                    let current = search.selected.min(count - 1);
                    search.selected = (current + if backward { count - 1 } else { 1 }) % count;
                    search.scroll_to_selected();
                    cx.notify();
                }
            }
            _ => return,
        }
        if stroke.key == "enter"
            && let Some(editor) = self
                .palette
                .as_mut()
                .and_then(|palette| palette.editor.as_mut())
        {
            editor.held_key = Some(stroke.key.clone());
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn command_palette(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let palette = self.palette.as_ref()?;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .justify_center()
                .items_start()
                .px_4()
                .pt(px(62.0))
                .child(
                    div()
                        .id("command-palette-backdrop")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(color("commandPalette.backdrop"))
                        .occlude()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_command_palette(window, cx);
                        })),
                )
                .child(
                    div()
                        .id("command-palette")
                        .accessibility_id("command-palette")
                        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "backspace"
                                && !event.keystroke.modifiers.modified()
                                && !event.is_held
                                && this.palette.as_ref().is_some_and(|p| {
                                    p.editor.is_none()
                                        && (p.form.is_none()
                                            || matches!(p.search().page, Page::CreateChoice(_)))
                                        && p.pages.len() > 1
                                        && p.search().input.read(cx).value().is_empty()
                                })
                            {
                                this.palette_back(window, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        }))
                        .role(Role::Dialog)
                        .aria_label(if palette.form.is_some() {
                            self.palette_form_title()
                        } else if palette.editor.is_some() {
                            "Change Keybinding"
                        } else {
                            "Command Palette"
                        })
                        .occlude()
                        .w_full()
                        .max_w(px(
                            if palette.form.is_some()
                                && matches!(
                                    self.dialog,
                                    Some(
                                        Dialog::Add { .. } | Dialog::Copy(_) | Dialog::Shortcut(_)
                                    )
                                )
                                && !matches!(palette.search().page, Page::CreateChoice(_))
                            {
                                500.
                            } else if palette.search().versions_scroll.is_some() {
                                440.
                            } else {
                                330.
                            },
                        ))
                        .rounded(px(number("commandPalette.borderRadius")))
                        .border_1()
                        .border_color(color("commandPalette.border"))
                        .bg(color("commandPalette.background"))
                        .when(theme::shadows(), |palette| palette.shadow_lg())
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(color("commandPalette.text"))
                        .flex()
                        .flex_col()
                        .child(match &palette.editor {
                            Some(editor) => self.keybinding_editor(palette, editor, cx),
                            None if palette.form.is_some()
                                && !matches!(palette.search().page, Page::CreateChoice(_)) =>
                            {
                                self.palette_form(window, cx)
                            }
                            None => self.command_list(palette, window, cx),
                        }),
                )
                .into_any_element(),
        )
    }

    fn command_list(
        &self,
        palette: &CommandPalette,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let search = palette.search();
        if let Some(scroll) = &search.versions_scroll {
            return self.palette_version_list(search, scroll, window, cx);
        }
        let shortcuts = matches!(search.page, Page::Shortcuts);
        let chip = match &search.page {
            Page::Commands => None,
            Page::Shortcuts => Some("Change Shortcut"),
            Page::Picker(step) => Some(step.chip()),
            Page::CreateChoice(_) => Some("New Instance"),
        };
        let results = self.palette_results(search);
        let selected_index = search.selected.min(results.len().saturating_sub(1));
        let selected_item = results.get(selected_index);
        let destination_instance = match &search.page {
            Page::Picker(LibraryPicker::Destination(id)) => {
                self.instances.iter().find(|instance| &instance.id == id)
            }
            _ => None,
        };
        let mut previous_group = None;
        let rows = results.iter().cloned().enumerate().map(|(index, item)| {
            let group = item.group(shortcuts);
            let show_group = previous_group.replace(group) != Some(group);
            let selected = selected_index == index;
            let detail = item
                .command()
                .and_then(|command| self.settings.keybindings.display(command))
                .or_else(|| shortcuts.then(|| "None".to_owned()))
                .or_else(|| match &item {
                    PaletteItem::Target(target) => target.detail().map(str::to_owned),
                    PaletteItem::CreateOption(option) => option.detail(),
                    _ => None,
                });
            let id = item.id();
            let element = palette_row(id.clone(), selected)
                .accessibility_id(id)
                .role(Role::ListBoxOption)
                .aria_label(item.label().to_owned())
                .when_some(detail.as_ref(), |row, value| {
                    row.aria_description(if item.command().is_some() {
                        format!("Shortcut {value}")
                    } else {
                        value.clone()
                    })
                })
                .aria_selected(selected)
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(palette) = &mut this.palette
                        && palette.search().selected != index
                    {
                        palette.search_mut().selected = index;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().min_w_0().truncate().child(item.label().to_owned()))
                        .when_some(item.split_icon(), |row, key| {
                            row.child(inherited_glyph(key).size(px(14.)))
                        }),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when_some(detail, |row, value| {
                            row.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .ml_1()
                                    .text_size(px(12.))
                                    .opacity(0.8)
                                    .child(value),
                            )
                        })
                        .when(
                            shortcuts
                                || matches!(
                                    item,
                                    PaletteItem::ChangeShortcut
                                        | PaletteItem::Command(TabCommand::Rename)
                                        | PaletteItem::Command(TabCommand::Group(_))
                                        | PaletteItem::Command(TabCommand::Instance(_))
                                        | PaletteItem::InstanceCommand(_)
                                ),
                            |row| row.child(inherited_glyph("chevron-right").size(px(12.))),
                        ),
                );
            div()
                .flex_none()
                .when(show_group, |row| {
                    let heading = if let Page::CreateChoice(kind) = &search.page {
                        kind.title().to_owned()
                    } else {
                        match destination_instance {
                            Some(instance) if group == "Groups" => {
                                format!("Group for {}", instance.name)
                            }
                            _ => group.to_owned(),
                        }
                    };
                    row.child(
                        div()
                            .px(px(11.))
                            .pt(px(7.))
                            .pb(px(3.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color("commandPalette.mutedText"))
                            .truncate()
                            .child(heading),
                    )
                })
                .child(palette_action(
                    element,
                    move |this, window, cx| this.activate_palette_item(item.clone(), window, cx),
                    cx,
                ))
        });
        div()
            .flex()
            .flex_col()
            .pt(px(4.))
            .child(
                palette_field()
                    .gap(px(7.))
                    .pl(px(if chip.is_some() { 4. } else { 10. }))
                    .pr(px(6.))
                    .when_some(chip, |field, label| {
                        field.child(self.palette_back_chip(label, cx))
                    })
                    .when(chip.is_none(), |field| {
                        field.child(
                            glyph("search", color("commandPalette.searchIcon").into())
                                .size(px(14.)),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(search.input.clone()))
                    .when(!search.query.is_empty(), |field| {
                        field.child(palette_action(
                            div()
                                .id("clear-palette-search")
                                .role(Role::Button)
                                .aria_label("Clear search")
                                .size(px(15.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(color("commandPalette.badge"))
                                .child(inherited_glyph("close-tab").size(px(10.))),
                            |this, window, cx| {
                                if let Some(palette) = &this.palette {
                                    let input = palette.search().input.clone();
                                    input.update(cx, |input, cx| input.clear(window, cx));
                                    window.focus(&input.read(cx).focus_handle(), cx);
                                }
                            },
                            cx,
                        ))
                    }),
            )
            .child(
                div()
                    .id("command-palette-results")
                    .role(Role::ListBox)
                    .aria_label(match &search.page {
                        Page::Commands => "Commands",
                        Page::Shortcuts => "Shortcut actions",
                        Page::Picker(step) => step.search_label(),
                        Page::CreateChoice(kind) => kind.search_label(),
                    })
                    .mx(px(4.))
                    .mt(px(5.))
                    .pb(px(4.))
                    .max_h((window.viewport_size().height - px(151.)).clamp(px(48.), px(308.)))
                    .overflow_y_scroll()
                    .track_scroll(&search.scroll)
                    .children(rows)
                    .when(selected_item.is_none(), |list| {
                        list.child(
                            div()
                                .p_2()
                                .text_color(color("commandPalette.mutedText"))
                                .child(match &search.page {
                                    Page::Commands => "No matching commands",
                                    Page::Shortcuts => "No matching actions",
                                    Page::Picker(step) => step.empty(&search.query),
                                    Page::CreateChoice(_) => "No matching options",
                                }),
                        )
                    }),
            )
            .when(matches!(search.page, Page::Commands), |list| {
                list.child(
                    div()
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .px(px(6.))
                        .border_t_1()
                        .border_color(color("commandPalette.divider"))
                        .child(footer_action(
                            "palette-change-keybinding",
                            "Change Keybinding",
                            "⌘↩",
                            selected_item.and_then(PaletteItem::command).is_some(),
                            |this, item, window, cx| {
                                if let Some(command) = item.command() {
                                    this.edit_command_binding(command, window, cx);
                                }
                            },
                            cx,
                        ))
                        .child(footer_action(
                            "palette-run-command",
                            "Action",
                            "↩",
                            selected_item.is_some(),
                            Workspace::activate_palette_item,
                            cx,
                        )),
                )
            })
            .into_any_element()
    }

    fn palette_back_chip(&self, label: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let (id, name) = match &self.dialog {
            Some(Dialog::Shortcut(shortcut)) if shortcut.created.is_none() => {
                ("shortcut-close", "Cancel")
            }
            Some(Dialog::Remove {
                permanent_token: Some(_),
                ..
            }) => ("delete-fallback-cancel", "Cancel"),
            Some(Dialog::Remove { .. }) => ("delete-instance-cancel", "Cancel"),
            Some(Dialog::Add { .. }) if self.palette_archive_import() => {
                ("creation-import-cancel", "Cancel")
            }
            _ => ("palette-back", "Go back"),
        };
        let back = div()
            .id(id)
            .accessibility_id(id)
            .role(Role::Button)
            .aria_label(name)
            .flex_none()
            .px(px(7.))
            .rounded(palette_radius(7.))
            .bg(color("commandPalette.badge"))
            .font_weight(FontWeight::MEDIUM)
            .child(label);
        if self.busy
            && self.has_palette_form()
            && !(self.palette_archive_import()
                && (self.sheep.archive_download.is_some() || self.archive_can_cancel_extraction()))
        {
            super::view::disabled_control(back)
        } else {
            palette_action(back, Workspace::palette_back, cx)
        }
    }

    fn keybinding_editor(
        &self,
        palette: &CommandPalette,
        editor: &KeybindingEditor,
        cx: &Context<Self>,
    ) -> AnyElement {
        let command = editor.command;
        let bindings = &self.settings.keybindings;
        let is_default = bindings.is_default(command);
        let binding = bindings.display(command);
        div()
            .id("palette-keybinding-editor")
            .track_focus(&palette.editor_focus)
            .role(Role::Group)
            .aria_label(format!("Press a shortcut for {}", command.label()))
            .aria_description("Press Escape to go back")
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, _| {
                if let Some(editor) = this
                    .palette
                    .as_mut()
                    .and_then(|palette| palette.editor.as_mut())
                    && editor.held_key.as_ref() == Some(&event.keystroke.key)
                {
                    editor.held_key = None;
                }
            }))
            .flex()
            .flex_col()
            .py(px(4.0))
            .child(
                palette_field()
                    .gap(px(7.0))
                    .pl(px(4.0))
                    .pr(px(8.0))
                    .child(self.palette_back_chip(command.label(), cx))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(color("commandPalette.mutedText"))
                            .child(format!("Press a shortcut for {}", command.label())),
                    ),
            )
            .child(
                div()
                    .mx(px(4.0))
                    .mt(px(14.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(11.0))
                            .pb(px(5.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color("commandPalette.mutedText"))
                            .child(if binding.is_some() {
                                "Choose a Key to Remove It"
                            } else {
                                "No shortcut assigned"
                            }),
                    )
                    .when_some(binding, |list, binding| {
                        let element =
                            palette_row("palette-remove-keybinding", !editor.restore_selected)
                                .role(Role::Button)
                                .aria_label(format!("Remove {} shortcut", command.label()))
                                .child(binding)
                                .when(is_default, |row| {
                                    row.child(div().opacity(0.8).child("Default"))
                                });
                        list.child(palette_action(
                            element,
                            |this, _, cx| this.update_edited_binding(None, false, cx),
                            cx,
                        ))
                    })
                    .when(!is_default, |list| {
                        let element =
                            palette_row("palette-restore-keybinding", editor.restore_selected)
                                .role(Role::Button)
                                .aria_label(format!(
                                    "Restore default shortcut for {}",
                                    command.label()
                                ))
                                .child("Restore Default");
                        list.child(palette_action(
                            element,
                            |this, _, cx| this.update_edited_binding(None, true, cx),
                            cx,
                        ))
                    })
                    .when_some(editor.error.as_ref(), |list, error| {
                        list.child(
                            div()
                                .px(px(10.0))
                                .py(px(5.0))
                                .text_color(color("commandPalette.danger"))
                                .child(error.clone()),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn palette_radius(default: f32) -> gpui::Pixels {
    px(default * (number("commandPalette.borderRadius") / 16.))
}

fn palette_field() -> Div {
    div()
        .mx(px(4.0))
        .h(px(30.0))
        .rounded(palette_radius(12.))
        .bg(color("commandPalette.input"))
        .flex()
        .items_center()
}

fn palette_row_base(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.0))
        .px(px(10.0))
        .rounded(palette_radius(10.))
        .flex()
        .items_center()
        .justify_between()
}

fn palette_row(id: impl Into<gpui::ElementId>, selected: bool) -> Stateful<Div> {
    palette_row_base(id)
        .when(selected, |row| {
            row.bg(color("commandPalette.selection"))
                .text_color(color("commandPalette.selectedText"))
        })
        .when(!selected, |row| {
            row.hover(|style| style.bg(color("commandPalette.hover")))
        })
}

fn palette_action(
    element: Stateful<Div>,
    activate: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Clone + 'static,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let workspace = cx.weak_entity();
    let click = activate.clone();
    element
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            let _ = workspace.update(cx, |this, cx| activate(this, window, cx));
        })
}

fn footer_action(
    id: &'static str,
    label: &'static str,
    keys: &'static str,
    has_selection: bool,
    activate: fn(&mut Workspace, PaletteItem, &mut Window, &mut Context<Workspace>),
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded(palette_radius(5.))
        .px(px(4.0))
        .py(px(2.0))
        .text_size(px(11.0))
        .text_color(color("commandPalette.mutedText"))
        .child(label)
        .child(
            div()
                .px(px(4.0))
                .border_1()
                .border_color(color("commandPalette.keyBorder"))
                .rounded(palette_radius(4.))
                .line_height(px(15.0))
                .child(keys),
        )
        .when(has_selection, |element| {
            palette_action(
                element
                    .role(Role::Button)
                    .aria_label(label)
                    .hover(|style| style.bg(color("commandPalette.hover"))),
                move |this, window, cx| {
                    if let Some(command) = this.selected_palette_item() {
                        activate(this, command, window, cx);
                    }
                },
                cx,
            )
        })
}

pub(super) fn search_icon() -> Div {
    glyph("search", color("controls.searchIcon").into()).size(px(14.))
}
