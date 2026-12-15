use std::{
    fs::File,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use gpui::{Context, Window};
use url::Url;

use super::{Dialog, LaunchOptions, QuickPlay, Workspace, remote_pack};
use crate::backend::{OpenRequest, ShortcutLaunch};

impl Workspace {
    pub(super) fn receive_open_request(&mut self, request: OpenRequest, cx: &mut Context<Self>) {
        if !request.valid() {
            self.report_error("Unsupported launcher request.".into(), cx);
            return;
        }
        let home = self.home;
        cx.defer(move |cx| {
            let _ = home.update(cx, |_, window, cx| {
                cx.activate(true);
                window.activate_window();
            });
        });
        match request {
            OpenRequest::Activate => {}
            OpenRequest::Import { urls } => {
                self.pending_imports.extend(urls);
                self.handle_resource_open(cx);
            }
            OpenRequest::Launch { .. } | OpenRequest::Shortcut(_) => {
                self.sheep.pending_launches.push_back(request);
                self.discover_sheep(cx);
            }
        }
    }

    pub(super) fn launch_request(
        &mut self,
        request: OpenRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, shortcut, offline_name) = match request {
            OpenRequest::Shortcut(request) => {
                let mut matches = self.instances.iter().filter(|i| i.uuid == request.uuid);
                let Some(instance) = matches.next() else {
                    return self.report_error(
                        "Shortcut instance not found. It may have been removed.".into(),
                        cx,
                    );
                };
                if matches.next().is_some() {
                    return self
                        .report_error("More than one instance has this shortcut ID.".into(), cx);
                }
                (instance.id.clone(), request, None)
            }
            OpenRequest::Launch {
                id,
                profile,
                world,
                server,
                offline,
            } => {
                let Some(instance) = self.instances.iter().find(|i| i.id == id) else {
                    return self.report_error("Launch instance not found.".into(), cx);
                };
                let profile = if let Some(name) = profile {
                    let mut accounts = self.profiles().iter().filter(|p| p.name == name);
                    let Some(account) = accounts.next() else {
                        return self.report_error("Launch profile not found.".into(), cx);
                    };
                    if accounts.next().is_some() {
                        return self.report_error(
                            "More than one account has this profile name.".into(),
                            cx,
                        );
                    }
                    Some(account.id.clone())
                } else {
                    None
                };
                (
                    id,
                    ShortcutLaunch {
                        uuid: instance.uuid.clone(),
                        profile,
                        world,
                        server,
                    },
                    offline,
                )
            }
            _ => return,
        };
        if self.busy {
            return self.report_error(
                "The launcher is busy. Try launching again when it finishes.".into(),
                cx,
            );
        }
        let target = shortcut
            .world
            .clone()
            .map(QuickPlay::World)
            .or_else(|| shortcut.server.clone().map(QuickPlay::Server));
        self.launch_with_options(
            &id,
            None,
            window.viewport_size(),
            LaunchOptions {
                target,
                shortcut: Some(&shortcut),
                offline_name,
                ..Default::default()
            },
            cx,
        );
    }

    pub(super) fn handle_resource_open(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.dialog.is_some()
            || self.palette.is_some()
            || self.creation_window.is_some()
            || self.sheep_backend().is_none()
        {
            return;
        }
        let Some(raw) = self.pending_imports.pop_front() else {
            return;
        };
        // A ZIP can contain either an instance or a resource. Inspect only the
        // directory here. The normal importer revalidates the file on submit.
        self.busy = true;
        let inspect = cx
            .background_executor()
            .spawn(async move { import_target(&raw) });
        cx.spawn(async move |workspace, cx| {
            let target = inspect.await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.busy = false;
                cx.notify();
                match target {
                    Ok(Import::Resource(path)) => workspace.open_resource_target(path, cx),
                    Ok(Import::Project(project)) => {
                        workspace.open_add(cx);
                        workspace.set_source("modrinth", cx);
                        if let Some(Dialog::Add { creation, .. }) = workspace.creation_dialog_mut()
                        {
                            creation
                                .search
                                .update(cx, |field, cx| field.set_value(format!("#{project}"), cx));
                            workspace.search_packs(cx);
                        }
                    }
                    Ok(Import::Archive { file, url, name }) => {
                        let mut dialog = Self::creation_form(None, cx);
                        let Dialog::Add { creation, .. } = &mut dialog else {
                            unreachable!()
                        };
                        creation.source = "import";
                        creation.archive.file = file;
                        creation
                            .archive
                            .name
                            .update(cx, |field, cx| field.set_value(name, cx));
                        if let Some(url) = url {
                            creation
                                .archive
                                .url
                                .update(cx, |field, cx| field.set_value(url.into(), cx));
                        }
                        workspace.present_creation_window(dialog, cx);
                        workspace.load_creation_options(cx);
                    }
                    Err(error) => workspace.report_error(error, cx),
                }
            });
        })
        .detach();
    }
}

