use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::Arc,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::json;

use crate::backend::Backend;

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
    pub(super) filename: Option<String>,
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
            filename: None,
            source: Source::Png(png.into()),
        })
    }
}

macro_rules! skin {
    ($name:literal, $model:ident) => {
        Skin {
            name: Cow::Borrowed($name),
            model: Model::$model,
            filename: None,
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

#[derive(Deserialize)]
struct LocalSkin {
    filename: String,
    name: String,
    model: String,
    png: String,
}

impl LocalSkin {
    fn decode(self) -> Option<Skin> {
        if self.png.len() > preview::MAX_SKIN_BYTES.div_ceil(3) * 4 {
            return None;
        }
        let mut skin = Skin::from_png(
            self.name,
            Model::from_variant(Some(&self.model)),
            STANDARD.decode(self.png).ok()?,
        )?;
        skin.filename = Some(self.filename);
        Some(skin)
    }
}

#[derive(Deserialize)]
struct SkinPage {
    directory: PathBuf,
    items: Vec<LocalSkin>,
    next: String,
}

pub(super) async fn local_skins(backend: &Backend) -> Result<(PathBuf, Vec<Skin>), String> {
    let mut cursor = String::new();
    let mut skins = Vec::new();
    let mut directory = None;
    loop {
        let response = backend
            .request("skins.list", json!({"after": cursor}))
            .await?;
        let page: SkinPage = serde_json::from_value(response)
            .map_err(|error| format!("Couldn’t read the skins from Sheep. {error}"))?;
        if directory
            .as_ref()
            .is_some_and(|previous| previous != &page.directory)
            || page.next == cursor && !cursor.is_empty()
        {
            return Err("The skins folder changed while it was being listed.".into());
        }
        skins.extend(page.items.into_iter().filter_map(LocalSkin::decode));
        if page.next.is_empty() {
            return Ok((page.directory, skins));
        }
        directory = Some(page.directory);
        cursor = page.next;
    }
}

pub(super) async fn edit(
    backend: &Backend,
    method: &str,
    params: serde_json::Value,
) -> Result<Option<Skin>, String> {
    let response = backend.request(method, params).await?;
    if method == "skins.delete" {
        return Ok(None);
    }
    serde_json::from_value::<LocalSkin>(response)
        .ok()
        .and_then(LocalSkin::decode)
        .map(Some)
        .ok_or_else(|| "Couldn’t read the saved skin.".to_owned())
}

pub(super) async fn export(
    backend: &Backend,
    skin: &Skin,
    model: Model,
    path: &Path,
) -> Result<(), String> {
    backend
        .request(
            "skins.export",
            json!({"path": path, "png": STANDARD.encode(skin.png(model))}),
        )
        .await?;
    Ok(())
}
