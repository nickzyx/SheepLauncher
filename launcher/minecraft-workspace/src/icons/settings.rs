use gpui::{
    Div, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, canvas, div,
    linear_color_stop, linear_gradient, point, prelude::*, px, rgb, rgba,
};

pub fn settings_icon(key: &'static str) -> Div {
    super::themed_or(key, move || {
        default_icon(key).size_full().into_any_element()
    })
    .size(px(20.))
}

fn default_icon(key: &'static str) -> Div {
    let Some(symbol) = Symbol::for_key(key) else {
        return div()
            .size(px(20.))
            .flex_none()
            .child(super::monochrome(key, None));
    };
    let (highlight, shadow) = symbol.colors();
    div()
        .size(px(20.0))
        .flex_none()
        .rounded(px(5.0))
        .border_1()
        .border_color(rgba(0xffffff26))
        .bg(linear_gradient(
            153.0,
            linear_color_stop(rgb(highlight), 0.0),
            linear_color_stop(rgb(shadow), 1.0),
        ))
        .child(settings_glyph(symbol, 0xfffbff).size_full())
}

fn settings_glyph(symbol: Symbol, foreground: u32) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let scale = f32::from(bounds.size.width.min(bounds.size.height)) / 20.0;
            let origin = bounds.center() - point(px(10.0 * scale), px(10.0 * scale));
            let mut drawing = Drawing::new(origin, scale);
            symbol.draw(&mut drawing);
            if let Ok(shape) = drawing.outline.build() {
                window.paint_path(shape, rgb(foreground));
            }
            if let Some(solid) = drawing.solid
                && let Ok(shape) = solid.build()
            {
                window.paint_path(shape, rgb(foreground));
            }
        },
    )
    .size(px(20.))
    .flex_none()
}

#[derive(Clone, Copy)]
enum Symbol {
    Log,
    Version,
    LoaderMods,
    CoreMods,
    ResourcePacks,
    DataPacks,
    TexturePacks,
    ShaderPacks,
    Notes,
    Worlds,
    Servers,
    Screenshots,
    Settings,
    Logs,
    Upgrade,
    Manage,
    Java,
    GameWindows,
    CustomCommands,
    Workarounds,
    Miscellaneous,
    Accounts,
    Folder,
}

impl Symbol {
    fn for_key(key: &str) -> Option<Self> {
        Some(match key {
            "log" | "log-upload" => Self::Log,
            "version" | "minecraft" => Self::Version,
            "language" => Self::Worlds,
            "accounts" => Self::Accounts,
            "folder" => Self::Folder,
            "loader-mods" | "mods" => Self::LoaderMods,
            "core-mods" => Self::CoreMods,
            "resource-packs" => Self::ResourcePacks,
            "data-packs" => Self::DataPacks,
            "texture-packs" => Self::TexturePacks,
            "shader-packs" => Self::ShaderPacks,
            "notes" => Self::Notes,
            "worlds" => Self::Worlds,
            "servers" | "proxy" => Self::Servers,
            "screenshots" => Self::Screenshots,
            "settings" | "appearance" => Self::Settings,
            "logs" => Self::Logs,
            "upgrade" => Self::Upgrade,
            "manage" | "instances" => Self::Manage,
            "java" => Self::Java,
            "game-windows" => Self::GameWindows,
            "custom-commands" => Self::CustomCommands,
            "workarounds" | "external-tools" => Self::Workarounds,
            "miscellaneous" => Self::Miscellaneous,
            _ => return None,
        })
    }

    fn colors(self) -> (u32, u32) {
        match self {
            Self::Accounts => (0x7ca7bf, 0x4a7187),
            Self::Folder => (0xc29e64, 0x937641),
            Self::Log => (0x6786a5, 0x3c5876),
            Self::Version => (0x65a9a9, 0x3d777d),
            Self::LoaderMods => (0xa689c6, 0x76569e),
            Self::CoreMods => (0x8889c3, 0x575d96),
            Self::ResourcePacks => (0xc5966e, 0x946247),
            Self::DataPacks => (0x69a8ad, 0x326775),
            Self::TexturePacks => (0xcc7f84, 0x9b505d),
            Self::ShaderPacks => (0xb383bc, 0x86538f),
            Self::Notes => (0xcda467, 0x9b703f),
            Self::Worlds => (0x76ad82, 0x477b59),
            Self::Servers => (0x688dba, 0x425f89),
            Self::Screenshots => (0xc688a0, 0x95556e),
            Self::Settings => (0x9c89bc, 0x675087),
            Self::Logs => (0x8994a9, 0x5b677f),
            Self::Upgrade => (0x70a899, 0x477e6f),
            Self::Manage => (0xa295b6, 0x726482),
            Self::Java => (0xc4846d, 0x97563f),
            Self::GameWindows => (0x748ec8, 0x4a5b93),
            Self::CustomCommands => (0x7b86aa, 0x4d557b),
            Self::Workarounds => (0xb58d6c, 0x846246),
            Self::Miscellaneous => (0xa589b9, 0x785f8d),
        }
    }

