use gpui::{Context, Div, Window, div, prelude::*};

use crate::macos;

use super::{Field, Group, PageSpec, Preferences, color, editor};

pub(super) static JAVA_PAGE: PageSpec = PageSpec {
    label: "Java",
    icon: "java",
    sections: &[Group {
        label: "Java Runtime",
        fields: &[Field::Custom("sheep-java")],
    }],
};

impl Preferences {
    pub(super) fn sheep_java_control(&self, cx: &Context<Self>) -> Div {
        let active = self.java_runtimes.as_ref().map_or_else(
            || {
                if self.java_busy {
                    "Loading…"
                } else {
                    "Unavailable"
                }
            },
            |runtimes| {
                if runtimes.selected.is_empty() {
                    "Automatic"
                } else {
                    &runtimes.selected
                }
            },
        );
        let available = self.sheep.is_some() && !self.java_busy;
        let enabled = available && self.java_runtimes.is_some();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .py_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Java executable"),
            )
            .child(
                div()
                    .text_color(color("controls.secondary"))
                    .child(active.to_owned()),
            )
            .when_some(std::env::var_os("SHEEP_JAVA_PATH"), |panel, path| {
                panel.child(div().text_color(color("controls.secondary")).child(format!(
                    "SHEEP_JAVA_PATH override · {}",
                    path.to_string_lossy()
                )))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        editor::button("sheep-java-choice", "Choose…", enabled).on_click(
                            cx.listener(|this, _, window, cx| this.choose_sheep_java(window, cx)),
                        ),
                    )
                    .child(
                        editor::button("sheep-java-browse", "Browse…", available)
                            .on_click(cx.listener(|this, _, _, cx| this.browse_sheep_java(cx))),
                    )
                    .child(
                        editor::button("sheep-java-reload", "Refresh", available)
                            .on_click(cx.listener(|this, _, _, cx| this.load_sheep_java(cx))),
                    ),
            )
    }

    pub(super) fn load_sheep_java(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.java_busy {
            return;
        }
        self.java_busy = true;
        self.notice = Some("Looking for Java runtimes…".into());
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend.java().await;
            let _ = view.update(cx, |view, cx| {
                if !view
                    .sheep
                    .as_ref()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                view.java_busy = false;
                view.notice = match result {
                    Ok(runtimes) => {
                        view.java_runtimes = Some(runtimes);
                        None
                    }
                    Err(error) => Some(error),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_sheep_java(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(runtimes) = self.java_runtimes.as_ref() else {
            return;
        };
        if self.java_busy {
            return;
        }
        let mut paths = vec![String::new()];
        paths.extend(
            runtimes
                .paths
                .iter()
                .filter(|path| !path.is_empty())
                .cloned(),
        );
        if !paths.contains(&runtimes.selected) {
            paths.push(runtimes.selected.clone());
        }
        let choices = paths
            .iter()
            .map(|path| {
                (
                    if path.is_empty() {
                        "Automatic"
                    } else {
                        path.as_str()
                    },
                    true,
                )
            })
            .collect::<Vec<_>>();
        let checked = paths.iter().position(|path| path == &runtimes.selected);
        let Some(choice) =
            macos::show_checked_context_menu(window, window.mouse_position(), &choices, checked)
        else {
            return;
        };
        cx.spawn(async move |view, cx| {
            if let Ok(index) = choice.recv().await
                && let Some(path) = paths.get(index)
            {
                let _ = view.update(cx, |view, cx| view.select_sheep_java(path.clone(), cx));
            }
        })
        .detach();
    }

    fn browse_sheep_java(&mut self, cx: &mut Context<Self>) {
        if self.java_busy {
            return;
        }
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose the Java executable".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt.await;
            let _ = view.update(cx, |view, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        if let Some(path) = path.to_str() {
                            view.select_sheep_java(path.to_owned(), cx);
                        } else {
                            view.notice = Some("The Java path must be valid UTF-8.".into());
                            cx.notify();
                        }
                    }
                }
                Ok(Err(error)) => {
                    view.notice = Some(error.to_string());
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    fn select_sheep_java(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(backend) = self.sheep.clone() else {
            return;
        };
        if self.java_busy {
            return;
        }
        self.java_busy = true;
        self.notice = Some("Saving Java preference…".into());
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = backend
                .request("java.select", serde_json::json!({ "path": path }))
                .await;
            let _ = view.update(cx, |view, cx| {
                if !view
                    .sheep
                    .as_ref()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                view.java_busy = false;
                match result {
                    Ok(_) => {
                        view.load_sheep_java(cx);
                    }
                    Err(error) => view.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
