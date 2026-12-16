macro_rules! line_icons {
    ($($($key:literal)|+ => $name:literal),+ $(,)?) => {
        pub(super) fn lookup(key: &str) -> Option<(&'static str, &'static [u8])> {
            match key {
                $($($key)|+ => Some((
                    concat!("kubai-line/", $name, ".svg"),
                    include_bytes!(concat!("../../resources/kubai-line/scalable/", $name, ".svg")),
                )),)+
                _ => None,
            }
        }
    };
}

line_icons! {
    "command-palette" => "command",
    "new" | "new-tab" => "plus",
    "close-tab" | "pane-close" => "x",
    "pane-layout" => "columns-2",
    "split-horizontal" | "pane-split-right" => "square-split-horizontal",
    "split-vertical" | "pane-split-down" => "square-split-vertical",
    "move-pane-to-tab" | "pane-move-to-new-tab" | "copy" => "copy",
    "zoom-pane" | "pane-zoom" => "maximize",
    "restore-pane" | "pane-restore" => "minimize",
    "sidebar-left" => "sidebar",
    "sidebar-toggle" => "panel-right",
    "search" => "search",
    "chevron-left" => "chevron-left",
    "chevron-right" => "chevron-right",
    "chevron-down" => "chevron-down",
    "add-account" | "accounts" | "noaccount" => "users",
    "more" => "more-horizontal",
    "check" => "check",
    "import" => "upload",
    "download" | "export" => "download",
    "refresh" => "sync",
    "play" | "launch" => "play",
    "folder" | "viewfolder" => "folder",
    "rename" => "pencil",
    "change-group" => "folder-input",
    "shortcut" => "square-arrow-up-right",
    "delete" => "trash",
    "instances" | "manage" => "blocks",
    "version" | "minecraft" => "cube",
    "memory" | "servers" => "server",
    "nil-mods" | "mods" | "loader-mods" | "loadermods" => "package",
    "core-mods" | "coremods" => "archive",
    "resource-packs" | "resourcepacks" => "layers",
    "data-packs" | "log" | "logs" => "file-text",
    "texture-packs" | "texturepacks" | "icon-themes" => "images",
    "shader-packs" | "shaderpacks" => "sun",
    "worlds" => "globe",
    "screenshots" => "camera",
    "settings" => "settings",
    "appearance" => "palette",
    "notes" => "notebook",
    "log-upload" => "file-up",
    "upgrade" | "checkupdate" => "circle-arrow-up",
    "java" => "coffee",
    "game-windows" => "app-window",
    "custom-commands" | "external-tools" | "externaltools" => "terminal",
    "workarounds" => "wrench",
    "miscellaneous" => "sliders",
    "language" => "languages",
    "proxy" => "network",
    "help" => "circle-help",
}
