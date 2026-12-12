// A role is the filename a workspace theme can override. Aliases are searched
// within the same theme before moving on to its parents.
pub(super) struct Spec {
    pub aliases: &'static [&'static str],
    pub path: &'static str,
    pub svg: &'static [u8],
}

macro_rules! lucide {
    ($name:literal, $aliases:expr) => {
        Spec {
            aliases: $aliases,
            path: concat!("lucide/", $name, ".svg"),
            svg: include_bytes!(concat!("lucide/", $name, ".svg")),
        }
    };
}

macro_rules! registry {
    ($($key:literal => $name:literal $(, [$($alias:literal),+])?;)+) => {
        pub(super) fn lookup(key: &str) -> Spec {
            match key {
                $($key => lucide!($name, &[$($($alias),+)?]),)+
                _ => lucide!("image-off", &[]),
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
    "sidebar-toggle" => "panel-right";
    "search" => "search";
    "chevron-left" => "chevron-left";
    "chevron-right" => "chevron-right";
    "chevron-down" => "chevron-down";
    "add-account" => "plus";
    "more" => "ellipsis";
    "check" => "check";
    "import" => "upload";
    "download" => "download", ["export"];
    "refresh" => "refresh-cw";
    "play" => "play", ["launch"];
    "folder" => "folder", ["viewfolder"];
    "viewfolder" => "folder", ["folder"];
    "accounts" => "users", ["noaccount"];
    "noaccount" => "users", ["accounts"];
    "instances" => "boxes", ["instance-settings", "manage", "launcher"];
    "manage" => "boxes", ["launcher", "instances", "instance-settings"];
    "version" => "box", ["minecraft"];
    "minecraft" => "box", ["version"];
    "mods" => "package", ["loader-mods", "loadermods"];
    "loader-mods" => "package", ["loadermods", "mods"];
    "core-mods" => "package-open", ["coremods"];
    "resource-packs" => "layers", ["resourcepacks"];
    "data-packs" => "layers", ["datapacks"];
    "texture-packs" => "images", ["texturepacks", "resourcepacks"];
    "shader-packs" => "sun", ["shaderpacks"];
    "worlds" => "earth";
    "servers" => "server", ["server"];
    "screenshots" => "camera";
    "settings" => "settings";
    "appearance" => "palette", ["settings"];
    "notes" => "notebook";
    "log" => "file-text", ["logs"];
    "logs" => "file-text", ["log"];
    "log-upload" => "file-up", ["log", "logs"];
    "upgrade" => "arrow-up-circle", ["checkupdate"];
    "java" => "coffee";
    "game-windows" => "app-window", ["instance-settings"];
    "custom-commands" => "terminal";
    "workarounds" => "wrench", ["externaltools"];
    "external-tools" => "wrench", ["externaltools", "workarounds"];
    "miscellaneous" => "sliders-horizontal", ["settings"];
    "language" => "languages";
    "proxy" => "network", ["servers", "server"];
    "providers/modrinth" => "package", ["modrinth"];
    "providers/atlauncher" => "package", ["atlauncher"];
    "providers/technic" => "package", ["technic"];
}
