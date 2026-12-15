use super::{Palette, mix};
use gpui::{Rgba, rgb};

/// One set of component colors per built-in theme. Native surfaces are
/// independent of the terminal palette. Control overlay amounts are per mille.
pub(in crate::workspace) struct BuiltinPalette {
    pub canvas: u32,
    pub pane: u32,
    pub border: u32,
    pub active_tab: u32,
    pub active_border: u32,
    pub sidebar: u32,
    pub sidebar_border: u32,
    pub selected: u32,
    pub search: u32,
    pub card: u32,
    pub switch_track: u32,
    pub switch_knob: u32,
    pub raised: u32,
    pub overlay_control: u32,
    pub strong_border: u32,
    pub scrollbar: u32,
    pub text: u32,
    pub secondary: u32,
    pub tertiary: u32,
    pub control: u32,
    pub hover: u32,
    pub pressed: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub accent_container: u32,
    pub accent_border: u32,
    pub danger: u32,
    pub danger_container: u32,
    pub success: u32,
    pub success_container: u32,
    pub warning: u32,
    pub terminal: u32,
    pub terminal_text: u32,
    pub terminal_cursor: u32,
    pub terminal_debug: u32,
    pub terminal_selection: u32,
    pub terminal_selected_text: u32,
    pub ansi: [u32; 8],
}

impl BuiltinPalette {
    pub(in crate::workspace) fn widget_palette(&self) -> Palette {
        [
            ("Window", self.canvas),
            ("WindowText", self.text),
            ("Base", self.pane),
            ("AlternateBase", self.sidebar),
            ("Text", self.text),
            ("Button", self.overlay_control),
            ("ButtonText", self.text),
            ("Highlight", self.accent),
            ("HighlightedText", self.on_accent),
            ("Link", self.accent),
            ("ToolTipBase", self.raised),
            ("ToolTipText", self.text),
        ]
        .map(|(role, color)| (role.to_owned(), color))
        .into()
    }

    pub(in crate::workspace) fn log_palette(&self) -> Palette {
        [
            ("Launcher", self.terminal_cursor),
            ("Message", self.terminal_text),
            ("Debug", self.terminal_debug),
            ("Warning", self.warning),
            ("Error", self.danger),
            ("Fatal", self.danger),
            ("FatalHighlight", self.danger_container),
        ]
        .map(|(role, color)| (role.to_owned(), color))
        .into()
    }

