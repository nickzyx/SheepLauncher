use super::*;

#[derive(Deserialize)]
struct PackRelease {
    id: String,
    name: String,
    current: bool,
    changelog: String,
    hash: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackCatalog {
    versions: Vec<PackRelease>,
    installed: Value,
    skip_confirmation: bool,
}

pub(super) struct PackPicker {
    catalog: Option<PackCatalog>,
    selected: usize,
    source: Option<String>,
    link: Entity<TextInput>,
    confirming: bool,
    scroll: ScrollHandle,
    notes: ScrollHandle,
}

impl PackPicker {
    fn selected(&self) -> Option<&PackRelease> {
        self.catalog.as_ref()?.versions.get(self.selected)
    }

    fn request(&self, instance_id: &str) -> Value {
        let mut params = json!({ "instanceId": instance_id });
        if let Some(url) = &self.source {
            params["url"] = json!(url);
        }
        params
    }
}

impl Editor {
    pub(super) fn open_pack_updates(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.versions.busy {
            return;
        }
        let link = cx.new(|cx| {
            TextInput::new("", "Direct Modrinth .mrpack link", cx)
                .accessible_label("Modrinth download URL")
                .accessible_id("managed-pack-link")
        });
        cx.observe(&link, |_, _, cx| cx.notify()).detach();
        self.versions.pack_picker = Some(PackPicker {
            catalog: None,
            selected: 0,
            source: None,
            link,
            confirming: false,
            scroll: ScrollHandle::new(),
            notes: ScrollHandle::new(),
        });
        self.versions.download = None;
        self.versions.reload_state = None;
        self.versions.notice = None;
        if self
            .versions
            .profile
            .as_ref()
            .and_then(|p| p.pack.as_ref())
            .is_some_and(|p| p.homepage.is_some())
        {
            self.fetch_pack_updates(None, cx);
        } else {
            cx.notify();
        }
    }

