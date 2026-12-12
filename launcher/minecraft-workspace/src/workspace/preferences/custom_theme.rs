use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

use serde::Deserialize;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{client::existing_directory, icons::IconLayer};

const DEFINITION: &str = "theme.json";
const PALETTE_BYTES: u64 = 1 << 20;
const ARCHIVE_BYTES: u64 = 16 << 20;
const ARCHIVE_FILES: usize = 256;
const ICON_ARCHIVE_BYTES: u64 = 64 << 20;
const ICON_ARCHIVE_FILES: usize = 4096;
const ICON_PARENT_LIMIT: usize = 32;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Kind {
    Colors,
    Icons,
}

impl Kind {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Colors => "Theme",
            Self::Icons => "IconTheme",
        }
    }

    pub(super) fn directory(self) -> &'static str {
        match self {
            Self::Colors => "themes",
            Self::Icons => "iconthemes",
        }
    }

    pub(super) fn default(self) -> &'static str {
        match self {
            Self::Colors => "dark",
            Self::Icons => "workspace",
        }
    }

    fn definition(self) -> &'static str {
        match self {
            Self::Colors => DEFINITION,
            Self::Icons => "index.theme",
        }
    }

    fn valid_id(self, id: &str) -> bool {
        !id.is_empty()
            && !id.starts_with('.')
            && !id.contains(['/', '\\', '\0', '\n', '\r'])
            && match self {
                Self::Colors => !["system", "bright", "dark"]
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(id)),
                Self::Icons => !id.eq_ignore_ascii_case("workspace"),
            }
    }

    fn read_name(self, root: &Path, id: &str) -> io::Result<String> {
        let name = match self {
            Self::Colors => load(root, id)?.name,
            Self::Icons => IconIndex::load(&folder(root, id, self)?)?.name,
        };
        Ok(name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| id.to_owned()))
    }

    fn archive_limits(self) -> (u64, usize) {
        match self {
            Self::Colors => (ARCHIVE_BYTES, ARCHIVE_FILES),
            Self::Icons => (ICON_ARCHIVE_BYTES, ICON_ARCHIVE_FILES),
        }
    }
}

fn builtin_theme(id: &str) -> Option<&'static str> {
    crate::icons::THEMES
        .iter()
        .copied()
        .find(|name| name.eq_ignore_ascii_case(id))
}

struct IconIndex {
    name: Option<String>,
    directories: Vec<String>,
    inherits: Vec<String>,
}

