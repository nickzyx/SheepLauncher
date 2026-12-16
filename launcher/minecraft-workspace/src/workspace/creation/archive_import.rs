use super::{Dialog, TextInput, Workspace};
use crate::workspace::{
    preferences::translate,
    remote_pack::{ImportSource, import_source},
};
use gpui::{AppContext, Context, Entity, PathPromptOptions};

pub(in crate::workspace) const SOURCE: &str = "import";
pub(in crate::workspace) const INPUT_ID: &str = "creation-import-source";
pub(in crate::workspace) const INPUT_LABEL: &str = "Archive path or HTTPS link";

pub(in crate::workspace) struct ArchiveImport {
    pub input: Entity<TextInput>,
    pub selection: Option<Result<ImportSource, String>>,
    pub browsing: bool,
    pub picker_error: Option<&'static str>,
    validated_input: String,
}

impl ArchiveImport {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(|cx| {
            TextInput::new("", "Paste a file path or HTTPS link", cx)
                .accessible_id(INPUT_ID)
                .accessible_label(INPUT_LABEL)
                .hide_accessible_value()
        });
        cx.observe(&input, move |workspace, input, cx| {
            workspace.validate_creation_archive(&input, false, cx);
        })
        .detach();
        Self {
            input,
            selection: None,
            browsing: false,
            picker_error: None,
            validated_input: String::new(),
        }
    }

    pub(in crate::workspace) fn prefill(
        &mut self,
        input: &str,
        cx: &mut Context<Workspace>,
    ) -> Result<(), String> {
        let input = input.trim();
        let source = import_source(input)?;
        self.validated_input = input.to_owned();
        self.selection = Some(Ok(source));
        self.input
            .update(cx, |field, cx| field.set_value(input.to_owned(), cx));
        Ok(())
    }

    pub(super) fn selected(&self, cx: &Context<Workspace>) -> Option<&ImportSource> {
        let field = self.input.read(cx);
        if field.is_composing() || field.value().trim() != self.validated_input {
            return None;
        }
        self.selection.as_ref()?.as_ref().ok()
    }
}

impl Workspace {
    pub(in crate::workspace) fn open_archive_import(
        &mut self,
        input: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut dialog = Self::creation_form(None, cx);
        let Dialog::Add { creation, .. } = &mut dialog else {
            unreachable!()
        };
        creation.source = SOURCE;
        creation.archive_import.prefill(input, cx)?;
        self.present_creation_window(dialog, cx);
        self.update_creation_name(cx);
        self.load_creation_options(cx);
        Ok(())
    }

    fn validate_creation_archive(
        &mut self,
        input: &Entity<TextInput>,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let field = input.read(cx);
        if field.is_composing() {
            return;
        }
        let value = field.value().trim().to_owned();
        let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() else {
            return;
        };
        let archive = &mut creation.archive_import;
        if archive.input != *input || (!force && archive.validated_input == value) {
            return;
        }
        archive.selection = (!value.is_empty()).then(|| import_source(&value));
        archive.validated_input = value;
        archive.picker_error = None;
        let selected = creation.source == SOURCE;
        self.sheep.archive_cancelled = false;
        if selected {
            self.clear_creation_error();
            self.update_creation_name(cx);
        }
        cx.notify();
    }

    pub(in crate::workspace) fn browse_creation_archive(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() else {
            return;
        };
        let archive = &mut creation.archive_import;
        if creation.source != SOURCE || archive.browsing {
            return;
        }
        archive.browsing = true;
        archive.picker_error = None;
        let input = archive.input.clone();
        self.clear_creation_error();
        let reply = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(translate("Choose Archive")),
        });
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = reply.await;
            let _ = workspace.update(cx, |workspace, cx| {
                let Some(Dialog::Add { creation, .. }) = workspace.creation_dialog_mut() else {
                    return;
                };
                let archive = &mut creation.archive_import;
                if archive.input != input {
                    return;
                }
                archive.browsing = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            if let Some(path) = path.to_str() {
                                input.update(cx, |field, cx| field.set_value(path.to_owned(), cx));
                                workspace.validate_creation_archive(&input, true, cx);
                            } else {
                                archive.picker_error =
                                    Some("The archive filename must be valid UTF-8.");
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => archive.picker_error = Some("Could not open the archive picker."),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
