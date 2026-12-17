use std::{
    cell::Cell,
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use gpui::{
    App, Bounds, Context, Div, ElementId, Entity, EntityId, EntityInputHandler, FontWeight, Render,
    Role, ScrollHandle, SharedString, Stateful, TitlebarOptions, WeakEntity, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use serde_json::{Map, Value};

use super::{
    Preferences,
    custom_theme::{self, COLOR_FORMAT, DEFINITION, Kind, PALETTE_BYTES, hex_color, read_document},
    theme_v2, translate,
};
use crate::{
    CloseAuxiliaryWindow,
    client::existing_directory,
    workspace::{
        CloseTab, editor::button, input::TextInput, preferences::shell, scrollbar::with_scrollbar,
        theme,
    },
};

use super::custom_theme::rename_new;

#[path = "theme_editor/native.rs"]
mod native;
#[path = "theme_editor/simple.rs"]
mod simple;

thread_local! {
    static PREVIEW_OWNER: Cell<Option<EntityId>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Launcher,
    Widgets,
    Console,
}

impl Group {
    fn key(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Widgets => "colors",
            Self::Console => "logColors",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Launcher => "Launcher",
            Self::Widgets => "Widgets",
            Self::Console => "Console",
        }
    }

    fn roles(self) -> &'static [ColorRole] {
        match self {
            Self::Launcher => &[],
            Self::Widgets => WIDGETS,
            Self::Console => CONSOLE,
        }
    }
}

struct ColorRole {
    key: &'static str,
    label: &'static str,
    dark: u32,
    light: u32,
}

const fn role(key: &'static str, label: &'static str, dark: u32, light: u32) -> ColorRole {
    ColorRole {
        key,
        label,
        dark,
        light,
    }
}

const WIDGETS: &[ColorRole] = &[
    role("Window", "Window background", 0x15131d, 0xf3f3f3),
    role("WindowText", "Window text", 0xeee8f6, 0x211b28),
    role("Base", "Field and list background", 0x201d2b, 0xffffff),
    role("AlternateBase", "Alternate list rows", 0x16121f, 0xecebed),
    role("Text", "Field and list text", 0xeee8f6, 0x211b28),
    role("Button", "Button background", 0x292433, 0xf7f5f9),
    role("ButtonText", "Button text", 0xeee8f6, 0x211b28),
    role("Highlight", "Selection and accent", 0xa995ef, 0x7952bb),
    role("HighlightedText", "Selected text", 0x241123, 0xffffff),
    role("Link", "Links", 0xe766cc, 0x942875),
    role("ToolTipBase", "Tooltip background", 0x292433, 0xf7f5f9),
    role("ToolTipText", "Tooltip text", 0xeee8f6, 0x211b28),
    role("BrightText", "Bright text", 0xe9a3aa, 0x982841),
];

const CONSOLE: &[ColorRole] = &[
    role("Launcher", "Launcher messages", 0xeee8f6, 0x211b28),
    role("Message", "Game messages", 0xeee8f6, 0x211b28),
    role("Debug", "Debug messages", 0xeee8f6, 0x211b28),
    role("Warning", "Warnings", 0xeee8f6, 0x211b28),
    role("Error", "Errors", 0xeee8f6, 0x211b28),
    role("Fatal", "Fatal errors", 0xeee8f6, 0x211b28),
    role(
        "FatalHighlight",
        "Fatal error background",
        0x201d2b,
        0xffffff,
    ),
];

const LOG_SAMPLE: &[&str] = &[
    "[Launcher] Starting Minecraft",
    "[INFO] Loaded resource packs",
    "[DEBUG] Preparing game directory",
    "[WARN] Resource pack is out of date",
    "[ERROR] Could not load a resource",
    "[FATAL] Game exited unexpectedly",
];

type ColorEdits = BTreeMap<(&'static str, &'static str), Option<u32>>;

struct ThemeDocument {
    root: PathBuf,
    id: String,
    original: Value,
    name: String,
    built_in: bool,
}

impl ThemeDocument {
    fn new(root: PathBuf, light: bool) -> Self {
        let name = translate("Untitled Theme").to_string();
        Self {
            root,
            id: String::new(),
            original: theme_v2::new_document(&name, light),
            name,
            built_in: false,
        }
    }