impl IconIndex {
    fn load(theme: &Path) -> io::Result<Self> {
        let mut input = String::new();
        theme_definition(&theme.join(Kind::Icons.definition()))?.read_to_string(&mut input)?;
        let mut sections = BTreeMap::<_, BTreeMap<_, _>>::new();
        let mut section = "";
        for line in input.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if let Some(heading) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                section = heading;
            } else if !line.starts_with(['#', ';'])
                && let Some((key, value)) = line.split_once('=')
            {
                sections
                    .entry(section)
                    .or_default()
                    .insert(key.trim(), value.trim());
            }
        }
        let index = sections
            .get("Icon Theme")
            .ok_or_else(|| invalid("The icon theme index needs an [Icon Theme] section."))?;
        if !index.contains_key("Directories") && !index.contains_key("ScaledDirectories") {
            return Err(invalid("The icon theme index needs a Directories entry."));
        }
        let list = |key| {
            index
                .get(key)
                .into_iter()
                .flat_map(|paths| paths.split([',', ';']))
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        let mut directories = list("Directories")
            .chain(list("ScaledDirectories"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        directories.sort_by_key(|directory| {
            let properties = sections.get(directory.as_str());
            let scalable = directory.split('/').next() == Some("scalable")
                || properties.and_then(|section| section.get("Type")).copied() == Some("Scalable");
            let size = properties
                .and_then(|section| section.get("Size"))
                .and_then(|size| size.parse::<u32>().ok())
                .or_else(|| directory.split_once('x')?.0.parse().ok());
            (!scalable, size.map_or(u32::MAX, |size| size.abs_diff(32)))
        });
        let mut seen = BTreeSet::new();
        directories.retain(|directory| seen.insert(directory.clone()));
        if directories.len() > ICON_ARCHIVE_FILES {
            return Err(invalid("The icon theme index lists too many directories."));
        }
        Ok(Self {
            name: index.get("Name").map(|name| (*name).to_owned()),
            directories,
            inherits: list("Inherits")
                .take(ICON_PARENT_LIMIT)
                .map(str::to_owned)
                .collect(),
        })
    }
}

pub(super) fn icon_sources_with_fallbacks(root: &Path, id: &str) -> io::Result<Vec<IconLayer>> {
    let mut pending = vec![id.to_owned()];
    let mut visited = BTreeSet::new();
    let mut layers = Vec::new();
    while let Some(name) = pending.pop() {
        if visited.len() == ICON_PARENT_LIMIT {
            break;
        }
        if !visited.insert(name.clone()) {
            continue;
        }
        let theme = folder(root, &name, Kind::Icons)
            .and_then(|path| path.canonicalize())
            .and_then(|path| {
                let index = IconIndex::load(&path)?;
                let assets = read_icon_directories(&path, &index)?;
                Ok((assets, index.inherits))
            });
        match theme {
            Ok((assets, inherits)) => {
                layers.push(IconLayer::Custom(assets));
                pending.extend(inherits.into_iter().rev());
            }
            Err(error) if name == id => return Err(error),
            Err(_) => {
                if let Some(builtin) = builtin_theme(&name) {
                    layers.push(IconLayer::Builtin(builtin));
                }
            }
        }
    }
    Ok(layers)
}

fn read_icon_directories(theme: &Path, index: &IconIndex) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut icons = BTreeMap::new();
    let mut entries = 0;
    for directory in &index.directories {
        let path = Path::new(directory);
        if path != Path::new(".")
            && (directory.contains('\\')
                || path
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_))))
        {
            continue;
        }
        let instances = path
            .components()
            .any(|part| part.as_os_str() == "instances");
        let Ok(path) = theme.join(path).canonicalize() else {
            continue;
        };
        if !path.starts_with(theme) {
            continue;
        }
        let mut candidates = BTreeMap::<String, PathBuf>::new();
        for file in fs::read_dir(path).into_iter().flatten().flatten() {
            entries += 1;
            if entries > ICON_ARCHIVE_FILES {
                return Err(invalid(
                    "The icon theme directories contain too many entries.",
                ));
            }
            let path = file.path();
            if let Some(name) = path.file_stem().and_then(|name| name.to_str())
                && matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("svg" | "png")
                )
                && file.file_type().is_ok_and(|kind| kind.is_file())
                && file
                    .metadata()
                    .is_ok_and(|meta| meta.len() <= PALETTE_BYTES)
            {
                let key = if instances {
                    format!("instances/{name}")
                } else {
                    name.to_owned()
                };
                if path.extension().is_some_and(|ext| ext == "svg") {
                    candidates.insert(key, path);
                } else {
                    candidates.entry(key).or_insert(path);
                }
            }
        }
        for (key, path) in candidates {
            icons.entry(key).or_insert(path);
        }
    }
    Ok(icons)
}

#[derive(Deserialize)]
pub(super) struct Definition {
    pub name: Option<String>,
    #[serde(default)]
    pub(super) launcher: serde_json::Value,
    #[serde(default)]
    colors: BTreeMap<String, serde_json::Value>,
    #[serde(default, rename = "logColors")]
    log_colors: BTreeMap<String, serde_json::Value>,
}

impl Definition {
    pub(super) fn palette(&self) -> BTreeMap<String, u32> {
        Self::read_colors(&self.colors)
    }

    pub(super) fn log_palette(&self) -> BTreeMap<String, u32> {
        Self::read_colors(&self.log_colors)
    }

    fn read_colors(colors: &BTreeMap<String, serde_json::Value>) -> BTreeMap<String, u32> {
        colors
            .iter()
            .filter_map(|(role, value)| {
                hex_color(value.as_str()?).map(|color| (role.clone(), color))
            })
            .collect()
    }
}

