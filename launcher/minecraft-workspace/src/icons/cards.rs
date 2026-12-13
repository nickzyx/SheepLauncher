use gpui::{
    App, Bounds, BoxShadow, IntoElement, Rgba, Window, canvas, fill, linear_color_stop,
    linear_gradient, prelude::*, px, rgb, size,
};
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
struct Style {
    radius: f32,
    border: f32,
    gradient: f32,
    shadow: f32,
    highlight: f32,
    scale: f32,
}

#[derive(Deserialize)]
struct Palette {
    card: Rgba,
    ink: Rgba,
}

#[derive(Deserialize)]
struct Card {
    id: String,
    glyph: String,
    light: Palette,
    dark: Palette,
}

static STYLE: LazyLock<Style> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../resources/workspace-icons/style.json"))
        .expect("Workspace icon style")
});

static CARDS: LazyLock<HashMap<String, Card>> = LazyLock::new(|| {
    let cards: Vec<Card> =
        serde_json::from_str(include_str!("../../resources/workspace-icons/cards.json"))
            .expect("Workspace icon cards");
    cards
        .into_iter()
        .map(|card| (card.id.clone(), card))
        .collect()
});

#[derive(IntoElement)]
pub(super) struct WorkspaceIcon(&'static Card, bool);

pub(super) fn lookup(key: &str, light: bool) -> Option<WorkspaceIcon> {
    let spec = super::registry::lookup(key);
    if !spec.path.starts_with("lucide/")
        || matches!(
            key,
            "check"
                | "chevron-down"
                | "chevron-left"
                | "chevron-right"
                | "more"
                | "search"
                | "play"
                | "new-tab"
                | "close-tab"
                | "command-palette"
        )
    {
        return None;
    }
    CARDS
        .get(key)
        .or_else(|| CARDS.get(spec.name))
        .map(|p| WorkspaceIcon(p, light))
}

fn gradient(top: Rgba, bottom: Rgba) -> gpui::Background {
    linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(bottom, 1.),
    )
}

impl RenderOnce for WorkspaceIcon {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let artwork = self.0;
        let palette = if self.1 {
            &artwork.light
        } else {
            &artwork.dark
        };
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let side = bounds.size.width.min(bounds.size.height);
                let unit = side / 18.;
                let card_side = unit * 16.;
                let card = window.pixel_snap_bounds(Bounds::centered_at(
                    bounds.center(),
                    size(card_side, card_side),
                ));
                if card.is_empty() {
                    return;
                }
                let style = &*STYLE;
                let radius = unit * style.radius;
                let border = window.pixel_snap(unit * style.border);
                let white = rgb(0xffffff);
                let black = rgb(0);
                let shade = |amount| palette.card.blend(black.alpha(amount));
                let tint = |amount| palette.card.blend(white.alpha(amount));

                window.paint_drop_shadows(
                    card,
                    radius.into(),
                    &[
                        BoxShadow::new(px(0.), unit * 0.32, black.alpha(style.shadow).into())
                            .blur_radius(unit),
                    ],
                );
                window.paint_quad(
                    fill(card, gradient(shade(0.12), shade(0.24))).corner_radii(radius),
                );
                let inner = card.inset(border);
                let inner_radius = (radius - border).max(px(0.));
                window.paint_quad(
                    fill(inner, gradient(tint(style.gradient), shade(style.gradient)))
                        .corner_radii(inner_radius),
                );
                window.paint_inset_shadows(
                    inner,
                    inner_radius.into(),
                    &[
                        BoxShadow::new(px(0.), unit * 0.55, white.alpha(style.highlight).into())
                            .inset(),
                    ],
                );

                let glyph = card_side * style.scale;
                let _ = window.paint_svg(
                    Bounds::centered_at(card.center(), size(glyph, glyph)),
                    format!("workspace/{}.svg", artwork.id).into(),
                    Some(artwork.glyph.as_bytes()),
                    Default::default(),
                    palette.ink.into(),
                    cx,
                );
            },
        )
        .size_full()
    }
}
