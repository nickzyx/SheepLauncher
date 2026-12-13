use super::*;
use std::time::Instant;

#[derive(Clone, Deserialize, PartialEq)]
struct Candidate {
    path: String,
    revision: String,
}

#[derive(Clone, Default, Deserialize, PartialEq)]
struct Candidates {
    directory: Option<PathBuf>,
    items: Vec<Candidate>,
    #[serde(rename = "move")]
    move_original: bool,
    #[serde(default)]
    limited: bool,
}

#[derive(Default)]
pub(super) struct DownloadedMods {
    pub(super) open: bool,
    candidates: Candidates,
    error: Option<String>,
    last_poll: Option<Instant>,
    polling: bool,
}

impl DownloadedMods {
    pub(super) fn refresh(&mut self) {
        self.last_poll = None;
    }
}

impl Editor {
    pub(in crate::workspace::editor) fn poll_download_candidates(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.content.downloaded_mods;
        if state.polling
            || self.content.saving
            || state
                .last_poll
                .is_some_and(|time| time.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        let Some(backend) = self.backend.clone().filter(|_| self.available) else {
            return;
        };
        let instance = self.instance.id.clone();
        state.last_poll = Some(Instant::now());
        state.polling = true;
        cx.spawn(async move |view, cx| {
            let result = backend
                .request(
                    "instances.content",
                    json!({"instanceId":instance,"section":"mods","downloadCandidates":true}),
                )
                .await
                .and_then(|value| {
                    serde_json::from_value::<Candidates>(value).map_err(|error| error.to_string())
                });
            let _ = view.update(cx, |editor, cx| {
                let state = &mut editor.content.downloaded_mods;
                state.polling = false;
                let (candidates, error) = match result {
                    Ok(candidates) => (candidates, None),
                    Err(error) => (Candidates::default(), Some(error)),
                };
                if state.candidates != candidates || state.error != error {
                    state.candidates = candidates;
                    state.error = error;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn downloaded_mods_bar(&self, cx: &Context<Self>) -> Div {
        let state = &self.content.downloaded_mods;
        div().flex().items_center().child(
            button(
                "downloaded-mods",
                if state.open {
                    "Installed Mods".into()
                } else {
                    match state.candidates.items.len() {
                        0 => "From Downloads…".into(),
                        count => format!(
                            "From Downloads ({count}{})…",
                            if state.candidates.limited { "+" } else { "" }
                        ),
                    }
                },
                self.available,
            )
            .on_click(cx.listener(|editor, _, _, cx| {
                let state = &mut editor.content.downloaded_mods;
                state.open = !state.open;
                cx.notify();
            })),
        )
    }

    pub(super) fn downloaded_mods_panel(&self, cx: &Context<Self>) -> Div {
        let state = &self.content.downloaded_mods;
        let candidates = &state.candidates;
        let directory = candidates.directory.clone();
        let can_import = self.editable() && !self.content.saving && !self.content.loading;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div().truncate().child(
                            directory.as_ref().map_or_else(
                                || "Downloads".into(),
                                |path| path.display().to_string(),
                            ),
                        ),
                    )
                    .when_some(directory, |row, directory| {
                        row.child(
                            button("open-downloads", "Open Folder", directory.is_dir()).on_click(
                                cx.listener(move |_, _, _, cx| cx.open_with_system(&directory)),
                            ),
                        )
                    }),
            )
            .when_some(state.error.clone(), |panel, error| {
                panel.child(muted(error))
            })
            .when(
                state.error.is_none() && candidates.items.is_empty(),
                |panel| {
                    panel.child(muted(if candidates.directory.is_none() {
                        "Choose a Downloads folder in General settings."
                    } else {
                        "No new mod files found."
                    }))
                },
            )
            .when(candidates.limited, |panel| {
                panel.child(muted(
                    "Only part of this folder is shown. Choose Add Local for other files.",
                ))
            })
            .child(
                div()
                    .id("download-candidates")
                    .overflow_y_scroll()
                    .min_h_0()
                    .children(candidates.items.iter().enumerate().map(|(index, item)| {
                        let item = item.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .child(div().flex_1().min_w_0().truncate().child(item.path.clone()))
                            .child(
                                button(("import-download", index), "Import…", can_import)
                                    .aria_label(format!("Import {}", item.path))
                                    .on_click(cx.listener(move |editor, _, window, cx| {
                                        editor.confirm_download_import(&item, window, cx);
                                    })),
                            )
                    })),
            )
    }

    fn confirm_download_import(
        &self,
        candidate: &Candidate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let candidates = &self.content.downloaded_mods.candidates;
        let response = window.prompt(
            PromptLevel::Warning,
            &format!("Import {}?", candidate.path),
            Some(if candidates.move_original {
                "Only import mods you trust. Sheep Launcher will remove the original from Downloads after installing it."
            } else {
                "Only import mods you trust. Sheep Launcher will keep the original in Downloads."
            }),
            &["Cancel", "Import"],
            cx,
        );
        let patch = json!({
            "action":"importDownload",
            "downloadDirectory":candidates.directory,
            "downloadPath":candidate.path,
            "revision":candidate.revision,
            "move":candidates.move_original,
        });
        cx.spawn(async move |view, cx| {
            if response.await == Ok(1) {
                let _ = view.update(cx, |editor, cx| {
                    if editor.page == Page::Files(Mods) {
                        editor.change_files(patch, cx);
                    }
                });
            }
        })
        .detach();
    }
}
