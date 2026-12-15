use std::path::Path;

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
        let [path] = paths.paths() else {
            if !paths.paths().is_empty() {
                self.report_error("Drop one modpack archive or URL at a time.".into(), cx);
            }
            return;
        };

        if path.is_absolute() {
            self.drop_local_pack(path, cx);
        } else if let Some(link) = path.to_str() {
            // The macOS window delivers URL pasteboard items through GPUI's file drop event.
            if is_modrinth_link(link) {
                self.open_modrinth_link(link, cx);
            } else if let Ok(url) = Url::parse(link)
                && url.scheme() == "file"
            {
                match url.to_file_path() {
                    Ok(path) => self.drop_local_pack(&path, cx),
                    Err(()) => self.report_error("Drop a local modpack archive.".into(), cx),
                }
            } else {
                match remote_pack::direct_url(link) {
                    Ok(url) => self.drop_remote_pack(url, cx),
                    Err(error) => self.report_error(error, cx),
                }
            }
        }
    }

    fn drop_local_pack(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !path.is_file() {
            self.report_error("Drop a local modpack archive file.".into(), cx);
            return;
        }
        let mut dialog = Self::creation_form(None, cx);
        let Dialog::Add { creation, .. } = &mut dialog else {
            unreachable!()
        };
        creation.source = "import";
        if let Err(error) = creation.archive.select_file(path.to_path_buf(), cx) {
            self.report_error(error, cx);
            return;
        }
        self.show_dropped_pack(dialog, cx);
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
        self.launcher_error = None;
        self.present_creation_window(dialog, cx);
        self.load_creation_options(cx);
    }
}
