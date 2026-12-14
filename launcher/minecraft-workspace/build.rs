use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=src/macos.m");
    println!("cargo:rerun-if-changed=src/game_window_agent.m");
    println!("cargo:rerun-if-changed=src/game_gl_preview.h");
    println!("cargo:rerun-if-changed=src/live_pane.h");
    println!("cargo:rerun-if-changed=src/shortcut_keys.h");
    println!("cargo:rustc-check-cfg=cfg(workspace_linux_lint)");
    let target = env::var("CARGO_CFG_TARGET_OS");
    if target.as_deref() == Ok("linux") && env::var_os("CARGO_FEATURE_LINUX_LINT").is_some() {
        println!("cargo:rustc-cfg=workspace_linux_lint");
    }
    if target.as_deref() != Ok("macos") {
        return;
    }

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
