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
    ($($key:literal => $name:literal $(in $directory:literal)? $(, [$($alias:literal),+])?;)+) => {
        pub(super) fn lookup(key: &str) -> Spec {
            match key {
                $($key => artwork!($name, &[$($($alias),+)?] $(, $directory)?),)+
                _ => artwork!("image-off", &[]),
            }
        }
    };
}

registry! {
    "command-palette" => "command";
    "new-tab" => "plus";
    "close-tab" => "x";
    "pane-layout" => "columns-2";
    "split-horizontal" => "panel-left";
    "split-vertical" => "panel-top";
    "move-pane-to-tab" => "copy";
    "zoom-pane" => "maximize-2";
    "restore-pane" => "minimize-2";
    "pane-split-right" => "split-right" in "pane-controls", ["split-horizontal"];
    "pane-split-down" => "split-down" in "pane-controls", ["split-vertical"];
    "pane-move-to-new-tab" => "move-to-new-tab" in "pane-controls", ["move-pane-to-tab"];
    "pane-zoom" => "zoom" in "pane-controls", ["zoom-pane"];
    "pane-restore" => "restore" in "pane-controls", ["restore-pane"];
    "pane-close" => "close" in "pane-controls", ["close-tab"];
    "sidebar-left" => "sidebar-left" in "pane-controls", ["pane-layout"];
    "sidebar-toggle" => "sidebar-right" in "pane-controls";
    "search" => "search";
    "chevron-left" => "chevron-left";
    "chevron-right" => "chevron-right";
    "chevron-down" => "chevron-down";
    "add-account" => "users";
    "more" => "ellipsis";
    "check" => "check";
    "import" => "upload";
    "download" => "download", ["export"];
    "export" => "download", ["download"];
    "refresh" => "refresh-cw";
    "play" => "play", ["launch"];
    "folder" => "folder", ["viewfolder"];
    "viewfolder" => "folder", ["folder"];
    "rename" => "pencil" in "workspace";
    "change-group" => "folder-input" in "workspace", ["tag"];
    "copy" => "copy";
    "shortcut" => "square-arrow-out" in "workspace";
    "delete" => "trash" in "workspace";
    "accounts" => "users", ["noaccount"];
    "noaccount" => "users", ["accounts"];
    "instances" => "boxes", ["instance-settings", "manage", "launcher"];
    "manage" => "boxes", ["launcher", "instances", "instance-settings"];
    "version" => "box", ["minecraft"];
    "minecraft" => "box", ["version"];
    "memory" => "server", ["instances", "instance-settings", "manage", "launcher"];
    "nil-mods" => "package", ["mods", "loader-mods", "loadermods"];
    "mods" => "package", ["loader-mods", "loadermods"];
    "loader-mods" => "package", ["loadermods", "mods"];
    "core-mods" => "package-open", ["coremods"];
    "resource-packs" => "layers", ["resourcepacks"];
    "data-packs" => "file-text", ["datapacks"];
    "texture-packs" => "images", ["texturepacks", "resourcepacks"];
    "shader-packs" => "sun", ["shaderpacks"];
    "worlds" => "earth";
    "servers" => "server", ["server"];
    "screenshots" => "camera";
    "settings" => "settings";
    "appearance" => "palette", ["settings"];
    "icon-themes" => "images", ["appearance"];
    "notes" => "notebook";
    "log" => "file-text", ["logs"];
    "logs" => "file-text", ["log"];
    "log-upload" => "file-up", ["log", "logs"];
    "upgrade" => "arrow-up-circle", ["checkupdate"];
    "java" => "java" in "workspace";
    "game-windows" => "app-window", ["instance-settings"];
    "custom-commands" => "terminal";
    "workarounds" => "wrench", ["externaltools"];
    "external-tools" => "terminal", ["externaltools", "workarounds"];
    "miscellaneous" => "sliders-horizontal", ["settings"];
    "language" => "languages";
    "proxy" => "network", ["servers", "server"];
    "loaders/fabric" => "fabric" in "loaders", ["fabricmc"];
    "loaders/forge" => "forge" in "loaders", ["forge"];
    "loaders/neoforge" => "neoforge" in "loaders", ["neoforged"];
    "loaders/quilt" => "quilt" in "loaders", ["quiltmc"];
    "providers/ftb" => "ftb" in "providers", ["ftb", "ftb_logo"];
    "providers/modrinth" => "modrinth" in "providers", ["modrinth"];
    "providers/atlauncher" => "atlauncher" in "providers", ["atlauncher"];
    "providers/technic" => "technic" in "providers", ["technic"];
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_uses_the_download_glyph() {
        assert_eq!(super::lookup("export").path, "lucide/download.svg");
    }
}