    fn draw(self, mark: &mut Drawing) {
        match self {
            Self::Log => {
                mark.rect(5.6, 4.0, 14.4, 16.0, 1.5);
                for y in [7.6, 10.0, 12.4] {
                    mark.dot(7.8, y, 0.52);
                    mark.line(&[(9.4, y), (12.2, y)]);
                }
            }
            Self::Version => {
                mark.polygon(&[(3.7, 7.1), (10.0, 3.7), (16.3, 7.1), (10.0, 10.5)]);
                mark.line(&[(3.9, 10.3), (10.0, 13.6), (16.1, 10.3)]);
                mark.line(&[(3.9, 13.4), (10.0, 16.7), (16.1, 13.4)]);
            }
            Self::LoaderMods => {
                mark.line(&[(11.0, 5.3), (14.1, 5.3), (14.1, 8.2), (15.2, 8.2)]);
                mark.curve((15.2, 8.2), (15.2, 11.8), (18.2, 10.0));
                mark.line(&[
                    (15.2, 11.8),
                    (14.1, 11.8),
                    (14.1, 15.0),
                    (10.8, 15.0),
                    (10.8, 14.0),
                ]);
                mark.curve((10.8, 14.0), (7.4, 14.0), (9.1, 11.0));
                mark.line(&[
                    (7.4, 14.0),
                    (7.4, 15.0),
                    (4.2, 15.0),
                    (4.2, 5.3),
                    (7.4, 5.3),
                ]);
                mark.curve((7.4, 5.3), (11.0, 5.3), (9.2, 2.1));
            }
            Self::CoreMods => {
                mark.rect(6.0, 6.0, 14.0, 14.0, 1.2);
                mark.rect(8.5, 8.5, 11.5, 11.5, 0.45);
                for axis in [7.8, 12.2] {
                    mark.line(&[(axis, 3.9), (axis, 6.0)]);
                    mark.line(&[(axis, 14.0), (axis, 16.1)]);
                    mark.line(&[(3.9, axis), (6.0, axis)]);
                    mark.line(&[(14.0, axis), (16.1, axis)]);
                }
            }
            Self::ResourcePacks => {
                mark.polygon(&[
                    (4.2, 6.7),
                    (10.0, 3.8),
                    (15.8, 6.7),
                    (15.8, 13.3),
                    (10.0, 16.2),
                    (4.2, 13.3),
                ]);
                mark.line(&[(4.2, 6.7), (10.0, 9.7), (15.8, 6.7)]);
                mark.line(&[(10.0, 9.7), (10.0, 16.2)]);
                mark.line(&[(7.0, 5.3), (12.9, 8.2)]);
            }
            Self::DataPacks => {
                mark.ellipse(10., 6., 5.4, 2.);
                for x in [4.6, 15.4] {
                    mark.line(&[(x, 6.), (x, 14.)]);
                }
                for y in [10., 14.] {
                    mark.curve((4.6, y), (15.4, y), (10., y + 3.8));
                }
            }
            Self::TexturePacks => {
                mark.rect(4.6, 4.6, 15.4, 15.4, 1.0);
                for (col, row) in [(0, 0), (2, 0), (1, 1), (0, 2), (2, 2)] {
                    let x = 5.2 + col as f32 * 3.2;
                    let y = 5.2 + row as f32 * 3.2;
                    mark.square(x, y, 3.2);
                }
            }
            Self::ShaderPacks => {
                mark.polygon(&[
                    (8.7, 3.5),
                    (10.1, 7.7),
                    (14.3, 9.1),
                    (10.1, 10.5),
                    (8.7, 14.7),
                    (7.3, 10.5),
                    (3.1, 9.1),
                    (7.3, 7.7),
                ]);
                mark.line(&[(14.7, 11.7), (14.7, 16.5)]);
                mark.line(&[(12.3, 14.1), (17.1, 14.1)]);
            }
            Self::Notes => {
                mark.rect(5.1, 4.3, 14.9, 15.7, 1.3);
                mark.line(&[(7.5, 3.8), (7.5, 6.0)]);
                mark.line(&[(12.5, 3.8), (12.5, 6.0)]);
                mark.line(&[(7.5, 8.5), (12.5, 8.5)]);
                mark.line(&[(7.5, 11.0), (12.5, 11.0)]);
                mark.line(&[(7.5, 13.3), (10.5, 13.3)]);
            }
            Self::Worlds => {
                mark.ellipse(10.0, 10.0, 6.1, 6.1);
                mark.ellipse(10.0, 10.0, 2.7, 6.1);
                mark.line(&[(4.0, 10.0), (16.0, 10.0)]);
            }
            Self::Accounts => {
                mark.ellipse(10., 7., 2.8, 2.8);
                mark.curve((4.5, 16.), (15.5, 16.), (10., 6.7));
            }
            Self::Folder => {
                mark.polygon(&[
                    (4., 6.),
                    (8., 6.),
                    (9.5, 8.),
                    (16., 8.),
                    (16., 15.),
                    (4., 15.),
                ]);
            }
            Self::Servers => {
                mark.rect(4.2, 4.5, 15.8, 9.3, 1.05);
                mark.rect(4.2, 10.7, 15.8, 15.5, 1.05);
                for y in [6.9, 13.1] {
                    mark.dot(6.7, y, 0.65);
                    mark.line(&[(10.4, y), (13.5, y)]);
                }
            }
            Self::Screenshots => {
                mark.polygon(&[
                    (3.8, 6.9),
                    (6.7, 6.9),
                    (7.7, 5.0),
                    (12.3, 5.0),
                    (13.3, 6.9),
                    (16.2, 6.9),
                    (16.2, 15.2),
                    (3.8, 15.2),
                ]);
                mark.ellipse(10.0, 10.9, 2.4, 2.4);
            }
            Self::Settings => {
                let mut points = [(0.0, 0.0); 24];
                for (index, point) in points.iter_mut().enumerate() {
                    let angle = index as f32 * std::f32::consts::TAU / 24.0;
                    let radius = if index % 4 < 2 { 6.1 } else { 4.8 };
                    *point = (10.0 + radius * angle.cos(), 10.0 + radius * angle.sin());
                }
                mark.polygon(&points);
                mark.ellipse(10.0, 10.0, 2.0, 2.0);
            }
            Self::Logs => {
                mark.rect(4.6, 6.2, 12.9, 16.1, 1.15);
                mark.line(&[(7.2, 3.9), (15.4, 3.9), (15.4, 13.3)]);
                mark.line(&[(6.8, 9.2), (10.6, 9.2)]);
                mark.line(&[(6.8, 11.4), (10.6, 11.4)]);
                mark.line(&[(6.8, 13.6), (9.6, 13.6)]);
            }
            Self::Upgrade => {
                mark.line(&[(10.0, 13.0), (10.0, 4.1)]);
                mark.line(&[(6.3, 7.8), (10.0, 4.1), (13.7, 7.8)]);
                mark.line(&[(4.4, 12.1), (4.4, 15.7), (15.6, 15.7), (15.6, 12.1)]);
            }
            Self::Manage => {
                for (y, x) in [(5.6, 7.7), (10.0, 12.4), (14.4, 8.8)] {
                    mark.line(&[(4.2, y), (x - 1.5, y)]);
                    mark.line(&[(x + 1.5, y), (15.8, y)]);
                    mark.ellipse(x, y, 1.5, 1.5);
                }
            }
            Self::Java => {
                mark.line(&[(4.8, 8.4), (13.2, 8.4), (12.9, 12.5)]);
                mark.curve((12.9, 12.5), (10.7, 14.0), (12.6, 14.0));
                mark.line(&[(10.7, 14.0), (7.4, 14.0)]);
                mark.curve((7.4, 14.0), (5.1, 12.5), (5.5, 14.0));
                mark.line(&[(5.1, 12.5), (4.8, 8.4)]);
                mark.curve((13.2, 8.9), (13.0, 12.1), (18.6, 10.3));
                mark.curve((8.1, 6.2), (8.3, 3.6), (6.4, 5.1));
                mark.curve((11.0, 6.2), (11.2, 3.6), (9.3, 5.1));
                mark.line(&[(4.1, 16.1), (14.4, 16.1)]);
            }
            Self::GameWindows => {
                mark.rect(3.9, 7.0, 13.8, 15.8, 1.15);
                mark.line(&[(4.0, 9.6), (13.8, 9.6)]);
                mark.line(&[(7.1, 4.1), (16.0, 4.1), (16.0, 13.0)]);
            }
            Self::CustomCommands => {
                mark.rect(3.5, 5.0, 16.5, 15.0, 1.45);
                mark.line(&[(6.6, 8.0), (8.6, 10.0), (6.6, 12.0)]);
                mark.line(&[(10.6, 12.0), (13.5, 12.0)]);
            }
            Self::Workarounds => {
                mark.polygon(&[
                    (12.2, 3.8),
                    (10.2, 5.7),
                    (10.1, 8.0),
                    (4.1, 13.9),
                    (6.1, 15.9),
                    (12.0, 10.0),
                    (14.3, 9.9),
                    (16.2, 7.9),
                    (13.6, 8.0),
                    (12.2, 6.6),
                ]);
            }
            Self::Miscellaneous => {
                for (x, y) in [(6.8, 6.8), (13.2, 6.8), (6.8, 13.2), (13.2, 13.2)] {
                    mark.ellipse(x, y, 1.7, 1.7);
                }
            }
        }
    }
}

