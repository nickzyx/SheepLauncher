use gpui::{
    AnyElement, AssetSource, Div, Hsla, ImageSource, Img, SharedString, canvas, div, img,
    prelude::*, px,
};
use std::{borrow::Cow, cell::RefCell, collections::BTreeMap, path::PathBuf};

mod kubai;
mod registry;

pub struct LauncherIcons;

const LIGHT_MANAGE_ICON: &str = "workspace/manage-light.png";
const DARK_MANAGE_ICON: &str = "workspace/manage-dark.png";
pub(crate) const KUBAI_LINE: &str = "kubai-line";

pub(crate) const THEMES: &[&str] = &[
    "workspace",
    KUBAI_LINE,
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
    TintedSvg(&'static str, &'static [u8]),
}

impl Artwork {
    fn source(self) -> Option<ImageSource> {
        match self {
            Self::File(path) => Some(path.into()),
            Self::Embedded(path) => Some(path.into()),
            Self::TintedSvg(..) => None,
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
                IconLayer::Builtin(KUBAI_LINE) => {
                    kubai::lookup(name).map(|(path, svg)| Artwork::TintedSvg(path, svg))
                }
                IconLayer::Builtin(theme) => theme_assets(theme)
                    .iter()
                    .any(|(key, _)| *key == name)
                    .then(|| Artwork::Embedded(format!("theme/{theme}/{name}"))),
            })
    })
}

fn themed_artwork(key: &str) -> Option<Artwork> {
    ACTIVE.with_borrow(|layers| resolve(layers, key))
}

fn monochrome(key: &str, color: Option<Hsla>) -> impl IntoElement + use<> {
    let spec = registry::lookup(key);
    tinted_svg(spec.path, spec.svg, color)
}

fn tinted_svg(path: &'static str, svg: &'static [u8], color: Option<Hsla>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let ink = color.unwrap_or_else(|| window.text_style().color);
            let _ = window.paint_svg(bounds, path.into(), Some(svg), Default::default(), ink, cx);
        },
    )
    .size_full()
}

pub(crate) fn preview_icon(layers: &[IconLayer], key: &'static str, light: bool) -> Div {
    icon_or(resolve(layers, key), None, move || {
        workspace_glyph(key, None, light)
    })
}

fn themed_or(
    key: &'static str,
    color: Option<Hsla>,
    fallback: impl Fn() -> AnyElement + 'static,
) -> Div {
    icon_or(themed_artwork(key), color, fallback)
}

fn icon_or(
    artwork: Option<Artwork>,
    color: Option<Hsla>,
    fallback: impl Fn() -> AnyElement + 'static,
) -> Div {
    let container = div().flex_none().size(px(16.));
    if let Some(Artwork::TintedSvg(path, svg)) = artwork {
        return container.child(tinted_svg(path, svg, color));
    }
    match artwork.and_then(Artwork::source) {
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
    if matches!(key, "providers/ftb" | "providers/atlauncher") {
        return img(key).size_full().into_any_element();
    }
    let colors = match key {
        "loaders/fabric" => Some((0x8a7b71, 0xdbb69b)),
        "loaders/forge" => Some((0x5b6197, 0x959eef)),
        "loaders/neoforge" => Some((0xdc895c, 0xf99e6b)),
        "loaders/quilt" => Some((0x8b61b4, 0xc796f9)),
        "providers/modrinth" => Some((0x1bd96a, 0x1bd96a)),
        "providers/technic" => Some((0x1389d2, 0x1389d2)),
        _ => None,
    };
    let brand = colors.map(|(day, night)| gpui::rgb(if light { day } else { night }).into());
    monochrome(key, tint.or(brand)).into_any_element()
}

pub(crate) fn settings_icon(key: &'static str) -> Div {
    inherited_glyph(key).size(px(20.))
}

pub(crate) fn glyph(key: &'static str, color: Hsla) -> Div {
    themed_or(key, Some(color), move || {
        workspace_glyph(key, Some(color), crate::workspace::light_mode())
    })
}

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
    themed_or(key, None, move || {
        workspace_glyph(key, None, crate::workspace::light_mode())
    })
}

pub(crate) fn monochrome_glyph(key: &'static str) -> Div {
    let container = div().flex_none().size(px(16.));
    if let Some(Artwork::TintedSvg(path, svg)) = themed_artwork(key) {
        return container.child(tinted_svg(path, svg, None));
    }
    container.child(monochrome(key, None))
}

macro_rules! icons {
    ($($path:literal),+ $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $(($path, include_bytes!(concat!("../resources/multimc/32x32/", $path, ".png")))),+,
            ("instances/grass", include_bytes!("../resources/grass.png")),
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
);

impl AssetSource for LauncherIcons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == LIGHT_MANAGE_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../resources/settings/manage-light.png"
            ))));
        }
        if path == DARK_MANAGE_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../resources/settings/manage-dark.png"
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
    themed_or(name, None, move || {
        if name.starts_with("instances/") {
            img(name).size_full().into_any_element()
        } else {
            workspace_glyph(name, None, crate::workspace::light_mode())
        }
    })
}

pub fn library_icon(launcher: Option<&crate::client::WorkspaceStore>, key: &str) -> Img {
    rounded_icon(library_icon_source(launcher, key), gpui::rems(0.375))
}

pub(crate) fn rounded_icon(source: ImageSource, radius: impl Into<gpui::AbsoluteLength>) -> Img {
    let radius = radius.into();
    img(source)
        .object_fit(gpui::ObjectFit::Cover)
        .rounded(radius)
        .with_fallback(move || {
            img("instances/grass")
                .size_full()
                .rounded(radius)
                .into_any_element()
        })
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
    themed_artwork("instances/grass")
        .and_then(Artwork::source)
        .unwrap_or_else(|| "instances/grass".into())
}
