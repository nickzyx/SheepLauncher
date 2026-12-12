use std::{cell::RefCell, collections::VecDeque, f32::consts::TAU, io::Cursor, sync::Arc};

use gpui::RenderImage;
use image::{DynamicImage, Frame, ImageDecoder, Rgba, RgbaImage, codecs::png::PngDecoder};

const WIDTH: u32 = 128;
const HEIGHT: u32 = 192;
const SCALE: f32 = 5.5;
const ELEVATION: f32 = 0.15;
const ORBIT_SCALE: f32 = 5.05;
pub(super) const MAX_SKIN_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Orbit {
    yaw: f32,
    pitch: f32,
}

impl Orbit {
    pub(super) const FRONT: Self = Self::at_yaw(-0.42);
    pub(super) const BACK: Self = Self::at_yaw(std::f32::consts::PI);

    const fn at_yaw(yaw: f32) -> Self {
        Self {
            yaw,
            pitch: ELEVATION,
        }
    }

    pub(super) fn turned(self, horizontal: f32, vertical: f32) -> Self {
        let turn = |angle: f32, delta: f32| {
            if delta == 0. {
                angle
            } else {
                (angle + delta + TAU * 0.5).rem_euclid(TAU) - TAU * 0.5
            }
        };
        Self {
            yaw: turn(self.yaw, horizontal),
            pitch: turn(self.pitch, vertical),
        }
    }
}

impl Default for Orbit {
    fn default() -> Self {
        Self::FRONT
    }
}

#[derive(Clone, Copy)]
enum Quality {
    Thumbnail,
    Drag,
    Still,
}

impl Quality {
    fn density(self) -> u32 {
        match self {
            Self::Thumbnail => 1,
            Self::Drag => 2,
            Self::Still => 6,
        }
    }

    fn samples(self) -> u32 {
        match self {
            Self::Thumbnail | Self::Drag => 1,
            Self::Still => 2,
        }
    }

    fn scale(self) -> f32 {
        match self {
            Self::Thumbnail => SCALE,
            Self::Drag | Self::Still => ORBIT_SCALE,
        }
    }
}

pub(super) fn inspector(
    skin: &[u8],
    slim: bool,
    cape: Option<&[u8]>,
    orbit: Orbit,
    dragging: bool,
) -> Option<Arc<RenderImage>> {
    let quality = if dragging {
        Quality::Drag
    } else {
        Quality::Still
    };
    // Avoid a fresh raster and texture upload for subpixel pointer movement.
    let snap = |angle: f32| (angle.rem_euclid(TAU) * 128.).round() / 128.;
    render_at(
        skin,
        slim,
        cape,
        Orbit {
            yaw: snap(orbit.yaw),
            pitch: snap(orbit.pitch),
        },
        quality,
    )
}

pub(super) fn render(
    skin: &[u8],
    slim: bool,
    cape: Option<&[u8]>,
    yaw: f32,
) -> Option<Arc<RenderImage>> {
    render_at(
        skin,
        slim,
        cape,
        Orbit::at_yaw(yaw.rem_euclid(TAU)),
        Quality::Thumbnail,
    )
}

fn render_at(
    skin: &[u8],
    slim: bool,
    cape: Option<&[u8]>,
    orbit: Orbit,
    quality: Quality,
) -> Option<Arc<RenderImage>> {
    if !orbit.yaw.is_finite()
        || !orbit.pitch.is_finite()
        || skin.len() > MAX_SKIN_BYTES
        || cape.is_some_and(|data| data.len() > MAX_SKIN_BYTES)
    {
        return None;
    }
    if matches!(quality, Quality::Still) {
        // The caller already retains this frame. Keep large, one-off final renders out of the
        // per-thread thumbnail cache because different background jobs can run on different workers.
        let skin = decode_skin(skin)?;
        let cape = cape.and_then(decode_cape);
        return Some(render_image(&skin, slim, cape.as_ref(), orbit, quality));
    }

    // Keep separate slots for fixed thumbnails and interactive frames.
    thread_local! {
        static CACHE: RefCell<VecDeque<CachedPreview>> = const { RefCell::new(VecDeque::new()) };
    }
    CACHE.with_borrow_mut(|cache| {
        let index = cache.iter().position(|entry| {
            entry.skin_bytes == skin && entry.cape_bytes.as_deref() == cape && entry.slim == slim
        });
        let mut entry = match index {
            Some(index) => cache.remove(index)?,
            None => CachedPreview {
                skin_bytes: skin.to_vec(),
                cape_bytes: cape.map(<[u8]>::to_vec),
                slim,
                skin: decode_skin(skin)?,
                cape: cape.and_then(decode_cape),
                frames: Default::default(),
            },
        };
        let slot = match quality {
            Quality::Thumbnail if orbit.yaw == 0. => 0,
            Quality::Thumbnail if orbit.yaw == std::f32::consts::PI => 1,
            Quality::Thumbnail => 2,
            Quality::Drag => 3,
            Quality::Still => unreachable!(),
        };
        let image = match &entry.frames[slot] {
            Some((angle, image)) if *angle == orbit => image.clone(),
            _ => {
                let image = render_image(&entry.skin, slim, entry.cape.as_ref(), orbit, quality);
                entry.frames[slot] = Some((orbit, image.clone()));
                image
            }
        };
        cache.push_front(entry);
        cache.truncate(24);
        Some(image)
    })
}