pub(super) fn hex_color(value: &str) -> Option<u32> {
    let hex = value.trim().strip_prefix('#')?;
    let color = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        3 => {
            let red = ((color >> 8) & 0xf) * 17;
            let green = ((color >> 4) & 0xf) * 17;
            let blue = (color & 0xf) * 17;
            Some((red << 16) | (green << 8) | blue)
        }
        6 | 8 => Some(color & 0xffffff),
        _ => None,
    }
}

pub(super) fn installed(root: &Path, kind: Kind) -> BTreeMap<String, String> {
    let mut themes = BTreeMap::new();
    if !existing_directory(root).is_ok_and(|exists| exists) {
        return themes;
    }
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        if let Some(id) = entry.file_name().to_str()
            && let Ok(name) = kind.read_name(root, id)
        {
            themes.insert(id.to_owned(), name);
        }
    }
    themes
}

pub(super) fn installed_colors(root: &Path) -> BTreeMap<String, Definition> {
    if !existing_directory(root).is_ok_and(|exists| exists) {
        return BTreeMap::new();
    }
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            let definition = load(root, &id).ok()?;
            Some((id, definition))
        })
        .collect()
}

fn theme_definition(path: &Path) -> io::Result<io::Take<File>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > PALETTE_BYTES {
        return Err(invalid(
            "The theme definition is too large or is not a regular file.",
        ));
    }
    Ok(File::open(path)?.take(PALETTE_BYTES + 1))
}

pub(super) fn load(root: &Path, id: &str) -> io::Result<Definition> {
    let folder = folder(root, id, Kind::Colors)?;
    Ok(serde_json::from_reader(theme_definition(
        &folder.join(DEFINITION),
    )?)?)
}

pub(super) fn folder(root: &Path, id: &str, kind: Kind) -> io::Result<PathBuf> {
    if !kind.valid_id(id) {
        return Err(invalid("Choose an installed custom theme."));
    }
    let folder = root.join(id);
    if !existing_directory(root)? || !existing_directory(&folder)? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The selected custom theme is missing.",
        ));
    }
    Ok(folder)
}

pub(super) fn classify(source: &Path) -> io::Result<Kind> {
    let (_, kind, _) = open_archive(source)?;
    Ok(kind)
}

fn open_archive(source: &Path) -> io::Result<(ZipArchive<File>, Kind, String)> {
    let metadata = fs::metadata(source)?;
    if !metadata.is_file() || metadata.len() > ICON_ARCHIVE_BYTES + PALETTE_BYTES {
        return Err(invalid("Choose a theme ZIP smaller than 65 MB."));
    }
    let archive = ZipArchive::new(File::open(source)?)?;
    if archive.len() > ICON_ARCHIVE_FILES {
        return Err(invalid("The theme archive has too many entries."));
    }
    let (kind, definition) = archive_type(&archive)?;
    let (bytes, files) = kind.archive_limits();
    if metadata.len() > bytes + PALETTE_BYTES {
        return Err(invalid("Choose a color theme ZIP smaller than 17 MB."));
    }
    if archive.len() > files {
        return Err(invalid("The theme archive has too many entries."));
    }
    Ok((archive, kind, definition))
}

fn archive_type<R: io::Read + io::Seek>(archive: &ZipArchive<R>) -> io::Result<(Kind, String)> {
    let definitions = archive
        .file_names()
        .filter_map(|name| {
            let path = Path::new(name);
            if name.ends_with('/')
                || name.contains('\\')
                || path
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
            {
                return None;
            }
            let depth = path.components().count();
            let kind = match path.file_name()?.to_str()? {
                "theme.json" if depth <= 2 || (depth == 3 && path.starts_with("themes")) => {
                    Kind::Colors
                }
                "index.theme" => Kind::Icons,
                _ => return None,
            };
            Some((kind, name, depth))
        })
        .collect::<Vec<_>>();
    let has_shallow = definitions.iter().any(|(_, _, depth)| *depth <= 2);
    let mut definitions = definitions
        .into_iter()
        .filter(|(_, _, depth)| !has_shallow || *depth <= 2);
    match (definitions.next(), definitions.next()) {
        (Some((kind, name, _)), None) => Ok((kind, name.to_owned())),
        _ => Err(invalid(
            "The archive needs one theme.json or index.theme in the theme folder.",
        )),
    }
}

