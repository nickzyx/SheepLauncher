use super::*;

#[derive(Deserialize)]
struct MissingDependency {
    name: String,
    filename: String,
    version: String,
}

#[derive(Deserialize)]
struct Report {
    checked: usize,
    unchecked: Vec<String>,
    missing: Vec<MissingDependency>,
}

pub(super) struct DependencyVerification {
    ids: Vec<String>,
    active: bool,
    report: Option<Result<Report, String>>,
}

impl Editor {
    pub(super) fn begin_dependency_verification(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.content;
        if c.section != Mods
            || c.loading
            || c.saving
            || !self.available
            || c.listing.items.is_empty()
        {
            return;
        }
        c.verification_generation += 1;
        c.dependency_verification = Some(DependencyVerification {
            ids: c.selection().map(|item| item.id.clone()).collect(),
            active: false,
            report: None,
        });
        cx.notify();
    }

    fn verify_mod_dependencies(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let c = &mut self.content;
        let Some(verification) = &mut c.dependency_verification else {
            return;
        };
        if verification.active || !self.available {
            return;
        }
        let generation = c.verification_generation;
        let params = json!({
            "instanceId": self.instance.id,
            "section": "mods",
            "verifyDependencies": verification.ids,
        });
        verification.active = true;
        verification.report = None;
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("instances.downloads", params)
                .await
                .and_then(|value| {
                    serde_json::from_value::<Report>(value).map_err(|error| error.to_string())
                });
            let _ = view.update(cx, |editor, cx| {
                if editor.content.verification_generation == generation
                    && let Some(verification) = &mut editor.content.dependency_verification
                {
                    verification.active = false;
                    verification.report = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn dependency_verification_panel(
        &self,
        verification: &DependencyVerification,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let scope = match verification.ids.len() {
            0 => "All installed mods".into(),
            1 => "1 selected mod".into(),
            count => format!("{count} selected mods"),
        };
        let status = match &verification.report {
            None if verification.active => Some(("Checking required dependencies…".into(), false)),
            None => None,
            Some(Err(error)) => Some((error.clone(), true)),
            Some(Ok(report)) if report.checked == 0 => {
                Some(("Modrinth could not verify any of these mods.".into(), true))
            }
            Some(Ok(report)) if report.missing.is_empty() => Some((
                "All required dependencies for the checked mods are installed.".into(),
                false,
            )),
            Some(Ok(report)) if report.missing.len() == 1 => {
                Some(("1 missing required dependency.".into(), false))
            }
            Some(Ok(report)) => Some((
                format!("{} missing required dependencies.", report.missing.len()),
                false,
            )),
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(self.resource_button(
                "mod-verify-dependencies-check".into(),
                "Check on Modrinth".into(),
                !verification.active && self.available,
                cx,
                |editor, _, cx| editor.verify_mod_dependencies(cx),
            ))
            .child(self.resource_button(
                "mod-verify-dependencies-close".into(),
                if !verification.active && verification.report.is_none() {
                    "Cancel".into()
                } else {
                    "Close".into()
                },
                true,
                cx,
                |editor, _, cx| {
                    editor.content.dependency_verification = None;
                    cx.notify();
                },
            ));
        div()
            .id("mod-verify-dependencies")
            .accessibility_id("mod-verify-dependencies")
            .role(Role::Group)
            .aria_label("Verify mod dependencies")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Verify Dependencies"),
            )
            .child(muted(format!(
                "{scope} · Sheep sends file hashes to Modrinth to identify mods, then checks dependencies by project and version ID."
            )))
            .child(actions)
            .when_some(status, |panel, (status, error)| {
                panel.child(
                    muted(status.clone())
                        .id("mod-verify-dependencies-status")
                        .accessibility_id("mod-verify-dependencies-status")
                        .role(if error { Role::Alert } else { Role::Status })
                        .aria_label(status)
                        .when(error, |label| label.text_color(color("window.danger"))),
                )
            })
            .when_some(
                verification
                    .report
                    .as_ref()
                    .and_then(|result| result.as_ref().ok()),
                |panel, report| {
                    let text = format!(
                        "{} checked · {} unverified",
                        report.checked,
                        report.unchecked.len()
                    );
                    panel
                        .child(
                            muted(text.clone())
                                .id("mod-verify-dependencies-summary")
                                .accessibility_id("mod-verify-dependencies-summary")
                                .role(Role::Label)
                                .aria_label(text),
                        )
                        .child(
                            div()
                                .id("mod-verify-dependencies-results")
                                .accessibility_id("mod-verify-dependencies-results")
                                .role(Role::Group)
                                .aria_label("Dependency check results")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(report.missing.iter().enumerate().map(
                                    |(index, entry)| {
                                        let name = if entry.name.is_empty() {
                                            &entry.filename
                                        } else {
                                            &entry.name
                                        };
                                        let label = format!("Missing · {name} · {}", entry.version);
                                        let id = format!("mod-verify-dependencies-missing/{index}");
                                        muted(label.clone())
                                            .id(id.clone())
                                            .accessibility_id(id)
                                            .role(Role::Label)
                                            .aria_label(label)
                                    },
                                ))
                                .children(report.unchecked.iter().enumerate().map(
                                    |(index, name)| {
                                        let label = format!("Unverified · {name}");
                                        let id =
                                            format!("mod-verify-dependencies-unchecked/{index}");
                                        muted(label.clone())
                                            .id(id.clone())
                                            .accessibility_id(id)
                                            .role(Role::Label)
                                            .aria_label(label)
                                    },
                                )),
                        )
                },
            )
    }
}
