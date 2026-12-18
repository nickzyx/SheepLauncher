use super::{KUBAI_LINE, KUBAI_LINE_SOLID, KUBAI_TWO_TONE};

macro_rules! bundled_icon {
    ($pack:literal, $name:literal) => {
        (
            concat!($pack, "/", $name, ".svg"),
            include_bytes!(concat!(
                "../../resources/",
                $pack,
                "/scalable/",
                $name,
                ".svg"
            )),
        )
    };
}

macro_rules! two_tone_icon {
    ($name:literal) => {
        bundled_icon!("kubai-two-tone", $name)
    };
    ($name:literal, line) => {
        bundled_icon!("kubai-line", $name)
    };
    ($name:literal, $alternate:literal) => {
        bundled_icon!("kubai-two-tone", $alternate)
    };
}

macro_rules! kubai_icons {
    ($($($key:literal)|+ => $name:literal $(($fallback:tt))?),+ $(,)?) => {
        pub(super) fn lookup(pack: &str, key: &str) -> Option<(&'static str, &'static [u8])> {
            Some(match (pack, key) {
                $(
                    (KUBAI_LINE, $($key)|+) => bundled_icon!("kubai-line", $name),
                    (KUBAI_TWO_TONE, $($key)|+) => two_tone_icon!($name $(, $fallback)?),
                    (KUBAI_LINE_SOLID, $($key)|+) => bundled_icon!("kubai-line-solid", $name),
                )+
                _ => return None,
            })
        }
    };
}

kubai_icons! {
    "command-palette" => "command",
    "new" => "plus" (line),
    "new-tab" => "plus" ("plus-square"),
    "close-tab" | "pane-close" => "x" ("square-x"),
    "undo-2" => "undo-2" ("undo"),
    "save" => "save",
    "theme-auto" => "monitor",
    "theme-dark" => "moon",
    "pane-layout" => "columns-2" ("columns"),
    "split-horizontal" | "pane-split-right" => "square-split-horizontal" ("split-view"),
    "split-vertical" | "pane-split-down" => "square-split-vertical" ("split-view-stacked"),
    "move-pane-to-tab" | "pane-move-to-new-tab" | "copy" => "copy",
    "zoom-pane" | "pane-zoom" => "maximize",
    "restore-pane" | "pane-restore" => "minimize",
    "sidebar-left" => "sidebar",
    "sidebar-toggle" => "panel-right",
    "search" => "search",
    "chevron-left" => "chevron-left" (line),
    "chevron-right" => "chevron-right" (line),
    "chevron-down" => "chevron-down" (line),
    "add-account" | "accounts" | "noaccount" => "users",
    "more" => "more-horizontal",
    "check" => "check" (line),
    "import" => "upload",
    "download" | "export" => "download",
    "refresh" => "sync",
    "play" | "launch" => "play",
    "folder" | "viewfolder" => "folder",
    "rename" => "pencil",
    "change-group" => "folder-input" (line),
    "shortcut" => "square-arrow-up-right",
    "delete" => "trash",
    "instances" => "blocks",
    "version" | "minecraft" => "cube",
    "memory" | "servers" => "server",
    "nil-mods" | "mods" | "loader-mods" | "loadermods" => "package",
    "core-mods" | "coremods" => "archive",
    "resource-packs" | "resourcepacks" => "layers",
    "data-packs" | "log" | "logs" => "file-text",
    "texture-packs" | "texturepacks" | "icon-themes" => "images",
    "theme-light" | "shader-packs" | "shaderpacks" => "sun",
    "worlds" => "globe",
    "screenshots" => "camera",
    "settings" => "settings",
    "notifications" => "bell",
    "info" => "info",
    "appearance" => "palette" (line),
    "notes" => "notebook",
    "log-upload" => "file-up",
    "upgrade" | "checkupdate" => "circle-arrow-up",
    "java" => "coffee",
    "game-windows" => "app-window",
    "custom-commands" | "external-tools" | "externaltools" => "terminal",
    "workarounds" => "wrench",
    "miscellaneous" => "sliders",
    "language" => "languages" (line),
    "proxy" => "network",
    "help" => "circle-help",
}
