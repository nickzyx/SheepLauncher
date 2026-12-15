use gpui::{
    AnyElement, AssetSource, Div, Hsla, ImageSource, Img, SharedString, canvas, div, img,
    prelude::*, px,
};
use std::{borrow::Cow, cell::RefCell, collections::BTreeMap, path::PathBuf};

mod registry;

pub struct LauncherIcons;

const LIGHT_MANAGE_ICON: &str = "workspace/manage-light.png";
const DARK_MANAGE_ICON: &str = "workspace/manage-dark.png";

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

fn workspace_glyph(key: &'static str, tint: Option<Hsla>, light: bool) -> AnyElement {
    if key == "manage" {
        let path = if light {
            LIGHT_MANAGE_ICON
        } else {
            DARK_MANAGE_ICON
        };
        return img(path).size_full().into_any_element();
    }
    if key == "providers/ftb" {
        // FTB has multicolor lettering and needs full-color SVG rendering.
        return img(key).size_full().into_any_element();
    }
    let colors = match key {
        // Platform colors from Modrinth Discover, light then dark.
        "loaders/fabric" => Some((0x8a7b71, 0xdbb69b)),
        "loaders/forge" => Some((0x5b6197, 0x959eef)),
        "loaders/neoforge" => Some((0xdc895c, 0xf99e6b)),
        "loaders/quilt" => Some((0x8b61b4, 0xc796f9)),
        "providers/modrinth" => Some((0x08794d, 0x43e398)),
        "providers/technic" => Some((0x166ca8, 0x5bb3f7)),
        "providers/atlauncher" => Some((0x507c20, 0xa4d858)),
        _ => None,
    };
    let brand = colors.map(|(day, night)| gpui::rgb(if light { day } else { night }).into());
    monochrome(key, tint.or(brand)).into_any_element()
}

pub(crate) fn settings_icon(key: &'static str) -> Div {
    inherited_glyph(key).size(px(20.))
}

pub(crate) fn glyph(key: &'static str, color: Hsla) -> Div {
    themed_or(key, move || {
        workspace_glyph(key, Some(color), crate::workspace::light_mode())
    })
}

/// Creation uses component IDs, while Modrinth filters use loader slugs.
pub(crate) fn loader_icon(loader: &str) -> Option<Div> {
    let key = match loader {
        "fabric" | "net.fabricmc.fabric-loader" => "loaders/fabric",
        "forge" | "net.minecraftforge" => "loaders/forge",
        "neoforge" | "net.neoforged" => "loaders/neoforge",
        "quilt" | "org.quiltmc.quilt-loader" => "loaders/quilt",
        _ => return None,
    };
    Some(icon(key))
}

pub(crate) fn inherited_glyph(key: &'static str) -> Div {
    themed_or(key, move || {
        workspace_glyph(key, None, crate::workspace::light_mode())
    })
}

pub(crate) fn monochrome_glyph(key: &'static str) -> Div {
    div().flex_none().size(px(16.)).child(monochrome(key, None))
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

impl AssetSource for LauncherIcons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == LIGHT_MANAGE_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../resources/tab-icons/launcher/noir-light@3x.png"
            ))));
        }
        if path == DARK_MANAGE_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../resources/tab-icons/launcher/dark@3x.png"
            ))));
        }
        let (assets, path) = match path
            .strip_prefix("theme/")
            .and_then(|path| path.split_once('/'))
        {
            Some((theme, icon)) => (theme_assets(theme), icon),
            None if path.starts_with("providers/") => {
                return Ok(Some(Cow::Borrowed(registry::lookup(path).svg)));
            }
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

pub fn icon(name: &'static str) -> Div {
    themed_or(name, move || {
        if name.starts_with("instances/") {
            img(name).size_full().into_any_element()
        } else {
            workspace_glyph(name, None, crate::workspace::light_mode())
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
    if let Some(path) = launcher.and_then(|store| store.custom_icons.get(key))
        && path.symlink_metadata().is_ok_and(|info| info.is_file())
    {
        return path.as_path().into();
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
