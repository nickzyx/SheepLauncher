use std::{
    io::Write,
    process::{Command, Stdio},
};
use tempfile::TempDir;
use url::Url;

fn direct_url(input: &str) -> Result<Url, String> {
    let url = Url::parse(input.trim()).map_err(|_| "Enter a direct HTTPS archive URL.")?;
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if url.scheme() != "https"
        || host.is_empty()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().contains(['"', '\\', '\n', '\r'])
        || host == "curseforge.com"
        || host.ends_with(".curseforge.com")
    {
        return Err("Use a direct HTTPS download link without credentials. Import CurseForge files from disk.".into());
    }
    Ok(url)
}

pub(super) fn download(input: &str) -> Result<TempDir, String> {
    let url = direct_url(input)?;
    let directory =
        tempfile::tempdir().map_err(|_| "Could not create a temporary download folder.")?;
    // Keep signed URLs out of process arguments and diagnostics. Only accept direct responses.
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
    let output = child
        .wait_with_output()
        .map_err(|_| "Could not finish the HTTPS download.")?;
    if sent.is_err() || !output.status.success() || output.stdout != b"200" {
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
    fn only_direct_https_links() {
        assert!(direct_url("https://files.example.org/pack.zip?key=abc").is_ok());
        for url in [
            "file:///tmp/a.zip",
            "http://example.com",
            "https://u:p@example.com",
            "https://api.curseforge.com./a",
        ] {
            assert!(direct_url(url).is_err());
        }
    }
}
