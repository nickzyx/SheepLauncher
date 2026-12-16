use std::{
    cell::{Cell, RefCell},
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
    png: &'static [u8],
    pub artwork: DockPreview,
}

pub(crate) struct DockPreview {
    pixels: [&'static [u8]; 2],
    previews: [OnceLock<Arc<RenderImage>>; 2],
}

impl DockPreview {
    pub(crate) fn preview(&self, scale: usize) -> Arc<RenderImage> {
        self.previews[scale - 1]
            .get_or_init(|| {
                let side = PREVIEW_SIZE * scale as u32;
                let pixels =
                    image::RgbaImage::from_raw(side, side, self.pixels[scale - 1].to_vec())
                        .expect("build-generated Dock preview dimensions");
                Arc::new(RenderImage::new([image::Frame::new(pixels)]))
            })
            .clone()
    }
}

macro_rules! dock_preview {
    ($name:literal) => {
        DockPreview {
            pixels: [
                include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/dock-previews/",
                    $name,
                    "-64.bgra"
                )),
                include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/dock-previews/",
                    $name,
                    "-128.bgra"
                )),
            ],
            previews: [OnceLock::new(), OnceLock::new()],
        }
    };
}

macro_rules! dock_icon {
    ($name:literal, $label:literal) => {
        DockIcon {
            id: $name,
            label: $label,
            png: include_bytes!(concat!("../../../../branding/macos/dock/", $name, ".png")),
            artwork: dock_preview!($name),
        }
    };
}

static DYNAMIC: [DockPreview; 4] = [
    dock_preview!("Default"),
    dock_preview!("Dark"),
    dock_preview!("ClearLight"),
    dock_preview!("ClearDark"),
];

pub(crate) static ARTWORK: [DockIcon; 8] = [
    dock_icon!("sky", "Sky"),
    dock_icon!("blue", "Blue"),
    dock_icon!("coral", "Coral"),
    dock_icon!("gold", "Gold"),
    dock_icon!("green", "Green"),
    dock_icon!("marshmallow", "Charcoal"),
    dock_icon!("midnight", "Midnight"),
    dock_icon!("noir", "Noir"),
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

thread_local! {
    static SELECTED: Cell<Option<&'static DockIcon>> = const { Cell::new(None) };
    static APPLIED: Cell<Option<(&'static str, bool)>> = const { Cell::new(None) };
    static SYSTEM_PREVIEW: RefCell<Option<(bool, Arc<RenderImage>)>> = const { RefCell::new(None) };
}

unsafe extern "C" {
    fn mw_set_dock_icon(bytes: *const u8, length: usize, id: *const u8, id_length: usize);
    fn mw_copy_application_icon(pixels: *mut u8, side: usize) -> bool;
}

pub(crate) fn active_preview() -> Arc<RenderImage> {
    if let Some(icon) = SELECTED.get() {
        return icon.artwork.preview(1);
    }

    let light = super::system_light();
    SYSTEM_PREVIEW.with_borrow_mut(|cached| {
        if let Some((cached_light, image)) = cached
            && *cached_light == light
        {
            return image.clone();
        }
        let image =
            read_application_icon().unwrap_or_else(|| DYNAMIC[usize::from(!light)].preview(1));
        *cached = Some((light, image.clone()));
        image
    })
}

pub(crate) fn invalidate_system_preview() {
    SYSTEM_PREVIEW.take();
}

fn read_application_icon() -> Option<Arc<RenderImage>> {
    let size = PREVIEW_SIZE as usize;
    let mut bytes = vec![0; size * size * 4];
    if !unsafe { mw_copy_application_icon(bytes.as_mut_ptr(), size) } {
        return None;
    }
    // Quartz provides premultiplied RGBA, while GPUI expects straight BGRA.
    for pixel in bytes.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha != 0 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
        pixel.swap(0, 2);
    }
    let pixels = image::RgbaImage::from_raw(PREVIEW_SIZE, PREVIEW_SIZE, bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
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
    invalidate_system_preview();
    let bytes: &[u8] = if let Some(icon) = icon {
        icon.png
    } else if light {
        include_bytes!("../../../../branding/macos/SheepLauncher.icns")
    } else {
        include_bytes!("../../../../branding/macos/SheepLauncher-dark.icns")
    };
    let id = icon.map_or("", |icon| icon.id);
    unsafe { mw_set_dock_icon(bytes.as_ptr(), bytes.len(), id.as_ptr(), id.len()) };
}