    fn open(root: PathBuf, id: String, system_light: bool) -> io::Result<Self> {
        let preset = super::schemes::preset(&id);
        let builtin_name = match id.as_str() {
            "dark" | "" => Some("Dark"),
            "bright" => Some("Bright"),
            "system" => Some("System"),
            _ => preset.map(|p| p.name),
        };
        let built_in = builtin_name.is_some();
        let light =
            id == "bright" || (id == "system" && system_light) || preset.is_some_and(|p| p.light);
        let original = if let Some(name) = builtin_name {
            let base = preset.map_or_else(|| super::schemes::default_id(light), |p| p.id);
            theme_v2::from_preset(name, base, light)
        } else {
            let path = custom_theme::folder(&root, &id, Kind::Colors)?.join(DEFINITION);
            read_document(&path)?
        };
        let name = builtin_name.map_or_else(
            || {
                original
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or(&id)
                    .to_owned()
            },
            |name| name.to_owned(),
        );
        Ok(Self {
            root,
            id,
            original,
            name,
            built_in,
        })
    }

    fn stored_color(&self, group: Group, key: &str) -> Option<u32> {
        self.original
            .get(group.key())?
            .get(key)?
            .as_str()
            .and_then(hex_color)
    }

    fn edited(&self, edits: &ColorEdits, launcher_edits: &native::Edits) -> io::Result<Value> {
        let mut result = self.original.clone();
        for (&(group, key), &color) in edits {
            let section = result.as_object_mut().expect("theme document is an object");
            match color {
                Some(color) => {
                    let values = section
                        .entry(group)
                        .or_insert_with(|| Value::Object(Map::new()));
                    let values = values
                        .as_object_mut()
                        .ok_or_else(|| invalid("A theme color section is invalid."))?;
                    values.insert(key.to_owned(), Value::String(hex(color)));
                }
                None => {
                    if let Some(values) = section.get_mut(group).and_then(Value::as_object_mut) {
                        values.remove(key);
                    }
                }
            }
        }
        native::apply_edits(&mut result, launcher_edits)?;
        Ok(result)
    }

    fn save(
        &self,
        name: &str,
        edits: &ColorEdits,
        launcher_edits: &native::Edits,
    ) -> io::Result<String> {
        let mut result = self.edited(edits, launcher_edits)?;
        result["format"] = COLOR_FORMAT.into();
        self.save_document(name, result)
    }

    fn save_document(&self, name: &str, mut result: Value) -> io::Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(invalid("Enter a theme name without control characters."));
        }
        if self.built_in || self.id.is_empty() || name != self.name.trim() {
            result["name"] = Value::String(name.to_owned());
        }
        if theme_v2::is_v2(&result) {
            theme_v2::expand(&result)?;
        }
        let mut encoded = serde_json::to_vec_pretty(&result)?;
        encoded.push(b'\n');
        if encoded.len() as u64 > PALETTE_BYTES {
            return Err(invalid("The theme definition is too large."));
        }
        if self.built_in || self.id.is_empty() {
            return save_copy(&self.root, name, &encoded);
        }

        let folder = custom_theme::folder(&self.root, &self.id, Kind::Colors)?;
        let guard = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(&folder)?;
        guard.lock()?;
        let path = folder.join(DEFINITION);
        if read_document(&path)? != self.original {
            return Err(invalid(
                "The theme changed on disk. Reopen the editor to edit the latest version.",
            ));
        }
        if result != self.original {
            let mut pending = tempfile::NamedTempFile::new_in(&folder)?;
            pending
                .as_file()
                .set_permissions(fs::metadata(&path)?.permissions())?;
            pending.write_all(&encoded)?;
            pending.as_file().sync_all()?;
            pending.persist(&path).map_err(|error| error.error)?;
        }
        Ok(self.id.clone())
    }
}

