use gpui::{
    AnyElement, AssetSource, Div, Hsla, ImageSource, Img, SharedString, canvas, div, img,
    prelude::*, px,
};
use std::{borrow::Cow, cell::RefCell, collections::BTreeMap, path::PathBuf};

mod cards;
mod registry;

pub struct LauncherIcons;

const APP_ICON: &str = "branding/sheep-launcher.png";

pub(crate) const THEMES: &[&str] = &[
    "workspace",
    "multimc",
    "pe_colored",
    "pe_blue",
    "pe_dark",
    "pe_light",
    "flat",
    "OSX",
    "iOS",
];

#[derive(Debug)]
pub(crate) enum IconLayer {
    Custom(BTreeMap<String, PathBuf>),
    Builtin(&'static str),
}

thread_local! {
    static ACTIVE: RefCell<Vec<IconLayer>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn set_icon_theme(theme: Option<&str>, layers: Vec<IconLayer>) {
    ACTIVE.set(theme_layers(theme, layers));
}

pub(crate) fn theme_layers(theme: Option<&str>, mut layers: Vec<IconLayer>) -> Vec<IconLayer> {
    if let Some(id) = THEMES
        .iter()
        .copied()
        .find(|id| Some(*id) == theme && *id != "workspace")
        && !layers
            .iter()
            .any(|layer| matches!(layer, IconLayer::Builtin(name) if *name == id))
    {
        layers.push(IconLayer::Builtin(id));
    }
    layers
}

// GPUI caches decoded images by path. A theme author may edit a file in place.
pub(crate) fn invalidate_theme_images(cx: &mut gpui::App) {
    ACTIVE.with_borrow(|layers| {
        for layer in layers {
            if let IconLayer::Custom(files) = layer {
                for path in files.values() {
                    ImageSource::from(path.as_path()).remove_asset(cx);
                }
            }
        }
    });
}

macro_rules! themed_icons {
    ($($theme:literal),+; $names:tt) => {
        const THEMES_ASSETS: &[(&str, &[(&str, &[u8])])] = &[
            $(($theme, themed_icons!(@icons $theme; $names))),+
        ];
    };
    (@icons $theme:literal; [$($name:literal),+ $(,)?]) => {
        &[$(($name, include_bytes!(concat!("../resources/", $theme, "/scalable/", $name, ".svg")))),+]
    };
}

themed_icons!("pe_colored", "pe_blue", "pe_dark", "pe_light", "flat", "OSX", "iOS"; [
    "copy", "help", "new", "refresh", "accounts", "centralmods", "checkupdate", "coremods", "custom-commands", "externaltools", "instance-settings", "jarmods", "java", "language", "launcher", "loadermods", "log", "minecraft", "notes", "proxy", "resourcepacks", "screenshots", "settings", "shaderpacks", "viewfolder", "worlds",
]);

fn theme_assets(theme: &str) -> &[(&'static str, &'static [u8])] {
    if theme == "multimc" {
        return ICONS;
    }
    THEMES_ASSETS
        .iter()
        .find(|(name, _)| *name == theme)
        .map_or(&[], |(_, icons)| icons)
}

#[derive(Debug, PartialEq, Eq)]
enum Artwork {
    File(PathBuf),
    Embedded(String),
}

impl Artwork {
    fn source(self) -> ImageSource {
        match self {
            Self::File(path) => path.into(),
            Self::Embedded(path) => path.into(),
        }
    }
}

fn resolve(layers: &[IconLayer], key: &str) -> Option<Artwork> {
    let spec = registry::lookup(key);
    layers.iter().find_map(|layer| {
        std::iter::once(key)
            .chain(spec.aliases.iter().copied())
            .find_map(|name| match layer {
                IconLayer::Custom(files) => files.get(name).cloned().map(Artwork::File),
                IconLayer::Builtin(theme) => theme_assets(theme)
                    .iter()
                    .any(|(key, _)| *key == name)
                    .then(|| Artwork::Embedded(format!("theme/{theme}/{name}"))),
            })
    })
}

fn themed_source(key: &str) -> Option<ImageSource> {
    ACTIVE.with_borrow(|layers| resolve(layers, key).map(Artwork::source))
}

// Only the built-in monochrome artwork is tinted. Theme artwork retains its
// original colors, and a failed image decode falls back to the local drawing.
fn monochrome(key: &str, color: Option<Hsla>) -> impl IntoElement + use<> {
    let spec = registry::lookup(key);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let ink = color.unwrap_or_else(|| window.text_style().color);
            let _ = window.paint_svg(
                bounds,
                spec.path.into(),
                Some(spec.svg),
                Default::default(),
                ink,
                cx,
            );
        },
    )
    .size_full()
}

