use std::io::Write;
use std::{
    env, fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::keybindings::TabKeybindings;

const CONFIG: &str = "launcher.cfg";
const SETTINGS: &str = "launcher-settings.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub uuid: String,
    pub id: String,
    pub name: String,
    pub icon_key: String,
    pub loaders: Vec<String>,
    pub path: PathBuf,
    pub game_root: PathBuf,
    pub instance_account_id: Option<String>,
    pub window_size: Option<[u32; 2]>,
    pub launch_maximized: bool,
    pub locked: bool,
    pub max_mib: Option<u64>,
    pub min_mib: Option<u64>,
    pub play_time: u64,
    pub show_time: bool,
    pub count_time: bool,
    pub last_launch: u64,
    pub console: Option<[bool; 3]>,
    pub version: Option<String>,
    pub group: Option<String>,
    pub can_link: bool,
    pub can_hard_link: bool,
    pub can_clone: bool,
    pub file_system: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct LauncherSettings {
    pub selected_instance: Option<String>,
    pub collapsed_groups: std::collections::BTreeSet<String>,
    pub instance_sidebar_hidden: bool,
    pub tab_icons: std::collections::BTreeMap<String, String>,
    pub keybindings: TabKeybindings,
}

#[derive(Clone)]
pub struct WorkspaceStore {
    pub(crate) root: PathBuf,
    pub(crate) data: PathBuf,
    pub(crate) custom_icons: std::collections::HashMap<String, PathBuf>,
}

impl WorkspaceStore {
    pub(crate) fn root_path() -> io::Result<PathBuf> {
        let home = env::home_dir()
            .filter(|home| home.is_absolute())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "Couldn’t locate the home folder.")
            })?;
        Ok(home.join("Library/Application Support/Minecraft Workspace"))
    }

    pub(crate) fn open_at(root: PathBuf) -> io::Result<Self> {
        if !existing_directory(&root)? {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&root)?;
        }
        let data = root.join("library");
        if !existing_directory(&data)? {
            fs::create_dir_all(&data)?;
        }
        Ok(Self {
            root,
            data,
            custom_icons: Default::default(),
        })
    }

    pub(crate) fn set_custom_icons(&mut self, icons: &[crate::backend::CustomIcon]) {
        self.custom_icons = icons
            .iter()
            .filter(|icon| icon.path.is_absolute())
            .map(|icon| (icon.key.clone(), icon.path.clone()))
            .collect();
    }

    pub fn settings(&self) -> io::Result<LauncherSettings> {
        let settings: LauncherSettings = match read_optional(self.root.join(SETTINGS))? {
            Some(contents) => serde_json::from_str(&contents)?,
            None => LauncherSettings::default(),
        };
        settings.keybindings.validate().map_err(io::Error::other)?;
        Ok(settings)
    }

    pub fn save_keybindings(&self, keybindings: &TabKeybindings) -> io::Result<()> {
        keybindings.validate().map_err(io::Error::other)?;
        self.save_setting("keybindings", keybindings)
    }

    pub fn save_selected_instance(&self, id: Option<&str>) -> io::Result<()> {
        self.save_setting("selected_instance", id)
    }

    pub fn save_sidebar_hidden(&self, hidden: bool) -> io::Result<()> {
        self.save_setting("instance_sidebar_hidden", hidden)
    }

    pub fn save_tab_icons(
        &self,
        icons: &std::collections::BTreeMap<String, String>,
    ) -> io::Result<()> {
        self.save_setting("tab_icons", icons)
    }

    fn save_setting(&self, key: &str, value: impl Serialize) -> io::Result<()> {
        let mut settings: serde_json::Map<String, serde_json::Value> =
            match read_optional(self.root.join(SETTINGS))? {
                Some(contents) => serde_json::from_str(&contents)?,
                None => serde_json::Map::new(),
            };
        settings.insert(key.into(), serde_json::to_value(value)?);
        self.write_settings(&settings)
    }

    fn write_settings(&self, settings: &impl Serialize) -> io::Result<()> {
        let file = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer_pretty(file.as_file(), settings)?;
        file.persist(self.root.join(SETTINGS))?;
        Ok(())
    }

    pub(crate) fn read_preferences(&self) -> io::Result<String> {
        Ok(read_optional(self.data.join(CONFIG))?.unwrap_or_default())
    }

    pub fn save_collapsed_groups(&self, names: &[String]) -> io::Result<()> {
        self.save_setting("collapsed_groups", names)
    }
}

pub(crate) fn existing_directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Expected a directory at {}.", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn read_optional(path: PathBuf) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn setting(contents: &str, name: &str) -> Option<String> {
    contents
        .trim_start_matches('\u{feff}')
        .lines()
        .rev()
        .filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| (key.trim() == name).then(|| decode_value(value)))
}

fn decode_value(value: &str) -> String {
    let mut escaped = false;
    let end = value
        .char_indices()
        .find_map(|(index, character)| {
            let comment = !escaped && character == '#';
            escaped = !escaped && character == '\\';
            comment.then_some(index)
        })
        .unwrap_or(value.len());
    let mut result = String::new();
    let mut chars = value[..end].trim().chars();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some('n') => result.push('\n'),
                Some('t') => result.push('\t'),
                Some(escaped) => result.push(escaped),
                None => break,
            },
            literal => result.push(literal),
        }
    }
    result
}

pub(crate) fn save_global_preferences(
    launcher: &WorkspaceStore,
    changes: &std::collections::BTreeMap<&'static str, String>,
) -> io::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let lock = fs::File::open(&launcher.data)?;
    lock.lock()?;
    let config = launcher.read_preferences()?;
    let mut temporary = tempfile::NamedTempFile::new_in(&launcher.data)?;
    for line in config.lines() {
        if !line
            .split_once('=')
            .is_some_and(|(name, _)| changes.contains_key(name.trim()))
        {
            writeln!(temporary, "{line}")?;
        }
    }
    for (name, value) in changes {
        writeln!(temporary, "{name}={}", encode(value))?;
    }
    temporary.persist(launcher.data.join("launcher.cfg"))?;
    Ok(())
}

fn encode(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('#', "\\#")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

pub(crate) fn format_duration(seconds: u64, without_days: bool) -> String {
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, minutes) => format!("{minutes}m {}s", seconds % 60),
        (hours, minutes) if hours >= 24 && !without_days => {
            format!("{}d {}h {minutes}m", hours / 24, hours % 24)
        }
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}
