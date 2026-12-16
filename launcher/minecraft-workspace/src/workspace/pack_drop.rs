use std::path::PathBuf;

use gpui::{Context, ExternalPaths};

use super::{
    Dialog, Workspace,
    creation::{archive_import, is_modrinth_link},
};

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
        let input = path.to_str().ok_or("Drop an archive with a UTF-8 path.")?;
        if is_modrinth_link(input) {
            return self.open_modrinth_link(input, cx);
        }
        let mut dialog = Self::creation_form(None, cx);
        let Dialog::Add { creation, .. } = &mut dialog else {
            unreachable!()
        };
        creation.source = archive_import::SOURCE;
        creation.archive_import.prefill(input, cx)?;
        self.present_creation_window(dialog, cx);
        self.update_creation_name(cx);
        self.load_creation_options(cx);
        Ok(())
    }
}
