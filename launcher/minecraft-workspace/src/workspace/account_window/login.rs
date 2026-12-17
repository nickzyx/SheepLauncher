use super::{AccountsWindow, session::SignInMethod, view::control};
use crate::{
    CloseAuxiliaryWindow,
    icons::inherited_glyph,
    workspace::{CloseTab, editor::button, preferences::translate, theme},
};
use gpui::{
    App, Bounds, ClipboardItem, Context, Div, FocusHandle, FontWeight, Render, RenderImage, Role,
    TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, img, prelude::*, px, size,
};
use std::sync::Arc;
use theme::color;

fn verification_link(url: &str, code: &str) -> Option<String> {
    if !matches!(
        url,
        "https://www.microsoft.com/link"
            | "https://microsoft.com/link"
            | "https://www.microsoft.com/devicelogin"
            | "https://microsoft.com/devicelogin"
    ) || !(1..=32).contains(&code.len())
        || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    Some(url.to_owned())
}

fn qr_image(link: &str) -> Option<Arc<RenderImage>> {
    unsafe extern "C" {
        fn mw_login_qr(link: *const u8, length: usize, pixels: *mut u8, capacity: usize) -> i32;
    }
    const MAX_SIDE: usize = 1080;
    let mut pixels = vec![0; MAX_SIDE * MAX_SIDE];
    let side = unsafe { mw_login_qr(link.as_ptr(), link.len(), pixels.as_mut_ptr(), pixels.len()) };
    if !(1..=MAX_SIDE as i32).contains(&side) {
        return None;
    }
    let side = side as u32;
    let mut image = image::RgbaImage::from_fn(side, side, |x, y| {
        let value = pixels[(y * side + x) as usize];
        image::Rgba([value, value, value, 255])
    });
    let logo = image::load_from_memory_with_format(
        include_bytes!("../../../../../branding/artwork/noir.png"),
        image::ImageFormat::Png,
    )
    .ok()?
    .into_luma_alpha8();
    let logo = image::GrayImage::from_fn(logo.width(), logo.height(), |x, y| {
        let [luma, alpha] = logo.get_pixel(x, y).0;
        let ink = if luma < 128 { alpha } else { 0 };
        image::Luma([255 - ink])
    });
    let logo_size = side / 8;
    let logo = image::imageops::resize(
        &logo,
        logo_size,
        logo_size,
        image::imageops::FilterType::Lanczos3,
    );
    let logo = image::DynamicImage::ImageLuma8(logo).into_rgba8();
    let offset = i64::from((side - logo_size) / 2);
    image::imageops::overlay(&mut image, &logo, offset, offset);
    Some(Arc::new(RenderImage::new([image::Frame::new(image)])))
}

pub(super) struct SignInWindow {
    owner: WeakEntity<AccountsWindow>,
    focus: FocusHandle,
    background: Option<WindowBackgroundAppearance>,
}

impl SignInWindow {
    fn new(owner: WeakEntity<AccountsWindow>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        window.activate_window();
        if let Some(accounts) = owner.upgrade() {
            cx.observe(&accounts, |_, _, cx| cx.notify()).detach();
        }
        let closing_owner = owner.clone();
        window.on_window_should_close(cx, move |_, app| {
            closing_owner
                .update(app, |accounts, cx| accounts.dismiss_sign_in(cx))
                .is_err()
        });
        Self {
            owner,
            focus,
            background: None,
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .owner
            .update(cx, |accounts, cx| accounts.dismiss_sign_in(cx))
            .is_err()
        {
            window.remove_window();
        }
    }
}

impl Render for SignInWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::sync_background(window, &mut self.background);
        let (content, show_qr_instruction) = self
            .owner
            .update(cx, |accounts, cx| accounts.login_page(cx))
            .map(|(page, show_qr_instruction)| (Some(page), show_qr_instruction))
            .unwrap_or_default();
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context("AuxiliaryWindow")
            .flex()
            .flex_col()
            .bg(color("window.settingsBackground"))
            .text_color(color("controls.text"))
            .text_size(px(13.))
            .when_some(theme::font_family(), |root, font| root.font_family(font))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.dismiss(window, cx)))
            .on_action(
                cx.listener(|this, _: &CloseAuxiliaryWindow, window, cx| this.dismiss(window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.dismiss(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_start()
                    .justify_center()
                    .min_h(px(48.))
                    .gap_1()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(color("controls.divider"))
                    .child(
                        div()
                            .id("sign-in-heading")
                            .accessibility_id("sign-in-heading")
                            .role(Role::Heading)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translate("Add Minecraft Account")),
                    )
                    .when(show_qr_instruction, |header| {
                        let instruction = translate("Scan this QR and enter the code.");
                        header.child(
                            div()
                                .id("sign-in-qr-instruction")
                                .accessibility_id("sign-in-qr-instruction")
                                .role(Role::Label)
                                .aria_label(instruction.clone())
                                .text_color(color("window.mutedText"))
                                .child(instruction),
                        )
                    }),
            )
            .children(content)
    }
}

