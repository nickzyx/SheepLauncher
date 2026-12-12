mod preview;
mod skins;
mod stage;
mod wardrobe;

use gpui::{
    Bounds, Context, FocusHandle, Render, TitlebarOptions, Window, WindowBounds, WindowOptions,
    div, point, prelude::*, px, size,
};

use super::{Workspace, theme};
use crate::{CloseAuxiliaryWindow, macos};

impl Workspace {
    pub(super) fn open_accounts(&mut self, cx: &mut Context<Self>) {
        if self.opening_accounts {
            return;
        }
        if let Some(handle) = self.accounts_window
            && handle
                .update(cx, |_, window, cx| {
                    cx.activate(true);
                    window.activate_window();
                })
                .is_ok()
        {
            return;
        }
        self.opening_accounts = true;
        let bounds = Bounds::centered(None, size(px(1060.), px(665.)), cx);
        let pending = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Minecraft Accounts".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(20.), px(19.))),
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(764.), px(552.))),
                is_minimizable: false,
                app_owns_titlebar_drag: true,
                ..Default::default()
            },
            |window, app| {
                macos::configure_settings_window(window);
                app.new(|cx| AccountsWindow::new(window, cx))
            },
        );
        cx.spawn(async move |workspace, cx| {
            let result = pending.await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.opening_accounts = false;
                match result {
                    Ok(handle) => workspace.accounts_window = Some(handle),
                    Err(error) => workspace.report_error(error.to_string(), cx),
                }
            });
        })
        .detach();
    }
}

pub(super) struct AccountsWindow {
    background: Option<gpui::WindowBackgroundAppearance>,
    focus: FocusHandle,
    wardrobe: wardrobe::Wardrobe,
}

impl AccountsWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.activate(true);
        window.activate_window();
        cx.on_release(|this, cx| this.wardrobe.release(cx)).detach();
        Self {
            background: None,
            focus,
            wardrobe: wardrobe::Wardrobe::new(),
        }
    }
}

impl Render for AccountsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context("AuxiliaryWindow")
            .bg(theme::color("window.settingsBackground"))
            .text_color(theme::color("controls.text"))
            .text_size(px(13.))
            .when_some(theme::font_family(), |root, font| root.font_family(font))
            .on_action(cx.listener(|_, _: &super::CloseTab, w, _| w.remove_window()))
            .on_action(cx.listener(|_, _: &CloseAuxiliaryWindow, w, _| w.remove_window()))
            .child(self.demo_appearance(window, cx))
    }
}