    pub(in crate::workspace) fn color(&self, path: &str, accent: Option<u32>) -> Option<Rgba> {
        if let Some(color) = accent.and_then(|rgb| accent_color(path, rgb, self.canvas)) {
            return Some(color);
        }
        let overlay = |base, alpha| mix(base, self.text, alpha, 1000);
        let color = match path {
            "window.modalBackdrop" | "commandPalette.backdrop" => {
                return Some(rgb(mix(self.canvas, 0, 3, 4)).alpha(0.6));
            }
            "commandPalette.hover" => overlay(self.raised, self.hover),
            "workspace.canvas"
            | "settings.background"
            | "window.background"
            | "window.settingsBackground" => self.canvas,
            "workspace.library" | "panes.background" | "preview.background" => self.pane,
            "workspace.libraryBorder" => self.border,
            "workspace.sidebar"
            | "settings.sidebar"
            | "sidebar.background"
            | "controls.navigation"
            | "controls.thumbnail" => self.sidebar,
            "workspace.sidebarBorder" | "settings.sidebarBorder" | "sidebar.border" => {
                self.sidebar_border
            }
            "workspace.tile" | "settings.selectedNav" | "sidebar.selection" => self.selected,
            "tabs.activeBackground" => self.active_tab,
            "tabs.activeBorder" => self.active_border,
            "settings.card" | "controls.card" => self.card,
            "settings.navText" | "settings.inactiveNavText" => self.text,
            "settings.search" | "controls.search" => self.search,
            "settings.switchActive" | "controls.switchActive" => self.switch_track,
            "settings.activeSwitchKnob" | "controls.activeSwitchKnob" => self.switch_knob,
            "preview.selection" => self.terminal_selection,
            "preview.selectedText" => self.terminal_selected_text,
            "window.surface" | "tabs.background" | "commandPalette.background" => self.raised,
            "window.control" | "controls.segmented" | "controls.button" => {
                overlay(self.pane, self.control)
            }
            "window.text"
            | "tabs.activeText"
            | "sidebar.text"
            | "commandPalette.text"
            | "controls.text" => self.text,
            "window.mutedText"
            | "tabs.inactiveText"
            | "sidebar.mutedText"
            | "commandPalette.mutedText"
            | "commandPalette.searchIcon"
            | "controls.searchIcon"
            | "controls.placeholder"
            | "controls.secondary" => self.secondary,
            "controls.subdued" => self.tertiary,
            "window.border"
            | "panes.divider"
            | "commandPalette.divider"
            | "controls.thumbnailBorder"
            | "controls.divider"
            | "controls.insetBorder" => self.border,
            "window.hover"
            | "controls.contentHover"
            | "controls.fieldHover"
            | "controls.buttonHover"
            | "controls.controlHover" => overlay(self.pane, self.hover),
            "window.selection"
            | "controls.selectedItem"
            | "controls.selectedRow"
            | "controls.selectedWorld" => overlay(self.pane, self.pressed),
            "window.accent" | "window.accentText" | "controls.link" => self.accent,
            "panes.activeBorder" | "controls.focus" => self.accent_border,
            "window.danger"
            | "commandPalette.danger"
            | "controls.dangerBorder"
            | "controls.errorText" => self.danger,
            "window.warning" => self.warning,
            "window.success" | "controls.signedIn" => self.success,
            "tabs.hoverBackground" => overlay(self.canvas, self.hover),
            "controls.rowFocus" => overlay(self.sidebar, self.pressed),
            "controls.navHover" | "controls.rowHover" => overlay(self.sidebar, self.hover),
            "sidebar.launchText" | "controls.primaryText" => self.on_accent,
            "commandPalette.border"
            | "commandPalette.keyBorder"
            | "controls.swatchBorder"
            | "controls.inputBorder"
            | "controls.toggleTrack"
            | "controls.switchTrack" => self.strong_border,
            "commandPalette.input" | "commandPalette.badge" | "controls.iconTile" => {
                self.overlay_control
            }
            "commandPalette.selection" => self.accent_container,
            "commandPalette.selectedText" => readable_text(self.accent, self.accent_container),
            "controls.logBackground" => self.terminal,
            "controls.textSelection" => mix(self.canvas, self.text, 1, 5),
            "controls.logSelection" => self.terminal_selection,
            "controls.selectedLogText" => self.terminal_selected_text,
            "controls.successBackground" => self.success_container,
            "controls.insetInput" | "controls.field" => overlay(self.canvas, self.control),
            "controls.deletionBackground"
            | "controls.errorBackground"
            | "controls.dangerButton" => self.danger_container,
            "controls.dangerHover" => button_state(self.danger_container, self.danger, 1),
            "controls.scrollbarThumb" => self.scrollbar,
            "controls.scrollbarTrack" => overlay(self.canvas, self.control),
            "controls.scrollbarDrag" => self.secondary,
            "controls.primaryHover" => button_state(self.accent, self.on_accent, 1),
            "controls.primaryPressed" => button_state(self.accent, self.on_accent, 2),
            "controls.dangerPressed" => button_state(self.danger_container, self.danger, 2),
            "controls.toggleKnob" | "controls.switchKnob" => self.text,
            _ => return None,
        };
        Some(rgb(color))
    }
}

pub(super) fn accent_color(path: &str, accent: u32, canvas: u32) -> Option<Rgba> {
    let color = match path {
        "window.accent"
        | "window.accentText"
        | "controls.switchActive"
        | "settings.switchActive"
        | "controls.link"
        | "panes.activeBorder"
        | "controls.focus" => accent,
        "commandPalette.selectedText" => readable_text(accent, mix(canvas, accent, 1, 7)),
        "sidebar.launchText"
        | "controls.primaryText"
        | "controls.activeSwitchKnob"
        | "settings.activeSwitchKnob" => contrasting_text(accent),
        "commandPalette.selection" => mix(canvas, accent, 1, 7),
        "controls.primaryHover" => button_state(accent, contrasting_text(accent), 1),
        "controls.primaryPressed" => button_state(accent, contrasting_text(accent), 2),
        _ => return None,
    };
    Some(rgb(color))
}

// Push the fill away from its label to preserve contrast during interaction.
fn button_state(fill: u32, label: u32, step: u32) -> u32 {
    mix(fill, contrasting_text(label), step, 10)
}

fn luminance(rgb: u32) -> f32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    let linear = |v: u8| {
        let v = f32::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

pub(super) fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn readable_text(ink: u32, fill: u32) -> u32 {
    let target = contrasting_text(fill);
    (0..20)
        .map(|step| mix(ink, target, step, 20))
        .find(|&candidate| contrast(candidate, fill) >= 4.5)
        .unwrap_or(target)
}

pub(super) fn contrasting_text(rgb: u32) -> u32 {
    if luminance(rgb) >= 0.179 {
        0x000000
    } else {
        0xffffff
    }
}