struct CachedPreview {
    skin_bytes: Vec<u8>,
    cape_bytes: Option<Vec<u8>>,
    slim: bool,
    skin: RgbaImage,
    cape: Option<RgbaImage>,
    frames: [Option<(Orbit, Arc<RenderImage>)>; 4],
}

fn render_image(
    skin: &RgbaImage,
    slim: bool,
    cape: Option<&RgbaImage>,
    orbit: Orbit,
    quality: Quality,
) -> Arc<RenderImage> {
    let mut pixels = draw_at(skin, slim, cape, orbit, quality);
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // GPUI expects BGRA.
    }
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

fn decode_skin(png: &[u8]) -> Option<RgbaImage> {
    decode(png, |w, h| w == 64 && matches!(h, 32 | 64))
}

pub(super) fn valid_skin(png: &[u8]) -> bool {
    png.len() <= MAX_SKIN_BYTES && decode_skin(png).is_some()
}

pub(super) fn valid_cape(png: &[u8]) -> bool {
    png.len() <= MAX_SKIN_BYTES && decode_cape(png).is_some()
}

fn decode_cape(png: &[u8]) -> Option<RgbaImage> {
    decode(png, |w, h| {
        w <= 256 && h <= 256 && cape_scale(w, h).is_some()
    })
}

fn decode(png: &[u8], valid_size: impl FnOnce(u32, u32) -> bool) -> Option<RgbaImage> {
    let decoder = PngDecoder::new(Cursor::new(png)).ok()?;
    let (width, height) = decoder.dimensions();
    if !valid_size(width, height) {
        return None;
    }
    Some(DynamicImage::from_decoder(decoder).ok()?.into_rgba8())
}

fn cape_scale(width: u32, height: u32) -> Option<u32> {
    // Exact padded and cropped atlases retain their full resolution. Keep support for capes
    // that include additional padding beyond the usual bounds.
    let scale = if width == 2 * height && height.is_multiple_of(32) {
        height / 32
    } else if height.is_multiple_of(17) && width >= 22 * (height / 17) {
        height / 17
    } else if width >= 44 && height >= 34 {
        2
    } else {
        1
    };
    (width >= 22 * scale && height >= 17 * scale).then_some(scale)
}

#[derive(Clone, Copy)]
enum Face {
    Right,
    Front,
    Left,
    Back,
    Top,
    Bottom,
}

impl Face {
    // Minecraft lays the four vertical faces out as a strip, starting at the character's right.
    fn texture(self, origin: [u32; 2], size: [u32; 3]) -> [u32; 4] {
        let [x, y] = origin;
        let [width, height, depth] = size;
        let (offset, columns) = match self {
            Self::Right => (0, depth),
            Self::Front => (depth, width),
            Self::Left => (depth + width, depth),
            Self::Back => (2 * depth + width, width),
            Self::Top => return [x + depth, y, width, depth],
            Self::Bottom => return [x + depth + width, y, width, depth],
        };
        [x + offset, y + depth, columns, height]
    }

    fn mirrored(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
            face => face,
        }
    }

    fn normal(self) -> [f32; 3] {
        match self {
            Self::Right => [-1.0, 0.0, 0.0],
            Self::Front => [0.0, 0.0, 1.0],
            Self::Left => [1.0, 0.0, 0.0],
            Self::Back => [0.0, 0.0, -1.0],
            Self::Top => [0.0, -1.0, 0.0],
            Self::Bottom => [0.0, 1.0, 0.0],
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
            Self::Front => Self::Back,
            Self::Back => Self::Front,
            face => face,
        }
    }
}

