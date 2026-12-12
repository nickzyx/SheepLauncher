//! Paint Studio cards at their final layout size, including on scaled displays.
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
struct Project {
    id: String,
    glyph: String,
    light: Palette,
    dark: Palette,
}

static STYLE: LazyLock<Style> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../resources/workspace-icons/style.json"))
        .expect("Workspace icon style")
});

static CARDS: LazyLock<HashMap<String, Project>> = LazyLock::new(|| {
    let projects: Vec<Project> = serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/workspace-icons.json"
    )))
    .expect("Workspace icon projects");
    projects.into_iter().map(|p| (p.id.clone(), p)).collect()
});

#[derive(IntoElement)]
pub(super) struct WorkspaceIcon(&'static Project, bool);

pub(super) fn lookup(key: &str, light: bool) -> Option<WorkspaceIcon> {
    let spec = super::registry::lookup(key);
    // Custom pane controls and compact interface symbols keep their monochrome glyphs.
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
        let project = self.0;
        let palette = if self.1 {
            &project.light
        } else {
            &project.dark
        };
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                // Studio's 18-unit canvas includes one unit of space for the shadow.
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

                // GPUI caches the SVG mask by path and device-pixel dimensions.
                // Use a separate key from the thinner monochrome control glyph.
                let glyph = card_side * style.scale;
                let _ = window.paint_svg(
                    Bounds::centered_at(card.center(), size(glyph, glyph)),
                    format!("workspace/{}.svg", project.id).into(),
                    Some(project.glyph.as_bytes()),
                    Default::default(),
                    palette.ink.into(),
                    cx,
                );
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_uses_scalable_studio_projects() {
        assert!(!CARDS.is_empty());
        for project in CARDS.values() {
            assert!(
                project.glyph.contains("<svg") && !project.glyph.contains("<image"),
                "{}",
                project.id
            );
            assert_ne!(project.light.card, project.dark.card);
        }
        assert!(STYLE.scale > 0. && STYLE.scale <= 1.);
    }

    #[test]
    fn tab_bar_and_pane_controls_keep_their_existing_glyphs() {
        for key in [
            "new-tab",
            "close-tab",
            "command-palette",
            "chevron-left",
            "chevron-right",
            "sidebar-toggle",
            "pane-split-right",
            "pane-split-down",
            "pane-move-to-new-tab",
            "pane-zoom",
            "pane-restore",
            "pane-close",
            "check",
        ] {
            assert!(lookup(key, false).is_none(), "{key}");
        }
    }

    #[test]
    fn roles_can_override_a_shared_lucide_glyph() {
        for (role, id) in [
            ("java", "java"),
            ("resource-packs", "layers"),
            ("data-packs", "data-packs"),
            ("log", "file-text"),
            ("logs", "logs"),
            ("memory", "memory"),
            ("nil-mods", "nil-mods"),
            ("appearance", "palette"),
        ] {
            assert!(
                std::ptr::eq(lookup(role, false).unwrap().0, &CARDS[id]),
                "{role}"
            );
        }
    }
}
