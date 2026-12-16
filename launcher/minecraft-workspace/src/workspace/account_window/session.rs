use gpui::{App, Context, RenderImage, ScrollHandle, Task, WeakEntity};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{AccountsWindow, Page, Workspace};
use crate::backend::{Account, AccountRecovery, Accounts, Backend, Login};

pub(super) struct Session {
    owner: WeakEntity<Workspace>,
    pub(super) backend: Option<Arc<Backend>>,
    pub(super) accounts: Option<Accounts>,
    pub(super) scroll: ScrollHandle,
    pub(super) sign_in: Option<SignIn>,
    pub(super) notice: Option<Notice>,
    pub(super) busy: bool,
    pub(super) operation: Option<&'static str>,
    login_request: Option<Task<()>>,
    canceling: Option<String>,
    recovery: Option<AccountRecovery>,
    restart_after_cancel: Option<SignInMethod>,
    reload_after_request: bool,
}

pub(super) enum Notice {
    Status(&'static str),
    Error(String),
}

pub(super) struct SignIn {
    id: String,
    pub(super) method: SignInMethod,
    pub(super) login: Option<Login>,
    pub(super) error: Option<String>,
    pub(super) qr: Option<(String, Arc<RenderImage>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SignInMethod {
    Device,
    Browser,
}

impl SignIn {
    pub(super) fn pending(&self) -> bool {
        self.error.is_none()
    }

    fn drop_qr(&mut self, cx: &mut App) {
        if let Some((_, image)) = self.qr.take() {
            cx.drop_image(image, None);
        }
    }
}

impl Session {
    pub(super) fn new(owner: WeakEntity<Workspace>) -> Self {
        Self {
            owner,
            backend: None,
            accounts: None,
            scroll: ScrollHandle::new(),
            sign_in: None,
            notice: None,
            busy: false,
            operation: None,
            login_request: None,
            canceling: None,
            recovery: None,
            restart_after_cancel: None,
            reload_after_request: false,
        }
    }

    pub(super) fn active_id(&self) -> &str {
        self.accounts
            .as_ref()
            .map_or("", |accounts| accounts.active_id.as_str())
    }

    pub(super) fn profiles(&self) -> &[Account] {
        self.accounts
            .as_ref()
            .map_or(&[], |accounts| accounts.accounts.as_slice())
    }

    pub(super) fn can_reorder(&self) -> bool {
        self.backend.is_some() && !self.busy && self.sign_in.is_none() && self.profiles().len() > 1
    }

    pub(super) fn can_navigate(&self) -> bool {
        !self.busy || self.sign_in.as_ref().is_some_and(SignIn::pending)
    }

    pub(super) fn can_sign_in(&self) -> bool {
        !self.busy
            && self
                .sign_in
                .as_ref()
                .is_none_or(|sign_in| !sign_in.pending())
            && self
                .accounts
                .as_ref()
                .is_some_and(|accounts| accounts.configured)
    }
}

impl AccountsWindow {
    pub(super) fn set_backend(&mut self, next: Option<Arc<Backend>>, cx: &mut Context<Self>) {
        match (&self.session.backend, &next) {
            (None, None) => return,
            (Some(old), Some(new)) if Arc::ptr_eq(old, new) => return,
            _ => {}
        }
        let _ = self.release_sign_in();
        if let Some(sign_in) = self.session.sign_in.as_mut() {
            sign_in.drop_qr(cx);
        }
        self.session.recovery = None;
        self.session.backend = next;
        self.session.accounts = None;
        self.session.sign_in = None;
        self.close_sign_in_window(cx);
        self.session.notice = None;
        self.session.busy = false;
        self.session.operation = None;
        self.session.canceling = None;
        self.session.restart_after_cancel = None;
        self.session.reload_after_request = false;
        self.refresh_accounts(cx);
        cx.notify();
    }

    pub(super) fn refresh_accounts(&mut self, cx: &mut Context<Self>) {
        self.request_accounts("accounts.list", json!({}), None, cx);
    }

    pub(in crate::workspace) fn reload_accounts(&mut self, cx: &mut Context<Self>) {
        if self.session.sign_in.as_ref().is_some_and(SignIn::pending) {
            return;
        }
        if self.session.busy {
            self.session.reload_after_request = true;
        } else {
            self.refresh_accounts(cx);
        }
    }

    pub(super) fn refresh_account(&mut self, id: &str, cx: &mut Context<Self>) {
        self.request_accounts("accounts.refresh", json!({ "accountId": id }), None, cx);
    }

    pub(super) fn select_account(&mut self, id: &str, cx: &mut Context<Self>) {
        if id.is_empty() {
            self.select_no_default(true, cx);
            return;
        }
        if self.session.sign_in.as_ref().is_some_and(SignIn::pending) {
            return;
        }
        self.dismiss_sign_in(cx);
        if id == self.session.active_id() {
            cx.notify();
            return;
        }
        self.request_accounts("accounts.select", json!({ "accountId": id }), None, cx);
    }

    pub(super) fn select_no_default(&mut self, demo: bool, cx: &mut Context<Self>) {
        if self.session.sign_in.is_some() {
            return;
        }
        self.request_accounts(
            "accounts.select",
            json!({ "accountId": "", "demo": demo }),
            Some(if demo {
                "Demo Mode selected."
            } else {
                "The launcher will ask for an account at launch."
            }),
            cx,
        );
    }

    pub(super) fn move_account(&mut self, source: &str, target: &str, cx: &mut Context<Self>) {
        if source == target || !self.session.can_reorder() {
            return;
        }
        let profiles = self.session.profiles();
        if !profiles.iter().any(|p| p.id == source) || !profiles.iter().any(|p| p.id == target) {
            return;
        }
        self.request_accounts(
            "accounts.move",
            json!({ "accountId": source, "targetId": target }),
            Some("Account order saved."),
            cx,
        );
    }

    pub(super) fn remove_account(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.session.busy || self.session.sign_in.is_some() {
            return;
        }
        self.request_accounts(
            "accounts.remove",
            json!({ "accountId": id }),
            Some("Account removed."),
            cx,
        );
    }

    pub(super) fn recover_account(&mut self, request: AccountRecovery, cx: &mut Context<Self>) {
        if self.session.sign_in.is_some() || (self.session.busy && self.session.accounts.is_some())
        {
            self.session.notice = Some(Notice::Error(
                "Finish the current account operation, then launch again.".into(),
            ));
            cx.notify();
            return;
        }
        self.session.recovery = Some(request);
        if !self.session.busy {
            self.begin_recovery(cx);
        }
    }

    fn begin_recovery(&mut self, cx: &mut Context<Self>) {
        if self.session.can_sign_in() {
            self.start_sign_in(cx);
        } else {
            self.session.recovery = None;
        }
    }

    pub(super) fn start_sign_in(&mut self, cx: &mut Context<Self>) {
        self.start_sign_in_with(SignInMethod::Device, cx);
    }

    fn start_sign_in_with(&mut self, method: SignInMethod, cx: &mut Context<Self>) {
        if !self.session.can_sign_in() {
            return;
        }
        static NEXT_LOGIN: AtomicU64 = AtomicU64::new(1);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = NEXT_LOGIN.fetch_add(1, Ordering::Relaxed);
        let id = format!("{}-{now}-{sequence}", std::process::id());
        self.session.sign_in = Some(SignIn {
            id: id.clone(),
            method,
            login: None,
            error: None,
            qr: None,
        });
        let flow = match method {
            SignInMethod::Device => "device",
            SignInMethod::Browser => "browser",
        };
        let mut parameters = json!({ "loginId": id, "flow": flow });
        if let Some(AccountRecovery::Reauthenticate { account_id }) = &self.session.recovery {
            parameters["accountId"] = json!(account_id);
        }
        self.request_accounts("accounts.login", parameters, None, cx);
        self.open_sign_in_window(cx);
    }

    pub(super) fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        self.session.recovery = None;
        self.session.restart_after_cancel = None;
        let Some(mut sign_in) = self.session.sign_in.take() else {
            return;
        };
        sign_in.drop_qr(cx);
        if sign_in.pending() {
            self.session.login_request = None;
            self.session.busy = false;
            self.session.canceling = Some(sign_in.id.clone());
            self.request_accounts(
                "accounts.cancel",
                json!({ "loginId": sign_in.id }),
                None,
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn start_fresh_sign_in(&mut self, cx: &mut Context<Self>) {
        let method = self
            .session
            .sign_in
            .as_ref()
            .map_or(SignInMethod::Device, |sign_in| sign_in.method);
        self.switch_sign_in(method, cx);
    }

    pub(super) fn switch_sign_in(&mut self, method: SignInMethod, cx: &mut Context<Self>) {
        if self.session.sign_in.as_ref().is_some_and(SignIn::pending) {
            let recovery = self.session.recovery.take();
            self.cancel_sign_in(cx);
            self.session.recovery = recovery;
            self.session.restart_after_cancel = Some(method);
        } else {
            self.start_sign_in_with(method, cx);
        }
    }

    fn release_sign_in(&mut self) -> Option<Arc<Backend>> {
        self.session.login_request = None;
        let backend = self.session.backend.as_ref()?;
        let id = self
            .session
            .sign_in
            .as_ref()
            .filter(|sign_in| sign_in.pending())
            .map(|sign_in| sign_in.id.as_str())
            .or(self.session.canceling.as_deref())?;
        backend.cancel_login(id);
        Some(backend.clone())
    }

    pub(super) fn close_session(&mut self, cx: &mut App) {
        self.close_sign_in_window(cx);
        if let Some(sign_in) = self.session.sign_in.as_mut() {
            sign_in.drop_qr(cx);
        }
        let Some(backend) = self.release_sign_in() else {
            return;
        };
        let owner = self.session.owner.clone();
        cx.spawn(async move |cx| {
            if let Ok(snapshot) = backend.accounts("accounts.list", json!({})).await {
                let _ = owner.update(cx, |workspace, cx| {
                    if workspace
                        .sheep_backend()
                        .is_some_and(|next| Arc::ptr_eq(next, &backend))
                    {
                        workspace.set_accounts(snapshot, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn request_accounts(
        &mut self,
        method: &'static str,
        params: Value,
        success: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        if self.session.busy {
            return;
        }
        self.session.busy = true;
        self.session.operation = match method {
            "accounts.list" => Some("Loading accounts…"),
            "accounts.refresh" => Some("Refreshing account…"),
            "accounts.skin.apply" => Some("Applying skin…"),
            "accounts.skin.reset" => Some("Resetting skin…"),
            "accounts.move" => Some("Saving account order…"),
            "accounts.addOffline" => Some("Adding offline profile…"),
            "accounts.remove" => Some("Removing account…"),
            "accounts.select" => Some("Selecting account…"),
            _ => None,
        };
        self.session.notice = None;
        if method == "accounts.login" {
            self.session.login_request = Some(cx.spawn(async move |view, cx| {
                let mut response = backend.accounts(method, params).await;
                while view
                    .update(cx, |this, cx| {
                        this.receive_accounts(&backend, response, success, cx)
                    })
                    .unwrap_or(false)
                {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    response = backend.accounts("accounts.list", json!({})).await;
                }
            }));
        } else {
            let owner = self.session.owner.clone();
            cx.spawn(async move |view, cx| {
                let mut response = backend.accounts(method, params).await;
                let mut refresh_error = None;
                if matches!(
                    method,
                    "accounts.refresh" | "accounts.skin.apply" | "accounts.skin.reset"
                ) && let Err(error) = &response
                    && let Ok(snapshot) = backend.accounts("accounts.list", json!({})).await
                {
                    refresh_error = Some(error.clone());
                    response = Ok(snapshot);
                }
                if view.upgrade().is_some() {
                    let _ = view.update(cx, |this, cx| {
                        if this
                            .session
                            .backend
                            .as_ref()
                            .is_some_and(|next| Arc::ptr_eq(next, &backend))
                        {
                            this.session.canceling = None;
                            let restart = this
                                .session
                                .restart_after_cancel
                                .take()
                                .filter(|_| response.is_ok());
                            let reload = std::mem::take(&mut this.session.reload_after_request);
                            let created = if method == "accounts.addOffline" {
                                response.as_ref().ok().and_then(|snapshot| {
                                    snapshot
                                        .accounts
                                        .last()
                                        .filter(|account| account.offline)
                                        .map(|account| account.id.clone())
                                })
                            } else {
                                None
                            };
                            if matches!(method, "accounts.skin.apply" | "accounts.skin.reset")
                                && response.is_ok()
                                && refresh_error.is_none()
                            {
                                this.wardrobe.clear_selection();
                            }
                            this.receive_accounts(&backend, response, success, cx);
                            if let Some(id) = created {
                                this.open_page(Page::Profile(id), cx);
                                this.session.notice =
                                    Some(Notice::Status("Offline profile added."));
                            }
                            if let Some(error) = refresh_error {
                                this.session.notice = Some(Notice::Error(error));
                            }
                            if let Some(method) = restart {
                                this.start_sign_in_with(method, cx);
                            } else if reload {
                                this.reload_accounts(cx);
                            }
                        }
                    });
                } else if let Ok(snapshot) = response {
                    let _ = owner.update(cx, |workspace, cx| {
                        if workspace
                            .sheep_backend()
                            .is_some_and(|next| Arc::ptr_eq(next, &backend))
                        {
                            workspace.set_accounts(snapshot, cx);
                        }
                    });
                }
            })
            .detach();
        }
        cx.notify();
    }

    fn receive_accounts(
        &mut self,
        backend: &Arc<Backend>,
        response: Result<Accounts, String>,
        success: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.session.busy = false;
        self.session.operation = None;
        match response {
            Ok(mut snapshot) => {
                let _ = self.session.owner.update(cx, |workspace, cx| {
                    if workspace
                        .sheep_backend()
                        .is_some_and(|next| Arc::ptr_eq(next, backend))
                    {
                        workspace.set_accounts(snapshot.clone(), cx);
                    }
                });
                self.session.notice = success.map(Notice::Status);
                let mut signed_in = false;
                if let Some(sign_in) = self
                    .session
                    .sign_in
                    .as_mut()
                    .filter(|sign_in| sign_in.pending())
                {
                    let matching = snapshot
                        .login
                        .as_ref()
                        .filter(|login| login.id == sign_in.id);
                    match matching {
                        Some(login) if login.state == "pending" => {
                            if sign_in.login.as_ref().map(|old| (&old.url, &old.user_code))
                                != Some((&login.url, &login.user_code))
                            {
                                sign_in.drop_qr(cx);
                            }
                            if sign_in.method == SignInMethod::Browser
                                && let Some(url) = &login.browser_url
                                && sign_in
                                    .login
                                    .as_ref()
                                    .and_then(|old| old.browser_url.as_ref())
                                    != Some(url)
                            {
                                cx.open_url(url);
                            }
                            sign_in.login = Some(login.clone());
                        }
                        Some(login) if login.state == "success" => {
                            sign_in.drop_qr(cx);
                            self.session.sign_in = None;
                            signed_in = true;
                        }
                        Some(login) if login.state == "failed" => {
                            sign_in.drop_qr(cx);
                            sign_in.login = None;
                            sign_in.error = Some(login.status.clone());
                        }
                        _ => {
                            sign_in.drop_qr(cx);
                            if let Some(backend) = &self.session.backend {
                                backend.cancel_login(&sign_in.id);
                            }
                            sign_in.login = None;
                            sign_in.error =
                                Some("Microsoft sign-in ended before it completed.".into());
                        }
                    }
                }
                let first_load = self.session.accounts.is_none();
                for profile in &mut snapshot.accounts {
                    if let Some(previous) = self
                        .session
                        .profiles()
                        .iter()
                        .find(|old| old.id == profile.id)
                    {
                        profile.reuse_face(previous);
                    }
                }
                self.session.accounts = Some(snapshot);
                if signed_in {
                    self.close_sign_in_window(cx);
                    let recovered = self.session.recovery.take().is_some();
                    self.open_page(self.preferred_page(), cx);
                    self.session.notice = Some(Notice::Status(if recovered {
                        "Signed in. Launch the instance again."
                    } else {
                        "Microsoft account added."
                    }));
                } else if first_load && self.session.recovery.is_some() {
                    self.begin_recovery(cx);
                } else {
                    self.reconcile_pages(first_load, cx);
                }
            }
            Err(error) => {
                if let Some(sign_in) = self
                    .session
                    .sign_in
                    .as_mut()
                    .filter(|sign_in| sign_in.pending())
                {
                    sign_in.drop_qr(cx);
                    if let Some(backend) = &self.session.backend {
                        backend.cancel_login(&sign_in.id);
                    }
                    sign_in.login = None;
                    sign_in.error = Some(error);
                } else {
                    self.session.recovery = None;
                    self.session.notice = Some(Notice::Error(error));
                }
            }
        }
        cx.notify();
        self.session.sign_in.as_ref().is_some_and(SignIn::pending)
    }

    fn preferred_page(&self) -> Page {
        self.session
            .profiles()
            .iter()
            .find(|profile| profile.id == self.session.active_id())
            .or_else(|| self.session.profiles().first())
            .map_or(Page::SignIn, |profile| Page::Profile(profile.id.clone()))
    }

    fn reconcile_pages(&mut self, first_load: bool, cx: &mut Context<Self>) {
        let available = |page: &Page| match page {
            Page::Profile(id) => self
                .session
                .profiles()
                .iter()
                .any(|profile| profile.id == *id),
            Page::Demo | Page::SignIn | Page::Offline => true,
        };
        let change_page = !available(&self.page)
            || (first_load && self.page == Page::SignIn && self.session.sign_in.is_none());
        for history in [&mut self.back, &mut self.forward] {
            history.retain(&available);
            history.dedup();
        }
        if change_page {
            let notice = self.session.notice.take();
            self.show_page(self.preferred_page(), cx);
            self.session.notice = notice;
        }
        for history in [&mut self.back, &mut self.forward] {
            if history.last() == Some(&self.page) {
                history.pop();
            }
        }
    }
}