struct Cuboid {
    position: [f32; 3],
    size: [u32; 3],
    texture: [u32; 2],
    inflation: f32,
    mirrored: bool,
}

impl Cuboid {
    fn new(position: [f32; 3], size: [u32; 3], texture: [u32; 2]) -> Self {
        Self {
            position,
            size,
            texture,
            inflation: 0.0,
            mirrored: false,
        }
    }

    fn layer(&self, texture: [u32; 2], inflation: f32) -> Self {
        Self {
            texture,
            inflation,
            ..*self
        }
    }

    fn paint(
        &self,
        image: &RgbaImage,
        camera: &Camera,
        cape: Option<u32>,
        overlay_key: Option<Rgba<u8>>,
        raster: &mut Raster,
    ) {
        let [x, y, z] = self.position;
        let [width, height, depth] = self.size;
        let [l, r] = [x - self.inflation, x + width as f32 + self.inflation];
        let [t, b] = [y - self.inflation, y + height as f32 + self.inflation];
        let [rear, front] = [z - self.inflation, z + depth as f32 + self.inflation];
        let is_cape = cape.is_some();
        let texture_scale = cape.unwrap_or(1);
        let opaque = !is_cape && self.inflation == 0.0;
        let (tilt_sin, tilt_cos) = if is_cape {
            0.14_f32.sin_cos()
        } else {
            (0., 1.)
        };
        let tilt =
            |[x, y, z]: [f32; 3]| [x, y * tilt_cos + z * tilt_sin, z * tilt_cos - y * tilt_sin];
        // Pivot the cape at its shoulder attachment, leaving the hem behind the torso.
        let pose = |[x, py, pz]: [f32; 3]| {
            let [x, dy, dz] = tilt([x, py - y, pz - front]);
            [x, y + dy, front + dz]
        };

        // Each face is described by the world positions of its UV origin, right and lower corners.
        for (face, origin, right, lower) in [
            (Face::Right, [l, t, rear], [l, t, front], [l, b, rear]),
            (Face::Front, [l, t, front], [r, t, front], [l, b, front]),
            (Face::Left, [r, t, front], [r, t, rear], [r, b, front]),
            (Face::Back, [r, t, rear], [l, t, rear], [r, b, rear]),
            (Face::Top, [l, t, rear], [r, t, rear], [l, t, front]),
            (Face::Bottom, [l, b, front], [r, b, front], [l, b, rear]),
        ] {
            let [nx, ny, nz] = camera.rotate(tilt(face.normal()));
            if nz <= 0.0001 {
                continue;
            }
            let texture_face = if is_cape {
                face.opposite()
            } else if self.mirrored {
                face.mirrored()
            } else {
                face
            };
            let texture = texture_face
                .texture(self.texture, self.size)
                .map(|value| value * texture_scale);
            let face_rotated = [origin, right, lower].map(|point| camera.project(pose(point)));
            let material = Material {
                texture,
                image,
                flip_x: self.mirrored || (is_cape && matches!(face, Face::Top | Face::Bottom)),
                flip_y: is_cape && matches!(face, Face::Top | Face::Bottom),
                opaque,
                background: overlay_key,
                light: camera.light([nx, ny, nz]),
            };
            raster.paint(face_rotated, material);
        }
    }
}

struct Camera {
    yaw: (f32, f32),
    elevation: (f32, f32),
    reference_light: f32,
    scale: f32,
}

impl Camera {
    fn new(orbit: Orbit, scale: f32) -> Self {
        Self {
            yaw: orbit.yaw.sin_cos(),
            elevation: orbit.pitch.sin_cos(),
            reference_light: Self::lambert([0.0, ELEVATION.sin(), ELEVATION.cos()]),
            scale,
        }
    }

    fn rotate(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let (sin_yaw, cos_yaw) = self.yaw;
        let (sin_pitch, cos_pitch) = self.elevation;
        let depth = -x * sin_yaw + z * cos_yaw;
        [
            x * cos_yaw + z * sin_yaw,
            y * cos_pitch + depth * sin_pitch,
            depth * cos_pitch - y * sin_pitch,
        ]
    }

