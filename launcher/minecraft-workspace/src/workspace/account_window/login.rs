use super::{AccountsWindow, session::SignInMethod, view::control};
use crate::workspace::{editor::button, preferences::translate, theme::color};
use gpui::{ClipboardItem, Context, Div, FontWeight, RenderImage, div, img, prelude::*, px};
use std::sync::Arc;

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
    Some(if url == "https://www.microsoft.com/link" {
        format!("{url}?otc={code}")
    } else {
        url.to_owned()
    })
}

fn qr_image(link: &str) -> Option<Arc<RenderImage>> {
    unsafe extern "C" {
        fn mw_login_qr(link: *const u8, length: usize, pixels: *mut u8, capacity: usize) -> i32;
    }
    let mut pixels = vec![255u8; 179 * 179];
    let side = unsafe { mw_login_qr(link.as_ptr(), link.len(), pixels.as_mut_ptr(), pixels.len()) };
    if !(21..=179).contains(&side) {
        return None;
    }
    let side = side as u32;
    let size = (side + 8) * 6;
    let image = image::RgbaImage::from_fn(size, size, |x, y| {
        let (x, y) = ((x / 6).wrapping_sub(4), (y / 6).wrapping_sub(4));
        let value = if x < side && y < side && pixels[(y * side + x) as usize] < 128 {
            0
        } else {
            255
        };
        image::Rgba([value, value, value, 255])
    });
    Some(Arc::new(RenderImage::new([image::Frame::new(image)])))
}

impl AccountsWindow {
    pub(super) fn login_page(&mut self, cx: &Context<Self>) -> Div {
        let mut page = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .rounded(px(12.))
            .bg(color("controls.card"))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .child(translate("Sign in with Microsoft")),
            );
        let enabled = self.session.can_sign_in();
        let provider = self
            .session
            .accounts
            .as_ref()
            .and_then(|s| s.provider.as_deref());
        let Some(sign_in) = self.session.sign_in.as_mut() else {
            let help = match &self.session.accounts {
                Some(s) if !s.configured => {
                    "Microsoft sign-in requires a configured app registration."
                }
                None if self.session.busy => "Loading accounts…",
                None => "Account service unavailable.",
                _ => "Use the Microsoft account you play Minecraft with.",
            };
            return page.child(translate(help)).child(
                div()
                    .flex()
                    .gap_2()
                    .child(sign_in_method(SignInMethod::Browser, enabled, cx))
                    .child(sign_in_method(SignInMethod::Device, enabled, cx)),
            );
        };
        let other_method = match sign_in.method {
            SignInMethod::Browser => SignInMethod::Device,
            SignInMethod::Device => SignInMethod::Browser,
        };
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
            let seconds = login.expires_in.unwrap_or_default().max(0);
            if let Some(link) = verification_link(url, code).filter(|_| seconds > 0) {
                if sign_in.qr.is_none() {
                    sign_in.qr = qr_image(&link).map(|image| (link.clone(), image));
                }
                let qr = sign_in
                    .qr
                    .as_ref()
                    .filter(|(cached, _)| cached == &link)
                    .map(|(_, image)| image.clone());
                let copy_code = code.clone();
                let copy_link = link.clone();
                page = page
                    .child(translate(if qr.is_some() {
                        "Scan the QR code or open the link on this Mac."
                    } else {
                        "Open the link on this Mac and enter the code."
                    }))
                    .when_some(provider, |page, app| {
                        page.child(detail(
                            translate("Microsoft will show {app} during sign-in.")
                                .replace("{app}", app),
                        ))
                    })
                    .when_some(qr, |page, image| {
                        page.child(img(image).size(px(155.)).flex_none())
                    })
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(20.))
                            .child(code.clone()),
                    )
                    .child(detail(format!(
                        "Code expires in {}:{:02}",
                        seconds / 60,
                        seconds % 60
                    )))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button("open-microsoft", "Open Link", true)
                                    .bg(color("window.selection"))
                                    .on_click(move |_, _, cx| cx.open_url(&link)),
                            )
                            .child(button("copy-link", "Copy Link", true).on_click(
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_link.clone(),
                                    ));
                                },
                            ))
                            .child(button("copy-code", "Copy Code", true).on_click(
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_code.clone(),
                                    ));
                                },
                            )),
                    );
            } else {
                page = page.child(translate(
                    "This sign-in code is unavailable. Request a fresh code.",
                ));
            }
            page = page.child(control(
                button("new-code", "Get Fresh Code", true),
                "new-code",
                true,
                cx,
                |this, _, cx| this.start_fresh_sign_in(cx),
            ));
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
        page.child(sign_in_method(other_method, true, cx))
            .child(control(
                button("cancel-login", "Cancel", true),
                "cancel-login",
                true,
                cx,
                |this, _, cx| this.cancel_sign_in(cx),
            ))
    }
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

fn detail(text: String) -> Div {
    div()
        .text_size(px(12.))
        .text_color(color("window.mutedText"))
        .child(text)
}