type Coord = (f32, f32);

struct Drawing {
    outline: PathBuilder,
    solid: Option<PathBuilder>,
    origin: Point<Pixels>,
    scale: f32,
}

impl Drawing {
    fn new(origin: Point<Pixels>, scale: f32) -> Self {
        Self {
            outline: PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width: 1.45 * scale,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..StrokeOptions::default()
            })),
            solid: None,
            origin,
            scale,
        }
    }

    fn at(&self, (x, y): Coord) -> Point<Pixels> {
        self.origin + point(px(x * self.scale), px(y * self.scale))
    }

    fn line(&mut self, points: &[Coord]) {
        self.outline.move_to(self.at(points[0]));
        for &point in &points[1..] {
            self.outline.line_to(self.at(point));
        }
    }

    fn polygon(&mut self, points: &[Coord]) {
        self.line(points);
        self.outline.close();
    }

    fn curve(&mut self, from: Coord, to: Coord, through: Coord) {
        self.outline.move_to(self.at(from));
        self.outline.curve_to(self.at(to), self.at(through));
    }

    fn rect(&mut self, left: f32, top: f32, right: f32, bottom: f32, radius: f32) {
        self.outline.move_to(self.at((left + radius, top)));
        self.outline.line_to(self.at((right - radius, top)));
        self.outline
            .curve_to(self.at((right, top + radius)), self.at((right, top)));
        self.outline.line_to(self.at((right, bottom - radius)));
        self.outline
            .curve_to(self.at((right - radius, bottom)), self.at((right, bottom)));
        self.outline.line_to(self.at((left + radius, bottom)));
        self.outline
            .curve_to(self.at((left, bottom - radius)), self.at((left, bottom)));
        self.outline.line_to(self.at((left, top + radius)));
        self.outline
            .curve_to(self.at((left + radius, top)), self.at((left, top)));
        self.outline.close();
    }

    fn ellipse(&mut self, x: f32, y: f32, rx: f32, ry: f32) {
        let (left, right) = (self.at((x - rx, y)), self.at((x + rx, y)));
        ellipse(
            &mut self.outline,
            left,
            right,
            point(px(rx * self.scale), px(ry * self.scale)),
        );
    }

    fn dot(&mut self, x: f32, y: f32, radius: f32) {
        let (left, right) = (self.at((x - radius, y)), self.at((x + radius, y)));
        let radius = px(radius * self.scale);
        ellipse(
            self.solid.get_or_insert_with(PathBuilder::fill),
            left,
            right,
            point(radius, radius),
        );
    }

    fn square(&mut self, x: f32, y: f32, width: f32) {
        let corners = [
            self.at((x, y)),
            self.at((x + width, y)),
            self.at((x + width, y + width)),
            self.at((x, y + width)),
        ];
        self.solid
            .get_or_insert_with(PathBuilder::fill)
            .add_polygon(&corners, true);
    }
}

fn ellipse(
    path: &mut PathBuilder,
    left: Point<Pixels>,
    right: Point<Pixels>,
    radii: Point<Pixels>,
) {
    path.move_to(left);
    path.arc_to(radii, px(0.0), false, true, right);
    path.arc_to(radii, px(0.0), false, true, left);
    path.close();
}
