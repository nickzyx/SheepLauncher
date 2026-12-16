use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=src/macos.m");
    println!("cargo:rerun-if-changed=src/game_window_agent.m");
    println!("cargo:rerun-if-changed=src/game_gl_preview.h");
    println!("cargo:rerun-if-changed=src/live_pane.h");
    println!("cargo:rerun-if-changed=src/shortcut_keys.h");
    println!("cargo:rerun-if-changed=native/qr");
    println!("cargo:rerun-if-env-changed=SHEEP_QR_ARCHIVE_DIR");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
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

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build directory"));
    build_login_qr(&out);

    let agent = out.join("libminecraft_workspace_window.dylib");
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

    for framework in ["AppKit", "Carbon", "QuartzCore"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn build_login_qr(out: &std::path::Path) {
    let build = out.join("login-qr");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("unsupported macOS QR renderer architecture"),
    };
    let mut configure = Command::new("cmake");
    configure
        .args(["-S", "native/qr", "-B"])
        .arg(&build)
        .args(["-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release"])
        .arg(format!("-DCMAKE_OSX_ARCHITECTURES={arch}"))
        .arg(format!(
            "-DCMAKE_OSX_DEPLOYMENT_TARGET={}",
            env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "12.3".to_owned())
        ));
    if let Some(archives) = env::var_os("SHEEP_QR_ARCHIVE_DIR") {
        let mut option = std::ffi::OsString::from("-DSHEEP_QR_ARCHIVE_DIR=");
        option.push(archives);
        configure.arg(option);
    } else {
        configure.arg("-USHEEP_QR_ARCHIVE_DIR");
    }
    assert!(
        configure.status().expect("run CMake").success(),
        "could not configure the sign-in QR renderer"
    );
    assert!(
        Command::new("cmake")
            .arg("--build")
            .arg(&build)
            .args(["--target", "sheep_login_qr", "--parallel"])
            .arg(env::var("NUM_JOBS").unwrap_or_else(|_| "2".to_owned()))
            .status()
            .expect("build the sign-in QR renderer")
            .success(),
        "could not build the sign-in QR renderer"
    );
    println!(
        "cargo:rustc-link-search=native={}",
        build.join("lib").display()
    );
    for library in ["sheep_login_qr", "opencv_imgproc", "opencv_core"] {
        println!("cargo:rustc-link-lib=static={library}");
    }
    println!("cargo:rustc-link-lib=c++");
    println!("cargo:rustc-link-lib=z");
}
