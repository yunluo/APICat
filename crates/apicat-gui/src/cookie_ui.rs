//! The cookie manager sheet and its delete/clear confirmations.

use super::*;
use apicat_core::cookies::{self, CookieInput, CookieSummary};

#[derive(Default)]
pub(crate) struct CookieManagerState {
    pub(crate) cookies: Vec<CookieSummary>,
    search: String,
    draft: Option<CookieDraft>,
    pending_delete: Option<(String, String, String)>,
    pending_clear_domain: Option<String>,
    confirm_clear: bool,
}

#[derive(Clone, Default)]
struct CookieDraft {
    original: Option<(String, String, String)>,
    domain: String,
    path: String,
    name: String,
    value: String,
    secure: bool,
    http_only: bool,
    /// Fields carried over unchanged when editing an existing cookie, so a
    /// value change never turns a persistent or host-only cookie into
    /// something else.
    host_only: bool,
    expires: Option<i64>,
    same_site: Option<String>,
    error: Option<String>,
}

/// Builds the edit draft from a stored cookie, keeping its host-only flag,
/// expiry and SameSite policy untouched.
fn draft_from_cookie(cookie: &CookieSummary) -> CookieDraft {
    CookieDraft {
        original: Some((
            cookie.domain.clone(),
            cookie.path.clone(),
            cookie.name.clone(),
        )),
        domain: cookie.domain.clone(),
        path: cookie.path.clone(),
        name: cookie.name.clone(),
        value: cookie.value.clone(),
        secure: cookie.secure,
        http_only: cookie.http_only,
        host_only: cookie.host_only,
        expires: cookie.expires,
        same_site: cookie.same_site.clone(),
        error: None,
    }
}

impl ApicatApp {
    pub(crate) fn open_cookie_manager(&mut self, ui: &mut Ui<'_>) {
        self.reload_cookie_manager();
        self.cookie_manager.search.clear();
        self.cookie_manager.draft = None;
        self.cookie_manager.pending_delete = None;
        self.cookie_manager.pending_clear_domain = None;
        self.cookie_manager.confirm_clear = false;
        ui.open_dialog("cookie-manager");
    }

    fn reload_cookie_manager(&mut self) {
        self.cookie_manager.cookies = self
            .collection
            .as_ref()
            .map(|collection| cookies::list(&collection.root))
            .unwrap_or_default();
    }

