use std::{
    borrow::Cow,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::client::WorkspaceStore;

use super::preview;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Model {
    Classic,
    Slim,
}

impl Model {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Slim => "Slim",
        }
    }

    pub(super) fn from_variant(variant: Option<&str>) -> Self {
        if variant.is_some_and(|variant| variant.eq_ignore_ascii_case("slim")) {
            Self::Slim
        } else {
            Self::Classic
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Skin {
    pub(super) name: Cow<'static, str>,
    pub(super) model: Model,
    source: Source,
}

#[derive(Clone, PartialEq, Eq)]
enum Source {
    Bundled {
        classic: &'static [u8],
        slim: &'static [u8],
    },
    Png(Arc<[u8]>),
}

impl Skin {
    pub(super) fn png(&self, model: Model) -> &[u8] {
        match (&self.source, model) {
            (Source::Bundled { classic, .. }, Model::Classic) => classic,
            (Source::Bundled { slim, .. }, Model::Slim) => slim,
            (Source::Png(bytes), _) => bytes,
        }
    }

    pub(super) fn from_png(name: String, model: Model, png: Vec<u8>) -> Option<Self> {
        preview::valid_skin(&png).then(|| Self {
            name: name.into(),
            model,
            source: Source::Png(png.into()),
        })
    }
}

macro_rules! skin {
    ($name:literal, $model:ident) => {
        Skin {
            name: Cow::Borrowed($name),
            model: Model::$model,
            source: Source::Bundled {
                classic: include_bytes!(concat!(
                    "../../../resources/skins/textures/",
                    $name,
                    "_Classic.png"
                )),
                slim: include_bytes!(concat!(
                    "../../../resources/skins/textures/",
                    $name,
                    "_Slim.png"
                )),
            },
        }
    };
}

pub(super) const BUNDLED: [Skin; 9] = [
    skin!("Steve", Classic),
    skin!("Alex", Slim),
    skin!("Ari", Slim),
    skin!("Efe", Slim),
    skin!("Kai", Classic),
    skin!("Makena", Slim),
    skin!("Noor", Classic),
    skin!("Sunny", Classic),
    skin!("Zuri", Classic),
];

pub(super) fn folder(configured: Option<&Path>) -> io::Result<PathBuf> {
    let directory = match configured {
        Some(path) => path.to_owned(),
        None => WorkspaceStore::root_path()?.join("Sheep/workspace/skins"),
    };
    fs::create_dir_all(&directory)?;
    Ok(directory)
}

pub(super) fn local_skins(configured: Option<&Path>) -> io::Result<Vec<Skin>> {
    let mut paths = fs::read_dir(folder(configured)?)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .collect::<Vec<_>>();
    paths.sort_by_key(|entry| entry.file_name());
    Ok(paths
        .into_iter()
        .filter_map(|entry| read(&entry.path()).ok())
        .collect())
}

pub(super) fn import(path: &Path, configured: Option<&Path>) -> io::Result<Skin> {
    let skin = read(path)?;
    let directory = folder(configured)?;
    let file = directory.join(format!("{}.png", skin.name));
    if let Ok(existing) = read(&file)
        && existing == skin
    {
        return Ok(existing);
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&directory)?;
    temporary.write_all(skin.png(skin.model))?;
    match temporary.persist_noclobber(&file) {
        Ok(_) => Ok(skin),
        Err(error) => Err(error.error),
    }
}

pub(super) fn export(skin: &Skin, model: Model, path: &Path) -> io::Result<()> {
    png_name(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Choose a destination folder."))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(skin.png(model))?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn read(path: &Path) -> io::Result<Skin> {
    let name = png_name(path)?;
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("Choose a PNG skin file."));
    }
    let mut png = Vec::new();
    fs::File::open(path)?
        .take(preview::MAX_SKIN_BYTES as u64 + 1)
        .read_to_end(&mut png)?;
    let lowercase = name.to_ascii_lowercase();
    let model = if lowercase.ends_with("-slim") || lowercase.ends_with("_slim") {
        Model::Slim
    } else {
        Model::Classic
    };
    Skin::from_png(name.to_owned(), model, png)
        .ok_or_else(|| io::Error::other("Choose a 64 × 64 or 64 × 32 Minecraft PNG skin."))
}

fn png_name(path: &Path) -> io::Result<&str> {
    path.file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| {
            !name.trim().is_empty()
                && name.len() <= 200
                && !name.contains(['/', '\\', ':'])
                && !name.chars().any(char::is_control)
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .ok_or_else(|| io::Error::other("Choose a skin file with a .png extension."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_skin_directory_is_used_for_import_listing_and_export() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("custom-slim.png");
        let directory = temp.path().join("wardrobe");
        fs::write(&input, BUNDLED[1].png(Model::Slim)).unwrap();
        let imported = import(&input, Some(&directory)).unwrap();
        let loaded = local_skins(Some(&directory)).unwrap();
        assert!(loaded.len() == 1 && loaded[0] == imported);
        assert!(
            local_skins(Some(&temp.path().join("another")))
                .unwrap()
                .is_empty()
        );
        let copy = folder(Some(&directory)).unwrap().join("copy.png");
        export(&imported, Model::Slim, &copy).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), fs::read(&input).unwrap());
        assert!(directory.join("custom-slim.png").is_file());
    }
}
