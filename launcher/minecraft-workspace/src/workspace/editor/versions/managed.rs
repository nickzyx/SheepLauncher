use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackRelease {
    id: String,
    name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    release_time: String,
    #[serde(default, rename = "type")]
    kind: String,
    current: bool,
    hash: String,
}

impl PackRelease {
    fn columns(&self) -> [String; 4] {
        let title = if self.title.is_empty() {
            &self.name
        } else {
            &self.title
        };
        [
            if self.current {
                format!("{title} (Current)")
            } else {
                title.clone()
            },
            self.version.clone(),
            self.release_time
                .split('T')
                .next()
                .unwrap_or_default()
                .to_owned(),
            self.kind.clone(),
        ]
    }
}

fn pack_columns(values: [SharedString; 4]) -> [Div; 4] {
    let [name, version, released, kind] = values;
    [
        div().flex_1().min_w_0().truncate().child(name),
        div().w(px(58.)).flex_none().truncate().child(version),
        div().w(px(82.)).flex_none().truncate().child(released),
        div().w(px(53.)).flex_none().truncate().child(kind),
    ]
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackCatalog {
    versions: Vec<PackRelease>,
    installed: Value,
}

pub(super) struct PackPicker {
    catalog: Option<PackCatalog>,
    selected: usize,
    source: Option<String>,
    link: Entity<TextInput>,
    confirming: bool,
    loading: bool,
    show_url: bool,
    search: Entity<TextInput>,
    version_scroll: UniformListScrollHandle,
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
        if self.versions.pack_picker.is_some()
            || !self
                .managed_pack()
                .is_some_and(|pack| pack.platform == "modrinth")
        {
            return;
        }
        let link = cx.new(|cx| {
            TextInput::new("", "Direct HTTPS .mrpack link", cx)
                .accessible_label("Modpack download URL")
                .accessible_id("managed-pack-link")
        });
        cx.observe(&link, |_, _, cx| cx.notify()).detach();
        let search = cx.new(|cx| {
            TextInput::new("", "Search versions…", cx)
                .inline()
                .accessible_label("Search modpack versions")
                .accessible_id("managed-pack-version-search")
        });
        cx.observe(&search, |editor, _, cx| {
            if let Some(picker) = &editor.versions.pack_picker {
                picker
                    .version_scroll
                    .scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
            cx.notify();
        })
        .detach();
        self.versions.pack_picker = Some(PackPicker {
            catalog: None,
            selected: 0,
            source: None,
            link,
            confirming: false,
            loading: false,
            show_url: false,
            search,
            version_scroll: UniformListScrollHandle::new(),
        });
        if self.managed_pack().is_some_and(|p| p.homepage.is_some()) {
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
        if picker.loading {
            return;
        }
        picker.loading = true;
        let from_link = source.is_some();
        picker.source = source;
        picker.catalog = None;
        picker.selected = 0;
        picker.confirming = false;
        let params = picker.request(&self.instance.id);
        let picker_id = picker.link.entity_id();
        self.versions.pack_notice = Some("Loading Modrinth versions…".into());
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = backend
                .request("instances.modpack.versions", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<PackCatalog>(value).map_err(|e| e.to_string())
                });
            let _ = editor.update(cx, |editor, cx| {
                let Some(picker) = editor
                    .versions
                    .pack_picker
                    .as_mut()
                    .filter(|picker| picker.link.entity_id() == picker_id)
                else {
                    return;
                };
                picker.loading = false;
                editor.versions.pack_notice = match result {
                    Ok(catalog) if catalog.versions.is_empty() => {
                        Some("No Modrinth versions are available.".into())
                    }
                    Ok(catalog) => {
                        picker.catalog = Some(catalog);
                        editor.select_pack_release(0, cx);
                        if from_link && editor.page == Page::Overview {
                            editor.select(Page::PackVersions, cx);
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
        if release.current || picker.loading {
            return;
        }
        if !picker.confirming {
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
        self.versions.pack_notice = Some("Verifying and installing the selected modpack…".into());
        cx.notify();
        let parent = cx.active_window();
        cx.spawn(async move |editor, cx| {
            let result = crate::workspace::pack_prompt::run(
                &backend,
                "instances.modpack.apply",
                params,
                editor.clone(),
                parent,
                cx,
            )
            .await;
            let profile = if result.is_ok() {
                Some(
                    backend
                        .request("instances.versions", json!({ "instanceId": id }))
                        .await
                        .and_then(|value| {
                            serde_json::from_value::<Profile>(value).map_err(|e| e.to_string())
                        }),
                )
            } else {
                None
            };
            let _ = editor.update(cx, |editor, cx| {
                editor.versions.busy = false;
                editor.versions.pack_notice = match result {
                    Err(error) if error == "Aborted" => None,
                    Err(error) => Some(error),
                    Ok(result) => {
                        editor.versions.pack_picker = None;
                        editor.rediscover(cx);
                        let message = if let Some(Ok(profile)) = profile {
                            editor.versions.set_profile(profile);
                            result["warning"].as_str().unwrap_or("Updated the modpack.")
                        } else {
                            editor.versions.profile = None;
                            editor.versions.overview_pack = None;
                            editor.versions.pack_metadata_requested = false;
                            "Modpack updated. Reopen Version to refresh the installed components."
                        };
                        if editor.page == Page::PackVersions {
                            editor.back.retain(|page| *page != Page::PackVersions);
                            editor.forward.retain(|page| *page != Page::PackVersions);
                            let parent = editor.back.pop().unwrap_or(Page::Overview);
                            editor.show_page(parent, cx);
                        } else if editor.page == Page::Overview {
                            editor.load_overview_pack(cx);
                        }
                        Some(message.into())
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn select_pack_release(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.versions.pack_picker else {
            return;
        };
        if picker
            .catalog
            .as_ref()
            .is_some_and(|catalog| index < catalog.versions.len())
        {
            picker.selected = index;
            cx.notify();
        }
    }

    pub(in crate::workspace::editor) fn overview_pack_section(
        &self,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let pack = self.managed_pack()?;
        let picker = self.versions.pack_picker.as_ref();
        let installed = picker
            .and_then(|picker| picker.catalog.as_ref())
            .map(|catalog| &catalog.installed);
        let project = installed
            .and_then(|info| info["project"].as_str())
            .filter(|id| !id.is_empty())
            .or_else(|| pack.homepage.as_deref()?.rsplit('/').next());
        let ready =
            self.editable() && !self.versions.busy && !picker.is_some_and(|picker| picker.loading);
        let info = [
            (
                "Pack name",
                Some(pack.name.as_str())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&self.instance.name),
            ),
            ("Current version", pack.version.as_str()),
            ("Pack ID", project.unwrap_or_default()),
            (
                "Version ID",
                installed
                    .and_then(|info| info["id"].as_str())
                    .unwrap_or_default(),
            ),
        ];
        let provider = match pack.platform.as_str() {
            "modrinth" => "Modrinth",
            "flame" => "CurseForge",
            _ => "Unknown",
        };
        let changelog_url = (pack.platform == "modrinth")
            .then(|| {
                let project = project?;
                let version = picker
                    .and_then(PackPicker::selected)
                    .map(|release| release.id.as_str())
                    .or_else(|| installed.and_then(|info| info["id"].as_str()));
                let valid_id = |id: &str| {
                    !id.is_empty()
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                };
                if !valid_id(project) {
                    return None;
                }
                let base = format!("https://modrinth.com/modpack/{project}");
                Some(match version.filter(|id| valid_id(id)) {
                    Some(version) => format!("{base}/version/{version}"),
                    None => format!("{base}/changelog"),
                })
            })
            .flatten();
        let external_link_icon = |button: gpui::Stateful<Div>| {
            button
                .gap_2()
                .child(crate::icons::inherited_glyph("shortcut").size(px(14.)))
        };
        let metadata = shell::card()
            .children(
                info.into_iter()
                    .filter(|(_, value)| !value.is_empty())
                    .enumerate()
                    .map(|(index, (label, value))| {
                        shell::card_row(index > 0).child(
                            shell::setting_row()
                                .child(super::super::translate(label))
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_color(color("window.mutedText"))
                                        .child(value.to_owned()),
                                ),
                        )
                    }),
            )
            .child(
                shell::card_row(true).child(
                    shell::setting_row()
                        .child("Provider")
                        .when_some(pack.homepage.clone(), |row, homepage| {
                            row.child(
                                self.version_action_button(
                                    "managed-pack-project",
                                    if pack.platform == "modrinth" {
                                        "Open Modrinth"
                                    } else {
                                        provider
                                    },
                                    true,
                                    cx,
                                    move |_, cx| cx.open_url(&homepage),
                                )
                                .when(pack.platform == "modrinth", external_link_icon),
                            )
                        })
                        .when(pack.homepage.is_none(), |row| {
                            row.child(provider.to_owned())
                        }),
                ),
            )
            .when(pack.platform == "modrinth", |card| {
                let enabled = changelog_url.is_some();
                card.child(
                    shell::card_row(true).child(
                        shell::setting_row().child("Changelog").child(
                            external_link_icon(self.version_action_button(
                                "managed-pack-changelog",
                                "Open Changelog",
                                enabled,
                                cx,
                                move |_, cx| {
                                    if let Some(url) = &changelog_url {
                                        cx.open_url(url);
                                    }
                                },
                            ))
                            .role(Role::Link),
                        ),
                    ),
                )
            });
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap_3()
                .child(super::super::section_title("Pack Information"))
                .child(metadata)
                .when_some(picker, |section, picker| {
                    let file_id = "managed-pack-update-file";
                    let updates = shell::card()
                        .child(shell::card_row(false).child(
                            shell::setting_row().child("Update to version").child(
                                self.version_action_button(
                                    "managed-pack-open-versions",
                                    "Choose Version…",
                                    true,
                                    cx,
                                    |editor, cx| editor.select(Page::PackVersions, cx),
                                ),
                            ),
                        ))
                        .child(
                            shell::card_row(true).child(
                                shell::setting_row().child("Update from archive").child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(shell::action(
                                            button(file_id, "Update From File…", ready)
                                                .accessibility_id(file_id),
                                            file_id,
                                            ready,
                                            cx,
                                            |editor, window, cx| {
                                                editor.choose_managed_pack(None, window, cx)
                                            },
                                        ))
                                        .child(self.version_action_button(
                                            "managed-pack-update-url",
                                            "Update From URL…",
                                            ready,
                                            cx,
                                            |editor, cx| {
                                                if let Some(picker) =
                                                    &mut editor.versions.pack_picker
                                                {
                                                    picker.show_url = !picker.show_url;
                                                    let reset_catalog =
                                                        !picker.show_url && picker.source.is_some();
                                                    if reset_catalog {
                                                        editor.fetch_pack_updates(None, cx);
                                                    } else {
                                                        cx.notify();
                                                    }
                                                }
                                            },
                                        )),
                                ),
                            ),
                        )
                        .when(picker.show_url, |card| {
                            let link = picker.link.read(cx).value().trim().to_owned();
                            card.child(
                                shell::card_row(true).child(
                                    shell::setting_row()
                                        .child(div().flex_1().min_w_0().child(picker.link.clone()))
                                        .child(shell::action(
                                            button(
                                                "managed-pack-resolve-link",
                                                "Check Link",
                                                ready && !link.is_empty(),
                                            ),
                                            "managed-pack-resolve-link",
                                            ready && !link.is_empty(),
                                            cx,
                                            move |editor, window, cx| {
                                                let provider_link = url::Url::parse(&link)
                                                    .is_ok_and(|url| {
                                                        url.host_str() == Some("cdn.modrinth.com")
                                                            && url.path().starts_with("/data/")
                                                            && url.path().contains("/versions/")
                                                    });
                                                if provider_link {
                                                    editor
                                                        .fetch_pack_updates(Some(link.clone()), cx);
                                                } else {
                                                    editor.choose_managed_pack(
                                                        Some(link.clone()),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            },
                                        )),
                                ),
                            )
                        });
                    section
                        .child(super::super::section_title("Updates"))
                        .child(updates)
                }),
        )
    }

    pub(in crate::workspace::editor) fn pack_versions_page(&self, cx: &Context<Self>) -> Div {
        let mut page = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_5()
            .pt(px(11.))
            .pb_3()
            .children(self.overview_pack_notice());
        let Some(picker) = &self.versions.pack_picker else {
            return page;
        };
        let query = picker.search.read(cx).value().trim().to_lowercase();
        let releases = picker
            .catalog
            .as_ref()
            .map_or(&[][..], |catalog| catalog.versions.as_slice());
        let visible = releases
            .iter()
            .enumerate()
            .filter_map(|(index, release)| {
                (query.is_empty()
                    || release
                        .columns()
                        .iter()
                        .any(|value| value.to_lowercase().contains(&query)))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        let count = visible.len();
        let can_apply = self.editable()
            && !self.versions.busy
            && !picker.loading
            && visible.contains(&picker.selected)
            && picker.selected().is_some_and(|release| !release.current);
        let rows = uniform_list(
            "managed-pack-version-rows",
            count,
            cx.processor(move |editor, range: Range<usize>, _, cx| {
                let Some(picker) = &editor.versions.pack_picker else {
                    return Vec::new();
                };
                let Some(catalog) = &picker.catalog else {
                    return Vec::new();
                };
                range
                    .filter_map(|row| {
                        let index = *visible.get(row)?;
                        let release = catalog.versions.get(index)?;
                        let id: SharedString =
                            format!("managed-pack-version/{}", release.id).into();
                        let selected = picker.selected == index;
                        let columns = release.columns();
                        let label = columns
                            .iter()
                            .filter(|field| !field.is_empty())
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ");
                        let row_content = div()
                            .id(id.clone())
                            .accessibility_id(id.clone())
                            .role(Role::ListBoxOption)
                            .aria_label(label)
                            .aria_selected(selected)
                            .focusable()
                            .tab_stop(true)
                            .rounded(px(5.))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .focus_visible(|row| row.border_color(color("controls.focus")))
                            .when(selected, |row| row.bg(color("controls.button")))
                            .child(table::row(
                                cx,
                                pack_columns(columns.map(SharedString::from)),
                            ));
                        Some(
                            table::entry(
                                id,
                                row > 0,
                                editor.version_action(
                                    row_content,
                                    !editor.versions.busy && !picker.loading && !picker.confirming,
                                    cx,
                                    move |editor, cx| editor.select_pack_release(index, cx),
                                ),
                            )
                            .h(table::row_size(cx, 32., 27.)),
                        )
                    })
                    .collect()
            }),
        )
        .size_full()
        .track_scroll(&picker.version_scroll);
        let table = table::card()
            .child(
                table::toolbar()
                    .child(table::search(
                        "managed-pack-versions",
                        picker.search.clone(),
                        cx,
                    ))
                    .child(self.pack_submit(
                        "managed-pack-apply",
                        can_apply && !picker.confirming,
                        cx,
                    )),
            )
            .child(
                div()
                    .pr(px(scrollbar::TRACK_WIDTH))
                    .child(table::header(pack_columns(
                        ["Name", "Version", "Released", "Type"].map(super::super::translate),
                    ))),
            )
            .child(
                div()
                    .id("managed-pack-version-choices")
                    .accessibility_id("managed-pack-version-choices")
                    .role(Role::ListBox)
                    .aria_label("Available modpack versions")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .relative()
                    .min_h_0()
                    .child(
                        with_scrollbar(
                            "managed-pack-version-scrollbar",
                            &picker.version_scroll.0.borrow().base_handle,
                            rows,
                        )
                        .pr(px(scrollbar::TRACK_WIDTH)),
                    )
                    .when(
                        count == 0 && !picker.loading && self.versions.pack_notice.is_none(),
                        |body| {
                            body.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .id("managed-pack-no-versions")
                                    .accessibility_id("managed-pack-no-versions")
                                    .role(Role::Status)
                                    .aria_label("No Results")
                                    .child("No Results"),
                            )
                        },
                    ),
            );
        page = page.child(table);
        if let Some(release) = picker.selected().filter(|_| picker.confirming) {
            let message = format!(
                "Install {}? Managed files and settings may be replaced. Existing worlds are preserved.",
                release.name
            );
            page = page.child(
                shell::card()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .py_3()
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
                    ),
            );
        }
        page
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
