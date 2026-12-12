//! Only the finished cards cross the Studio boundary. Artwork and design presets
//! stay in the catalogue. A local folder can augment the embedded snapshot.
use gpui::{Image, ImageFormat, ImageSource};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io::Cursor, path::Path, sync::Arc};

use crate::client::Instance;

pub(super) const SIDE: u32 = 18;

const FILES: [&str; 6] = [
    "light.png",
    "light@2x.png",
    "light@3x.png",
    "dark.png",
    "dark@2x.png",
    "dark@3x.png",
];

type Bundle = (&'static str, &'static [u8], [&'static [u8]; 6]);

macro_rules! bundled_icon {
    ($id:literal) => {{
        macro_rules! asset {
            ($file:literal) => {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/resources/tab-icons/",
                    $id,
                    "/",
                    $file
                ))
            };
        }
        (
            $id,
            asset!("icon.json"),
            [
                asset!("light.png"),
                asset!("light@2x.png"),
                asset!("light@3x.png"),
                asset!("dark.png"),
                asset!("dark@2x.png"),
                asset!("dark@3x.png"),
            ],
        )
    }};
}

const BUNDLED: &[Bundle] = include!(concat!(env!("OUT_DIR"), "/tab_icons.rs"));

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Matches {
    instance_icons: Vec<String>,
    loaders: Vec<String>,
    modrinth: Vec<String>,
    curseforge: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    schema_version: u32,
    id: String,
    name: String,
    matches: Matches,
}

pub(super) struct Card {
    meta: Metadata,
    variants: [Arc<Image>; 6],
}

impl Card {
    pub(super) fn name(&self) -> &str {
        &self.meta.name
    }

    pub(super) fn image(&self, light: bool, scale: f32) -> ImageSource {
        let index = (if light { 0 } else { 3 }) + scale.ceil().clamp(1., 3.) as usize - 1;
        ImageSource::Image(self.variants[index].clone())
    }