    fn fetch_pack_updates(&mut self, source: Option<String>, cx: &mut Context<Self>) {
        if self.versions.busy || !self.editable() {
            return;
        }
        let (Some(picker), Some(backend)) = (&mut self.versions.pack_picker, self.backend.clone())
        else {
            return;
        };
        picker.source = source;
        picker.catalog = None;
        picker.selected = 0;
        picker.scroll = ScrollHandle::new();
        picker.notes = ScrollHandle::new();
        picker.confirming = false;
        let params = picker.request(&self.instance.id);
        self.versions.busy = true;
        self.versions.notice = Some("Loading Modrinth versions and changelogs…".into());
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.modpack.versions", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<PackCatalog>(value).map_err(|e| e.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                editor.versions.notice = match result {
                    Ok(catalog) if catalog.versions.is_empty() => {
                        Some("No Modrinth versions are available.".into())
                    }
                    Ok(catalog) => {
                        if let Some(picker) = &mut editor.versions.pack_picker {
                            picker.catalog = Some(catalog);
                        }
                        None
                    }
                    Err(error) => Some(error),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_pack_update(&mut self, cx: &mut Context<Self>) {
        if self.versions.busy || !self.editable() {
            return;
        }
        let (Some(picker), Some(backend)) = (&mut self.versions.pack_picker, self.backend.clone())
        else {
            return;
        };
        let (Some(catalog), Some(release)) = (&picker.catalog, picker.selected()) else {
            return;
        };
        if release.current {
            return;
        }
        if !catalog.skip_confirmation && !picker.confirming {
            picker.confirming = true;
            cx.notify();
            return;
        }
        let id = self.instance.id.clone();
        let mut params = picker.request(&id);
        params["installed"] = catalog.installed.clone();
        params["versionId"] = json!(release.id);
        params["hash"] = json!(release.hash);
        picker.confirming = false;
        self.versions.busy = true;
        self.versions.notice = Some("Verifying and installing the selected modpack…".into());
        cx.notify();
        let parent = cx.active_window();
        cx.spawn(async move |editor, cx| {
            let result = crate::workspace::pack_prompt::run(
                &backend, "instances.modpack.apply", params, editor.clone(), parent, cx,
            ).await;
            let profile = if result.is_ok() {
                Some(backend.request("instances.versions", json!({ "instanceId": id })).await
                    .and_then(|value| serde_json::from_value::<Profile>(value).map_err(|e| e.to_string())))
            } else { None };
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                editor.versions.notice = match result {
                    Err(error) if error == "Aborted" => None,
                    Err(error) => Some(error),
                    Ok(result) => {
                        editor.versions.pack_picker = None;
                        editor.rediscover(cx);
                        if let Some(Ok(profile)) = profile {
                            editor.versions.set_profile(profile);
                            Some(result["warning"].as_str().unwrap_or("Updated the modpack.").into())
                        } else {
                            editor.versions.profile = None;
                            Some("Modpack updated. Reopen Version to refresh the installed components.".into())
                        }
                    }
                };
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn pack_update_panel(&self, picker: &PackPicker, cx: &Context<Self>) -> Div {
        let ready = !self.versions.busy && self.editable();
        let selected = picker.selected();
        let can_apply = ready && selected.is_some_and(|release| !release.current);
        let panel = div()
            .flex_1()
            .flex()
            .min_h_0()
            .min_w_0()
            .flex_col()
            .p_3()
            .gap_3();
        if picker.confirming
            && let Some(release) = selected
        {
            let message = format!(
                "Install {}? This replaces managed files and may overwrite settings. Existing worlds are preserved. Back up the instance before continuing.",
                release.name
            );
            return panel
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Confirm Modpack Update"),
                )
                .child(
                    div()
                        .id("managed-pack-warning")
                        .accessibility_id("managed-pack-warning")
                        .role(Role::Alert)
                        .aria_label(message.clone())
                        .child(message),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(self.version_action_button(
                            "managed-pack-cancel",
                            "Cancel",
                            true,
                            cx,
                            |editor, cx| {
                                if let Some(picker) = &mut editor.versions.pack_picker {
                                    picker.confirming = false;
                                    cx.notify();
                                }
                            },
                        ))
                        .child(self.pack_submit("managed-pack-confirm", can_apply, cx)),
                );
        }
        let linked = self
            .versions
            .profile
            .as_ref()
            .and_then(|profile| profile.pack.as_ref())
            .is_some_and(|pack| pack.homepage.is_some());
        let link = picker.link.read(cx).value().trim().to_owned();
        let matches_source = picker.source.as_deref().unwrap_or_default() == link;
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Modrinth Updates"),
            )
            .when(linked, |row| {
                row.child(self.version_action_button(
                    "managed-pack-reload",
                    "Reload Versions",
                    ready,
                    cx,
                    |editor, cx| {
                        if let Some(picker) = &editor.versions.pack_picker {
                            picker
                                .link
                                .update(cx, |link, cx| link.set_value(String::new(), cx));
                        }
                        editor.fetch_pack_updates(None, cx);
                    },
                ))
            });
        let url = div()
            .flex()
            .gap_2()
            .items_center()
            .child(div().flex_1().min_w_0().child(picker.link.clone()))
            .child(self.version_action_button(
                "managed-pack-resolve-link",
                "Check Link",
                ready && !link.is_empty(),
                cx,
                move |editor, cx| editor.fetch_pack_updates(Some(link.clone()), cx),
            ));
        let mut body = div().min_h_0().min_w_0().flex_1().flex().gap_3();
        if let (Some(catalog), Some(selected)) = (&picker.catalog, selected) {
            let rows = catalog.versions.iter().enumerate().map(|(index, release)| {
                let id: SharedString = format!("managed-pack-version/{}", release.id).into();
                let mut label = release.name.clone();
                if release.current {
                    label.push_str(" (Current)");
                } else if index == 0 && picker.source.is_none() {
                    label.push_str(" (Latest)");
                }
                let active = picker.selected == index;
                let row = div()
                    .id(id.clone())
                    .accessibility_id(id)
                    .role(Role::RadioButton)
                    .aria_label(label.clone())
                    .aria_toggled(if active {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .flex_none()
                    .min_w_0()
                    .rounded_md()
                    .px_2()
                    .py_2()
                    .text_sm()
                    .when(active, |row| row.bg(color("window.selection")))
                    .child(label);
                self.version_action(row, ready, cx, move |editor, cx| {
                    if let Some(picker) = &mut editor.versions.pack_picker {
                        picker.selected = index;
                        picker.notes = ScrollHandle::new();
                        cx.notify();
                    }
                })
                .when(ready, |row| {
                    row.focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .hover(|row| row.bg(color("window.hover")))
                })
            });
            let list = div()
                .id("managed-pack-versions")
                .accessibility_id("managed-pack-versions")
                .role(Role::RadioGroup)
                .aria_label("Available modpack versions")
                .size_full()
                .flex()
                .flex_col()
                .gap_1()
                .pr_3()
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .children(rows);
            let notes = match selected.changelog.trim() {
                "" => "No changelog was published for this version.",
                text => text,
            }
            .to_owned();
            let changelog = div()
                .id("managed-pack-changelog")
                .accessibility_id("managed-pack-changelog")
                .role(Role::Label)
                .aria_label(notes.clone())
                .size_full()
                .pr_3()
                .overflow_y_scroll()
                .track_scroll(&picker.notes)
                .text_sm()
                .child(notes);
            body = body
                .child(with_scrollbar(
                    "managed-pack-list-scroll",
                    &picker.scroll,
                    list,
                ))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Changelog"))
                        .child(with_scrollbar(
                            "managed-pack-notes-scroll",
                            &picker.notes,
                            changelog,
                        )),
                );
        } else if !linked && self.versions.notice.is_none() {
            body = body.child(div().text_sm().text_color(color("window.mutedText"))
                .child("This local pack has no linked project. Check a direct Modrinth download link to review a matching update."));
        }
        panel.child(header).child(url).child(body).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(self.version_action_button(
                    "managed-pack-back",
                    "Back",
                    !self.versions.busy,
                    cx,
                    |editor, cx| {
                        editor.versions.pack_picker = None;
                        editor.versions.notice = None;
                        cx.notify();
                    },
                ))
                .child(self.pack_submit("managed-pack-apply", can_apply && matches_source, cx)),
        )
    }

    fn pack_submit(
        &self,
        id: &'static str,
        enabled: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        self.version_action(
            primary(id, "Update Modpack", enabled).accessibility_id(id),
            enabled,
            cx,
            |editor, cx| editor.apply_pack_update(cx),
        )
    }
}