fn save_copy(root: &Path, name: &str, bytes: &[u8]) -> io::Result<String> {
    if !existing_directory(root)? {
        match fs::create_dir(root) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                existing_directory(root)?;
            }
            result => result?,
        }
    }

    let mut base = String::new();
    for word in name.split(|character: char| !character.is_ascii_alphanumeric()) {
        if word.is_empty() || base.len() >= 80 {
            continue;
        }
        if !base.is_empty() {
            base.push('-');
        }
        let remaining = 80 - base.len();
        base.extend(
            word.bytes()
                .take(remaining)
                .map(|byte| char::from(byte.to_ascii_lowercase())),
        );
    }
    if base.is_empty() {
        base = "theme".into();
    }

    let staging = tempfile::Builder::new()
        .prefix(".theme-new-")
        .tempdir_in(root)?;
    let mut file = fs::File::create(staging.path().join(DEFINITION))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    for number in 1..=10_000 {
        let id = if number == 1 {
            base.clone()
        } else {
            format!("{base}-{number}")
        };
        if ["dark", "bright", "system"].contains(&id.as_str()) {
            continue;
        }
        match rename_new(staging.path(), &root.join(&id)) {
            Ok(()) => return Ok(id),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(invalid("Choose a more specific theme name."))
}

pub(super) fn duplicate_builtin(root: &Path, id: &str, system_light: bool) -> io::Result<String> {
    let doc = ThemeDocument::open(root.to_path_buf(), id.to_owned(), system_light)?;
    if !doc.built_in {
        return Err(invalid("Choose a built-in theme."));
    }
    doc.save_document(
        &format!("{} {}", translate(&doc.name), translate("Copy")),
        doc.original.clone(),
    )
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, translate(message).to_string())
}

fn hex(color: u32) -> String {
    format!("#{color:06X}")
}

fn typed_color(value: &str) -> Option<u32> {
    let value = value.trim();
    if value.starts_with('#') {
        hex_color(value)
    } else {
        hex_color(&format!("#{value}"))
    }
}

impl Preferences {
    pub(super) fn open_theme_editor(&mut self, id: String, cx: &mut Context<Self>) {
        let root = self.launcher.data.join(Kind::Colors.directory());
        let system_light = crate::macos::system_light();
        self.show_theme_editor(move || ThemeDocument::open(root, id, system_light), cx);
    }

    pub(super) fn new_theme_editor(&mut self, light: bool, cx: &mut Context<Self>) {
        let root = self.launcher.data.join(Kind::Colors.directory());
        self.show_theme_editor(move || Ok(ThemeDocument::new(root, light)), cx);
    }