pub(crate) fn preview_icon(layers: &[IconLayer], key: &'static str, light: bool) -> Div {
    icon_or(resolve(layers, key).map(Artwork::source), move || {
        workspace_glyph(key, None, light)
    })
}

fn themed_or(key: &'static str, fallback: impl Fn() -> AnyElement + 'static) -> Div {
    icon_or(themed_source(key), fallback)
}

fn icon_or(source: Option<ImageSource>, fallback: impl Fn() -> AnyElement + 'static) -> Div {
    let container = div().flex_none().size(px(16.));
    match source {
        Some(source) => container.child(img(source).size_full().with_fallback(fallback)),
        None => container.child(fallback()),
    }
}

// Keep inline controls tintable. Only the icon theme's content artwork uses
// the Studio cards, after trying any installed theme overrides.
fn workspace_glyph(key: &'static str, tint: Option<Hsla>, light: bool) -> AnyElement {
    // The app artwork already includes its tile. Match the Studio card's outer inset.
    if key == "manage" {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(img(APP_ICON).size(gpui::relative(16. / 18.)))
            .into_any_element();
    }
    if let Some(card) = cards::lookup(key, light) {
        return card.into_any_element();
    }
    monochrome(key, tint).into_any_element()
}

pub(crate) fn settings_icon(key: &'static str) -> Div {
    inherited_glyph(key).size(px(20.))
}

pub(crate) fn glyph(key: &'static str, color: Hsla) -> Div {
    themed_or(key, move || {
        workspace_glyph(key, Some(color), crate::workspace::light_mode())
    })
}

pub(crate) fn inherited_glyph(key: &'static str) -> Div {
    themed_or(key, move || {
        workspace_glyph(key, None, crate::workspace::light_mode())
    })
}

macro_rules! icons {
    ($($path:literal),+ $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $(($path, include_bytes!(concat!("../resources/multimc/32x32/", $path, ".png")))),+,
            ("java", include_bytes!("../resources/multimc/scalable/java.svg")),
            ("language", include_bytes!("../resources/multimc/scalable/language.svg")),
            ("launcher", include_bytes!("../resources/multimc/scalable/launcher.svg")),
            ("custom-commands", include_bytes!("../resources/multimc/scalable/custom-commands.svg")),
            ("proxy", include_bytes!("../resources/multimc/scalable/proxy.svg")),
        ];
    };
}

icons!(
    "new",
    "coremods",
    "loadermods",
    "resourcepacks",
    "screenshots",
    "worlds",
    "copy",
    "settings",
    "viewfolder",
    "refresh",
    "centralmods",
    "checkupdate",
    "jarmods",
    "log",
    "minecraft",
    "instance-settings",
    "noaccount",
    "help",
    "instances/brick",
    "instances/chicken",
    "instances/creeper",
    "instances/diamond",
    "instances/dirt",
    "instances/enderpearl",
    "instances/flame",
    "instances/ftb_glow",
    "instances/ftb_logo",
    "instances/gear",
    "instances/gold",
    "instances/grass",
    "instances/herobrine",
    "instances/infinity",
    "instances/iron",
    "instances/magitech",
    "instances/meat",
    "instances/netherstar",
    "instances/planks",
    "instances/skeleton",
    "instances/squarecreeper",
    "instances/steve",
    "instances/stone",
    "instances/tnt",
);

const PACK_ICONS: &[(&str, &[u8])] = &[
    (
        "modrinth",
        include_bytes!("../resources/multimc/scalable/modrinth.svg"),
    ),
    (
        "atlauncher",
        include_bytes!("../resources/multimc/scalable/atlauncher.svg"),
    ),
    (
        "technic",
        include_bytes!("../resources/multimc/scalable/technic.svg"),
    ),
];