    fn local(path: &Path) -> Option<Self> {
        let read = |file: &str| {
            let file = path.join(file);
            let info = fs::symlink_metadata(&file).ok()?;
            if !info.is_file() || info.len() > 128 * 1024 {
                return None;
            }
            fs::read(file).ok()
        };
        let meta: Metadata = serde_json::from_slice(&read("icon.json")?).ok()?;
        if meta.schema_version != 1
            || meta.name.trim().is_empty()
            || meta.id.is_empty()
            || path.file_name()?.to_str()? != meta.id
            || !meta
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        {
            return None;
        }
        let mut variants = Vec::new();
        for (i, file) in FILES.iter().enumerate() {
            let bytes = read(file)?;
            let scale = (i % 3 + 1) as u32;
            let reader =
                image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
            let side = SIDE * scale;
            if reader.into_dimensions().ok()? != (side, side) {
                return None;
            }
            // Validate all variants before replacing a working built-in.
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
            variants.push(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
        }
        Some(Self {
            meta,
            variants: variants.try_into().ok()?,
        })
    }
}

pub(super) struct Catalogue {
    pub(super) cards: BTreeMap<String, Card>,
    pub(super) scale: f32,
}

impl Catalogue {
    pub(super) fn bundled() -> Self {
        let mut cards = BTreeMap::new();
        for &(id, json, pngs) in BUNDLED {
            let meta: Metadata = serde_json::from_slice(json).expect("bundled tab icon metadata");
            assert_eq!(meta.id, id);
            assert_eq!(meta.schema_version, 1);
            let variants =
                pngs.map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())));
            cards.insert(id.to_owned(), Card { meta, variants });
        }
        Self { cards, scale: 1. }
    }

    pub(super) fn load_local(&mut self, directory: &Path) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|ty| ty.is_dir()) {
                if let Some(card) = Card::local(&entry.path()) {
                    self.cards.insert(card.meta.id.clone(), card);
                } else {
                    eprintln!("Skipping invalid tab icon {}", entry.path().display());
                }
            }
        }
    }

    pub(super) fn automatic(&self, instance: &Instance) -> Option<&Card> {
        self.match_card(
            &instance.pack_platform,
            &instance.pack_id,
            &instance.loaders,
            &instance.icon_key,
        )
    }

    fn match_card(
        &self,
        platform: &str,
        pack: &str,
        loaders: &[String],
        key: &str,
    ) -> Option<&Card> {
        let matches = |field: fn(&Matches) -> &Vec<String>, value: &str| {
            self.cards.values().find(|card| {
                field(&card.meta.matches)
                    .iter()
                    .any(|candidate| candidate == value)
            })
        };
        let project = match platform {
            "modrinth" => matches(|m| &m.modrinth, pack),
            "flame" | "curseforge" => matches(|m| &m.curseforge, pack),
            _ => None,
        };
        project
            .or_else(|| {
                loaders
                    .iter()
                    .find_map(|loader| matches(|m| &m.loaders, loader))
            })
            .or_else(|| matches(|m| &m.instance_icons, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::WorkspaceStore;

    #[test]
    fn catalogue_has_both_appearances_at_all_three_scales() {
        let icons = Catalogue::bundled();
        assert!(icons.cards.contains_key("launcher") && icons.cards.contains_key("grass"));
        for &(id, _, files) in BUNDLED {
            let card = &icons.cards[id];
            for (index, data) in files.iter().enumerate() {
                let scale = (index % 3 + 1) as u32;
                let ImageSource::Image(source) = card.image(index < 3, scale as f32) else {
                    panic!()
                };
                assert_eq!(&source.bytes, data);
                let image = image::load_from_memory(&source.bytes).unwrap();
                assert_eq!((image.width(), image.height()), (18 * scale, 18 * scale));
            }
        }
    }

    #[test]
    fn local_pack_match_wins_over_loader_then_instance_artwork() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("pack");
        fs::create_dir(&path).unwrap();
        let (_, _, images) = BUNDLED[0];
        for (file, bytes) in FILES.into_iter().zip(images) {
            fs::write(path.join(file), bytes).unwrap();
        }
        fs::write(path.join("icon.json"),r#"{"schemaVersion":1,"name":"Pack","id":"pack","matches":{"modrinth":["ABC"],"curseforge":["123"]}}"#).unwrap();
        let mut icons = Catalogue::bundled();
        icons.load_local(root.path());
        let select = |platform, id, loaders: &[String], key| {
            icons
                .match_card(platform, id, loaders, key)
                .map(|c| c.meta.id.as_str())
        };
        assert_eq!(
            select("modrinth", "ABC", &["fabric".into()], "grass"),
            Some("pack")
        );
        assert_eq!(
            select("flame", "123", &["forge".into()], "grass"),
            Some("pack")
        );
        assert_eq!(
            select("modrinth", "123", &["fabric".into()], "grass"),
            Some("fabric")
        );
        assert_eq!(select("", "", &[], "grass"), Some("grass"));
        assert_eq!(select("", "", &[], "unlisted"), None);
        fs::write(path.join("dark@2x.png"), images[0]).unwrap();
        assert!(Card::local(&path).is_none());
    }

    #[test]
    fn tab_choice_round_trips_without_altering_prism_or_other_preferences() {
        let root = tempfile::tempdir().unwrap();
        let prefs = WorkspaceStore::open_at(root.path().to_owned()).unwrap();
        prefs.save_sidebar_hidden(true).unwrap();
        let choices = BTreeMap::from([("test-instance".into(), "diamond".into())]);
        prefs.save_tab_icons(&choices).unwrap();
        let loaded = prefs.settings().unwrap();
        assert_eq!(loaded.tab_icons, choices);
        assert!(loaded.instance_sidebar_hidden);
        prefs.save_tab_icons(&BTreeMap::new()).unwrap();
        assert!(prefs.settings().unwrap().tab_icons.is_empty());
        assert_eq!(fs::read_dir(prefs.data).unwrap().count(), 0);
    }
}
