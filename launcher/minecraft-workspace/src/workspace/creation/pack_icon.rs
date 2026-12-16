use super::{Backend, PackLogos};
use serde_json::json;
use std::path::PathBuf;

fn icon_key(logo: &str) -> Option<String> {
    (logo.len() == 64 && logo.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("Modrinth-{}", &logo[..16]))
}

fn prepare_icon(source: PathBuf, key: &str) -> Option<(tempfile::TempDir, PathBuf)> {
    let directory = tempfile::tempdir().ok()?;
    let path = directory.path().join(format!("{key}.png"));
    PackLogos::decode_logo(source)?.save(&path).ok()?;
    Some((directory, path))
}

pub(in crate::workspace) async fn install_pack_icon(
    backend: &Backend,
    id: &str,
    logo: &str,
    cx: &gpui::AsyncApp,
) -> Option<()> {
    let key = icon_key(logo)?;
    let library = backend.instances().await.ok()?;
    let instance = library.instances.iter().find(|item| item.id == id)?;
    if instance.icon.as_deref() != Some("grass") {
        return None;
    }

    if !library.custom_icons.iter().any(|icon| icon.key == key) {
        let source = PackLogos::logo_path(backend, logo).await?;
        let name = key.clone();
        let (directory, path) = cx
            .background_executor()
            .spawn(async move { prepare_icon(source, &name) })
            .await?;
        let imported = backend
            .request("instances.icons.import", json!({"paths": [path]}))
            .await
            .ok()?;
        drop(directory);
        if imported["firstImported"] != key {
            return None;
        }
    }
    backend
        .request("instances.icon", json!({"instanceId":id,"icon":key}))
        .await
        .ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modrinth_artwork_keys_are_stable_and_cannot_name_paths() {
        let hash = "abcdef01".repeat(8);
        assert_eq!(
            icon_key(&hash).as_deref(),
            Some("Modrinth-abcdef01abcdef01")
        );
        assert!(icon_key("").is_none());
        assert!(icon_key(&"../a".repeat(16)).is_none());
    }

    #[test]
    fn modrinth_artwork_converts_extensionless_webp_and_rejects_bad_data() {
        let cache = tempfile::tempdir().unwrap();
        let source = cache.path().join("logo");
        let pixel = image::Rgba([16u8, 32, 96, 128]);
        image::RgbaImage::from_pixel(64, 64, pixel)
            .save_with_format(&source, image::ImageFormat::WebP)
            .unwrap();
        let (dir, png) = prepare_icon(source.clone(), "Modrinth-test").unwrap();
        assert_eq!(
            image::open(&png).unwrap().to_rgba8().get_pixel(0, 0),
            &pixel
        );
        drop(dir);
        assert!(!png.exists());
        std::fs::write(&source, b"invalid artwork").unwrap();
        assert!(prepare_icon(source, "Modrinth-test").is_none());
    }
}
