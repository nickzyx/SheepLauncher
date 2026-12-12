use super::*;
use crate::{macos, workspace::preferences::translate};
use gpui::img;

impl Workspace {
    pub(super) fn account_manager_button(
        &self,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_account();
        let label = active.map_or_else(
            || translate("Accounts"),
            |profile| profile.name.clone().into(),
        );
        let avatar = active.and_then(|profile| profile.face()).map_or_else(
            || icon("noaccount"),
            |face| div().overflow_hidden().child(img(face).size_full()),
        );
        let anchor = Rc::new(Cell::new(Point::default()));
        let button = div()
            .id("account-manager")
            .role(Role::Button)
            .accessibility_id("account-manager")
            .aria_label(label.clone())
            .aria_description(translate("Minecraft Accounts"))
            .cursor_pointer()
            .flex()
            .flex_none()
            .h(TAB_BAR_BUTTON_SIZE)
            .max_w(px(142.))
            .items_center()
            .gap(px(6.))
            .px(px(7.))
            .rounded(px(6.))
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.control"))
            .text_size(px(12.))
            .text_color(color("window.text"))
            .font_weight(FontWeight::MEDIUM)
            .hover(|button| button.bg(color("window.hover")))
            .active(|button| button.bg(color("window.selection")))
            .focus_visible(|button| button.border_color(color("window.accent")))
            .child(avatar.size(px(16.)).rounded(px(2.)).flex_none())
            .when(!compact, |button| {
                button.child(div().min_w_0().truncate().child(label))
            })
            .child(glyph("chevron-down", color("window.mutedText").into()).size(px(8.)));

        div()
            .flex_none()
            .on_children_prepainted({
                let anchor = anchor.clone();
                move |bounds, _, _| anchor.set(point(bounds[0].left(), bounds[0].bottom()))
            })
            .child(workspace_action(
                button,
                move |this, window, cx| this.show_account_menu(anchor.get(), window, cx),
                cx,
            ))
    }

    fn show_account_menu(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        let profiles = self
            .profiles()
            .iter()
            .filter(|a| a.owns_minecraft)
            .collect::<Vec<_>>();
        let selected = self
            .active_account()
            .map(|account| account.id.as_str())
            .unwrap_or("");
        let mut ids = profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let mut items = profiles
            .iter()
            .map(|p| (p.name.as_str(), true))
            .collect::<Vec<_>>();
        let demo = translate("Minecraft Demo");
        let manage = translate("Manage Accounts");
        let backend = self.sheep_backend().cloned();
        ids.push(String::new());
        items.push((demo.as_ref(), backend.is_some()));
        items.push(("", false));
        let manage_index = items.len();
        items.push((manage.as_ref(), true));
        let checked = ids.iter().position(|id| id == selected);
        let Some(selection) = macos::show_checked_context_menu(window, at, &items, checked) else {
            return;
        };
        cx.spawn(async move |workspace, cx| {
            let Ok(index) = selection.recv().await else {
                return;
            };
            if index == manage_index {
                let _ = workspace.update(cx, |this, cx| this.open_accounts(cx));
                return;
            }
            let (Some(id), Some(backend)) = (ids.get(index), backend) else {
                return;
            };
            let result = backend
                .accounts("accounts.select", serde_json::json!({"accountId": id}))
                .await;
            let _ = workspace.update(cx, |this, cx| {
                if !this
                    .sheep_backend()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &backend))
                {
                    return;
                }
                match result {
                    Ok(accounts) => {
                        this.set_accounts(accounts, cx);
                        if let Some(handle) = this.accounts_window {
                            let _ = handle.update(cx, |view, _, cx| view.reload_accounts(cx));
                        }
                    }
                    Err(message) => this.report_error(message, cx),
                }
            });
        })
        .detach();
    }
}