    fn show_theme_editor(
        &mut self,
        load: impl FnOnce() -> io::Result<ThemeDocument> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let bounds = Bounds::centered(None, size(px(810.), px(640.)), cx);
        cx.spawn(async move |weak, cx| {
            let result = cx.background_executor().spawn(async move { load() }).await;
            let doc = match result {
                Ok(doc) => doc,
                Err(error) => {
                    let _ = weak.update(cx, |prefs, cx| {
                        prefs.notice = Some(error.to_string());
                        cx.notify();
                    });
                    return;
                }
            };
            let pending = cx.update(|app| {
                app.open_window(
                    WindowOptions {
                        titlebar: Some(TitlebarOptions {
                            title: Some(translate("Theme Editor")),
                            ..Default::default()
                        }),
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        window_min_size: Some(size(px(685.), px(510.))),
                        is_minimizable: false,
                        ..Default::default()
                    },
                    move |window, app| {
                        crate::macos::configure_settings_window(window);
                        app.new(|cx| {
                            let editor = cx.weak_entity();
                            window.on_window_should_close(cx, move |_, app| {
                                editor
                                    .update(app, |editor: &mut ThemeEditor, cx| {
                                        if editor.document.is_none() {
                                            return false;
                                        }
                                        stop_preview(cx.entity_id(), cx);
                                        true
                                    })
                                    .unwrap_or(true)
                            });
                            let mut doc = doc;
                            if doc.built_in {
                                doc.name =
                                    format!("{} {}", translate(&doc.name), translate("Copy"));
                            }
                            ThemeEditor::new(doc, owner, cx)
                        })
                    },
                )
            });
            if let Err(error) = pending.await {
                let _ = weak.update(cx, |prefs, cx| {
                    prefs.notice = Some(error.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

struct ThemeEditor {
    background: Option<gpui::WindowBackgroundAppearance>,
    document: Option<ThemeDocument>,
    owner: WeakEntity<Preferences>,
    name: Entity<TextInput>,
    entry: Entity<TextInput>,
    group: Group,
    native: native::NativeEditor,
    simple: Option<simple::SimpleEditor>,
    index: usize,
    edits: ColorEdits,
    staged_entry: String,
    error: Option<String>,
    roles_scroll: ScrollHandle,
    preview_scroll: ScrollHandle,
}

impl ThemeEditor {
    fn new(doc: ThemeDocument, owner: WeakEntity<Preferences>, cx: &mut Context<Self>) -> Self {
        let name = input(&doc.name, "Theme name", "theme-name", cx);
        let entry = input("", "Hex color", "theme-hex-color", cx);
        let simple =
            theme_v2::is_v2(&doc.original).then(|| simple::SimpleEditor::new(&doc.original, cx));
        let native = if simple.is_some() {
            native::NativeEditor::empty()
        } else {
            native::NativeEditor::new(&doc.original, cx)
        };
        let entity_id = cx.entity_id();
        cx.on_release(move |_, cx| stop_preview(entity_id, cx))
            .detach();
        Self {
            background: None,
            document: Some(doc),
            owner,
            name,
            entry,
            group: Group::Launcher,
            native,
            simple,
            index: 0,
            edits: BTreeMap::new(),
            staged_entry: String::new(),
            error: None,
            roles_scroll: ScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
        }
    }

    fn role(&self) -> &'static ColorRole {
        &self.group.roles()[self.index]
    }

    fn doc(&self) -> &ThemeDocument {
        self.document.as_ref().expect("editing requires a theme")
    }

    fn stored(&self, group: Group, role: &ColorRole) -> Option<u32> {
        self.edits
            .get(&(group.key(), role.key))
            .copied()
            .unwrap_or_else(|| self.doc().stored_color(group, role.key))
    }

    fn widget_default(&self, role: &ColorRole, window: Option<u32>) -> u32 {
        let light = window.is_some_and(is_light);
        if light { role.light } else { role.dark }
    }

    fn preview_color(&self, group: Group, role: &ColorRole, cx: &Context<Self>) -> Option<u32> {
        if self.group == group && self.role().key == role.key {
            let value = self.entry.read(cx).value();
            if value != self.staged_entry {
                if group == Group::Console && value.trim().is_empty() {
                    return None;
                }
                if let Some(color) = typed_color(value) {
                    return Some(color);
                }
            }
        }
        self.stored(group, role)
    }

    fn color(&self, group: Group, role: &ColorRole, cx: &Context<Self>) -> u32 {
        self.preview_color(group, role, cx)
            .unwrap_or_else(|| self.default_color(group, role, cx))
    }

    fn default_color(&self, group: Group, role: &ColorRole, cx: &Context<Self>) -> u32 {
        match group {
            Group::Launcher => unreachable!("launcher colors use the native theme"),
            Group::Widgets => {
                self.widget_default(role, self.preview_color(Group::Widgets, &WIDGETS[0], cx))
            }
            Group::Console => self.color(
                Group::Widgets,
                if role.key == "FatalHighlight" {
                    &WIDGETS[2]
                } else {
                    &WIDGETS[4]
                },
                cx,
            ),
        }
    }

    fn reload_entry(&mut self, cx: &mut Context<Self>) {
        let role = self.role();
        self.staged_entry = self.stored(self.group, role).map(hex).unwrap_or_else(|| {
            if self.group == Group::Widgets {
                hex(self.widget_default(role, self.stored(Group::Widgets, &WIDGETS[0])))
            } else {
                String::new()
            }
        });
        self.entry = input(&self.staged_entry, "Hex color", "theme-hex-color", cx);
        cx.notify();
    }

    fn stage_entry(&mut self, cx: &mut Context<Self>) -> bool {
        if self.group == Group::Launcher {
            return true;
        }
        let value = self.entry.read(cx).value().to_owned();
        if value == self.staged_entry {
            return true;
        }
        let color = if value.trim().is_empty() && self.group == Group::Console {
            None
        } else if let Some(color) = typed_color(&value) {
            Some(color)
        } else {
            self.error = Some(translate("Enter a hexadecimal color such as #A995EF.").to_string());
            cx.notify();
            return false;
        };
        let key = (self.group.key(), self.role().key);
        if color == self.doc().stored_color(self.group, self.role().key) {
            self.edits.remove(&key);
        } else {
            self.edits.insert(key, color);
        }
        self.error = None;
        self.staged_entry = value;
        true
    }

    fn select_role(&mut self, group: Group, index: usize, cx: &mut Context<Self>) {
        if (self.group != group || (group != Group::Launcher && self.index != index))
            && self.stage_entry(cx)
        {
            if self.group != group {
                self.roles_scroll.set_offset(Default::default());
                self.preview_scroll.set_offset(Default::default());
            }
            self.group = group;
            self.index = index;
            self.error = None;
            if group != Group::Launcher {
                self.reload_entry(cx);
            }
            self.changed(cx);
        }
    }

    fn set_entry(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.entry.update(cx, |field, cx| {
            let len = field.value().encode_utf16().count();
            field.replace_text_in_range(Some(0..len), value, window, cx);
        });
        self.error = None;
        self.stage_entry(cx);
        self.changed(cx);
    }

    fn reset_color(&mut self, cx: &mut Context<Self>) {
        let role = self.role();
        let key = (self.group.key(), role.key);
        if self.doc().stored_color(self.group, role.key).is_some() {
            self.edits.insert(key, None);
        } else {
            self.edits.remove(&key);
        }
        self.error = None;
        self.reload_entry(cx);
        self.changed(cx);
    }

    fn resolved(&self, cx: &Context<Self>) -> theme::Resolved {
        let doc = self.doc();
        if let Some(simple) = &self.simple {
            let draft = simple.draft(&doc.original, cx);
            return theme_v2::resolve(&draft).unwrap_or_else(|_| {
                theme_v2::resolve(&theme_v2::new_document(&doc.name, simple.light))
                    .expect("new theme defaults resolve")
            });
        }
        let mut colors = self.edits.clone();
        if self.group != Group::Launcher {
            let role = self.role();
            let color = self.preview_color(self.group, role, cx);
            if self.stored(self.group, role) != color {
                colors.insert((self.group.key(), role.key), color);
            }
        }
        let launcher_edits = self
            .native
            .edits(&doc.original, false, cx)
            .unwrap_or_default();
        let merged = doc.edited(&colors, &launcher_edits);
        let document = merged.as_ref().unwrap_or(&doc.original);
        let palette = document_colors(document, "colors");
        let launcher = native::section(document);
        let light = matches!(
            theme::appearance(&palette, launcher),
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
        );
        theme::resolve_with_accent(&palette, launcher, light, theme::accent())
            .with_log_palette(document_colors(document, "logColors"))
    }

    fn changed(&self, cx: &mut Context<Self>) {
        if self.document.is_some() && owns_preview(cx.entity_id()) {
            theme::preview(Some(self.resolved(cx)), cx);
        }
        cx.notify();
    }

    fn toggle_preview(&self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        if owns_preview(id) {
            stop_preview(id, cx);
        } else {
            PREVIEW_OWNER.set(Some(id));
            theme::preview(Some(self.resolved(cx)), cx);
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.is_none() || !self.stage_entry(cx) {
            return;
        }
        let name = self.name.read(cx).value().to_owned();
        if let Some(simple) = &mut self.simple {
            if let Some(field) = simple.invalid_field(cx) {
                simple.show(field);
                self.roles_scroll.set_offset(Default::default());
                self.preview_scroll.set_offset(Default::default());
                self.error = Some(simple::field_error(field));
                cx.notify();
                return;
            }
            let doc = self.document.as_ref().expect("editing requires a theme");
            let draft = simple.draft(&doc.original, cx);
            self.persist(window, cx, move |doc| doc.save_document(&name, draft));
            return;
        }
        let launcher_edits = match self.native.edits(&self.doc().original, true, cx) {
            Ok(edits) => edits,
            Err(error) => {
                self.group = Group::Launcher;
                self.native.select(error.component);
                self.roles_scroll.set_offset(Default::default());
                self.preview_scroll.set_offset(Default::default());
                self.error = Some(error.message);
                cx.notify();
                return;
            }
        };
        let edits = self.edits.clone();
        self.persist(window, cx, move |doc| {
            doc.save(&name, &edits, &launcher_edits)
        });
    }

    fn persist(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        save: impl FnOnce(&ThemeDocument) -> io::Result<String> + Send + 'static,
    ) {
        let doc = self.document.take().expect("editing requires a theme");
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let (doc, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = save(&doc);
                    (doc, result)
                })
                .await;
            let _ = weak.update_in(cx, |editor, window, cx| match result {
                Ok(id) => {
                    stop_preview(cx.entity_id(), cx);
                    let _ = editor.owner.update(cx, |prefs, cx| {
                        let was_active = prefs.active_theme(cx) == id;
                        prefs.invalidate_theme_gallery();
                        prefs.set("Theme", &id, cx);
                        if was_active {
                            super::apply_appearance(&prefs.launcher, cx);
                        }
                        prefs.notice = Some(translate("Theme saved.").to_string());
                    });
                    window.remove_window();
                }
                Err(error) => {
                    editor.document = Some(doc);
                    editor.error = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn document_colors(document: &Value, key: &str) -> BTreeMap<String, u32> {
    document
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(role, value)| hex_color(value.as_str()?).map(|color| (role.clone(), color)))
        .collect()
}

fn owns_preview(id: EntityId) -> bool {
    PREVIEW_OWNER.get() == Some(id)
}

fn stop_preview(id: EntityId, cx: &mut App) {
    if owns_preview(id) {
        PREVIEW_OWNER.set(None);
        theme::preview(None, cx);
    }
}

fn input(
    value: &str,
    label: &'static str,
    id: &'static str,
    cx: &mut Context<ThemeEditor>,
) -> Entity<TextInput> {
    let input = cx.new(|cx| {
        TextInput::new(value, translate(label), cx)
            .inset()
            .accessible_label(translate(label))
            .accessible_id(id)
    });
    cx.observe(&input, |this, _, cx| this.changed(cx)).detach();
    input
}

fn list_row(id: impl Into<ElementId>, label: SharedString, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_2()
        .min_h(px(30.))
        .rounded(px(5.))
        .border_1()
        .border_color(gpui::transparent_black())
        .when(selected, |row| {
            row.bg(theme::color("window.selection"))
                .border_color(theme::color("controls.textSelection"))
        })
        .hover(|row| row.bg(theme::color("controls.buttonHover")))
        .focus_visible(|row| row.border_color(theme::color("controls.focus")))
}

impl ThemeEditor {
    fn roles(&self, cx: &Context<Self>) -> Div {
        let list = div()
            .id(match self.group {
                Group::Launcher => unreachable!("launcher sections use the component list"),
                Group::Widgets => "widget-role-list",
                Group::Console => "console-role-list",
            })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.roles_scroll)
            .pr_2()
            .children(self.group.roles().iter().enumerate().map(|(index, role)| {
                let group = self.group;
                let label = translate(role.label);
                let selected = self.index == index;
                list_row(("color-role", index), label.clone(), selected)
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(swatch(self.color(group, role, cx), 19.))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_role(group, index, cx)))
            }));
        theme::sidebar_panel()
            .flex_1()
            .max_h(px(10. + 30. * self.group.roles().len() as f32))
            .p_1()
            .child(with_scrollbar(
                "theme-roles-scrollbar",
                &self.roles_scroll,
                list,
            ))
    }

    fn picker(&self, cx: &Context<Self>) -> Div {
        let role = self.role();
        let group = self.group;
        let color = self.color(group, role, cx);
        let has_override =
            self.stored(group, role).is_some() || self.entry.read(cx).value() != self.staged_entry;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(8.))
            .border_1()
            .border_color(theme::color("controls.divider"))
            .bg(theme::color("controls.card"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(swatch(color, 26.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(translate(role.label)),
                    )
                    .child(div().w(px(104.)).child(self.entry.clone()))
                    .child(
                        button("reset-color", "Reset", has_override)
                            .on_click(cx.listener(|this, _, _, cx| this.reset_color(cx))),
                    ),
            )
            .child(self.swatches(color, None, cx))
    }

    fn swatches(&self, color: u32, native: Option<(&'static str, u8)>, cx: &Context<Self>) -> Div {
        let rows = [
            (0.25, 1.0),
            (0.52, 1.0),
            (0.76, 1.0),
            (1.0, 0.95),
            (1.0, 0.68),
            (0.74, 0.42),
        ];
        div().flex().flex_col().gap_1().children(
            std::iter::once(
                (0..12)
                    .map(|column| {
                        let gray = 255 - 255 * column / 11;
                        gray * 0x010101
                    })
                    .collect::<Vec<_>>(),
            )
            .chain(rows.into_iter().map(|(saturation, value)| {
                (0..12)
                    .map(|column| hsv(column as f32 / 12., saturation, value))
                    .collect()
            }))
            .enumerate()
            .map(|(row, colors)| {
                div()
                    .flex()
                    .gap_1()
                    .children(colors.into_iter().enumerate().map(|(column, value)| {
                        let name: SharedString = hex(value).into();
                        div()
                            .id(("palette-color", row * 12 + column))
                            .role(Role::Button)
                            .aria_label(name.clone())
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .flex_1()
                            .h(px(15.))
                            .bg(gpui::rgb(value))
                            .rounded(px(3.))
                            .border_2()
                            .border_color(if value == color {
                                contrast(value)
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(move |swatch| swatch.border_color(contrast(value)))
                            .focus_visible(move |swatch| swatch.border_color(contrast(value)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some((path, alpha)) = native {
                                    this.native.pick(path, value, alpha, cx);
                                    this.changed(cx);
                                } else {
                                    this.set_entry(&name, window, cx);
                                }
                            }))
                    }))
            }),
        )
    }

    fn preview(&self, cx: &Context<Self>) -> Div {
        let widget = |index| gpui::rgb(self.color(Group::Widgets, &WIDGETS[index], cx));
        let text_line = |message| div().px_2().py_0p5().child(translate(message));
        let sample = if self.group == Group::Widgets {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .bg(widget(0))
                .text_color(widget(1))
                .child(text_line("Example instance").font_weight(FontWeight::SEMIBOLD))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .rounded(px(4.))
                        .bg(widget(2))
                        .text_color(widget(4))
                        .child(text_line("Instance list"))
                        .child(text_line("Resource packs").bg(widget(3)))
                        .child(
                            text_line("Selected world")
                                .bg(widget(7))
                                .text_color(widget(8)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            text_line("Launch")
                                .rounded(px(4.))
                                .bg(widget(5))
                                .text_color(widget(6)),
                        )
                        .child(
                            text_line("Instance folder")
                                .text_color(widget(9))
                                .underline(),
                        )
                        .child(
                            text_line("Tooltip")
                                .rounded(px(4.))
                                .bg(widget(10))
                                .text_color(widget(11)),
                        )
                        .child(text_line("Alert").text_color(widget(12))),
                )
        } else {
            div().p_2().bg(widget(2)).font_family("Menlo").children(
                LOG_SAMPLE.iter().enumerate().map(|(index, text)| {
                    div()
                        .px_2()
                        .py_0p5()
                        .text_color(gpui::rgb(self.color(Group::Console, &CONSOLE[index], cx)))
                        .when(index == 5, |line| {
                            line.bg(gpui::rgb(self.color(Group::Console, &CONSOLE[6], cx)))
                        })
                        .child(*text)
                }),
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(
                div()
                    .text_color(theme::color("window.mutedText"))
                    .child(translate("Preview")),
            )
            .child(
                div()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(theme::color("controls.divider"))
                    .child(sample),
            )
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let view = div()
            .when_some(theme::font_family(), |root, family| {
                root.font_family(family)
            })
            .size_full()
            .key_context("AuxiliaryWindow")
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(theme::color("window.background"))
            .text_color(theme::color("controls.text"))
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                if this.document.is_some() {
                    stop_preview(cx.entity_id(), cx);
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(|this, _: &CloseAuxiliaryWindow, window, cx| {
                if this.document.is_some() {
                    stop_preview(cx.entity_id(), cx);
                    window.remove_window();
                }
            }));
        let Some(doc) = self.document.as_ref() else {
            let label = translate("Saving theme…");
            let saving = view.child(
                div()
                    .id("theme-saving")
                    .accessibility_id("theme-saving")
                    .role(Role::Status)
                    .aria_label(label.clone())
                    .child(label),
            );
            return saving;
        };
        let can_save = !self.name.read(cx).value().trim().is_empty();
        let save = if doc.built_in { "Save Copy…" } else { "Save" };
        let previewing = owns_preview(cx.entity_id());
        let (tabs, body) = if self.simple.is_some() {
            (self.simple_tabs(cx), self.simple_body(window, cx))
        } else {
            (self.legacy_tabs(cx), self.legacy_body(window, cx))
        };
        let header = |region| {
            theme::dim_inactive_chrome(region, window, theme::color("window.background"), 0.)
        };
        view.child(header(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translate("Theme name")),
                )
                .child(div().max_w(px(375.)).flex_1().child(self.name.clone())),
        ))
        .child(header(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(tabs)
                .child(div().flex_1())
                .child(shell::action(
                    button("toggle-live-theme-preview", "Live Preview", true)
                        .aria_toggled(if previewing {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .when(previewing, |toggle| {
                            toggle
                                .bg(theme::color("window.selection"))
                                .border_color(theme::color("controls.textSelection"))
                        }),
                    "toggle-live-theme-preview",
                    true,
                    cx,
                    |this, _, cx| this.toggle_preview(cx),
                )),
        ))
        .child(body)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_color(theme::color("window.danger"))
                        .when_some(self.error.clone(), |view, error| {
                            view.child(
                                div()
                                    .id("theme-editor-error")
                                    .accessibility_id("theme-editor-error")
                                    .role(Role::Alert)
                                    .aria_label(error.clone())
                                    .child(error),
                            )
                        }),
                )
                .child(shell::action(
                    button("cancel-theme", "Cancel", true),
                    "cancel-theme",
                    true,
                    cx,
                    |_, window, cx| {
                        stop_preview(cx.entity_id(), cx);
                        window.remove_window();
                    },
                ))
                .child(shell::action(
                    button("save-theme", save, can_save).bg(theme::color("window.selection")),
                    "save-theme",
                    can_save,
                    cx,
                    Self::save,
                )),
        )
    }
}

impl ThemeEditor {
    fn legacy_tabs(&self, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("legacy-theme-editor-sections")
            .accessibility_id("legacy-theme-editor-sections")
            .role(Role::TabList)
            .aria_label(translate("Theme editor sections"))
            .flex()
            .items_center()
            .gap_2()
            .children(
                [Group::Launcher, Group::Widgets, Group::Console].map(|group| {
                    let id = format!("legacy-theme-{}", group.key());
                    let active = self.group == group;
                    shell::action(
                        button(group.key(), group.label(), true)
                            .role(Role::Tab)
                            .aria_selected(active)
                            .when(active, |tab| {
                                tab.bg(theme::color("window.selection"))
                                    .border_color(theme::color("controls.textSelection"))
                            }),
                        id,
                        true,
                        cx,
                        move |this, _, cx| this.select_role(group, 0, cx),
                    )
                }),
            )
    }

    fn legacy_body(&self, window: &Window, cx: &Context<Self>) -> Div {
        let (left, right) = if self.group == Group::Launcher {
            (
                self.components(cx),
                self.launcher_panel(&self.resolved(cx), cx),
            )
        } else {
            (
                self.roles(cx),
                with_scrollbar(
                    "theme-preview-scrollbar",
                    &self.preview_scroll,
                    div()
                        .id("theme-preview-and-palette")
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .min_h_0()
                        .min_w_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.preview_scroll)
                        .pr_3()
                        .child(self.picker(cx).flex_none())
                        .child(self.preview(cx).flex_none()),
                ),
            )
        };
        div()
            .min_h_0()
            .flex_1()
            .flex()
            .gap_3()
            .child(theme::dim_inactive_chrome(
                div()
                    .flex_none()
                    .w(if window.viewport_size().width < px(740.) {
                        px(166.)
                    } else {
                        px(205.)
                    })
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(left),
                window,
                theme::color("window.background"),
                0.,
            ))
            .child(right)
    }
}

fn swatch(color: u32, size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(4.))
        .border_1()
        .border_color(theme::color("controls.swatchBorder"))
        .bg(gpui::rgb(color))
}

fn contrast(color: u32) -> gpui::Hsla {
    gpui::rgb(if is_light(color) { 0x000000 } else { 0xffffff }).into()
}

fn is_light(color: u32) -> bool {
    let light = 299 * ((color >> 16) & 0xff) + 587 * ((color >> 8) & 0xff) + 114 * (color & 0xff);
    light >= 140_000
}

fn hsv(hue: f32, saturation: f32, value: f32) -> u32 {
    let channel = |offset: f32| {
        let sector = (hue * 6. + offset) % 6.;
        let tint = sector.min(4. - sector).clamp(0., 1.);
        (255. * value * (1. - saturation * tint)).round() as u32
    };
    channel(5.) << 16 | channel(3.) << 8 | channel(1.)
}
