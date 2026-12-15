#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Color,
    Number { min: f32, max: f32 },
    Toggle,
    Font,
}

pub(crate) struct Field {
    pub path: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub(super) default: DefaultValue,
}

#[derive(Clone, Copy)]
pub(super) enum Shade {
    Background(u32, u32),
    Surface(u32, u32),
    Alternate(u32, u32),
    Button(u32, u32),
    Border(u32, u32),
    Focus(u32, u32),
    Hover(u32, u32),
    Selection(u32, u32),
    Text(u32, u32),
    Muted(u32, u32),
    Link(u32, u32),
    Highlight(u32, u32),
    OnHighlight(u32, u32),
    Alert(u32, u32),
    Fixed(u32, u32),
    Backdrop(u32),
}
use Shade::*;

pub(super) enum DefaultValue {
    Color(Shade, &'static str),
    Number(f32),
    Toggle(bool),
    Font,
}

const fn color(
    path: &'static str,
    label: &'static str,
    shade: Shade,
    parent: &'static str,
) -> Field {
    Field {
        path,
        label,
        kind: Kind::Color,
        default: DefaultValue::Color(shade, parent),
    }
}

const fn number(
    path: &'static str,
    label: &'static str,
    default: f32,
    min: f32,
    max: f32,
) -> Field {
    Field {
        path,
        label,
        kind: Kind::Number { min, max },
        default: DefaultValue::Number(default),
    }
}

pub(crate) const FIELDS: &[Field] = &[
    color(
        "window.background",
        "Background",
        Background(0x15131d, 0xf3f3f3),
        "",
    ),
    color(
        "window.settingsBackground",
        "Settings background",
        Background(0x100d19, 0xf3f3f3),
        "window.background",
    ),
    color(
        "window.surface",
        "Cards and menus",
        Surface(0x201d2b, 0xffffff),
        "",
    ),
    color("window.control", "Controls", Button(0x2c273b, 0xf7f5f9), ""),
    color("window.text", "Text", Text(0xeeeaf6, 0x211b28), ""),
    color(
        "window.mutedText",
        "Secondary text",
        Muted(0xb4adc3, 0x62596b),
        "",
    ),
    color("window.border", "Borders", Border(0x373244, 0xcfc9d7), ""),
    color("window.hover", "Hover", Hover(0x2a2539, 0xe9e3f1), ""),
    color(
        "window.selection",
        "Selection",
        Selection(0x41345e, 0xdfd3f4),
        "",
    ),
    color("window.accent", "Accent", Link(0xcab8ff, 0x52408a), ""),
    color(
        "window.accentText",
        "Accent text",
        Link(0xdcd2ff, 0x52408a),
        "",
    ),
    color("window.danger", "Errors", Alert(0xe9a3aa, 0x982841), ""),
    color("window.warning", "Warnings", Fixed(0xe5bd89, 0x86500d), ""),
    color("window.success", "Success", Fixed(0x97daa5, 0x27673d), ""),
    Field {
        path: "window.modalBackdrop",
        label: "Dialog backdrop",
        kind: Kind::Color,
        default: DefaultValue::Color(Backdrop(0x08060c99), ""),
    },
    number("window.opacity", "Background opacity", 1., 0.25, 1.),
    Field {
        path: "window.blur",
        label: "Blur behind window",
        kind: Kind::Toggle,
        default: DefaultValue::Toggle(false),
    },
    Field {
        path: "window.shadows",
        label: "Popover shadows",
        kind: Kind::Toggle,
        default: DefaultValue::Toggle(true),
    },
    color(
        "tabs.background",
        "Tab tooltip background",
        Surface(0x201d2b, 0xffffff),
        "window.surface",
    ),
    color(
        "tabs.activeBackground",
        "Active tab",
        Selection(0x41345e, 0xdfd3f4),
        "window.selection",
    ),
    color(
        "tabs.activeBorder",
        "Active border",
        Border(0x65538d, 0xcfc9d7),
        "window.border",
    ),
    color(
        "tabs.activeText",
        "Active title",
        Text(0xeeeaf6, 0x211b28),
        "window.text",
    ),
    color(
        "tabs.inactiveText",
        "Inactive title",
        Muted(0xb4adc3, 0x62596b),
        "window.mutedText",
    ),
    color(
        "tabs.hoverBackground",
        "Hover",
        Hover(0x2a2539, 0xe9e3f1),
        "window.hover",
    ),
    number("tabs.borderRadius", "Corner radius", 16., 0., 16.),
    number("tabs.previewBorderRadius", "Preview radius", 7., 0., 16.),
    color(
        "panes.background",
        "Background",
        Background(0x15131d, 0xf3f3f3),
        "window.background",
    ),
    color(
        "panes.activeBorder",
        "Active border",
        Focus(0xa995ef, 0x7952bb),
        "window.accent",
    ),
    color(
        "panes.divider",
        "Inactive border",
        Border(0x373244, 0xcfc9d7),
        "window.border",
    ),
    color(
        "sidebar.background",
        "Background",
        Alternate(0x16121f, 0xecebed),
        "window.surface",
    ),
    color(
        "sidebar.border",
        "Border",
        Border(0x332b40, 0xcfc9d7),
        "window.border",
    ),
    color(
        "sidebar.selection",
        "Selected row",
        Hover(0x282230, 0xe9e3f1),
        "window.selection",
    ),
    color(
        "sidebar.text",
        "Title",
        Text(0xeee8f6, 0x211b28),
        "window.text",
    ),
    color(
        "sidebar.mutedText",
        "Secondary text",
        Muted(0xa39aae, 0x62596b),
        "window.mutedText",
    ),
    color(
        "sidebar.launchText",
        "Launch button text",
        OnHighlight(0x241123, 0xffffff),
        "",
    ),
    number("sidebar.borderRadius", "Corner radius", 10., 0., 28.),
    number("sidebar.rowRadius", "Row radius", 6., 0., 14.),
    color(
        "commandPalette.background",
        "Background",
        Surface(0x24202f, 0xffffff),
        "window.surface",
    ),
    color(
        "commandPalette.border",
        "Border",
        Border(0x504d59, 0xcfc9d7),
        "window.border",
    ),
    color(
        "commandPalette.input",
        "Search field",
        Button(0x3a3744, 0xf7f5f9),
        "window.control",
    ),
    color(
        "commandPalette.text",
        "Text",
        Text(0xf5f5f5, 0x211b28),
        "window.text",
    ),
    color(
        "commandPalette.mutedText",
        "Secondary text",
        Muted(0xa19da9, 0x62596b),
        "window.mutedText",
    ),
    color(
        "commandPalette.selection",
        "Selection",
        Highlight(0xd74db4, 0x942875),
        "window.accent",
    ),
    color(
        "commandPalette.selectedText",
        "Selected text",
        OnHighlight(0x241123, 0xffffff),
        "",
    ),
    color(
        "commandPalette.badge",
        "Action badge",
        Border(0x56535e, 0xcfc9d7),
        "window.control",
    ),
    color(
        "commandPalette.divider",
        "Divider",
        Border(0x2f2b39, 0xcfc9d7),
        "window.border",
    ),
    color(
        "commandPalette.keyBorder",
        "Shortcut outline",
        Border(0x474253, 0xcfc9d7),
        "window.border",
    ),
    color(
        "commandPalette.searchIcon",
        "Search icon",
        Muted(0x929099, 0x62596b),
        "window.mutedText",
    ),
    color(
        "commandPalette.danger",
        "Destructive actions",
        Alert(0xffb5cb, 0x982841),
        "window.danger",
    ),
    Field {
        path: "commandPalette.backdrop",
        label: "Backdrop",
        kind: Kind::Color,
        default: DefaultValue::Color(Backdrop(0x08060c99), "window.modalBackdrop"),
    },
    number("commandPalette.borderRadius", "Corner radius", 16., 0., 24.),
    Field {
        path: "typography.fontFamily",
        label: "Interface font",
        kind: Kind::Font,
        default: DefaultValue::Font,
    },
    number("typography.tabSize", "Tab title size", 13., 9., 18.),
];

pub(super) const SHADES: &[(&str, &str, Shade)] = &[
    (
        "workspace.canvas",
        "window.background",
        Background(0x15131d, 0xf3f3f3),
    ),
    (
        "workspace.library",
        "sidebar.background",
        Alternate(0x16121f, 0xecebed),
    ),
    (
        "workspace.libraryBorder",
        "sidebar.border",
        Border(0x332b40, 0xcfc9d7),
    ),
    (
        "workspace.sidebar",
        "sidebar.background",
        Alternate(0x16121f, 0xecebed),
    ),
    (
        "workspace.sidebarBorder",
        "sidebar.border",
        Border(0x332b40, 0xcfc9d7),
    ),
    (
        "workspace.tile",
        "window.surface",
        Surface(0x201d2b, 0xffffff),
    ),
    (
        "settings.background",
        "window.settingsBackground",
        Background(0x100d19, 0xf3f3f3),
    ),
    (
        "settings.card",
        "window.surface",
        Surface(0x1a1624, 0xffffff),
    ),
    (
        "settings.sidebar",
        "sidebar.background",
        Alternate(0x16121f, 0xecebed),
    ),
    (
        "settings.sidebarBorder",
        "sidebar.border",
        Border(0x332b40, 0xcfc9d7),
    ),
    (
        "settings.selectedNav",
        "sidebar.selection",
        Selection(0x282230, 0xe9e3f1),
    ),
    ("settings.navText", "sidebar.text", Text(0xeee8f6, 0x211b28)),
    (
        "settings.inactiveNavText",
        "sidebar.mutedText",
        Text(0xeee8f6, 0x211b28),
    ),
    (
        "settings.search",
        "window.control",
        Button(0x272230, 0xf7f5f9),
    ),
    (
        "settings.switchActive",
        "window.accent",
        Focus(0x875296, 0x875296),
    ),
    (
        "settings.activeSwitchKnob",
        "",
        OnHighlight(0xf2eff7, 0xf2eff7),
    ),
    (
        "preview.background",
        "window.background",
        Background(0x15131d, 0xf3f3f3),
    ),
    (
        "preview.selection",
        "window.selection",
        Selection(0x41345e, 0xdfd3f4),
    ),
    (
        "preview.selectedText",
        "window.text",
        Text(0xeeeaf6, 0x211b28),
    ),
    (
        "controls.logBackground",
        "window.surface",
        Surface(0x14121b, 0xf3f3f3),
    ),
    (
        "controls.thumbnail",
        "window.surface",
        Alternate(0x16121f, 0xecebed),
    ),
    (
        "controls.navigation",
        "window.surface",
        Alternate(0x19151f, 0xecebed),
    ),
    (
        "controls.card",
        "window.surface",
        Surface(0x1a1624, 0xffffff),
    ),
    (
        "controls.iconTile",
        "window.surface",
        Alternate(0x221b30, 0xecebed),
    ),
    (
        "controls.signedIn",
        "window.success",
        Fixed(0x22cb55, 0x22cb55),
    ),
    (
        "controls.rowHover",
        "window.hover",
        Hover(0x231d2f, 0xe9e3f1),
    ),
    ("controls.primaryText", "", OnHighlight(0x241a3a, 0xffffff)),
    ("controls.successBackground", "", Fixed(0x24392d, 0xdcefe2)),
    (
        "controls.insetInput",
        "window.control",
        Button(0x252030, 0xf7f5f9),
    ),
    (
        "controls.field",
        "window.control",
        Button(0x252130, 0xf7f5f9),
    ),
    (
        "controls.segmented",
        "window.control",
        Button(0x27212f, 0xf7f5f9),
    ),
    (
        "controls.search",
        "window.control",
        Button(0x272230, 0xf7f5f9),
    ),
    (
        "controls.navHover",
        "window.hover",
        Hover(0x282230, 0xe9e3f1),
    ),
    (
        "controls.button",
        "window.control",
        Button(0x292433, 0xf7f5f9),
    ),
    (
        "controls.rowFocus",
        "window.selection",
        Selection(0x2d2339, 0xdfd3f4),
    ),
    (
        "controls.fieldHover",
        "window.hover",
        Hover(0x2f293c, 0xe9e3f1),
    ),
    (
        "controls.thumbnailBorder",
        "window.border",
        Border(0x2f2b39, 0xcfc9d7),
    ),
    (
        "controls.divider",
        "window.border",
        Border(0x332b40, 0xcfc9d7),
    ),
    (
        "controls.contentHover",
        "window.hover",
        Hover(0x332e42, 0xe9e3f1),
    ),
    (
        "controls.buttonHover",
        "window.hover",
        Hover(0x352c40, 0xe9e3f1),
    ),
    ("controls.deletionBackground", "", Fixed(0x36232c, 0xfae3e9)),
    (
        "controls.selectedItem",
        "window.selection",
        Selection(0x3a2840, 0xdfd3f4),
    ),
    (
        "controls.selectedRow",
        "window.selection",
        Selection(0x3a3051, 0xdfd3f4),
    ),
    (
        "controls.controlHover",
        "window.hover",
        Hover(0x3a314e, 0xe9e3f1),
    ),
    (
        "controls.toggleTrack",
        "window.control",
        Fixed(0x3a3346, 0xb2aeb8),
    ),
    (
        "controls.selectedWorld",
        "window.selection",
        Selection(0x3b2848, 0xdfd3f4),
    ),
    (
        "controls.insetBorder",
        "window.border",
        Border(0x3c3549, 0xcfc9d7),
    ),
    ("controls.errorBackground", "", Fixed(0x402735, 0xfae3e9)),
    (
        "controls.switchTrack",
        "window.control",
        Fixed(0x423d4b, 0xb2aeb8),
    ),
    ("controls.dangerButton", "", Fixed(0x482c38, 0xf9e1e4)),
    (
        "controls.swatchBorder",
        "window.border",
        Border(0x504d59, 0xcfc9d7),
    ),
    (
        "commandPalette.hover",
        "window.hover",
        Fixed(0x393345, 0xece9f2),
    ),
    (
        "controls.primaryPressed",
        "window.accent",
        Focus(0xa995ef, 0x7952bb),
    ),
    ("controls.dangerPressed", "", Fixed(0x70394a, 0xeeb7c3)),
    ("controls.dangerHover", "", Fixed(0x5d3443, 0xf4c9d2)),
    (
        "controls.inputBorder",
        "window.border",
        Border(0x655a78, 0xcfc9d7),
    ),
    (
        "controls.textSelection",
        "window.accent",
        Focus(0x6a53a3, 0x7952bb),
    ),
    ("controls.dangerBorder", "", Fixed(0x6b424f, 0xb78189)),
    (
        "controls.scrollbarTrack",
        "window.control",
        Button(0x302a3c, 0xeeeaf3),
    ),
    (
        "controls.scrollbarDrag",
        "window.mutedText",
        Muted(0xa39aae, 0x62596b),
    ),
    (
        "controls.scrollbarThumb",
        "window.mutedText",
        Muted(0x81778c, 0x62596b),
    ),
    (
        "controls.switchActive",
        "window.accent",
        Focus(0x875296, 0x875296),
    ),
    (
        "controls.searchIcon",
        "window.mutedText",
        Muted(0x929099, 0x62596b),
    ),
    (
        "controls.placeholder",
        "window.mutedText",
        Muted(0xa19da9, 0x62596b),
    ),
    (
        "controls.secondary",
        "window.mutedText",
        Muted(0xa39aae, 0x62596b),
    ),
    (
        "controls.subdued",
        "window.mutedText",
        Muted(0xa59ab2, 0x62596b),
    ),
    ("controls.focus", "window.accent", Focus(0xa995ef, 0x7952bb)),
    (
        "controls.primaryHover",
        "window.accentText",
        Link(0xdfd4ff, 0x6b4fa0),
    ),
    (
        "controls.logSelection",
        "window.selection",
        Selection(0x41345e, 0xdfd3f4),
    ),
    (
        "controls.selectedLogText",
        "window.accentText",
        Link(0xe4d7ff, 0x52408a),
    ),
    ("controls.link", "window.accent", Link(0xe766cc, 0x942875)),
    ("controls.text", "window.text", Text(0xeee8f6, 0x211b28)),
    ("controls.toggleKnob", "", Fixed(0xeee9f0, 0xeee9f0)),
    ("controls.switchKnob", "", Fixed(0xf2eff7, 0xf2eff7)),
    ("controls.activeSwitchKnob", "", Fixed(0xf2eff7, 0xf2eff7)),
    (
        "controls.errorText",
        "window.danger",
        Alert(0xfac3cf, 0x982841),
    ),
];