impl AccountsWindow {
    pub(super) fn open_sign_in_window(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.sign_in_window
            && window
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            return;
        }
        if self.opening_sign_in {
            return;
        }
        self.opening_sign_in = true;
        let owner = cx.weak_entity();
        let bounds = Bounds::centered(None, size(px(420.), px(519.)), cx);
        let pending = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(translate("Sign in with Microsoft")),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                kind: WindowKind::Dialog,
                is_minimizable: false,
                is_resizable: false,
                ..Default::default()
            },
            move |window, app| app.new(|cx| SignInWindow::new(owner, window, cx)),
        );
        cx.spawn(async move |owner, cx| {
            let result = pending.await;
            let keep = owner
                .update(cx, |accounts, cx| {
                    accounts.opening_sign_in = false;
                    match &result {
                        Ok(handle) if accounts.session.sign_in.is_some() => {
                            accounts.sign_in_window = Some(*handle);
                            true
                        }
                        Err(error) => {
                            accounts.cancel_sign_in(cx);
                            accounts.session.notice =
                                Some(super::session::Notice::Error(error.to_string()));
                            cx.notify();
                            false
                        }
                        Ok(_) => false,
                    }
                })
                .unwrap_or(false);
            if !keep && let Ok(handle) = result {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    pub(super) fn close_sign_in_window(&mut self, cx: &mut App) {
        if let Some(handle) = self.sign_in_window.take() {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    pub(super) fn dismiss_sign_in(&mut self, cx: &mut Context<Self>) {
        self.cancel_sign_in(cx);
        self.close_sign_in_window(cx);
    }

    pub(super) fn sign_in_start(&self, cx: &Context<Self>) -> Div {
        let enabled = self.session.can_sign_in();
        let text = match &self.session.accounts {
            Some(accounts) if !accounts.configured => {
                "Microsoft sign-in requires a configured app registration."
            }
            None if self.session.busy => "Loading accounts…",
            None => "Account service unavailable.",
            _ => "Use the Microsoft account you play Minecraft with.",
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(translate(text))
            .child(control(
                button("start-microsoft-sign-in", "Sign In with Microsoft", enabled),
                "start-microsoft-sign-in",
                enabled,
                cx,
                |this, _, cx| this.start_sign_in(cx),
            ))
    }

    fn login_page(&mut self, cx: &Context<Self>) -> (Div, bool) {
        let mut page = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .px_4()
            .py_3();
        let enabled = self.session.can_sign_in();
        let Some(sign_in) = self.session.sign_in.as_mut() else {
            let help = match &self.session.accounts {
                Some(s) if !s.configured => {
                    "Microsoft sign-in requires a configured app registration."
                }
                _ if self.session.busy => "Preparing Microsoft sign-in…",
                None => "Account service unavailable.",
                _ => "Use the Microsoft account you play Minecraft with.",
            };
            let page = page
                .child(translate(help))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(sign_in_method(SignInMethod::Browser, enabled, cx))
                        .child(sign_in_method(SignInMethod::Device, enabled, cx)),
                )
                .child(cancel_button(cx));
            return (page, false);
        };
        let method = sign_in.method;
        let mut show_qr_instruction = false;
        if let Some(error) = &sign_in.error {
            page = page
                .child(
                    div()
                        .px_4()
                        .text_center()
                        .text_color(color("window.warning"))
                        .child(error.clone()),
                )
                .child(control(
                    button("retry-sign-in", "Try Again", enabled),
                    "retry-sign-in",
                    enabled,
                    cx,
                    |this, _, cx| this.start_fresh_sign_in(cx),
                ));
        } else if sign_in.method == SignInMethod::Browser {
            let login = sign_in.login.as_ref();
            page = page.child(translate(
                login.map_or("Preparing Microsoft browser sign-in…", |login| {
                    login.status.as_str()
                }),
            ));
            if let Some(link) = login.and_then(|login| login.browser_url.clone()) {
                page = page.child(control(
                    button("open-sign-in-browser", "Open Browser", true),
                    "open-sign-in-browser",
                    true,
                    cx,
                    move |_, _, cx| cx.open_url(&link),
                ));
            }
        } else if let Some(login) = &sign_in.login
            && let (Some(code), Some(url)) = (&login.user_code, &login.url)
        {
            if let Some(link) =
                verification_link(url, code).filter(|_| login.expires_in.unwrap_or_default() > 0)
            {
                if sign_in.qr.is_none() {
                    sign_in.qr = qr_image(&link).map(|image| (link.clone(), image));
                }
                let qr = sign_in
                    .qr
                    .as_ref()
                    .filter(|(cached, _)| cached == &link)
                    .map(|(_, image)| image.clone());
                show_qr_instruction = qr.is_some();
                let copy_code = code.clone();
                page = page
                    .when_some(qr, |page, image| {
                        page.child(
                            div()
                                .id("sign-in-qr")
                                .accessibility_id("sign-in-qr")
                                .role(Role::Image)
                                .aria_label(translate("Microsoft sign-in QR code"))
                                .size(px(260.))
                                .flex_none()
                                .child(img(image).size_full().rounded(px(16.))),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .font_family("Menlo")
                                    .text_size(px(18.))
                                    .child(code.clone()),
                            )
                            .child(control(
                                div()
                                    .id("copy-code")
                                    .role(Role::Button)
                                    .aria_label(translate("Copy Code"))
                                    .absolute()
                                    .left(gpui::relative(1.))
                                    .top_0()
                                    .ml_1()
                                    .size(px(30.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(7.))
                                    .focusable()
                                    .tab_stop(true)
                                    .cursor_pointer()
                                    .hover(|button| button.bg(color("controls.button")))
                                    .focus_visible(|button| button.bg(color("window.selection")))
                                    .child(inherited_glyph("copy")),
                                "copy-code",
                                true,
                                cx,
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_code.clone(),
                                    ))
                                },
                            )),
                    );
            } else {
                page = page.child(translate("This sign-in code is unavailable."));
            }
        } else {
            page = page.child(translate(
                sign_in
                    .login
                    .as_ref()
                    .map_or("Requesting a sign-in code…", |login| {
                        login.status.as_str()
                    }),
            ));
        }
        let page = match method {
            SignInMethod::Device => page.child(browser_link(cx)).child(cancel_button(cx)),
            SignInMethod::Browser => page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(sign_in_method(SignInMethod::Device, true, cx))
                    .child(cancel_button(cx)),
            ),
        };
        (page, show_qr_instruction)
    }
}

fn cancel_button(cx: &Context<AccountsWindow>) -> gpui::Stateful<Div> {
    control(
        button("cancel-login", "Cancel", true),
        "cancel-login",
        true,
        cx,
        |this, _, cx| this.dismiss_sign_in(cx),
    )
}

fn sign_in_method(
    method: SignInMethod,
    enabled: bool,
    cx: &Context<AccountsWindow>,
) -> gpui::Stateful<Div> {
    let (id, label) = match method {
        SignInMethod::Browser => ("sign-in-browser", "Sign In with Browser"),
        SignInMethod::Device => ("sign-in", "Sign In with Code"),
    };
    control(
        button(id, label, enabled),
        id,
        enabled,
        cx,
        move |this, _, cx| this.switch_sign_in(method, cx),
    )
}

fn browser_link(cx: &Context<AccountsWindow>) -> Div {
    let blue = gpui::rgb(if theme::light_mode() {
        0x005ac8
    } else {
        0x57a5ff
    });
    div()
        .flex()
        .items_center()
        .gap_1()
        .px_3()
        .py_2()
        .rounded(px(8.))
        .border_1()
        .border_color(color("controls.divider"))
        .child(translate("Or sign in with"))
        .child(control(
            div()
                .id("sign-in-browser")
                .role(Role::Link)
                .aria_label(translate("Sign In with Microsoft in Browser"))
                .text_color(blue)
                .rounded(px(3.))
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .focus_visible(|link| link.bg(color("window.selection")))
                .child("Microsoft"),
            "sign-in-browser",
            true,
            cx,
            |this, _, cx| this.switch_sign_in(SignInMethod::Browser, cx),
        ))
}
