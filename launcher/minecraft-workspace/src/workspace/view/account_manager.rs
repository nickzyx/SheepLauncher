use super::*;
use crate::{macos, workspace::preferences::translate};
use gpui::img;

impl Workspace {
    pub(super) fn account_manager_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let active = self.active_account();
        let accounts = translate("Minecraft Accounts");
        let label = active.map_or_else(
            || accounts.clone(),
            |profile| format!("{accounts} · {}", profile.display_name()).into(),
        );
        let face = active.and_then(|profile| profile.face());
        let description = if face.is_some() {
            translate("Profile avatar")
        } else {
            translate("Default account icon")
        };
        let avatar = face.map_or_else(
            || icon("noaccount"),
            |face| div().overflow_hidden().child(img(face).size_full()),
        );
        let anchor = Rc::new(Cell::new(Point::default()));
        let button = icon_button(
            "account-manager",
            label,
            avatar.size(px(16.)).rounded(px(3.)).flex_none(),
            IconLocation::TabBar,
            cx,
        )
        .aria_description(description);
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
            .filter(|a| a.owns_minecraft || a.offline)
            .collect::<Vec<_>>();
        let ids = profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let ask = translate("Ask Each Time");
        let demo = translate("Minecraft Demo");
        let manage = translate("Manage Accounts");
        let backend = self.sheep_backend().cloned();
        let can_select = backend.is_some() && self.sheep.account_error.is_none();
        let names = profiles
            .iter()
            .map(|p| p.display_name())
            .collect::<Vec<_>>();
        let mut items = profiles
            .iter()
            .zip(&names)
            .map(|(p, name)| {
                (
                    name.as_str(),
                    can_select && (!p.offline || p.launch_eligible),
                )
            })
            .collect::<Vec<_>>();
        let ask_index = items.len();
        items.push((ask.as_ref(), can_select));
        let demo_index = items.len();
        items.push((demo.as_ref(), can_select));
        items.push(("", false));
        let manage_index = items.len();
        items.push((manage.as_ref(), true));
        let checked = if !can_select {
            None
        } else if let Some(account) = self.active_account() {
            ids.iter().position(|id| id == &account.id)
        } else if self.sheep.demo_selected {
            Some(demo_index)
        } else {
            Some(ask_index)
        };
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
            let Some(backend) = backend.filter(|_| can_select) else {
                return;
            };
            let (id, demo) = if index == ask_index || index == demo_index {
                ("", index == demo_index)
            } else if let Some(id) = ids.get(index) {
                (id.as_str(), false)
            } else {
                return;
            };
            let result = backend
                .accounts(
                    "accounts.select",
                    serde_json::json!({"accountId": id, "demo": demo}),
                )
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