enum Import {
    Resource(PathBuf),
    Project(String),
    Archive {
        file: Option<PathBuf>,
        url: Option<Url>,
        name: String,
    },
}

fn pack_zip(path: &Path) -> bool {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path);
    let Ok(file) = file else { return false };
    if !file.metadata().is_ok_and(|info| info.is_file()) {
        return false;
    }
    let Ok(zip) = zip::ZipArchive::new(file) else {
        return false;
    };
    zip.file_names().any(|entry| {
        matches!(
            entry,
            "modrinth.index.json" | "manifest.json" | "instance.cfg"
        ) || entry
            .split_once('/')
            .is_some_and(|(_, leaf)| leaf == "instance.cfg")
    })
}

fn import_target(raw: &str) -> Result<Import, String> {
    const INVALID: &str = "Choose a local Minecraft file or a direct HTTPS modpack link.";
    let url = Url::parse(raw).map_err(|_| INVALID)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(INVALID.into());
    }
    if url.scheme() == "file" {
        if url.query().is_some()
            || url.fragment().is_some()
            || url.host_str().is_some_and(|h| h != "localhost")
        {
            return Err(INVALID.into());
        }
        let path = url.to_file_path().map_err(|_| INVALID)?;
        if !path.is_file() {
            return Err("The requested Minecraft file is unavailable.".into());
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if ext.eq_ignore_ascii_case("mrpack")
            || (ext.eq_ignore_ascii_case("zip") && pack_zip(&path))
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or(INVALID)?
                .to_owned();
            return Ok(Import::Archive {
                file: Some(path),
                url: None,
                name,
            });
        }
        return Ok(Import::Resource(path));
    }
    if url.scheme() == "modrinth" {
        let project = url.path().trim_matches('/');
        if url.host_str() != Some("modpack")
            || url.query().is_some()
            || url.fragment().is_some()
            || url.port().is_some()
            || !(1..=64).contains(&project.len())
            || !project
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("Choose a valid Modrinth modpack link.".into());
        }
        return Ok(Import::Project(project.to_owned()));
    }
    let target = if matches!(url.scheme(), "sheeplauncher" | "prismlauncher") {
        if url.host_str() != Some("import") || url.port().is_some() || url.fragment().is_some() {
            return Err(INVALID.into());
        }
        // This is an encoded URL, not a form. A literal plus may be part of a signature.
        let encoded = url
            .query()
            .and_then(|query| {
                query
                    .split('&')
                    .find_map(|field| field.strip_prefix("url="))
            })
            .unwrap_or_else(|| url.path().trim_start_matches('/'));
        percent_encoding::percent_decode_str(encoded)
            .decode_utf8()
            .map_err(|_| INVALID)?
            .into_owned()
    } else {
        raw.to_owned()
    };
    let url = remote_pack::direct_url(&target)?;
    let filename = url.path().rsplit('/').next().unwrap_or_default();
    let decoded = percent_encoding::percent_decode_str(filename).decode_utf8_lossy();
    let name = Path::new(decoded.as_ref())
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported Modpack")
        .to_owned();
    Ok(Import::Archive {
        file: None,
        url: Some(url),
        name,
    })
}

#[cfg(test)]
mod single_instance {
    use super::*;

    #[test]
    fn links_only_offer_supported_imports() {
        for link in [
            "sheeplauncher://import?url=https%3A%2F%2Fexample.invalid%2FTest.zip",
            "prismlauncher://import/https%3A%2F%2Fexample.invalid%2FTest.zip",
        ] {
            assert!(
                matches!(import_target(link),Ok(Import::Archive{url:Some(url),name,..})
                if name=="Test" && url.as_str()=="https://example.invalid/Test.zip")
            );
        }
        assert!(
            matches!(import_target("modrinth://modpack/example"),Ok(Import::Project(id)) if id=="example")
        );
        let signed =
            "sheeplauncher://import/https%3A%2F%2Fexample.invalid%2FA%2520B.zip%3Fx=a+b&y=c";
        assert!(
            matches!(import_target(signed), Ok(Import::Archive {url:Some(url), name, ..})
            if url.query()==Some("x=a+b&y=c") && name=="A B")
        );
        for link in [
            "sheeplauncher://import?url=file:///test.zip",
            "https://curseforge.com/example.zip",
            "https://example.invalid@other.invalid/a.zip",
            "file://other.invalid/a.jar",
            "modrinth://modpack/a/b",
            "sheeplauncher://install?platform=curseforge",
        ] {
            assert!(import_target(link).is_err());
        }
    }
}
