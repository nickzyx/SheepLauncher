use gpui::{
    ClipboardItem, Context, Div, Entity, PromptLevel, ScrollHandle, Window, div, prelude::*,
};
use serde::Deserialize;
use serde_json::json;

use super::{Editor, Page, button, color, section_title, with_scrollbar};
use crate::workspace::input::TextInput;

const NOTES_LIMIT: usize = 64 * 1024;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InstanceDetails {
    notes: String,
    mods: Vec<ModRecord>,
    worlds: Vec<String>,
    screenshots: Vec<String>,
    pub(super) latest_log: String,
}

#[derive(Deserialize)]
struct ModRecord {
    name: String,
    enabled: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ContentPage {
    #[default]
    Mods,
    Worlds,
    Screenshots,
}

impl ContentPage {
    fn label(self) -> &'static str {
        match self {
            Self::Mods => "Mods",
            Self::Worlds => "Worlds",
            Self::Screenshots => "Screenshots",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Mods => "mods",
            Self::Worlds => "saves",
            Self::Screenshots => "screenshots",
        }
    }
}

pub(super) struct DetailsView {
    pub(super) data: Option<InstanceDetails>,
    pub(super) notes: Entity<TextInput>,
    pub(super) loading: bool,
    saving: bool,
    notice: Option<String>,
    content: ContentPage,
    scroll: ScrollHandle,
}

