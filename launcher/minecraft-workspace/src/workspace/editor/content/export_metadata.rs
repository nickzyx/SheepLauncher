use super::*;
use std::io::{self, Write};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Html,
    Markdown,
    Text,
    Json,
    Csv,
    Custom,
}

impl Format {
    const ALL: [Self; 6] = [
        Self::Html,
        Self::Markdown,
        Self::Text,
        Self::Json,
        Self::Csv,
        Self::Custom,
    ];

    fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Html => ("html", "HTML", "html"),
            Self::Markdown => ("markdown", "Markdown", "md"),
            Self::Text => ("text", "Plain Text", "txt"),
            Self::Json => ("json", "JSON", "json"),
            Self::Csv => ("csv", "CSV", "csv"),
            Self::Custom => ("custom", "Custom Template", "txt"),
        }
    }
}

const FIELDS: [(u8, &str, &str); 4] = [
    (1, "authors", "Authors"),
    (2, "url", "URL"),
    (4, "version", "Version"),
    (8, "filename", "Filename"),
];

pub(super) struct ModExport {
    section: Section,
    directory: PathBuf,
    ids: Vec<String>,
    format: Format,
    fields: u8,
    template: Entity<TextInput>,
    preview_template: String,
    result: Option<String>,
    busy: bool,
    saving: bool,
    notice: Option<(bool, String)>,
}

impl ModExport {
    fn current_template(&self, cx: &Context<Editor>) -> String {
        if self.format == Format::Custom {
            self.template.read(cx).value().to_owned()
        } else {
            String::new()
        }
    }

    fn preview(&self, cx: &Context<Editor>) -> Option<&str> {
        (!self.busy && !self.saving && self.preview_template == self.current_template(cx))
            .then_some(self.result.as_deref())
            .flatten()
    }
}

fn write_export(path: &Path, data: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Choose an export destination."))?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    output.write_all(data.as_bytes())?;
    output.as_file().sync_all()?;
    output.persist(path).map_err(|error| error.error)?;
    Ok(())
}

impl Editor {
    pub(super) fn begin_mod_export(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.content;
        if !self.available
            || c.loading
            || c.saving
            || !c.section.is_mod()
            || c.listing.items.is_empty()
        {
            return;
        }
        let ids = c.selection().map(|item| item.id.clone()).collect();
        let template = cx.new(|cx| {
            TextInput::new("{name}", "Template", cx)
                .visible_rows(3.)
                .accessible_label("Export template")
                .accessible_id("mod-metadata-export-template")
        });
        c.mod_export = Some(ModExport {
            section: c.section,
            directory: c.listing.directory.clone(),
            ids,
            format: Format::Html,
            fields: 0,
            template: template.clone(),
            preview_template: String::new(),
            result: None,
            busy: false,
            saving: false,
            notice: None,
        });
        cx.observe(&template, |editor, _, cx| {
            if let Some(export) = &mut editor.content.mod_export {
                export.notice = None;
            }
            cx.notify();
        })
        .detach();
        self.select(Page::ModExport, cx);
        self.preview_mod_export(cx);
    }