    pub(crate) fn cookie_manager_sheet(&mut self, ui: &mut Ui<'_>) {
        if self.collection.is_none() {
            return;
        }
        let t = ui.theme();
        let mut refresh = false;
        let mut start_add = false;
        let mut start_edit: Option<usize> = None;
        let mut delete_target: Option<(String, String, String)> = None;
        let mut clear_domain_target: Option<String> = None;
        let mut clear_all = false;
        let mut save_draft = false;
        let mut cancel_draft = false;
        {
            let state = &mut self.cookie_manager;
            ui.sheet("cookie-manager")
                .title(tr("Cookies"))
                .size(580.0)
                .children(|ui| {
                    ui.column().w_fill().h_fill().gap(10).children(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text_input(&mut state.search)
                                .placeholder(tr("Search by domain"))
                                .w_fill();
                            if ui
                                .button(tr("Refresh"))
                                .small()
                                .outline()
                                .icon(IconName::Refresh)
                                .clicked()
                            {
                                refresh = true;
                            }
                            if ui
                                .button(tr("Add Cookie"))
                                .small()
                                .primary()
                                .icon(IconName::Plus)
                                .clicked()
                            {
                                start_add = true;
                            }
                        });
                        if let Some(draft) = state.draft.as_mut() {
                            let editable = draft.original.is_none();
                            ui.column()
                                .w_fill()
                                .gap(6)
                                .p(10)
                                .border(1, t.border)
                                .rounded(t.radius_sm)
                                .children(|ui| {
                                    ui.text(if editable {
                                        tr("Add Cookie")
                                    } else {
                                        tr("Edit cookie")
                                    })
                                    .font_bold();
                                    ui.row().w_fill().gap(8).children(|ui| {
                                        ui.column().w_fill().gap(3).children(|ui| {
                                            ui.text(tr("Domain")).text_sm().muted();
                                            ui.text_input(&mut draft.domain)
                                                .placeholder("example.com")
                                                .w_fill()
                                                .disabled(!editable);
                                        });
                                        ui.column().w_fill().gap(3).children(|ui| {
                                            ui.text(tr("Path")).text_sm().muted();
                                            ui.text_input(&mut draft.path)
                                                .placeholder("/")
                                                .w_fill()
                                                .disabled(!editable);
                                        });
                                    });
                                    ui.row().w_fill().gap(8).children(|ui| {
                                        ui.column().w_fill().gap(3).children(|ui| {
                                            ui.text(tr("Name")).text_sm().muted();
                                            ui.text_input(&mut draft.name)
                                                .placeholder("name")
                                                .w_fill()
                                                .disabled(!editable);
                                        });
                                        ui.column().w_fill().gap(3).children(|ui| {
                                            ui.text(tr("Value")).text_sm().muted();
                                            ui.text_input(&mut draft.value)
                                                .placeholder("value")
                                                .w_fill();
                                        });
                                    });
                                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                                        ui.checkbox(&mut draft.secure, tr("Secure"));
                                        ui.checkbox(&mut draft.http_only, "HttpOnly");
                                        if let Some(error) = draft.error.as_deref() {
                                            ui.text(error).text_sm().text_color(t.danger);
                                        }
                                    });
                                    ui.row().w_fill().justify_end().gap(8).children(|ui| {
                                        if ui.button(tr("Cancel")).ghost().small().clicked() {
                                            cancel_draft = true;
                                        }
                                        if ui.button(tr("Save")).primary().small().clicked() {
                                            save_draft = true;
                                        }
                                    });
                                });
                        }
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            if ui
                                .button(tr("Clear cookies"))
                                .small()
                                .outline()
                                .icon(IconName::Trash)
                                .disabled(state.cookies.is_empty())
                                .clicked()
                            {
                                clear_all = true;
                            }
                        });
                        let query = state.search.trim().to_lowercase();
                        let filtered: Vec<usize> = state
                            .cookies
                            .iter()
                            .enumerate()
                            .filter(|(_, cookie)| {
                                query.is_empty()
                                    || cookie.domain.to_lowercase().contains(&query)
                                    || cookie.name.to_lowercase().contains(&query)
                            })
                            .map(|(index, _)| index)
                            .collect();
                        if state.cookies.is_empty() {
                            ui.text(tr("No cookies stored yet.")).text_sm().muted();
                        } else if filtered.is_empty() {
                            ui.text(tr("No cookies found")).text_sm().muted();
                        } else {
                            ui.scroll().w_fill().h_fill().children(|ui| {
                                let mut previous_domain = String::new();
                                for index in filtered {
                                    let cookie = &state.cookies[index];
                                    if cookie.domain != previous_domain {
                                        previous_domain.clone_from(&cookie.domain);
                                        ui.row().w_fill().items_center().gap(6).children(|ui| {
                                            ui.text(cookie.domain.as_str()).font_bold().text_sm();
                                            ui.spacer();
                                            if ui
                                                .button("")
                                                .icon(IconName::Trash)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip(tr("Clear domain cookies"))
                                                .clicked()
                                            {
                                                clear_domain_target = Some(cookie.domain.clone());
                                            }
                                        });
                                    }
                                    ui.row()
                                        .w_fill()
                                        .p(4)
                                        .gap(8)
                                        .items_center()
                                        .rounded(t.radius_sm)
                                        .hover(|style| style.bg(t.muted))
                                        .children(|ui| {
                                            ui.text(cookie.name.as_str())
                                                .text_sm()
                                                .w(140.0)
                                                .truncate();
                                            ui.text(cookie.path.as_str())
                                                .text_sm()
                                                .muted()
                                                .w(70.0)
                                                .truncate();
                                            if cookie.secure {
                                                ui.text("Secure").text_sm().muted().w(48.0);
                                            }
                                            if cookie.http_only {
                                                ui.text("HttpOnly").text_sm().muted().w(58.0);
                                            }
                                            ui.text(cookie.value.as_str())
                                                .text_sm()
                                                .muted()
                                                .w_fill()
                                                .truncate();
                                            if ui
                                                .button("")
                                                .icon(IconName::Edit)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip(tr("Edit"))
                                                .clicked()
                                            {
                                                start_edit = Some(index);
                                            }
                                            if ui
                                                .button("")
                                                .icon(IconName::Trash)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip(tr("Delete"))
                                                .clicked()
                                            {
                                                delete_target = Some((
                                                    cookie.domain.clone(),
                                                    cookie.path.clone(),
                                                    cookie.name.clone(),
                                                ));
                                            }
                                        });
                                }
                            });
                        }
                    });
                });
        }
        if refresh {
            self.reload_cookie_manager();
        }
        if start_add {
            self.cookie_manager.draft = Some(CookieDraft {
                path: "/".to_string(),
                ..CookieDraft::default()
            });
        }
        if let Some(index) = start_edit {
            if let Some(cookie) = self.cookie_manager.cookies.get(index) {
                self.cookie_manager.draft = Some(draft_from_cookie(cookie));
            }
        }
        if cancel_draft {
            self.cookie_manager.draft = None;
        }
        if save_draft {
            self.save_cookie_draft();
        }
        if let Some(target) = delete_target {
            self.cookie_manager.pending_delete = Some(target);
            ui.open_dialog("cookie-delete-confirm");
        }
        if let Some(domain) = clear_domain_target {
            self.cookie_manager.pending_clear_domain = Some(domain);
            ui.open_dialog("cookie-clear-domain-confirm");
        }
        if clear_all {
            self.cookie_manager.confirm_clear = true;
            ui.open_dialog("cookie-clear-confirm");
        }
    }

    fn save_cookie_draft(&mut self) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        let Some(draft) = self.cookie_manager.draft.clone() else {
            return;
        };
        let domain = draft.domain.trim().to_string();
        let name = draft.name.trim().to_string();
        let path = if draft.path.trim().is_empty() {
            "/".to_string()
        } else {
            draft.path.trim().to_string()
        };
        if domain.is_empty() || name.is_empty() {
            if let Some(active) = self.cookie_manager.draft.as_mut() {
                active.error = Some(tr("Domain and name are required").to_string());
            }
            return;
        }
        let host = domain.trim_start_matches('.').to_string();
        let path_with_slash = if path.starts_with('/') {
            path.clone()
        } else {
            format!("/{path}")
        };
        let url = format!("https://{host}{path_with_slash}");
        let input = CookieInput {
            name,
            value: draft.value.clone(),
            domain: Some(domain),
            path: Some(path),
            secure: Some(draft.secure),
            http_only: Some(draft.http_only),
            expires: draft.expires,
            same_site: draft.same_site.clone(),
            host_only: Some(draft.host_only),
            ..CookieInput::default()
        };
        match cookies::upsert(&root, &url, &input) {
            Ok(()) => {
                self.cookie_manager.draft = None;
                self.reload_cookie_manager();
                self.set_status(tr("Cookie saved"), false);
            }
            Err(error) => {
                if let Some(active) = self.cookie_manager.draft.as_mut() {
                    active.error = Some(error.to_string());
                }
            }
        }
    }

    pub(crate) fn cookie_confirm_dialogs(&mut self, ui: &mut Ui<'_>) {
        let root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone());
        if self.cookie_manager.pending_delete.is_some() {
            if !ui.is_dialog_open("cookie-delete-confirm") {
                self.cookie_manager.pending_delete = None;
            } else if ui.dialog_dismissed("cookie-delete-confirm") {
                self.cookie_manager.pending_delete = None;
            } else {
                let target = self
                    .cookie_manager
                    .pending_delete
                    .clone()
                    .unwrap_or_default();
                let mut confirm = false;
                let mut cancel = false;
                ui.dialog("cookie-delete-confirm")
                    .title(tr("Delete cookie"))
                    .children(|ui| {
                        ui.text(trf("Delete cookie {name}?", &[("name", &target.2)]));
                        ui.row().justify_end().gap(8).mt(16).children(|ui| {
                            if ui.button(tr("Cancel")).ghost().clicked() {
                                cancel = true;
                            }
                            if ui.button(tr("Delete")).danger().clicked() {
                                confirm = true;
                            }
                        });
                    });
                if cancel {
                    self.cookie_manager.pending_delete = None;
                    ui.close_dialog("cookie-delete-confirm");
                }
                if confirm {
                    if let Some(root) = root.as_ref() {
                        match cookies::remove(&root, &target.0, &target.1, &target.2) {
                            Ok(_) => {
                                self.reload_cookie_manager();
                                self.set_status(tr("Cookie deleted"), false);
                            }
                            Err(error) => self.set_status(
                                trf(
                                    "Could not delete cookie: {error}",
                                    &[("error", &error.to_string())],
                                ),
                                true,
                            ),
                        }
                    }
                    self.cookie_manager.pending_delete = None;
                    ui.close_dialog("cookie-delete-confirm");
                }
            }
        }
        if self.cookie_manager.pending_clear_domain.is_some() {
            if !ui.is_dialog_open("cookie-clear-domain-confirm") {
                self.cookie_manager.pending_clear_domain = None;
            } else if ui.dialog_dismissed("cookie-clear-domain-confirm") {
                self.cookie_manager.pending_clear_domain = None;
            } else {
                let domain = self
                    .cookie_manager
                    .pending_clear_domain
                    .clone()
                    .unwrap_or_default();
                let mut confirm = false;
                let mut cancel = false;
                ui.dialog("cookie-clear-domain-confirm")
                    .title(tr("Clear domain cookies"))
                    .children(|ui| {
                        ui.text(trf(
                            "Clear all cookies for {domain}?",
                            &[("domain", &domain)],
                        ));
                        ui.row().justify_end().gap(8).mt(16).children(|ui| {
                            if ui.button(tr("Cancel")).ghost().clicked() {
                                cancel = true;
                            }
                            if ui.button(tr("Clear cookies")).danger().clicked() {
                                confirm = true;
                            }
                        });
                    });
                if cancel {
                    self.cookie_manager.pending_clear_domain = None;
                    ui.close_dialog("cookie-clear-domain-confirm");
                }
                if confirm {
                    if let Some(root) = root.as_ref() {
                        match cookies::clear_domain(&root, &domain) {
                            Ok(count) => {
                                self.reload_cookie_manager();
                                self.set_status(
                                    trf(
                                        "Cleared {count} cookies for {domain}",
                                        &[("count", &count.to_string()), ("domain", &domain)],
                                    ),
                                    false,
                                );
                            }
                            Err(error) => self.set_status(
                                trf(
                                    "Could not clear cookies: {error}",
                                    &[("error", &error.to_string())],
                                ),
                                true,
                            ),
                        }
                    }
                    self.cookie_manager.pending_clear_domain = None;
                    ui.close_dialog("cookie-clear-domain-confirm");
                }
            }
        }
        if self.cookie_manager.confirm_clear {
            if !ui.is_dialog_open("cookie-clear-confirm") {
                self.cookie_manager.confirm_clear = false;
            } else if ui.dialog_dismissed("cookie-clear-confirm") {
                self.cookie_manager.confirm_clear = false;
            } else {
                let mut confirm = false;
                let mut cancel = false;
                ui.dialog("cookie-clear-confirm")
                    .title(tr("Clear cookies"))
                    .children(|ui| {
                        ui.text(tr(
                            "Are you sure you want to clear all cookies for this collection?",
                        ));
                        ui.row().justify_end().gap(8).mt(16).children(|ui| {
                            if ui.button(tr("Cancel")).ghost().clicked() {
                                cancel = true;
                            }
                            if ui.button(tr("Clear cookies")).danger().clicked() {
                                confirm = true;
                            }
                        });
                    });
                if cancel {
                    self.cookie_manager.confirm_clear = false;
                    ui.close_dialog("cookie-clear-confirm");
                }
                if confirm {
                    if let Some(root) = root.as_ref() {
                        match cookies::clear(&root) {
                            Ok(()) => {
                                self.reload_cookie_manager();
                                self.set_status(tr("Cookies cleared"), false);
                            }
                            Err(error) => self.set_status(
                                trf(
                                    "Could not clear cookies: {error}",
                                    &[("error", &error.to_string())],
                                ),
                                true,
                            ),
                        }
                    }
                    self.cookie_manager.confirm_clear = false;
                    ui.close_dialog("cookie-clear-confirm");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_draft_keeps_attributes_that_are_not_editable() {
        let cookie = CookieSummary {
            name: "sid".to_string(),
            value: "abc".to_string(),
            domain: "example.test".to_string(),
            path: "/app".to_string(),
            secure: true,
            http_only: true,
            expires: Some(1_900_000_000),
            host_only: true,
            same_site: Some("Lax".to_string()),
        };
        let draft = draft_from_cookie(&cookie);
        assert_eq!(draft.original.as_ref().map(|o| o.2.as_str()), Some("sid"));
        assert_eq!(draft.domain, "example.test");
        assert_eq!(draft.path, "/app");
        assert!(draft.secure && draft.http_only);
        assert!(draft.host_only);
        assert_eq!(draft.expires, Some(1_900_000_000));
        assert_eq!(draft.same_site.as_deref(), Some("Lax"));
    }
}
