use super::*;
use crate::workspace::creation::FILTERS;

impl Workspace {
    pub(in crate::workspace) fn creation_body(&self, cx: &Context<Self>) -> Div {
        let Some(Dialog::Add {
            name,
            creation: state,
            group,
            versions,
            loading,
            ..
        }) = &self.dialog
        else {
            return div();
        };
        let ready = !self.busy;
        let top = div()
            .flex()
            .items_center()
            .gap_2()
            .child(field("Name", name.clone()))
            .child(
                control("reset-instance-name", "Reset", ready).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(Dialog::Add { name, .. }) = &this.dialog {
                            name.update(cx, |n, cx| n.set_value(String::new(), cx));
                        }
                    },
                )),
            )
            .child(field(
                "Group",
                self.add_group_control(
                    if state.editing_group {
                        Some("New Group…")
                    } else {
                        group.as_deref()
                    },
                    ready,
                    cx,
                ),
            ));
        let visible = versions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| state.includes(r).then_some(i))
            .collect();
        let panel = form()
            .child(self.add_version_control(visible, *loading, &state.vanilla_scroll, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(FILTERS.iter().enumerate().map(|(i, (id, label))| {
                        toggle(id, label, state.filters[i], ready).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(Dialog::Add {
                                    creation,
                                    versions,
                                    version,
                                    ..
                                }) = &mut this.dialog
                                {
                                    creation.filters[i] = !creation.filters[i];
                                    creation
                                        .vanilla_scroll
                                        .0
                                        .borrow()
                                        .base_handle
                                        .set_offset(Default::default());
                                    creation.correct_version(versions, version);
                                    this.update_creation_name(cx);
                                    cx.notify();
                                }
                            },
                        ))
                    })),
            );
        form()
            .relative()
            .child(top)
            .when(state.editing_group, |form| {
                form.child(field("New group", state.new_group.clone()))
            })
            .child(separator())
            .child(panel)
            .when(!ready, |body| {
                body.child(div().absolute().inset_0().occlude())
            })
    }
}