    fn preview_mod_export(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.content;
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(export) = &mut c.mod_export else {
            return;
        };
        if export.busy || export.saving {
            return;
        }
        let template = export.current_template(cx);
        if template.encode_utf16().count() > 4096 {
            export.result = None;
            export.notice = Some((true, "The export template is too long.".into()));
            cx.notify();
            return;
        }
        let params = json!({
            "instanceId": self.instance.id,
            "section": export.section.key(),
            "export": {
                "ids": export.ids, "format": export.format.info().0,
                "fields": export.fields, "template": template,
            },
        });
        export.busy = true;
        export.result = None;
        export.notice = None;
        c.export_generation += 1;
        let generation = c.export_generation;
        cx.spawn(async move |view, cx| {
            let response = backend
                .request("instances.content", params)
                .await
                .and_then(|value| {
                    value
                        .get("text")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| "The metadata export did not return text.".to_owned())
                });
            let _ = view.update(cx, |editor, cx| {
                if editor.content.export_generation != generation {
                    return;
                }
                let Some(export) = &mut editor.content.mod_export else {
                    return;
                };
                export.busy = false;
                match response {
                    Ok(text) => {
                        export.preview_template = template;
                        export.result = Some(text);
                    }
                    Err(message) => export.notice = Some((true, message)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save_mod_export(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.content;
        let Some(export) = &mut c.mod_export else {
            return;
        };
        let Some(data) = export.preview(cx).map(str::to_owned) else {
            return;
        };
        let file_name = format!("mod-list.{}", export.format.info().2);
        let reply = cx.prompt_for_new_path(&export.directory, Some(&file_name));
        export.saving = true;
        export.notice = None;
        let generation = c.export_generation;
        cx.spawn(async move |view, cx| {
            let mut message = None;
            match reply.await {
                Ok(Ok(Some(path))) => {
                    if !view
                        .update(cx, |editor, _| {
                            editor.content.export_generation == generation
                                && editor
                                    .content
                                    .mod_export
                                    .as_ref()
                                    .is_some_and(|export| export.saving)
                        })
                        .unwrap_or(false)
                    {
                        return;
                    }
                    let result = cx
                        .background_executor()
                        .spawn(async move { write_export(&path, &data) })
                        .await;
                    message = Some(match result {
                        Ok(()) => (false, "Mod metadata saved.".into()),
                        Err(error) => (true, format!("Could not save the mod metadata. {error}")),
                    });
                }
                Ok(Err(error)) => message = Some((true, error.to_string())),
                _ => {}
            }
            let _ = view.update(cx, |editor, cx| {
                if editor.content.export_generation == generation
                    && let Some(export) = &mut editor.content.mod_export
                {
                    export.saving = false;
                    export.notice = message;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::workspace::editor) fn mod_export_page(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px_5()
            .pt_2()
            .pb_4()
            .when_some(self.content.mod_export.as_ref(), |page, export| {
                page.child(self.mod_export_panel(export, cx))
            })
    }

    fn mod_export_panel(&self, export: &ModExport, cx: &Context<Self>) -> Stateful<Div> {
        let enabled = !export.busy && !export.saving;
        let preview = export.preview(cx);
        let can_preview = enabled
            && (export.format != Format::Custom || !export.current_template(cx).trim().is_empty());
        let status = export.notice.clone().or_else(|| {
            if export.saving {
                Some((false, "Saving mod metadata…".into()))
            } else if export.busy {
                Some((false, "Preparing export preview…".into()))
            } else {
                preview.map(|_| (false, "Preview ready.".into()))
            }
        });
        let formats = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(Format::ALL.map(|format| {
                let (key, label, _) = format.info();
                let selected = export.format == format;
                self.resource_button(
                    format!("mod-metadata-export-format-{key}"),
                    label.into(),
                    enabled,
                    cx,
                    move |editor, _, cx| {
                        if let Some(export) = &mut editor.content.mod_export {
                            export.format = format;
                            editor.preview_mod_export(cx);
                        }
                    },
                )
                .when(selected, |b| {
                    b.border_color(color("window.accent"))
                        .aria_label(format!("{label}, selected"))
                })
                .aria_selected(selected)
            }));
        let options = if export.format == Format::Custom {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(export.template.clone())
                .child(muted(
                    "{name} · {mod_id} · {url} · {version} · {authors} · {filename}",
                ))
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(FIELDS.map(|(bit, key, label)| {
                    let checked = export.fields & bit != 0;
                    let mark = if checked { "✓" } else { "□" };
                    self.resource_button(
                        format!("mod-metadata-export-field-{key}"),
                        format!("{mark} {label}"),
                        enabled,
                        cx,
                        move |editor, _, cx| {
                            if let Some(export) = &mut editor.content.mod_export {
                                export.fields ^= bit;
                                editor.preview_mod_export(cx);
                            }
                        },
                    )
                    .role(Role::CheckBox)
                    .aria_label(label)
                    .aria_toggled(if checked {
                        accesskit::Toggled::True
                    } else {
                        accesskit::Toggled::False
                    })
                }))
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(self.resource_button(
                "mod-metadata-export-preview".into(),
                "Preview".into(),
                can_preview,
                cx,
                |editor, _, cx| editor.preview_mod_export(cx),
            ))
            .child(self.resource_button(
                "mod-metadata-export-copy".into(),
                "Copy".into(),
                preview.is_some(),
                cx,
                |editor, _, cx| {
                    if let Some(export) = &mut editor.content.mod_export
                        && let Some(text) = export.preview(cx)
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                        export.notice = Some((false, "Mod metadata copied.".into()));
                        cx.notify();
                    }
                },
            ))
            .child(self.resource_button(
                "mod-metadata-export-save".into(),
                "Save…".into(),
                preview.is_some(),
                cx,
                |editor, _, cx| editor.save_mod_export(cx),
            ));
        div()
            .id("mod-metadata-export")
            .accessibility_id("mod-metadata-export")
            .role(Role::Group)
            .aria_label("Export mod metadata")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(formats)
            .child(options)
            .child(actions)
            .when_some(status, |panel, (error, message)| {
                panel.child(
                    muted(message.clone())
                        .id("mod-metadata-export-status")
                        .accessibility_id("mod-metadata-export-status")
                        .role(if error { Role::Alert } else { Role::Status })
                        .aria_label(message)
                        .when(error, |status| status.text_color(color("window.danger"))),
                )
            })
            .when_some(preview, |panel, text| {
                let mut excerpt: String = text.chars().take(16_384).collect();
                if excerpt.len() < text.len() {
                    excerpt.push('…');
                }
                panel.child(
                    div()
                        .id("mod-metadata-export-output")
                        .accessibility_id("mod-metadata-export-output")
                        .role(Role::Label)
                        .aria_label(excerpt.clone())
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .rounded_md()
                        .bg(color("controls.card"))
                        .p_3()
                        .child(excerpt),
                )
            })
    }
}