impl AssetSource for LauncherIcons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(pack) = path.strip_prefix("backgrounds/") {
            // Prism's original assets and license notices are in resources/backgrounds/backgrounds.qrc.
            let bytes: &'static [u8] = match pack {
                "kitteh" => include_bytes!("../../resources/backgrounds/kitteh.png"),
                "rory" => include_bytes!("../../resources/backgrounds/rory.png"),
                "rory-flat" => include_bytes!("../../resources/backgrounds/rory-flat.png"),
                "teawie" => include_bytes!("../../resources/backgrounds/teawie.png"),
                _ => return Ok(None),
            };
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if path == APP_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../branding/sheep/linux/hicolor/128x128/apps/sheep-launcher.png"
            ))));
        }
        let (assets, path) = match path
            .strip_prefix("theme/")
            .and_then(|path| path.split_once('/'))
        {
            Some((theme, icon)) => (theme_assets(theme), icon),
            None if path.starts_with("providers/") => (PACK_ICONS, &path["providers/".len()..]),
            None => (ICONS, path),
        };
        Ok(assets
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| (*name).into())
            .collect())
    }
}

// Branded artwork (Minecraft, modpack providers and profile placeholders)
// keeps its bundled colors when a theme doesn't replace it.
pub fn icon(name: &'static str) -> Div {
    themed_or(name, move || {
        if LauncherIcons.load(name).ok().flatten().is_some() {
            img(name).size_full().into_any_element()
        } else {
            monochrome(name, None).into_any_element()
        }
    })
}

fn instance_icon_source(key: &str) -> ImageSource {
    let candidate = format!("instances/{key}");
    if let Some(source) = themed_source(&candidate) {
        source
    } else if ICONS.iter().any(|(name, _)| *name == candidate) {
        candidate.into()
    } else {
        "instances/grass".into()
    }
}

pub fn library_icon(launcher: Option<&crate::client::WorkspaceStore>, key: &str) -> Img {
    img(library_icon_source(launcher, key))
        .with_fallback(|| img("instances/grass").size_full().into_any_element())
}

pub(crate) fn library_icon_source(
    launcher: Option<&crate::client::WorkspaceStore>,
    key: &str,
) -> ImageSource {
    if let Some(launcher) = launcher
        && !key.is_empty()
        && !key.contains(['/', '\\', '\0'])
    {
        let directory = launcher.icon_directory();
        for extension in ["png", "jpg", "jpeg", "gif"] {
            let path = directory.join(format!("{key}.{extension}"));
            if path.is_file() {
                return path.into();
            }
        }
    }
    instance_icon_source(key)
}

pub fn instance_icon_choices() -> Vec<(String, String)> {
    const BUILT_INS: &[(&str, &str)] = &[
        ("grass", "Grass · Default"),
        ("stone", "Stone"),
        ("diamond", "Diamond"),
        ("creeper", "Creeper"),
        ("chicken", "Chicken"),
        ("tnt", "TNT"),
        ("flame", "Flame"),
        ("gold", "Gold"),
        ("brick", "Brick"),
        ("dirt", "Dirt"),
        ("enderpearl", "Ender Pearl"),
        ("ftb_glow", "FTB Glow"),
        ("ftb_logo", "FTB"),
        ("gear", "Gear"),
        ("herobrine", "Herobrine"),
        ("infinity", "Infinity"),
        ("iron", "Iron"),
        ("magitech", "Magitech"),
        ("meat", "Meat"),
        ("netherstar", "Nether Star"),
        ("planks", "Planks"),
        ("skeleton", "Skeleton"),
        ("squarecreeper", "Square Creeper"),
        ("steve", "Steve"),
    ];
    BUILT_INS
        .iter()
        .map(|(key, name)| (key.to_string(), name.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_artwork_is_bundled_at_preview_resolution() {
        let bytes = LauncherIcons.load(APP_ICON).unwrap().unwrap();
        let image = image::load_from_memory(&bytes).unwrap();
        assert_eq!(image.width(), image.height());
        assert!(image.width() >= 48 * 2);
    }

    #[test]
    fn preview_layers_preserve_launcher_overrides_without_changing_the_active_theme() {
        let blue = theme_layers(Some("pe_blue"), vec![]);
        assert_eq!(
            resolve(&blue, "manage"),
            Some(Artwork::Embedded("theme/pe_blue/launcher".into()))
        );
        let path = PathBuf::from("launcher.svg");
        let custom = IconLayer::Custom(BTreeMap::from([("launcher".into(), path.clone())]));
        let layers = theme_layers(Some("pe_blue"), vec![custom]);
        assert_eq!(resolve(&layers, "manage"), Some(Artwork::File(path)));
        assert!(themed_source("manage").is_none());
    }
}
