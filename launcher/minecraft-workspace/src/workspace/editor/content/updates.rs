use gpui::{Context, Div, Role, Toggled, div, prelude::*, px};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Editor, Page, button, muted, primary};
use crate::workspace::editor::downloads::{Dependency, InstallPlan, PlannedFile, download_control};

const CHANNELS: [(&str, &str); 4] = [
    ("configured", "Use Settings"),
    ("release", "Release Only"),
    ("beta", "Release and Beta"),
    ("alpha", "Release, Beta and Alpha"),
];

#[derive(Default)]
pub(super) enum Updates {
    #[default]
    Closed,
    Options {
        files: Vec<Candidate>,
        channel: usize,
    },
    Checking,
    Problems(Review),
    Review(Review),
    Applying,
    Finished {
        message: String,
        failures: Vec<FileFailure>,
        retry: bool,
    },
}

pub(super) struct Candidate {
    name: String,
    id: String,
    enabled: bool,
}

#[derive(Default)]
pub(super) struct Review {
    rows: Vec<Replacement>,
    failures: Vec<FileFailure>,
    locked: usize,
}

pub(super) struct FileFailure {
    file: String,
    message: String,
}

struct Replacement {
    file: String,
    update: Update,
    request: Value,
    plan: Value,
    details: InstallPlan,
    enabled: bool,
    checked: bool,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Outcome {
    Current,
    Locked,
    Available(Box<Update>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Update {
    project_id: String,
    version_id: String,
    name: String,
    current_version: String,
    new_version: String,
    release_type: String,
    changelog: String,
    source: Value,
}

impl Editor {
    pub(super) fn open_update_options(&mut self, cx: &mut Context<Self>) {
        if !self.editable()
            || self.content.saving
            || self.content.loading
            || !matches!(self.content.updates, Updates::Closed)
        {
            return;
        }
        let content = &mut self.content;
        let files: Vec<_> = if content.selected.is_empty() {
            content.listing.items.iter().collect()
        } else {
            content.selection().collect()
        };
        let files = files
            .into_iter()
            .filter(|item| item.can_toggle)
            .map(|item| Candidate {
                id: item.id.clone(),
                name: item.name.clone(),
                enabled: item.enabled,
            })
            .collect::<Vec<_>>();
        if !files.is_empty() {
            content.updates = Updates::Options { files, channel: 0 };
            cx.notify();
        }
    }

    fn start_update_check(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if !matches!(self.content.updates, Updates::Options { .. }) {
            return;
        }
        let Updates::Options { files, channel } = std::mem::take(&mut self.content.updates) else {
            return;
        };
        let mut request = self.content.params(&self.instance.id);
        if let Some((_, _, identity)) = &self.content.world {
            request["worldIdentity"] = json!(identity);
        }
        request["provider"] = json!("modrinth");
        request["updateChannel"] = json!(CHANNELS[channel].0);
        self.content.generation = self.content.generation.wrapping_add(1);
        let ticket = self.content.generation;
        self.content.updates = Updates::Checking;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let mut review = Review::default();
            for file in files {
                let active = view
                    .update(cx, |editor, _| editor.checking_updates(ticket))
                    .unwrap_or(false);
                if !active {
                    return;
                }
                let file_name = if file.name == file.id {
                    file.name.clone()
                } else {
                    format!("{} · {}", file.name, file.id)
                };
                let mut check = request.clone();
                check["fileId"] = json!(file.id);
                check["updateCheck"] = json!(true);
                let result = backend
                    .request("instances.downloads", check)
                    .await
                    .and_then(|value| {
                        serde_json::from_value::<Outcome>(value).map_err(|error| error.to_string())
                    });
                match result {
                    Ok(Outcome::Current) => {}
                    Ok(Outcome::Locked) => review.locked += 1,
                    Ok(Outcome::Available(update)) => {
                        let mut request = request.clone();
                        request["source"] = update.source.clone();
                        request["projectId"] = json!(update.project_id);
                        request["versionId"] = json!(update.version_id);
                        match backend
                            .request("instances.downloads", request.clone())
                            .await
                            .and_then(|plan| {
                                serde_json::from_value::<InstallPlan>(plan.clone())
                                    .map(|details| (plan, details))
                                    .map_err(|error| error.to_string())
                            }) {
                            Ok((plan, details)) => review.rows.push(Replacement {
                                file: file_name,
                                update: *update,
                                request,
                                plan,
                                details,
                                enabled: file.enabled,
                                checked: file.enabled,
                            }),
                            Err(message) => review.failures.push(FileFailure {
                                file: file_name,
                                message,
                            }),
                        }
                    }
                    Err(message) => review.failures.push(FileFailure {
                        file: file_name,
                        message,
                    }),
                }
            }
            let _ = view.update(cx, |editor, cx| {
                if !editor.checking_updates(ticket) {
                    return;
                }
                editor.content.updates = if review.failures.is_empty() {
                    review.ready()
                } else {
                    Updates::Problems(review)
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn checking_updates(&self, ticket: u64) -> bool {
        self.page == Page::Files(self.content.section)
            && self.content.generation == ticket
            && matches!(self.content.updates, Updates::Checking)
    }

    fn continue_update_check(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.content.updates, Updates::Problems(_)) {
            return;
        }
        if let Updates::Problems(review) = std::mem::take(&mut self.content.updates) {
            self.content.updates = review.ready();
            cx.notify();
        }
    }

    fn apply_resource_updates(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.content.applying_updates {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if !matches!(&self.content.updates, Updates::Review(review) if review.rows.iter().any(|row| row.checked))
        {
            return;
        }
        let Updates::Review(review) = std::mem::take(&mut self.content.updates) else {
            return;
        };
        let section = self.content.section;
        self.content.updates = Updates::Applying;
        self.content.applying_updates = true;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let mut count = 0;
            let mut failures = review.failures;
            let mut retry = false;
            for mut row in review.rows.into_iter().filter(|row| row.checked) {
                row.request["action"] = json!("replace");
                row.request["confirmedPlan"] = row.plan;
                match backend
                    .request("instances.downloads.update", row.request)
                    .await
                {
                    Ok(result) => {
                        count += 1;
                        if result["metadataWarning"] == true {
                            failures.push(FileFailure {
                                file: row.file,
                                message:
                                    "Updated the file, but could not save its update metadata."
                                        .into(),
                            });
                        }
                    }
                    Err(message) => {
                        retry = true;
                        failures.push(FileFailure {
                            file: row.file,
                            message,
                        });
                    }
                }
            }
            let _ = view.update(cx, |editor, cx| {
                editor.content.applying_updates = false;
                editor.load_content(section, false, cx);
                editor.content.updates = Updates::Finished {
                    message: match count {
                        0 => "No resources were updated.".into(),
                        1 => "Updated 1 resource.".into(),
                        count => format!("Updated {count} resources."),
                    },
                    failures,
                    retry,
                };
                if count > 0 {
                    editor.rediscover(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close_updates(&mut self, cx: &mut Context<Self>) {
        if self.applying_resource_updates() {
            return;
        }
        self.content.updates = Updates::Closed;
        cx.notify();
    }

    pub(super) fn updates_panel(&self, cx: &Context<Self>) -> Option<Div> {
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .min_h_0()
            .id("resource-update-panel")
            .accessibility_id("resource-update-panel")
            .role(Role::Group)
            .aria_label("Resource updates");
        let editable = self.editable();
        let panel = match &self.content.updates {
            Updates::Closed => return None,
            Updates::Options { files, channel } => {
                panel
                    .child(status(format!(
                        "Check {} for updates",
                        count_label(files.len(), "installed resource", "installed resources")
                    )))
                    .child(muted(
                        "Modrinth identifies these files using SHA-512 hashes.",
                    ))
                    .child(
                        div().id("resource-update-channels")
                            .accessibility_id("resource-update-channels")
                            .role(Role::Group)
                            .aria_label("Update channels")
                            .flex().flex_wrap().gap_2().children(
                            CHANNELS
                                .into_iter()
                                .enumerate()
                                .map(|(index, (key, label))| {
                                    let id = format!("resource-update-channel-{key}");
                                    let checked = *channel == index;
                                    download_control(
                                        button(id.clone(), label, editable)
                                            .role(Role::RadioButton)
                                            .aria_label(label)
                                            .aria_toggled(toggled(checked))
                                            .when(checked, |element| {
                                                element.bg(super::color("window.selection"))
                                            }),
                                        id,
                                        editable,
                                        cx,
                                        move |editor, _, cx| {
                                            if let Updates::Options { channel, .. } =
                                                &mut editor.content.updates
                                            {
                                                *channel = index;
                                                cx.notify();
                                            }
                                        },
                                    )
                                }),
                        ),
                    )
                    .child(div().flex().gap_2().child(cancel("Cancel", cx)).child(
                        download_control(
                            primary(
                                "resource-update-provider-modrinth",
                                "Check on Modrinth",
                                editable,
                            ),
                            "resource-update-provider-modrinth",
                            editable,
                            cx,
                            |editor, _, cx| editor.start_update_check(cx),
                        ),
                    ))
            }
            Updates::Checking => panel
                .child(status("Checking for updates…"))
                .child(cancel("Cancel", cx)),
            Updates::Problems(review) => {
                panel
                    .child(status("Some resources could not be checked."))
                    .child(failure_list(&review.failures))
                    .child(div().flex().gap_2().child(cancel("Cancel", cx)).child(
                        download_control(
                            primary(
                                "resource-update-continue",
                                "Continue Without These Files",
                                true,
                            ),
                            "resource-update-continue",
                            true,
                            cx,
                            |editor, _, cx| editor.continue_update_check(cx),
                        ),
                    ))
            }
            Updates::Review(review) => {
                let selected = review.rows.iter().filter(|row| row.checked).count();
                let apply = editable && selected > 0;
                panel
                    .child(status("Review resource updates"))
                    .child(muted("Replacements keep the current filename and enabled state. Original files are backed up in the instance."))
                    .child(info("resource-update-selection", format!("{selected} of {} selected", review.rows.len())))
                    .when(review.locked > 0, |panel| {
                        panel.child(info("resource-update-locked", skipped_locked(review.locked)))
                    })
                    .child(
                        div().id("resource-update-list")
                            .accessibility_id("resource-update-list")
                            .role(Role::Group)
                            .aria_label("Available updates")
                            .overflow_y_scroll().flex_1().flex().flex_col().gap_3()
                            .children(review.rows.iter().enumerate().map(|(index, row)| replacement_row(index, row, editable, cx))),
                    )
                    .child(
                        div().flex().gap_2().child(cancel("Cancel", cx)).child(download_control(
                            primary("resource-update-apply", "Update Checked Files", apply),
                            "resource-update-apply",
                            apply,
                            cx,
                            |editor, _, cx| editor.apply_resource_updates(cx),
                        )),
                    )
            }
            Updates::Applying => panel
                .child(status("Applying resource updates…"))
                .child(muted("Keep this editor open until the update finishes.")),
            Updates::Finished { message, failures, retry } => panel
                .child(status(message.clone()))
                .when(!failures.is_empty(), |panel| {
                    panel.child(failure_list(failures))
                })
                .when(*retry, |panel| {
                    panel.child(info("resource-update-retry", "Check for updates again before retrying failed files. Update plans may have changed."))
                })
                .child(cancel("Done", cx)),
        };
        Some(div().flex().flex_col().min_h_0().flex_1().child(panel))
    }
}

impl Review {
    fn ready(self) -> Updates {
        if self.rows.is_empty() {
            let message = if !self.failures.is_empty() {
                "No updates found for the resources that could be checked.".into()
            } else if self.locked > 0 {
                format!("No updates found. {}", skipped_locked(self.locked))
            } else {
                "The checked resources are up to date.".into()
            };
            Updates::Finished {
                message,
                failures: self.failures,
                retry: false,
            }
        } else {
            Updates::Review(self)
        }
    }
}

fn toggled(selected: bool) -> Toggled {
    if selected {
        Toggled::True
    } else {
        Toggled::False
    }
}

fn status(label: impl Into<gpui::SharedString>) -> impl IntoElement {
    let label = label.into();
    div()
        .id("resource-update-status")
        .accessibility_id("resource-update-status")
        .role(Role::Status)
        .aria_label(label.clone())
        .text_lg()
        .child(label)
}

fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn skipped_locked(count: usize) -> String {
    format!(
        "Skipped {}.",
        count_label(count, "locked resource", "locked resources")
    )
}

fn info(
    id: impl Into<gpui::SharedString>,
    label: impl Into<gpui::SharedString>,
) -> impl IntoElement {
    let id = id.into();
    let label = label.into();
    muted(label.clone())
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::Label)
        .aria_label(label)
}

fn replacement_row(index: usize, row: &Replacement, editable: bool, cx: &Context<Editor>) -> Div {
    let id = format!("resource-update-row-{index}");
    let update = &row.update;
    let channel = match update.release_type.as_str() {
        "release" => "Release",
        "beta" => "Beta",
        "alpha" => "Alpha",
        other => other,
    };
    let label = format!(
        "{} · {} → {} · {channel} · Modrinth",
        update.name, update.current_version, update.new_version
    );
    let accessible_label = format!(
        "Update {}, from {} to {}, {channel}, Modrinth",
        row.file, update.current_version, update.new_version
    );
    let state = if row.enabled { "Enabled" } else { "Disabled" };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(download_control(
            button(id.clone(), label, editable)
                .role(Role::CheckBox)
                .aria_label(accessible_label)
                .aria_toggled(toggled(row.checked))
                .when(row.checked, |element| {
                    element.bg(super::color("window.selection"))
                }),
            id,
            editable,
            cx,
            move |editor, _, cx| {
                if let Updates::Review(review) = &mut editor.content.updates
                    && let Some(row) = review.rows.get_mut(index)
                {
                    row.checked = !row.checked;
                    cx.notify();
                }
            },
        ))
        .child(info(
            format!("resource-update-file-{index}"),
            format!("{} · {state}", row.file),
        ))
        .children(dependency_files(
            index,
            "required",
            "Required files to install",
            &row.details.dependencies,
        ))
        .children(dependency_files(
            index,
            "installed",
            "Required files already installed",
            &row.details.satisfied_dependencies,
        ))
        .when(row.details.manual_count > 0, |row_view| {
            let count = count_label(
                row.details.manual_count,
                "required dependency",
                "required dependencies",
            );
            let verb = if row.details.manual_count == 1 {
                "needs"
            } else {
                "need"
            };
            row_view
                .child(info(
                    format!("resource-update-manual-warning-{index}"),
                    format!("{count} {verb} manual installation or verification before launching."),
                ))
                .children(manual_references(index, &row.details.manual_dependencies))
                .when(
                    row.details.manual_count > row.details.manual_dependencies.len(),
                    |row_view| {
                        let remaining =
                            row.details.manual_count - row.details.manual_dependencies.len();
                        row_view.child(info(
                            format!("resource-update-manual-more-{index}"),
                            format!(
                                "{} omitted from this preview.",
                                count_label(
                                    remaining,
                                    "additional reference",
                                    "additional references"
                                )
                            ),
                        ))
                    },
                )
        })
        .when(!update.changelog.trim().is_empty(), |row_view| {
            row_view.child(info(
                format!("resource-update-changelog-{index}"),
                format!("Changelog\n{}", update.changelog),
            ))
        })
}

fn dependency_files(
    index: usize,
    kind: &str,
    label: &'static str,
    files: &[PlannedFile],
) -> Option<impl IntoElement> {
    if files.is_empty() {
        return None;
    }
    let id = format!("resource-update-{kind}-dependencies-{index}");
    Some(
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .flex_col()
            .child(muted(label))
            .children(files.iter().enumerate().map(|(file_index, file)| {
                info(
                    format!("resource-update-{kind}-dependency-{index}-{file_index}"),
                    file.display(),
                )
            })),
    )
}

fn manual_references(
    index: usize,
    references: &[Dependency],
) -> impl Iterator<Item = impl IntoElement> + '_ {
    references
        .iter()
        .enumerate()
        .map(move |(reference_index, dependency)| {
            let reference = match (
                dependency.project_id.as_str(),
                dependency.version_id.as_str(),
            ) {
                ("", "") => "Modrinth reference unavailable".into(),
                (project, "") => format!("Modrinth project {project}"),
                ("", version) => format!("Modrinth version {version}"),
                (project, version) => format!("Modrinth project {project} · Version {version}"),
            };
            info(
                format!("resource-update-manual-reference-{index}-{reference_index}"),
                reference,
            )
        })
}

fn failure_list(failures: &[FileFailure]) -> impl IntoElement {
    div()
        .id("resource-update-failures")
        .accessibility_id("resource-update-failures")
        .role(Role::Group)
        .aria_label("Update failures")
        .overflow_y_scroll()
        .max_h(px(360.))
        .flex()
        .flex_col()
        .gap_2()
        .children(failures.iter().enumerate().map(|(index, failure)| {
            let id = format!("resource-update-failure-{index}");
            let label = format!("{} · {}", failure.file, failure.message);
            div()
                .id(id.clone())
                .accessibility_id(id)
                .role(Role::Alert)
                .aria_label(label)
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(failure.file.clone()),
                )
                .child(muted(failure.message.clone()))
        }))
}

fn cancel(label: &'static str, cx: &Context<Editor>) -> impl IntoElement {
    download_control(
        button("resource-update-close", label, true),
        "resource-update-close",
        true,
        cx,
        |editor, _, cx| editor.close_updates(cx),
    )
}
