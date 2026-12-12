use std::{env, fs, path::PathBuf, process::Command};

// Embed a release snapshot. Building the launcher never requires a Studio checkout.
fn bundle_tab_icons() {
    let root = PathBuf::from("resources/tab-icons");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut names = Vec::new();
    for entry in fs::read_dir(root).expect("tab icon catalogue") {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            names.push(entry.file_name().into_string().unwrap());
        }
    }
    names.sort();
    let entries = names
        .iter()
        .map(|name| format!("bundled_icon!({name:?}),\n"))
        .collect::<String>();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("tab_icons.rs"),
        format!("&[{entries}]"),
    )
    .unwrap();
}

// Workspace icons use the editable Studio projects so the Lucide paths stay
// vector all the way to the window. No Studio install is required to build.
fn bundle_workspace_icons() {
    let root = PathBuf::from("resources/workspace-icons/sources");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut sources = Vec::new();
    for entry in fs::read_dir(root).expect("Workspace icon catalogue") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "sheepicon") {
            sources.push(fs::read_to_string(path).expect("Workspace icon project"));
        }
    }
    sources.sort();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("workspace-icons.json"),
        format!("[{}]", sources.join(",")),
    )
    .unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=src/macos.m");
    println!("cargo:rerun-if-changed=src/game_window_agent.m");
    println!("cargo:rerun-if-changed=src/game_gl_preview.h");
    println!("cargo:rerun-if-changed=src/live_pane.h");
    println!("cargo:rerun-if-changed=src/shortcut_keys.h");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    bundle_tab_icons();
    bundle_workspace_icons();
    cc::Build::new()
        .file("src/macos.m")
        .flag("-fobjc-arc")
        .compile("minecraft_workspace_macos");

    let agent = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build directory"))
        .join("libminecraft_workspace_window.dylib");
    let status = Command::new("/usr/bin/xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-dynamiclib",
            "-fobjc-arc",
            "-arch",
            "arm64",
            "-arch",
            "x86_64",
            "-mmacosx-version-min=12.3",
            "-framework",
            "AppKit",
            "-framework",
            "Carbon",
            "-framework",
            "CoreGraphics",
            "-framework",
            "ImageIO",
            "-framework",
            "OpenGL",
            "-framework",
            "ScreenCaptureKit",
            "src/game_window_agent.m",
            "-o",
        ])
        .arg(agent)
        .status()
        .expect("compile the Minecraft window agent with Xcode");
    assert!(
        status.success(),
        "could not compile the Minecraft window agent"
    );

    for framework in ["AppKit", "Carbon", "QuartzCore", "CoreImage"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
