pub(super) struct Spec {
    pub aliases: &'static [&'static str],
    pub path: &'static str,
    pub svg: &'static [u8],
}

macro_rules! artwork {
    ($name:literal, $aliases:expr) => {
        artwork!($name, $aliases, "lucide")
    };
    ($name:literal, $aliases:expr, $directory:literal) => {
        Spec {
            aliases: $aliases,
            path: concat!($directory, "/", $name, ".svg"),
            svg: include_bytes!(concat!($directory, "/", $name, ".svg")),
        }
    };
}

macro_rules! registry {
    ($($group:literal { $($key:literal => $label:literal, $name:literal $(in $directory:literal)? $(, [$($alias:literal),+])?;)+ })+) => {
        pub(super) const PREVIEW_GROUPS: &[super::PreviewGroup] = &[
            $(($group, &[$(($key, $label)),+])),+
        ];

        pub(super) fn lookup(key: &str) -> Spec {
            match key {
                $($($key => artwork!($name, &[$($($alias),+)?] $(, $directory)?),)+)+
                _ => artwork!("image-off", &[]),
            }
        }
    };
}

registry! {
    "Launcher" {
        "java" => "Java", "java" in "workspace";
        "appearance" => "Appearance", "palette", ["settings"];
        "theme-auto" => "Auto theme", "monitor";
        "theme-light" => "Light theme", "sun";
        "theme-dark" => "Dark theme", "moon";
        "language" => "Language", "languages";
        "accounts" => "Accounts", "users", ["noaccount"];
        "settings" => "Settings", "settings";
        "notifications" => "Notifications", "bell";
        "info" => "Information", "info";
        "add-account" => "Add account", "users";
        "noaccount" => "No account", "users", ["accounts"];
        "icon-themes" => "Icon themes", "images", ["appearance"];
        "game-windows" => "Game windows", "app-window", ["instance-settings"];
        "miscellaneous" => "Miscellaneous", "sliders-horizontal", ["settings"];
    }
    "Instances" {
        "instances" => "Instances", "boxes", ["instance-settings", "manage", "launcher"];
        "version" => "Version", "box", ["minecraft"];
        "minecraft" => "Minecraft", "box", ["version"];
        "mods" => "Mods", "package", ["loader-mods", "loadermods"];
        "worlds" => "Worlds", "earth";
        "screenshots" => "Screenshots", "camera";
        "folder" => "Folder", "folder", ["viewfolder"];
        "notes" => "Notes", "notebook";
        "viewfolder" => "View folder", "folder", ["folder"];
        "play" => "Play", "play", ["launch"];
        "rename" => "Rename", "pencil" in "workspace";
        "change-group" => "Change group", "folder-input" in "workspace", ["tag"];
        "copy" => "Copy", "copy";
        "shortcut" => "Shortcut", "square-arrow-out" in "workspace";
        "delete" => "Delete", "trash" in "workspace";
    }
    "Game content" {
        "resource-packs" => "Resources", "layers", ["resourcepacks"];
        "shader-packs" => "Shaders", "sun", ["shaderpacks"];
        "data-packs" => "Data packs", "file-text", ["datapacks"];
        "texture-packs" => "Texture packs", "images", ["texturepacks", "resourcepacks"];
        "servers" => "Servers", "server", ["server"];
        "core-mods" => "Core mods", "package-open", ["coremods"];
        "nil-mods" => "Nil mods", "package", ["mods", "loader-mods", "loadermods"];
        "loader-mods" => "Loader mods", "package", ["loadermods", "mods"];
    }
    "Tools & network" {
        "custom-commands" => "Commands", "terminal";
        "logs" => "Logs", "file-text", ["log"];
        "memory" => "Memory", "server", ["instances", "instance-settings", "manage", "launcher"];
        "proxy" => "Proxy", "network", ["servers", "server"];
        "refresh" => "Refresh", "refresh-cw";
        "upgrade" => "Updates", "arrow-up-circle", ["checkupdate"];
        "log" => "Log", "file-text", ["logs"];
        "log-upload" => "Upload log", "file-up", ["log", "logs"];
        "workarounds" => "Workarounds", "wrench", ["externaltools"];
        "external-tools" => "External tools", "terminal", ["externaltools", "workarounds"];
        "import" => "Import", "upload";
        "download" => "Download", "download", ["export"];
        "lock" => "Lock", "lock";
        "lock-open" => "Unlock", "lock-open";
        "export" => "Export", "download", ["download"];
    }
    "Tabs & panes" {
        "command-palette" => "Command palette", "command";
        "new-tab" => "New tab", "plus";
        "close-tab" => "Close tab", "x";
        "undo-2" => "Undo", "undo-2";
        "pane-layout" => "Pane layout", "columns-2";
        "split-horizontal" => "Horizontal split", "panel-left";
        "split-vertical" => "Vertical split", "panel-top";
        "move-pane-to-tab" => "Move pane to tab", "copy";
        "zoom-pane" => "Zoom pane", "maximize-2";
        "restore-pane" => "Restore pane", "minimize-2";
        "pane-split-right" => "Split right", "split-right" in "pane-controls", ["split-horizontal"];
        "pane-split-down" => "Split down", "split-down" in "pane-controls", ["split-vertical"];
        "pane-move-to-new-tab" => "Move to new tab", "move-to-new-tab" in "pane-controls", ["move-pane-to-tab"];
        "pane-zoom" => "Zoom control", "zoom" in "pane-controls", ["zoom-pane"];
        "pane-restore" => "Restore control", "restore" in "pane-controls", ["restore-pane"];
        "pane-close" => "Close pane", "x", ["close-tab"];
        "sidebar-left" => "Left sidebar", "sidebar-left" in "pane-controls", ["pane-layout"];
        "sidebar-toggle" => "Right sidebar", "sidebar-right" in "pane-controls";
    }
    "Navigation" {
        "search" => "Search", "search";
        "chevron-left" => "Back", "chevron-left";
        "chevron-right" => "Forward", "chevron-right";
        "chevron-down" => "Expand", "chevron-down";
        "more" => "More", "ellipsis";
        "check" => "Check", "check";
        "star" => "Recommended", "star";
        "save" => "Save", "save";
    }
    "Mod loaders" {
        "loaders/fabric" => "Fabric", "fabric" in "loaders", ["fabricmc"];
        "loaders/forge" => "Forge", "forge" in "loaders", ["forge"];
        "loaders/liteloader" => "LiteLoader", "liteloader" in "loaders", ["liteloader"];
        "loaders/neoforge" => "NeoForge", "neoforge" in "loaders", ["neoforged"];
        "loaders/quilt" => "Quilt", "quilt" in "loaders", ["quiltmc"];
    }
    "Pack providers" {
        "providers/ftb" => "FTB", "ftb" in "providers", ["ftb", "ftb_logo"];
        "providers/modrinth" => "Modrinth", "modrinth" in "providers", ["modrinth"];
        "providers/atlauncher" => "ATLauncher", "atlauncher" in "providers", ["atlauncher"];
        "providers/technic" => "Technic", "technic" in "providers", ["technic"];
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_uses_the_download_glyph() {
        assert_eq!(super::lookup("export").path, "lucide/download.svg");
    }
}