impl DetailsView {
    pub(super) fn new(notes: Entity<TextInput>) -> Self {
        Self {
            data: None,
            notes,
            loading: false,
            saving: false,
            notice: None,
            content: ContentPage::default(),
            scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn dirty(&self, cx: &Context<Editor>) -> bool {
        self.data
            .as_ref()
            .is_some_and(|data| self.notes.read(cx).value() != data.notes)
    }
}

impl Editor {
    pub(super) fn refresh_details(&mut self, cx: &mut Context<Self>) {
        if self.details.loading || self.details.saving {
            return;
        }
        if !self.available {
            self.details.notice = Some("The instance is unavailable.".into());
            cx.notify();
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.details.notice = Some("The Sheep backend is unavailable.".into());
            cx.notify();
            return;
        };
        let id = self.instance.id.clone();
        self.details.loading = true;
        self.details.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.details", json!({ "instanceId": id }))
                .await
                .and_then(|value| {
                    serde_json::from_value::<InstanceDetails>(value)
                        .map_err(|error| format!("Couldn’t read the instance details: {error}"))
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.details.loading = false;
                match result {
                    Ok(data) => {
                        if !editor.details.dirty(cx) {
                            editor
                                .details
                                .notes
                                .update(cx, |draft, cx| draft.set_value(data.notes.clone(), cx));
                        }
                        editor.details.data = Some(data);
                        if editor.page == Page::Logs && !editor.log.live {
                            editor.show_latest_log(cx);
                        }
                    }
                    Err(error) => editor.details.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn notes_editable(&self) -> bool {
        self.available && self.details.data.is_some() && !self.running && !self.instance.locked
    }

    fn save_notes(&mut self, cx: &mut Context<Self>) {
        if !self.notes_editable()
            || self.details.loading
            || self.details.saving
            || !self.details.dirty(cx)
        {
            return;
        }
        let input = self.details.notes.read(cx);
        if input.is_composing() || input.value().len() > NOTES_LIMIT {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            self.details.notice = Some("The Sheep backend is unavailable.".into());
            cx.notify();
            return;
        };
        let notes = input.value().to_owned();
        let id = self.instance.id.clone();
        self.details.saving = true;
        self.details.notice = None;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request(
                    "instances.notes",
                    json!({ "instanceId": id, "notes": notes }),
                )
                .await;
            let _ = editor.update(cx, |editor, cx| {
                editor.details.saving = false;
                match result {
                    Ok(_) => {
                        if let Some(data) = &mut editor.details.data {
                            data.notes = notes;
                        }
                        editor.details.notice = Some("Notes saved.".into());
                    }
                    Err(error) => editor.details.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn try_close(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.details.dirty(cx) && !self.details.saving {
            return true;
        }
        if self.details.saving {
            return false;
        }
        let reply = window.prompt(
            PromptLevel::Warning,
            "Discard unsaved notes?",
            Some("Your changes to the instance notes will be lost."),
            &["Keep Editing", "Discard Notes"],
            cx,
        );
        cx.spawn_in(window, async move |_, cx| {
            if reply.await == Ok(1) {
                let _ = cx.update(|window, _| window.remove_window());
            }
        })
        .detach();
        false
    }

    pub(super) fn notes_panel(&self, cx: &Context<Self>) -> Div {
        let input = self.details.notes.read(cx);
        let size = input.value().len();
        let can_edit = self.notes_editable();
        let can_save = can_edit
            && self.details.dirty(cx)
            && !self.details.loading
            && !self.details.saving
            && !input.is_composing()
            && size <= NOTES_LIMIT;
        let status = if self.details.loading {
            Some("Loading notes…")
        } else if self.details.saving {
            Some("Saving notes…")
        } else if !self.available {
            Some("The instance is unavailable. You can copy your notes.")
        } else if !can_edit && self.details.data.is_some() {
            Some("Stop the instance and unlock it to edit notes.")
        } else {
            None
        };
        div().flex_1().min_h_0().child(
            div()
                .id("instance-notes")
                .size_full()
                .overflow_y_scroll()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_title("Instance Notes"))
                .when(can_edit, |panel| panel.child(self.details.notes.clone()))
                .when(!can_edit && !input.value().is_empty(), |panel| {
                    panel.child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(color("controls.card"))
                            .child(input.value().to_owned()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            button("save-instance-notes", "Save Notes", can_save)
                                .on_click(cx.listener(|editor, _, _, cx| editor.save_notes(cx))),
                        )
                        .child(
                            button(
                                "refresh-instance-notes",
                                "Refresh",
                                !self.details.loading && !self.details.saving,
                            )
                            .on_click(cx.listener(|editor, _, _, cx| editor.refresh_details(cx))),
                        )
                        .when(!can_edit && size > 0, |row| {
                            row.child(button("copy-instance-notes", "Copy Notes", true).on_click(
                                cx.listener(|editor, _, _, cx| {
                                    let notes = editor.details.notes.read(cx).value().to_owned();
                                    cx.write_to_clipboard(ClipboardItem::new_string(notes));
                                }),
                            ))
                        })
                        .when(size > NOTES_LIMIT, |row| {
                            row.child(div().text_color(color("window.danger")).child(format!(
                                "Notes exceed the 64 KiB limit by {} bytes.",
                                size - NOTES_LIMIT
                            )))
                        }),
                )
                .when_some(status, |panel, status| panel.child(status))
                .when_some(self.details.notice.clone(), |panel, notice| {
                    panel.child(notice)
                }),
        )
    }

    pub(super) fn content_panel(&self, cx: &Context<Self>) -> Div {
        let content = self.details.content;
        let entries: Vec<(&str, Option<bool>)> =
            self.details
                .data
                .as_ref()
                .map_or_else(Vec::new, |details| match content {
                    ContentPage::Mods => details
                        .mods
                        .iter()
                        .map(|entry| (entry.name.as_str(), Some(entry.enabled)))
                        .collect(),
                    ContentPage::Worlds => details
                        .worlds
                        .iter()
                        .map(|entry| (entry.as_str(), None))
                        .collect(),
                    ContentPage::Screenshots => details
                        .screenshots
                        .iter()
                        .map(|entry| (entry.as_str(), None))
                        .collect(),
                });
        let list = div()
            .id("instance-content-entries")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.details.scroll)
            .when(entries.is_empty(), |list| {
                list.child(div().p_3().text_color(color("window.mutedText")).child(
                    if self.details.loading {
                        "Loading content…"
                    } else {
                        "No entries."
                    },
                ))
            })
            .children(
                entries
                    .into_iter()
                    .enumerate()
                    .map(|(index, (name, enabled))| {
                        let play = content == ContentPage::Worlds
                            && self.available
                            && !self.running
                            && !self.instance.locked;
                        let world = name.to_owned();
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(color("window.border"))
                            .child(div().min_w_0().truncate().child(world.clone()))
                            .when_some(enabled, |row, enabled| {
                                row.child(
                                    div()
                                        .text_color(color("window.mutedText"))
                                        .child(if enabled { "Enabled" } else { "Disabled" }),
                                )
                            })
                            .when(content == ContentPage::Worlds, |row| {
                                row.child(button(("play-world", index), "Play", play).on_click(
                                    cx.listener(move |editor, _, _, cx| {
                                        if !editor.available
                                            || editor.running
                                            || editor.instance.locked
                                        {
                                            return;
                                        }
                                        let home = editor.home;
                                        let id = editor.instance.id.clone();
                                        let world = world.clone();
                                        cx.defer(move |cx| {
                                            let _ = home.update(cx, |workspace, window, cx| {
                                                window.activate_window();
                                                workspace.launch_world(
                                                    &id,
                                                    world,
                                                    window.viewport_size(),
                                                    cx,
                                                );
                                            });
                                        });
                                    }),
                                ))
                            })
                    }),
            );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .p_3()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(
                        [
                            ContentPage::Mods,
                            ContentPage::Worlds,
                            ContentPage::Screenshots,
                        ]
                        .into_iter()
                        .map(|page| {
                            button(page.label(), page.label(), true)
                                .aria_selected(content == page)
                                .when(content == page, |tab| tab.bg(color("window.selection")))
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.details.content = page;
                                    editor.details.scroll.set_offset(gpui::Point::default());
                                    cx.notify();
                                }))
                        }),
                    )
                    .child(
                        button("open-instance-content-folder", "Open Folder", true).on_click(
                            cx.listener(move |editor, _, _, cx| {
                                let home = editor.home;
                                let id = editor.instance.id.clone();
                                cx.defer(move |cx| {
                                    let _ = home.update(cx, |workspace, _, cx| {
                                        workspace.open_instance_folder(
                                            &id,
                                            Some(content.folder()),
                                            cx,
                                        );
                                    });
                                });
                            }),
                        ),
                    )
                    .child(
                        button(
                            "refresh-instance-content",
                            "Refresh",
                            !self.details.loading && !self.details.saving,
                        )
                        .on_click(cx.listener(|editor, _, _, cx| editor.refresh_details(cx))),
                    ),
            )
            .when_some(self.details.notice.clone(), |panel, notice| {
                panel.child(notice)
            })
            .child(
                with_scrollbar("instance-content-scrollbar", &self.details.scroll, list)
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .bg(color("controls.card")),
            )
    }
}