pub(super) fn import(root: &Path, source: &Path, kind: Kind) -> io::Result<String> {
    let (mut archive, archive_kind, definition) = open_archive(source)?;
    if kind != archive_kind {
        return Err(invalid(&format!(
            "Choose a theme ZIP containing {}.",
            kind.definition()
        )));
    }
    let marker = kind.definition();
    let prefix = definition.strip_suffix(marker).unwrap_or_default();
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Custom");
    let proposed = Path::new(prefix)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(stem);
    if !kind.valid_id(proposed) {
        return Err(invalid("The theme folder name is reserved or invalid."));
    }

    if !existing_directory(root)? {
        fs::create_dir(root)?;
    }
    let stage = tempfile::Builder::new()
        .prefix(".theme-")
        .tempdir_in(root)?;
    let incoming = stage.path().join(proposed);
    fs::create_dir(&incoming)?;
    let (limit, _) = kind.archive_limits();
    let mut total = 0_u64;
    let mut seen = BTreeSet::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(relative) = entry.name().strip_prefix(prefix) else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        if relative.contains('\\') {
            return Err(invalid("The theme archive contains an unsafe path."));
        }
        let relative = Path::new(relative);
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
            || !seen.insert(relative.to_owned())
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(invalid(
                "The theme archive contains an unsafe or duplicate path.",
            ));
        }
        let destination = incoming.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(destination)?;
            continue;
        }
        if entry.size() > limit.saturating_sub(total) {
            return Err(invalid("The unpacked theme is too large."));
        }
        fs::create_dir_all(destination.parent().expect("theme file has a parent"))?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        let available = limit - total;
        let copied = io::copy(&mut (&mut entry).take(available + 1), &mut output)?;
        if copied > available {
            return Err(invalid("The unpacked theme is too large."));
        }
        total += copied;
    }
    kind.read_name(stage.path(), proposed)?;
    let first = if kind == Kind::Icons && builtin_theme(proposed).is_some() {
        2
    } else {
        1
    };
    for i in first.. {
        let id = if i == 1 {
            proposed.to_owned()
        } else {
            format!("{proposed} ({i})")
        };
        match rename_new(&incoming, &root.join(&id)) {
            Ok(()) => return Ok(id),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

// Normal export is lossless. Only the explicit Qt export flattens launcher
// roles, leaving the installed theme, stylesheet, and console colors intact.
pub(super) fn export_portable(root: &Path, id: &str, destination: &Path) -> io::Result<()> {
    use crate::workspace::theme;
    let file = folder(root, id, Kind::Colors)?.join(DEFINITION);
    let mut document: serde_json::Value = serde_json::from_reader(theme_definition(&file)?)?;
    let definition: Definition = serde_json::from_value(document.clone())?;
    let palette = definition.palette();
    let light = matches!(
        theme::appearance(&palette, &definition.launcher),
        gpui::WindowAppearance::Light
    );
    let resolved = theme::resolve(&palette, &definition.launcher, light);
    let map = document
        .as_object_mut()
        .ok_or_else(|| invalid("Expected a theme object."))?;
    map.remove("launcher");
    let colors = map
        .entry("colors")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| invalid("Expected a colors object."))?;
    for (role, path) in [
        ("Window", "window.background"),
        ("WindowText", "window.text"),
        ("Base", "window.surface"),
        ("AlternateBase", "sidebar.background"),
        ("Text", "window.text"),
        ("Button", "window.control"),
        ("ButtonText", "window.text"),
        ("BrightText", "window.danger"),
        ("Highlight", "commandPalette.selection"),
        ("HighlightedText", "commandPalette.selectedText"),
        ("Link", "window.accent"),
        ("ToolTipBase", "window.surface"),
        ("ToolTipText", "window.text"),
    ] {
        if resolved.is_overridden(path) || !palette.contains_key(role) {
            let rgb = u32::from(resolved.color(path)) >> 8;
            colors.insert(role.to_owned(), format!("#{rgb:06X}").into());
        }
    }
    let json = serde_json::to_vec_pretty(&document)?;
    if json.len() as u64 > PALETTE_BYTES {
        return Err(invalid("The exported theme definition is too large."));
    }
    write_archive(root, id, destination, Kind::Colors, Some(&json))
}

pub(super) fn export(root: &Path, id: &str, destination: &Path, kind: Kind) -> io::Result<()> {
    write_archive(root, id, destination, kind, None)
}

fn write_archive(
    root: &Path,
    id: &str,
    destination: &Path,
    kind: Kind,
    replacement: Option<&[u8]>,
) -> io::Result<()> {
    let theme = folder(root, id, kind)?;
    let parent = destination
        .parent()
        .ok_or_else(|| invalid("Choose a destination folder."))?;
    if parent.canonicalize()?.starts_with(theme.canonicalize()?) {
        return Err(invalid("Export outside the theme’s folder."));
    }
    let output = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = ZipWriter::new(output.reopen()?);
    let mut folders = vec![theme.clone()];
    let mut entries = 0;
    let mut total = 0;
    let (byte_limit, file_limit) = kind.archive_limits();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            entries += 1;
            if entries > file_limit {
                return Err(invalid("The theme contains too many entries."));
            }
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(&theme)
                    .expect("theme entry is inside theme");
                let name = Path::new(id).join(relative);
                zip.start_file(name.to_string_lossy(), SimpleFileOptions::default())?;
                let available = byte_limit - total;
                let bytes = match replacement {
                    Some(mut bytes) if relative == Path::new(DEFINITION) => {
                        io::copy(&mut bytes, &mut zip)?
                    }
                    _ => io::copy(&mut File::open(path)?.take(available + 1), &mut zip)?,
                };
                if bytes > available {
                    return Err(invalid("The exported theme is too large."));
                }
                total += bytes;
            }
        }
    }
    zip.finish()?.sync_all()?;
    output.persist(destination)?;
    Ok(())
}

