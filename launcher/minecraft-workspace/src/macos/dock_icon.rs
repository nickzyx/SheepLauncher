use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

use gpui::{ImageId, RenderImage};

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
    sizes: [SizedPreview; 8],
}

struct SizedPreview {
    side: u32,
    pixels: &'static [u8],
    image: OnceLock<Arc<RenderImage>>,
}

impl DockPreview {
    pub(crate) fn preview(&self, scale: usize) -> Arc<RenderImage> {
        self.closest(PREVIEW_SIZE * scale as u32).image()
    }

    fn closest(&self, side: u32) -> &SizedPreview {
        self.sizes
            .iter()
            .min_by_key(|preview| (preview.side.abs_diff(side), preview.side < side))
            .expect("every Dock icon has preview sizes")
    }
}

impl SizedPreview {
    fn image(&self) -> Arc<RenderImage> {
        self.image
            .get_or_init(|| {
                let pixels = image::RgbaImage::from_raw(self.side, self.side, self.pixels.to_vec())
                    .expect("build-generated Dock preview dimensions");
                Arc::new(RenderImage::new([image::Frame::new(pixels)]))
            })
            .clone()
    }
}

macro_rules! sized_preview {
    ($name:literal, $side:literal) => {
        SizedPreview {
            side: $side,
            pixels: include_bytes!(concat!(
                env!("OUT_DIR"),
                "/dock-previews/",
                $name,
                "-",
                stringify!($side),
                ".bgra"
            )),
            image: OnceLock::new(),
        }
    };
}

macro_rules! dock_preview {
    ($name:literal) => {
        DockPreview {
            sizes: [
                sized_preview!($name, 18),
                sized_preview!($name, 20),
                sized_preview!($name, 24),
                sized_preview!($name, 36),
                sized_preview!($name, 40),
                sized_preview!($name, 48),
                sized_preview!($name, 64),
                sized_preview!($name, 128),
            ],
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
    static SYSTEM_PREVIEWS: RefCell<BTreeMap<(bool, u32), Arc<RenderImage>>> = const { RefCell::new(BTreeMap::new()) };
    static TRIMMED_PREVIEWS: RefCell<BTreeMap<(ImageId, u32), Arc<RenderImage>>> = const { RefCell::new(BTreeMap::new()) };
}

unsafe extern "C" {
    fn mw_set_dock_icon(bytes: *const u8, length: usize, id: *const u8, id_length: usize);
    fn mw_copy_application_icon(pixels: *mut u8, side: usize) -> bool;
}

pub(crate) fn active_preview(side: u32) -> Arc<RenderImage> {
    if let Some(icon) = SELECTED.get() {
        return icon.artwork.closest(side).image();
    }

    let light = super::system_light();
    let fallback = DYNAMIC[usize::from(!light)].closest(side);
    SYSTEM_PREVIEWS.with_borrow_mut(|cached| {
        cached
            .entry((light, fallback.side))
            .or_insert_with(|| {
                read_application_icon(fallback.side).unwrap_or_else(|| fallback.image())
            })
            .clone()
    })
}

pub(crate) fn invalidate_system_preview() {
    SYSTEM_PREVIEWS.with_borrow_mut(BTreeMap::clear);
    TRIMMED_PREVIEWS.with_borrow_mut(BTreeMap::clear);
}

pub(crate) fn trimmed_preview(side: u32) -> Arc<RenderImage> {
    let source = active_preview(PREVIEW_SIZE * 2);
    let side = side.max(1);
    TRIMMED_PREVIEWS.with_borrow_mut(|previews| {
        previews
            .entry((source.id, side))
            .or_insert_with(|| crop_preview(&source, side))
            .clone()
    })
}

fn crop_preview(source: &RenderImage, side: u32) -> Arc<RenderImage> {
    let source_side = PREVIEW_SIZE * 2;
    let pixels = image::RgbaImage::from_raw(
        source_side,
        source_side,
        source.as_bytes(0).expect("Dock icon frame").to_vec(),
    )
    .expect("Dock icon dimensions");
    let mut left = source_side;
    let mut top = source_side;
    let mut right = 0;
    let mut bottom = 0;
    for (x, y, _) in pixels
        .enumerate_pixels()
        .filter(|(_, _, pixel)| pixel[3] >= 64)
    {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    if left >= right || top >= bottom {
        return active_preview(side);
    }
    let span = (right - left).max(bottom - top);
    let x = ((left + right).saturating_sub(span) / 2).min(source_side - span);
    let y = ((top + bottom).saturating_sub(span) / 2).min(source_side - span);
    let crop = image::imageops::crop_imm(&pixels, x, y, span, span).to_image();
    let image = image::imageops::resize(&crop, side, side, image::imageops::FilterType::Lanczos3);
    Arc::new(RenderImage::new([image::Frame::new(image)]))
}

fn read_application_icon(side: u32) -> Option<Arc<RenderImage>> {
    let size = side as usize;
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
    let pixels = image::RgbaImage::from_raw(side, side, bytes)?;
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