    fn project(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let [x, y, depth] = self.rotate([x, y - 16.0, z]);
        [
            WIDTH as f32 * 0.5 + x * self.scale,
            HEIGHT as f32 * 0.5 + y * self.scale,
            depth,
        ]
    }

    fn lambert([nx, ny, nz]: [f32; 3]) -> f32 {
        // A broad upper-left key light and enough ambient light to keep shadowed skin texels readable.
        0.77 + 0.36 * (-0.40 * nx - 0.70 * ny + 0.59 * nz).max(0.0)
    }

    fn light(&self, normal: [f32; 3]) -> f32 {
        Self::lambert(normal) / self.reference_light
    }
}

struct Material<'a> {
    texture: [u32; 4],
    image: &'a RgbaImage,
    flip_x: bool,
    flip_y: bool,
    opaque: bool,
    background: Option<Rgba<u8>>,
    light: f32,
}

struct Raster {
    width: u32,
    height: u32,
    density: f32,
    pixels: Vec<[u8; 4]>,
    depth: Vec<f32>,
    transparent: Vec<(usize, f32, Rgba<u8>)>,
}

impl Raster {
    fn new(density: u32) -> Self {
        let (width, height) = (WIDTH * density, HEIGHT * density);
        let pixels = (width * height) as usize;
        Self {
            width,
            height,
            density: density as f32,
            pixels: vec![[0; 4]; pixels],
            depth: vec![f32::NEG_INFINITY; pixels],
            transparent: Vec::new(),
        }
    }

    fn paint(&mut self, [origin, right, lower]: [[f32; 3]; 3], material: Material<'_>) {
        let [origin, right, lower] =
            [origin, right, lower].map(|[x, y, z]| [x * self.density, y * self.density, z]);
        let [ox, oy, oz] = origin;
        let [ax, ay, az] = [right[0] - ox, right[1] - oy, right[2] - oz];
        let [bx, by, bz] = [lower[0] - ox, lower[1] - oy, lower[2] - oz];
        let determinant = ax * by - ay * bx;
        if determinant <= 0.0001 {
            return;
        }
        let [ux, uy] = [by / determinant, -bx / determinant];
        let [vx, vy] = [-ay / determinant, ax / determinant];
        let dz_dx = ux * az + vx * bz;
        let dz_dy = uy * az + vy * bz;

        let bounds = |origin: f32, a: f32, b: f32, limit: u32| {
            let first = origin + a.min(0.0) + b.min(0.0);
            let last = origin + a.max(0.0) + b.max(0.0);
            (first.floor() as u32).min(limit)..(last.ceil() as u32).min(limit)
        };
        let columns = bounds(ox, ax, bx, self.width);
        let rows = bounds(oy, ay, by, self.height);
        let [tex_x, tex_y, width, height] = material.texture;
        let x_offset = columns.start as f32 + 0.5 - ox;
        for y in rows {
            let y_offset = y as f32 + 0.5 - oy;
            let start = y as usize * self.width as usize;
            let mut u = ux * x_offset + uy * y_offset;
            let mut v = vx * x_offset + vy * y_offset;
            let mut depth = oz + dz_dx * x_offset + dz_dy * y_offset;
            for x in columns.clone() {
                let index = start + x as usize;
                if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) && depth > self.depth[index] {
                    let column = if material.flip_x { 1.0 - u } else { u };
                    let row = if material.flip_y { 1.0 - v } else { v };
                    let mut pixel = *material.image.get_pixel(
                        tex_x + ((column * width as f32) as u32).min(width - 1),
                        tex_y + ((row * height as f32) as u32).min(height - 1),
                    );
                    if material.opaque {
                        pixel[3] = 255;
                    }
                    if pixel[3] != 0 && material.background != Some(pixel) {
                        if material.light != 1.0 {
                            for channel in &mut pixel.0[..3] {
                                *channel = (*channel as f32 * material.light).round() as u8;
                            }
                        }
                        if pixel[3] == 255 {
                            self.pixels[index] = pixel.0;
                            self.depth[index] = depth;
                        } else {
                            self.transparent.push((index, depth, pixel));
                        }
                    }
                }
                u += ux;
                v += vx;
                depth += dz_dx;
            }
        }
    }

    fn finish(mut self, samples: u32) -> RgbaImage {
        // The opaque depth buffer already contains each pixel's backstop. Blend only translucent
        // samples in front of it, back to front when several layers cover the same pixel.
        self.transparent
            .sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        for (index, depth, pixel) in self.transparent {
            if depth > self.depth[index] {
                let background = &mut self.pixels[index];
                let foreground_weight = u32::from(pixel[3]) * 255;
                let background_weight = u32::from(background[3]) * (255 - u32::from(pixel[3]));
                let alpha = foreground_weight + background_weight;
                for (channel, &foreground) in background[..3].iter_mut().zip(&pixel.0[..3]) {
                    let mixed = u32::from(foreground) * foreground_weight
                        + u32::from(*channel) * background_weight;
                    *channel = ((mixed + alpha / 2) / alpha) as u8;
                }
                background[3] = ((alpha + 127) / 255) as u8;
            }
        }
        if samples == 1 {
            return RgbaImage::from_raw(self.width, self.height, self.pixels.into_flattened())
                .unwrap();
        }
        RgbaImage::from_fn(self.width / samples, self.height / samples, |x, y| {
            let mut alpha = 0_u32;
            let mut color = [0_u32; 3];
            for row in y * samples..(y + 1) * samples {
                for column in x * samples..(x + 1) * samples {
                    let [r, g, b, a] =
                        self.pixels[(row * self.width + column) as usize].map(u32::from);
                    alpha += a;
                    for (sum, channel) in color.iter_mut().zip([r, g, b]) {
                        *sum += a * channel;
                    }
                }
            }
            if alpha == 0 {
                return Rgba([0; 4]);
            }
            // Resolve coverage in premultiplied space to avoid a dark fringe around the silhouette.
            let [r, g, b] = color.map(|channel| ((channel + alpha / 2) / alpha) as u8);
            let count = samples * samples;
            Rgba([r, g, b, ((alpha + count / 2) / count) as u8])
        })
    }
}

