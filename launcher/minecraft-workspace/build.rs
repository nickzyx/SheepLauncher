use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rerun-if-changed=src/macos.m");
    println!("cargo:rerun-if-changed=src/dock_tile_preferences.h");
    println!("cargo:rerun-if-changed=src/game_window_agent.m");
    println!("cargo:rerun-if-changed=src/game_gl_preview.h");
    println!("cargo:rerun-if-changed=src/live_pane.h");
    println!("cargo:rerun-if-changed=src/pane_corners.h");
    println!("cargo:rerun-if-changed=src/shortcut_keys.h");
    println!("cargo:rerun-if-changed=native/qr");
    println!("cargo:rerun-if-env-changed=SHEEP_QR_ARCHIVE_DIR");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    println!("cargo:rustc-check-cfg=cfg(workspace_linux_lint)");
    let target = env::var("CARGO_CFG_TARGET_OS");
    let linux_lint =
        target.as_deref() == Ok("linux") && env::var_os("CARGO_FEATURE_LINUX_LINT").is_some();
    if linux_lint {
        println!("cargo:rustc-cfg=workspace_linux_lint");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build directory"));
    if target.as_deref() == Ok("macos") || linux_lint {
        build_dock_previews(&out);
    }
    if target.as_deref() != Ok("macos") {
        return;
    }

    cc::Build::new()
        .file("src/macos.m")
        .flag("-fobjc-arc")
        .compile("minecraft_workspace_macos");

    println!("cargo:rerun-if-env-changed=SHEEP_QR_CHECK_ONLY");
    println!("cargo:rerun-if-env-changed=SHEEP_QR_LIB_DIR");
    if env::var_os("SHEEP_QR_CHECK_ONLY").is_none() {
        link_login_qr(&out);
    }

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
            "QuartzCore",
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

fn build_dock_previews(out: &Path) {
    let artwork = Path::new("../../branding/macos/dock");
    println!("cargo:rerun-if-changed={}", artwork.display());
    let destination = out.join("dock-previews");
    fs::create_dir_all(&destination).expect("create Dock preview directory");
    for entry in fs::read_dir(artwork).expect("list Dock artwork") {
        let path = entry.expect("read Dock artwork entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("png") {
            continue;
        }
        let source = image::open(&path)
            .unwrap_or_else(|err| panic!("load Dock artwork {}: {err}", path.display()))
            .into_rgba8();
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .expect("Dock artwork name");
        for side in [18, 20, 24, 36, 40, 48, 64, 128] {
            let mut pixels =
                image::imageops::resize(&source, side, side, image::imageops::FilterType::Lanczos3);
            for pixel in pixels.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            fs::write(
                destination.join(format!("{name}-{side}.bgra")),
                pixels.as_raw(),
            )
            .expect("write Dock preview");
        }
    }
}

fn link_login_qr(out: &Path) {
    let libraries = ["sheep_login_qr", "opencv_imgproc", "opencv_core"];
    let dir = match env::var_os("SHEEP_QR_LIB_DIR") {
        Some(path) => {
            let dir = PathBuf::from(path);
            assert!(dir.is_absolute(), "SHEEP_QR_LIB_DIR must be absolute");
            let archives = libraries.map(|name| format!("lib{name}.a"));
            if !archives.iter().all(|file| dir.join(file).is_file()) {
                let built = build_login_qr(out);
                fs::create_dir_all(&dir).expect("create QR cache");
                for file in &archives {
                    fs::copy(built.join(file), dir.join(file)).expect("cache QR library");
                }
            }
            for file in archives {
                println!("cargo:rerun-if-changed={}", dir.join(file).display());
            }
            dir
        }
        None => build_login_qr(out),
    };
    println!("cargo:rustc-link-search=native={}", dir.display());
    for library in libraries {
        println!("cargo:rustc-link-lib=static={library}");
    }
    println!("cargo:rustc-link-lib=c++");
    println!("cargo:rustc-link-lib=z");
}

fn build_login_qr(out: &Path) -> PathBuf {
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
    build.join("lib")
}