// Copy through the same bounded archive reader as import. This keeps
// stylesheet resources, license files and unknown metadata together, without
// following symlinks or exposing a partially written theme in the gallery.
pub(super) fn duplicate(root: &Path, id: &str, system_light: bool) -> io::Result<String> {
    if matches!(id, "dark" | "bright" | "system") || super::schemes::preset(id).is_some() {
        return super::theme_editor::duplicate_builtin(root, id, system_light);
    }
    let original = load(root, id)?;
    let staging = tempfile::Builder::new()
        .prefix(".duplicate-")
        .tempdir_in(root)?;
    let archive = staging.path().join("copy.zip");
    export(root, id, &archive, Kind::Colors)?;
    let staged = import(staging.path(), &archive, Kind::Colors)?;
    let source = staging.path().join(staged);
    let file = source.join(DEFINITION);
    let mut definition: serde_json::Value = serde_json::from_reader(theme_definition(&file)?)?;
    if !definition.is_object() {
        return Err(invalid("Expected a theme object."));
    }
    let label = original
        .name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(id);
    for i in 1.. {
        let suffix = if i == 1 {
            " Copy".to_string()
        } else {
            format!(" Copy {i}")
        };
        let target = format!("{id}{suffix}");
        definition["name"] = serde_json::Value::String(format!("{label}{suffix}"));
        let bytes = serde_json::to_vec_pretty(&definition)?;
        if bytes.len() as u64 > PALETTE_BYTES {
            return Err(invalid("The copied theme definition is too large."));
        }
        fs::write(&file, bytes)?;
        match rename_new(&source, &root.join(&target)) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

pub(super) fn remove(root: &Path, id: &str, kind: Kind) -> io::Result<()> {
    let theme = folder(root, id, kind)?;
    let trash = root.join(".trash");
    if !existing_directory(&trash)? {
        fs::create_dir(&trash)?;
    }
    let staging = tempfile::Builder::new().tempdir_in(trash)?;
    rename_new(&theme, &staging.path().join(id))?;
    let _ = staging.keep();
    Ok(())
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// On macOS this is a single filesystem operation for both files and directories.
pub(super) fn rename_new(source: &Path, destination: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(source.as_os_str().as_bytes())?;
    let destination = CString::new(destination.as_os_str().as_bytes())?;
    // Both paths are NUL-terminated and remain live for the duration of the call.
    if unsafe { libc::renamex_np(source.as_ptr(), destination.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
