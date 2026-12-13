use super::*;
use crate::backend::{JavaInstallation, JavaInstallations};

#[derive(Default)]
pub(super) struct JavaDetection {
    request: Option<Task<()>>,
    results: Option<Result<Vec<JavaInstallation>, String>>,
    selected_32_bit: Option<String>,
}

impl JavaDetection {
    pub(super) fn active(&self) -> bool {
        self.request.is_some() || self.results.is_some()
    }

    fn close(&mut self) {
        self.request = None;
        self.results = None;
    }
}

impl Editor {
    fn detect_java(&mut self, cx: &mut Context<Self>) {
        if self.settings_locked()
            || !self.settings.enabled("OverrideJavaLocation")
            || self.settings.java_detection.active()
            || self.settings.java_download.active()
        {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.settings.java_detection.request = Some(cx.spawn(async move |view, cx| {
            let result = backend.request("settings.java.detect", json!({})).await;
            let _ = view.update(cx, |editor, cx| {
                let detection = &mut editor.settings.java_detection;
                detection.request = None;
                if editor
                    .backend
                    .as_ref()
                    .is_some_and(|b| Arc::ptr_eq(b, &backend))
                {
                    detection.results = Some(result.and_then(|value| {
                        serde_json::from_value::<JavaInstallations>(value)
                            .map(|result| result.installations)
                            .map_err(|error| error.to_string())
                    }));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn choose_detected_java(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.settings_locked() || !self.settings.enabled("OverrideJavaLocation") {
            return;
        }
        let Some(Ok(choices)) = self.settings.java_detection.results.as_ref() else {
            return;
        };
        let Some(installation) = choices.get(index) else {
            return;
        };
        let Some(field) = self.settings.inputs.get("JavaPath") else {
            return;
        };
        let path = installation.path.clone();
        self.settings.java_detection.selected_32_bit =
            (!installation.is_64_bit).then(|| path.clone());
        self.settings.java_detection.close();
        self.settings.notice = None;
        field.update(cx, |input, cx| input.set_value(path, cx));
        cx.notify();
    }

    pub(super) fn java_action(
        id: impl Into<SharedString>,
        label: &str,
        enabled: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + Clone + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let control = button(id.clone(), label.to_owned(), enabled).accessibility_id(id);
        if !enabled {
            return crate::workspace::view::disabled_control(control);
        }
        let click = action.clone();
        let editor = cx.weak_entity();
        control
            .on_click(cx.listener(move |editor, _, _, cx| click(editor, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                let _ = editor.update(cx, |editor, cx| action(editor, cx));
            })
    }

    pub(super) fn detect_java_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        Self::java_action(
            "instance-java-detect",
            "Detect",
            !self.settings_locked()
                && !self.settings.java_detection.active()
                && !self.settings.java_download.active(),
            Self::detect_java,
            cx,
        )
    }

    pub(super) fn java_detection_panel(&self, cx: &Context<Self>) -> Div {
        let detection = &self.settings.java_detection;
        let current = self.settings.inputs["JavaPath"].read(cx).value();
        let maximum = if self.settings.enabled("OverrideMemory") {
            self.settings.inputs["MaxMemAlloc"]
                .read(cx)
                .value()
                .trim()
                .parse::<u64>()
                .ok()
        } else {
            self.settings.data.defaults["MaxMemAlloc"].as_u64()
        };
        let warn = detection.selected_32_bit.as_deref() == Some(current)
            && maximum.is_some_and(|memory| memory > 2048);
        div()
            .when(detection.active(), |d| {
                d.child(
                    div()
                        .id("instance-java-detection")
                        .accessibility_id("instance-java-detection")
                        .role(Role::Group)
                        .aria_label(translate("Detected Java installations"))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .when(detection.request.is_some(), |d| {
                            d.child(detection_notice(
                                "instance-java-detect-loading",
                                translate("Detecting Java installations…"),
                                false,
                            ))
                        })
                        .when_some(detection.results.as_ref(), |d, result| match result {
                            Err(message) => d.child(detection_notice(
                                "instance-java-detect-error",
                                message.clone().into(),
                                true,
                            )),
                            Ok(choices) if choices.is_empty() => d.child(detection_notice(
                                "instance-java-detect-empty",
                                translate("No Java installations were detected."),
                                false,
                            )),
                            Ok(choices) => d.children(choices.iter().enumerate().map(|(index, java)| {
                                let name = format!("Java {} · {}", java.version, java.architecture);
                                let details = format!("{name} · {}", java.path);
                                let selected = java.path == current;
                                let details = if selected {
                                    format!("{details}, {}", translate("selected"))
                                } else {
                                    details
                                };
                                setting_row()
                                    .child(div().min_w_0().flex_1().child(name).child(muted(java.path.clone())))
                                    .child(Self::java_action(
                                        format!("instance-java-detected/{index}"),
                                        if selected { "Selected" } else { "Select" },
                                        !self.settings_locked(),
                                        move |editor, cx| editor.choose_detected_java(index, cx),
                                        cx,
                                    ).aria_label(details).aria_selected(selected))
                            })),
                        })
                        .child(Self::java_action(
                            "instance-java-detect-cancel",
                            "Cancel",
                            true,
                            |editor, cx| {
                                editor.settings.java_detection.close();
                                cx.notify();
                            },
                            cx,
                        )),
                )
            })
            .when(warn, |d| {
                d.child(detection_notice(
                    "instance-java-32-bit-warning",
                    translate("The selected 32-bit Java installation supports at most 2048 MiB of memory."),
                    false,
                ).text_color(color("window.warning")))
            })
    }
}

fn detection_notice(id: &'static str, label: SharedString, error: bool) -> Stateful<Div> {
    muted(label.clone())
        .id(id)
        .accessibility_id(id)
        .role(if error { Role::Alert } else { Role::Status })
        .aria_label(label)
        .a11y_synthetic_children(move |tree| {
            tree.parent_node().set_live(if error {
                accesskit::Live::Assertive
            } else {
                accesskit::Live::Polite
            })
        })
        .when(error, |notice| notice.text_color(color("window.danger")))
}
