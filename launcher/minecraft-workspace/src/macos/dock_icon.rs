use std::{
    cell::Cell,
    sync::{Arc, OnceLock},
};

use gpui::RenderImage;

pub(crate) const SYSTEM: &str = "system";
pub(crate) const PREVIEW_SIZE: u32 = 64;
const DYNAMIC_DARK: usize = 1;
const MIDNIGHT: &str = "midnight";

pub(crate) struct DockIcon {
    pub id: &'static str,
    pub label: &'static str,
    pub artwork: DockPreview,
}

pub(crate) struct DockPreview {
    png: &'static [u8],
    pub size: u32,
    previews: [OnceLock<Option<Arc<RenderImage>>>; 2],
}

impl DockIcon {
    const fn new(id: &'static str, label: &'static str, png: &'static [u8]) -> Self {
        Self {
            id,
            label,
            artwork: DockPreview::new(png, PREVIEW_SIZE),
        }
    }
}

impl DockPreview {
    const fn new(png: &'static [u8], size: u32) -> Self {
        Self {
            png,
            size,
            previews: [OnceLock::new(), OnceLock::new()],
        }
    }

    pub(crate) fn preview(&self, scale: usize) -> Option<Arc<RenderImage>> {
        self.previews[scale - 1].get().cloned().flatten()
    }

    fn load_preview(&self, scale: usize) {
        self.previews[scale - 1]
            .get_or_init(|| {
                let source = image::load_from_memory_with_format(self.png, image::ImageFormat::Png)
                    .ok()?
                    .into_rgba8();
                let side = self.size * scale as u32;
                let mut pixels = image::imageops::resize(
                    &source,
                    side,
                    side,
                    image::imageops::FilterType::Lanczos3,
                );
                for pixel in pixels.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
            });
    }
}

static DYNAMIC: [DockPreview; 4] = [
    DockPreview::new(
        include_bytes!("../../../../branding/macos/dock/Default.png"),
        PREVIEW_SIZE,
    ),
    DockPreview::new(
        include_bytes!("../../../../branding/macos/dock/Dark.png"),
        PREVIEW_SIZE,
    ),
    DockPreview::new(
        include_bytes!("../../../../branding/macos/dock/ClearLight.png"),
        PREVIEW_SIZE,
    ),
    DockPreview::new(
        include_bytes!("../../../../branding/macos/dock/ClearDark.png"),
        PREVIEW_SIZE,
    ),
];

pub(crate) static ARTWORK: [DockIcon; 8] = [
    DockIcon::new(
        "sky",
        "Sky",
        include_bytes!("../../../../branding/macos/dock/sky.png"),
    ),
    DockIcon::new(
        "blue",
        "Blue",
        include_bytes!("../../../../branding/macos/dock/blue.png"),
    ),
    DockIcon::new(
        "coral",
        "Coral",
        include_bytes!("../../../../branding/macos/dock/coral.png"),
    ),
    DockIcon::new(
        "gold",
        "Gold",
        include_bytes!("../../../../branding/macos/dock/gold.png"),
    ),
    DockIcon::new(
        "green",
        "Green",
        include_bytes!("../../../../branding/macos/dock/green.png"),
    ),
    DockIcon::new(
        "marshmallow",
        "Charcoal",
        include_bytes!("../../../../branding/macos/dock/marshmallow.png"),
    ),
    DockIcon::new(
        MIDNIGHT,
        "Midnight",
        include_bytes!("../../../../branding/macos/dock/midnight.png"),
    ),
    DockIcon::new(
        "noir",
        "Noir",
        include_bytes!("../../../../branding/macos/dock/noir.png"),
    ),
];

pub(crate) fn preview_scale(scale_factor: f32) -> usize {
    if scale_factor > 1. { 2 } else { 1 }
}

pub(crate) fn dynamic_previews(color_scheme: &str) -> [&'static DockPreview; 4] {
    let mut previews = DYNAMIC.each_ref();
    if let Some(icon) = dynamic_override(color_scheme) {
        previews[DYNAMIC_DARK] = &icon.artwork;
    }
    previews
}

fn previews() -> impl Iterator<Item = &'static DockPreview> {
    DYNAMIC.iter().chain(ARTWORK.iter().map(|icon| &icon.artwork))
}

pub(crate) fn previews_loaded(scale: usize) -> bool {
    previews().all(|artwork| artwork.previews[scale - 1].get().is_some())
}

pub(crate) fn load_previews(scale: usize) {
    for artwork in previews() {
        artwork.load_preview(scale);
    }
}

thread_local! {
    static SELECTED: Cell<Option<&'static DockIcon>> = const { Cell::new(None) };
    static APPLIED: Cell<Option<(&'static str, bool)>> = const { Cell::new(None) };
}

unsafe extern "C" {
    fn mw_set_dock_icon(bytes: *const u8, length: usize, system_default: bool);
}

pub(crate) fn resolve(id: &str) -> Option<&'static DockIcon> {
    ARTWORK.iter().find(|icon| icon.id == id)
}

fn dynamic_override(color_scheme: &str) -> Option<&'static DockIcon> {
    if color_scheme == "dark" {
        resolve(MIDNIGHT)
    } else {
        None
    }
}

pub(crate) fn select(id: &str, color_scheme: &str, light: bool) {
    let icon = resolve(id).or_else(|| dynamic_override(color_scheme));
    SELECTED.set(icon);
    sync(light);
}

pub(crate) fn sync(light: bool) {
    let icon = SELECTED.get();
    let system_default = icon.is_none();
    let key = (icon.map_or(SYSTEM, |icon| icon.id), system_default && light);
    if APPLIED.replace(Some(key)) == Some(key) {
        return;
    }
    let bytes: &[u8] = if let Some(icon) = icon {
        icon.artwork.png
    } else if light {
        include_bytes!("../../../../branding/macos/SheepLauncher.icns")
    } else {
        include_bytes!("../../../../branding/macos/SheepLauncher-dark.icns")
    };
    unsafe { mw_set_dock_icon(bytes.as_ptr(), bytes.len(), system_default) };
}
