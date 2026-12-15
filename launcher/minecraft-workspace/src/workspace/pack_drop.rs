use std::path::{Path, PathBuf};

use gpui::{Context, ExternalPaths};
use url::Url;

use super::{Dialog, Workspace, creation::is_modrinth_link, preferences::translate, remote_pack};

impl Workspace {
    pub(super) fn can_drop_pack(&self) -> bool {
        self.dialog.is_none()
            && self.palette.is_none()
            && !self.busy
            && self.creation_window.is_none()
            && self.sheep_backend().is_some()
    }

    pub(super) fn drop_pack(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        if !self.can_drop_pack() {
            return;
        }
        self.pack_drop_errors.clear();
        self.launcher_error = None;
        self.pending_pack_drops
            .extend(paths.paths().iter().cloned());
        self.advance_pack_drop(cx);
    }

    pub(super) fn advance_pack_drop(&mut self, cx: &mut Context<Self>) {
        if self.pending_pack_drops.is_empty() || !self.can_drop_pack() {
            return;
        }
        while let Some(path) = self.pending_pack_drops.pop_front() {
            match self.open_dropped_pack(path, cx) {
                Ok(()) => return,
                Err(error) if !self.pack_drop_errors.contains(&error) => {
                    self.pack_drop_errors.push(error)
                }
                Err(_) => {}
            }
        }
        cx.notify();
    }

    fn open_dropped_pack(&mut self, path: PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        if path.is_absolute() {
            return self.drop_local_pack(path, cx);
        }
        let link = path.to_str().ok_or("Drop a local modpack archive.")?;
        if is_modrinth_link(link) {
            return self.open_modrinth_link(link, cx);
        }
        if let Ok(url) = Url::parse(link)
            && url.scheme() == "file"
        {
            let path = url
                .to_file_path()
                .map_err(|_| "Drop a local modpack archive.")?;
            return self.drop_local_pack(path, cx);
        }
        self.drop_remote_pack(remote_pack::direct_url(link)?, cx);
        Ok(())
    }

    fn drop_local_pack(&mut self, path: PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        if !path.is_file() {
            return Err("Drop a local modpack archive file.".into());
        }
        let mut dialog = Self::creation_form(None, cx);
        let Dialog::Add { creation, .. } = &mut dialog else {
            unreachable!()
        };
        creation.source = "import";
        creation.archive.select_file(path, cx)?;
        self.show_dropped_pack(dialog, cx);
        Ok(())
    }

    fn drop_remote_pack(&mut self, url: Url, cx: &mut Context<Self>) {
        let mut dialog = Self::creation_form(None, cx);
        let Dialog::Add { creation, .. } = &mut dialog else {
            unreachable!()
        };
        creation.source = "import";
        let filename = url.path().rsplit('/').next().unwrap_or_default();
        let decoded = percent_encoding::percent_decode_str(filename)
            .decode_utf8()
            .ok();
        let name = decoded
            .as_deref()
            .and_then(|filename| Path::new(filename).file_stem())
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.trim().is_empty())
            .map_or_else(|| translate("Imported Modpack").to_string(), str::to_owned);
        creation
            .archive
            .url
            .update(cx, |field, cx| field.set_value(url.into(), cx));
        creation
            .archive
            .name
            .update(cx, |field, cx| field.set_value(name, cx));
        self.show_dropped_pack(dialog, cx);
    }

    fn show_dropped_pack(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        self.present_creation_window(dialog, cx);
        self.load_creation_options(cx);
    }
}
