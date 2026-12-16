use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};
use tempfile::TempDir;
use url::Url;

pub(super) struct ImportSource {
    pub suggestion: String,
    pub location: serde_json::Value,
}

fn archive_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| {
            !stem.is_empty() && !stem.contains(['/', '\\']) && !stem.chars().any(char::is_control)
        })
        .unwrap_or("Imported Instance")
        .to_owned()
}

pub(super) fn import_source(input: &str) -> Result<ImportSource, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Choose an archive or enter a direct HTTPS link.".into());
    }
    let invalid_file = "Choose an existing .zip or .mrpack file.";
    let path = if Path::new(input).is_absolute() {
        Path::new(input).to_owned()
    } else if let Ok(url) = Url::parse(input)
        && url.scheme() == "file"
    {
        url.to_file_path().map_err(|_| invalid_file)?
    } else {
        let url = direct_url(input)?;
        let segment = url
            .path_segments()
            .and_then(|mut parts| parts.next_back())
            .unwrap_or_default();
        let filename = percent_encoding::percent_decode_str(segment).decode_utf8_lossy();
        return Ok(ImportSource {
            suggestion: archive_name(Path::new(filename.as_ref())),
            location: serde_json::json!({"url": url.as_str()}),
        });
    };
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("mrpack"))
        || !path.symlink_metadata().is_ok_and(|meta| meta.is_file())
    {
        return Err(invalid_file.into());
    }
    Ok(ImportSource {
        suggestion: archive_name(&path),
        location: serde_json::json!({"path": path.to_str().ok_or(invalid_file)?}),
    })
}

pub(super) fn direct_url(input: &str) -> Result<Url, String> {
    let url = Url::parse(input.trim()).map_err(|_| "Enter a direct HTTPS archive URL.")?;
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if !input
        .trim()
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        || input.trim().contains(['\\', '\n', '\r', '"'])
        || url.scheme() != "https"
        || host.is_empty()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().contains(['"', '\\', '\n', '\r'])
        || host == "forgecdn.net"
        || host.ends_with(".forgecdn.net")
        || host == "curseforge.com"
        || host.ends_with(".curseforge.com")
    {
        return Err("Use a direct HTTPS download link without credentials. Import CurseForge files from disk.".into());
    }
    Ok(url)
}

pub(super) fn download(input: &str, cancelled: &AtomicBool) -> Result<TempDir, String> {
    let url = direct_url(input)?;
    let directory =
        tempfile::tempdir().map_err(|_| "Could not create a temporary download folder.")?;
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--globoff",
            "--proto",
            "=https",
            "--connect-timeout",
            "15",
            "--max-time",
            "600",
            "--max-filesize",
            "2147483648",
            "--write-out",
            "%{http_code}",
            "--output",
        ])
        .arg(directory.path().join("archive.zip"))
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Could not start the HTTPS download.")?;
    let sent = writeln!(child.stdin.take().unwrap(), "url = \"{url}\"");
    loop {
        if cancelled.load(Ordering::Relaxed) || sent.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Download interrupted.".into());
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Could not finish the HTTPS download.".into());
            }
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "Could not finish the HTTPS download.")?;
    if !output.status.success() || output.stdout != b"200" {
        return Err(
            "Download failed. Use a direct HTTPS link without redirects (up to 2 GiB).".into(),
        );
    }
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_paths_and_file_urls() {
        let folder = tempfile::tempdir().unwrap();
        for extension in ["ZIP", "mrpack"] {
            let path = folder.path().join(format!("Local pack.2.{extension}"));
            assert!(import_source(path.to_str().unwrap()).is_err());
            std::fs::write(&path, b"fixture").unwrap();
            let url = Url::from_file_path(&path).unwrap();
            for input in [path.to_str().unwrap(), url.as_str()] {
                let source = import_source(input).unwrap();
                assert_eq!(source.location, serde_json::json!({"path": path}));
                assert_eq!(source.suggestion, "Local pack.2");
            }
        }
        for name in ["folder.zip", "invalid.jar"] {
            let path = folder.path().join(name);
            if name.ends_with("zip") {
                std::fs::create_dir(&path).unwrap();
            } else {
                std::fs::write(&path, b"fixture").unwrap();
            }
            assert!(import_source(path.to_str().unwrap()).is_err());
        }
    }

    #[test]
    fn archive_link_suggestions_exclude_query_and_fragment() {
        let url = "https://example.org/Example%20Pack.v2.mrpack?download=1#details";
        let source = import_source(url).unwrap();
        assert_eq!(source.suggestion, "Example Pack.v2");
        assert_eq!(source.location, serde_json::json!({"url": url}));
        assert_eq!(
            import_source("https://example.org/").unwrap().suggestion,
            "Imported Instance"
        );
        for invalid in [
            "",
            "https:archive.zip",
            "foo.zip",
            "https://example.org/\npack.zip",
            "file://other/pack.zip",
        ] {
            assert!(import_source(invalid).is_err());
        }
    }
    #[test]
    fn only_direct_https_links() {
        assert!(direct_url("https://files.example.org/pack.zip?key=abc").is_ok());
        for url in [
            "file:///tmp/a.zip",
            "http://example.com",
            "https://u:p@example.com",
            "https://api.curseforge.com./a",
            "https://edge.forgecdn.net/pack.zip",
        ] {
            assert!(direct_url(url).is_err());
        }
    }
}