fn draw_at(
    skin: &RgbaImage,
    slim: bool,
    cape: Option<&RgbaImage>,
    orbit: Orbit,
    quality: Quality,
) -> RgbaImage {
    let modern = skin.height() == 64;
    let arm = if slim { 3 } else { 4 };
    let head = Cuboid::new([-4.0, 0.0, -4.0], [8, 8, 8], [0, 0]);
    let torso = Cuboid::new([-4.0, 8.0, -2.0], [8, 12, 4], [16, 16]);
    let right_arm = Cuboid::new([-4.0 - arm as f32, 8.0, -2.0], [arm, 12, 4], [40, 16]);
    let right_leg = Cuboid::new([-4.0, 20.0, -2.0], [4, 12, 4], [0, 16]);
    let mut left_arm = Cuboid::new([4.0, 8.0, -2.0], [arm, 12, 4], [32, 48]);
    let mut left_leg = Cuboid::new([0.0, 20.0, -2.0], [4, 12, 4], [16, 48]);
    if !modern {
        left_arm.texture = right_arm.texture;
        left_leg.texture = right_leg.texture;
        left_arm.mirrored = true;
        left_leg.mirrored = true;
    }

    let camera = Camera::new(orbit, quality.scale());
    let mut raster = Raster::new(quality.density());
    for part in [&head, &torso, &right_arm, &left_arm, &right_leg, &left_leg] {
        part.paint(skin, &camera, None, None, &mut raster);
    }
    if let Some(cape) = cape
        && let Some(scale) = cape_scale(cape.width(), cape.height())
    {
        Cuboid::new([-5.0, 8.0, -3.35], [10, 16, 1], [0, 0]).paint(
            cape,
            &camera,
            Some(scale),
            None,
            &mut raster,
        );
    }
    let legacy_key =
        (!modern && skin.pixels().all(|pixel| pixel[3] == 255)).then(|| *skin.get_pixel(0, 0));
    head.layer([32, 0], 0.5)
        .paint(skin, &camera, None, legacy_key, &mut raster);
    if modern {
        for layer in [
            torso.layer([16, 32], 0.25),
            right_arm.layer([40, 32], 0.285),
            left_arm.layer([48, 48], 0.28),
            right_leg.layer([0, 32], 0.27),
            left_leg.layer([0, 48], 0.265),
        ] {
            layer.paint(skin, &camera, None, None, &mut raster);
        }
    }
    raster.finish(quality.samples())
}
