use gpui::{Image, ImageFormat, ImageSource};
use std::{collections::BTreeMap, sync::Arc};

use crate::client::Instance;

pub(super) const SIDE: u32 = 18;

struct BuiltIn {
    id: &'static str,
    name: &'static str,
    aliases: &'static [&'static str],
    loader: Option<&'static str>,
    variants: [&'static [u8]; 6],
}

macro_rules! bundled_icon {
    ($id:literal, $name:literal, $aliases:expr, $loader:expr) => {
        bundled_icon!($id, $id, "", $name, $aliases, $loader)
    };
    ($id:literal, $folder:literal, $prefix:literal, $name:literal, $aliases:expr, $loader:expr) => {{
        macro_rules! asset {
            ($file:literal) => {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/resources/tab-icons/",
                    $folder,
                    "/",
                    $prefix,
                    $file
                ))
            };
        }
        BuiltIn {
            id: $id,
            name: $name,
            aliases: $aliases,
            loader: $loader,
            variants: [
                asset!("light.png"),
                asset!("light@2x.png"),
                asset!("light@3x.png"),
                asset!("dark.png"),
                asset!("dark@2x.png"),
                asset!("dark@3x.png"),
            ],
        }
    }};
}

static BUILT_INS: &[BuiltIn] = &[
    bundled_icon!("brick", "Brick", &["brick", "brick_legacy"], None),
    bundled_icon!("chicken", "Chicken", &["chicken", "chicken_legacy"], None),
    bundled_icon!("diamond", "Diamond", &["diamond", "diamond_legacy"], None),
    bundled_icon!(
        "enderpearl",
        "Ender pearl",
        &["enderpearl", "enderpearl_legacy"],
        None
    ),
    bundled_icon!("fabric", "Fabric", &["fabric", "fabricmc"], Some("fabric")),
    bundled_icon!("forge", "Forge", &["forge"], Some("forge")),
    bundled_icon!("gear", "Gear", &["gear", "gear_legacy"], None),
    bundled_icon!("gold", "Gold", &["gold", "gold_legacy"], None),
    bundled_icon!("grass", "Grass block", &["grass", "grass_legacy"], None),
    bundled_icon!("infinity", "Infinity", &["infinity"], None),
    bundled_icon!("launcher", "Marshmallow", &[], None),
    bundled_icon!(
        "neoforge",
        "NeoForge",
        &["neoforge", "neoforged"],
        Some("neoforge")
    ),
    bundled_icon!(
        "netherstar",
        "Nether star",
        &["netherstar", "netherstar_legacy"],
        None
    ),
    bundled_icon!("noir", "launcher", "noir-", "Noir", &[], None),
    bundled_icon!("planks", "Planks", &["planks", "planks_legacy"], None),
    bundled_icon!("quilt", "Quilt", &["quilt", "quiltmc"], Some("quilt")),
    bundled_icon!("stone", "Stone", &["stone", "stone_legacy"], None),
];

pub(super) struct Card {
    definition: &'static BuiltIn,
    variants: [Arc<Image>; 6],
}

impl Card {
    pub(super) fn name(&self) -> &str {
        self.definition.name
    }

    pub(super) fn image(&self, light: bool, scale: f32) -> ImageSource {
        let index = (if light { 0 } else { 3 }) + scale.ceil().clamp(1., 3.) as usize - 1;
        ImageSource::Image(self.variants[index].clone())
    }
}

pub(super) struct Catalogue {
    pub(super) cards: BTreeMap<String, Card>,
    pub(super) scale: f32,
}

impl Catalogue {
    pub(super) fn bundled() -> Self {
        let cards = BUILT_INS
            .iter()
            .map(|definition| {
                let variants = definition
                    .variants
                    .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())));
                (
                    definition.id.to_owned(),
                    Card {
                        definition,
                        variants,
                    },
                )
            })
            .collect();
        Self { cards, scale: 1. }
    }

    pub(super) fn automatic(&self, instance: &Instance) -> Option<&Card> {
        instance
            .loaders
            .iter()
            .find_map(|loader| {
                self.cards
                    .values()
                    .find(|card| card.definition.loader == Some(loader.as_str()))
            })
            .or_else(|| {
                self.cards.values().find(|card| {
                    card.definition
                        .aliases
                        .contains(&instance.icon_key.as_str())
                })
            })
    }
}
