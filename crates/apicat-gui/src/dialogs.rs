//! Modal dialogs: settings, preferences, imports, search, history, prompts.

use super::*;
use crate::docs_editor::docs_editor;
use crate::env_editor::split_secret_vars;
use crate::markdown::docs_toggle;
use crate::request::{
    auth_editor, kv_editor, kv_table, method_color, tags_editor, AuthEditorOptions,
    InheritedAuthInfo, COLLECTION_AUTH_MODES,
};
use crate::sidebar::count_folders;
use crate::tabs::prefs_tabs;
use crate::tabs::{scrollable_tabs, settings_tabs};

/// A copy of table rows without the blank placeholder row the editors keep
/// at the bottom, so examples never persist it.
fn rows_without_blank_tail(rows: &[KeyValue]) -> Vec<KeyValue> {
    let mut out = rows.to_vec();
    while out
        .last()
        .is_some_and(|row| row.key.is_empty() && row.value.is_empty())
    {
        out.pop();
    }
    out
}

/// One official `SettingsGroup`: a bold 13px title with a 12px top margin to
/// its 8px-gapped body, separated from the previous group by a hairline.
fn prefs_group<'a>(ui: &mut Ui<'a>, title: &str, first: bool, f: impl FnOnce(&mut Ui<'a>)) {
    if !first {
        ui.separator();
    }
    ui.column().w_fill().children(|ui| {
        ui.text(title.to_string()).font_bold();
        ui.column().w_fill().gap(8).mt(12).children(f);
    });
}

/// One official `SettingsField`: a 13px label, optional 11px hint 2px below it
/// and the control 6px under the label/hint.
fn prefs_field<'a>(ui: &mut Ui<'a>, label: &str, hint: Option<&str>, f: impl FnOnce(&mut Ui<'a>)) {
    ui.column().w_fill().children(|ui| {
        ui.text(label.to_string());
        if let Some(hint) = hint {
            ui.text(hint.to_string()).text_size(11.0).muted().mt(2);
        }
        ui.row().w_fill().mt(6).items_center().children(f);
    });
}

impl ApicatApp {
    pub(crate) fn open_settings(&mut self, ui: &mut Ui<'_>, target: SettingsTarget) {
        let (name, defaults, http_version, location, stats, proxy, certs, stored_cookies) =
            match &target {
                SettingsTarget::Collection => {
                    let Some(collection) = self.collection.as_ref() else {
                        return;
                    };
                    (
                        collection.config.name.clone(),
                        collection.defaults.clone(),
                        collection.config.http_version().unwrap_or("").to_string(),
                        collection.root.clone(),
                        (
                            all_requests(collection).len(),
                            count_folders(&collection.items),
                            collection.environments.len(),
                        ),
                        collection.config.proxy.clone().unwrap_or_default(),
                        collection
                            .config
                            .client_certificates
                            .clone()
                            .unwrap_or_default(),
                        cookies::list(&collection.root),
                    )
                }
                SettingsTarget::Folder(path) => {
                    let Some(item) = self
                        .collection
                        .as_ref()
                        .and_then(|collection| collection.find(path))
                    else {
                        return;
                    };
                    (
                        item.name.clone(),
                        item.defaults.clone(),
                        String::new(),
                        path.clone(),
                        (0, 0, 0),
                        ProxyConfig::default(),
                        ClientCertificateSettings::default(),
                        Vec::new(),
                    )
                }
            };
        let is_collection = matches!(target, SettingsTarget::Collection);
        self.settings_target = Some(target);
        // The dialog renders through `ui.dialog`, which shows only an open
        // key, so opening it here is what makes the settings visible.
        ui.open_dialog("settings-dialog");
        // Official collection settings open on Overview, folders on Headers.
        self.settings_tab = if is_collection { 0 } else { 1 };
        self.settings_script_tab = 0;
        self.settings_tag_input.clear();
        self.settings_docs_preview = true;
        self.settings_docs_editor.reset();
        self.settings_name = name;
        self.settings_defaults = defaults;
        self.settings_http_version = http_version;
        self.settings_location = location;
        self.settings_stats = stats;
        self.settings_proxy_port = proxy.port.map(|port| port.to_string()).unwrap_or_default();
        self.settings_proxy = proxy;
        self.settings_certs = certs;
        self.settings_cookies = stored_cookies;
    }

    /// Saves the settings dialog back to collection.bru / folder.bru.
    pub(crate) fn save_settings(&mut self) -> bool {
        self.settings_defaults.name = self.settings_name.clone();
        // Empty auth fields are form placeholders from the render, not data.
        self.settings_defaults
            .auth_fields
            .retain(|field| !field.value.is_empty());
        let Some(target) = self.settings_target.clone() else {
            return false;
        };
        let result = match target {
            SettingsTarget::Collection => {
                let Some(collection) = self.collection.as_ref() else {
                    return false;
                };
                let root = collection.root.clone();
                let mut config = collection.config.clone();
                config.name = self.settings_name.trim().to_string();
                let mut proxy = self.settings_proxy.clone();
                proxy.port = self.settings_proxy_port.trim().parse::<u16>().ok();
                let proxy_is_default = !proxy.enabled
                    && proxy.hostname.trim().is_empty()
                    && proxy.bypass_proxy.trim().is_empty()
                    && !proxy.auth.enabled
                    && proxy.auth.username.is_empty();
                config.proxy = if proxy_is_default && collection.config.proxy.is_none() {
                    None
                } else {
                    Some(proxy)
                };
                config.client_certificates = if self.settings_certs.certs.is_empty()
                    && collection.config.client_certificates.is_none()
                {
                    None
                } else {
                    Some(self.settings_certs.clone())
                };
                // The official bruno.json stores the collection's HTTP version
                // in requestSettings.http.httpVersion (auto / "1.1" / "2");
                // inherit omits the slot, and the legacy `http` field is
                // migrated away.
                let version =
                    apicat_core::model::normalize_http_version(&self.settings_http_version);
                let mut settings = config.request_settings.take().unwrap_or_default();
                settings.http = version.map(|version| apicat_core::model::HttpSettings {
                    version: Some(version.to_string()),
                });
                config.request_settings = if settings.http.is_none()
                    && settings.graphql.is_none()
                    && settings.extra.is_empty()
                {
                    None
                } else {
                    Some(settings)
                };
                config.http = None;
                rename_collection(&root, &self.settings_name)
                    .and_then(|()| {
                        save_defaults(&collection_file(&root), &self.settings_defaults, true)
                    })
                    .and_then(|()| save_collection_config(&root, &config))
            }
            SettingsTarget::Folder(path) => {
                save_defaults(&folder_file(&path), &self.settings_defaults, false)
            }
        };
        match result {
            Ok(()) => {
                self.reload_collection();
                self.set_status(tr("Settings saved"), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not save settings: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }
}

impl ApicatApp {
    pub(crate) fn dialogs(&mut self, ui: &mut Ui<'_>) {
        self.new_item_dialog(ui);
        self.new_collection_dialog(ui);
        self.switch_collection_dialog(ui);
        self.import_url_dialog(ui);
        self.rename_env_dialog(ui);
        self.history_sheet(ui);
        self.response_fields_sheet(ui);
        self.cookie_manager_sheet(ui);
        self.cookie_confirm_dialogs(ui);
        self.global_search_dialog(ui);
        self.close_tab_dialog(ui);
        self.rename_item_dialog(ui);
        self.delete_item_dialog(ui);
        self.settings_dialog(ui);
        self.git_dialog(ui);
        self.discard_changes_dialog(ui);
        self.delete_env_dialog(ui);
        self.preferences_dialog(ui);
        self.generate_code_dialog(ui);
        self.run_config_dialog(ui);
        self.input_required_dialog(ui);
        self.set_as_variable_dialog(ui);
        self.global_envs_dialog(ui);
        self.save_transient_dialog(ui);
        self.save_example_dialog(ui);
    }

    fn switch_collection_dialog(&mut self, ui: &mut Ui<'_>) {
        let Some(target) = self.pending_collection.clone() else {
            if ui.is_dialog_open("switch-collection") {
                ui.close_dialog("switch-collection");
            }
            return;
        };
        if !ui.is_dialog_open("switch-collection") {
            ui.open_dialog("switch-collection");
        }
        let name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Collection");
        let mut choice = 0usize;
        ui.dialog("switch-collection")
            .title(tr("Unsaved changes"))
            .children(|ui| {
                ui.text(
                    tr("Save open requests before switching to {name}?").replace("{name}", name),
                );
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        choice = 3;
                    }
                    if ui.button(tr("Discard and switch")).danger().clicked() {
                        choice = 2;
                    }
                    if ui
                        .button(tr("Save and switch"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        choice = 1;
                    }
                });
            });
        match choice {
            1 => {
                self.resolve_collection_switch(true);
                if self.pending_collection.is_none() {
                    ui.close_dialog("switch-collection");
                }
            }
            2 => {
                self.resolve_collection_switch(false);
                ui.close_dialog("switch-collection");
            }
            3 => {
                self.pending_collection = None;
                self.pending_request_after_collection = None;
                ui.close_dialog("switch-collection");
            }
            _ => {}
        }
    }

    /// Opens the Generate Code dialog for `path`, using the editor's unsaved
    /// request when it is open.
    pub(crate) fn open_generate_code(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
        self.generate_code_path = Some(path);
        self.refresh_generate_code();
        ui.open_dialog("generate-code");
    }

    fn refresh_generate_code(&mut self) {
        let Some(path) = self.generate_code_path.clone() else {
            return;
        };
        let Some(collection) = self.collection.as_ref() else {
            return;
        };
        let request = self
            .editors
            .iter()
            .find(|editor| editor.path == path)
            .map(|editor| editor.request.clone())
            .or_else(|| collection.find(&path).and_then(|item| item.request.clone()));
        let Some(request) = request else {
            return;
        };
        let targets = apicat_core::codegen::Target::ALL;
        let target = targets[self.generate_code_target.min(targets.len() - 1)];
        self.generate_code_text = apicat_core::codegen::generate(
            target,
            collection,
            &path,
            &request,
            self.environment.as_deref(),
            self.generate_code_interpolate,
        );
    }

    pub(crate) fn generate_code_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("generate-code") {
            self.generate_code_path = None;
            return;
        }
        let labels: Vec<(usize, String)> = apicat_core::codegen::Target::ALL
            .iter()
            .enumerate()
            .map(|(index, target)| (index, target.label().to_string()))
            .collect();
        let mut changed = false;
        let mut copy = false;
        let mut close = false;
        ui.dialog("generate-code")
            .title(tr("Generate Code"))
            .children(|ui| {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    if ui
                        .select(&mut self.generate_code_target, &labels)
                        .w_fill()
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .checkbox(
                            &mut self.generate_code_interpolate,
                            tr("Interpolate variables"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                let targets = apicat_core::codegen::Target::ALL;
                let kind =
                    targets[self.generate_code_target.min(targets.len() - 1)].highlight_kind();
                crate::code_editor::code_preview(ui, &self.generate_code_text, kind);
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Copy")).small().icon(IconName::Copy).clicked() {
                        copy = true;
                    }
                    if ui.button(tr("Close")).ghost().clicked() {
                        close = true;
                    }
                });
            });
        if copy {
            ui.copy_text(self.generate_code_text.clone());
            self.set_status(tr("Copied to clipboard"), false);
        }
        if changed {
            self.refresh_generate_code();
        }
        if close {
            self.generate_code_path = None;
            ui.close_dialog("generate-code");
        }
    }

    pub(crate) fn rename_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("rename-item") {
            self.pending_rename = None;
            return;
        }
        let Some((_path, is_folder)) = self.pending_rename.clone() else {
            ui.close_dialog("rename-item");
            return;
        };
        let mut rename = false;
        let mut cancel = false;
        ui.dialog("rename-item")
            .title(if is_folder {
                tr("Rename folder")
            } else {
                tr("Rename request")
            })
            .children(|ui| {
                ui.text_input(&mut self.rename_name).w_fill();
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Rename")).primary().clicked() {
                        rename = true;
                    }
                });
            });
        if cancel {
            self.pending_rename = None;
            ui.close_dialog("rename-item");
        }
        if rename && self.apply_rename() {
            self.pending_rename = None;
            ui.close_dialog("rename-item");
        }
    }

    pub(crate) fn delete_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("delete-item") {
            self.pending_delete = None;
            return;
        }
        let Some((path, is_folder)) = self.pending_delete.clone() else {
            ui.close_dialog("delete-item");
            return;
        };
        let name = self.display_name(&path);
        let mut delete = false;
        let mut cancel = false;
        ui.dialog("delete-item")
            .title(if is_folder {
                tr("Delete folder")
            } else {
                tr("Delete request")
            })
            .children(|ui| {
                if is_folder {
                    ui.text(
                        tr("Delete the folder {name} and everything in it?")
                            .replace("{name}", &name),
                    );
                } else {
                    ui.text(tr("Delete the request {name}?").replace("{name}", &name));
                }
                ui.text(tr("This cannot be undone.")).muted().text_sm();
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Delete")).danger().clicked() {
                        delete = true;
                    }
                });
            });
        if cancel {
            self.pending_delete = None;
            ui.close_dialog("delete-item");
        }
        if delete && self.apply_delete() {
            self.pending_delete = None;
            ui.close_dialog("delete-item");
        }
    }

    /// Collection and folder settings: headers, auth, vars, scripts, tests
    /// and docs, persisted to collection.bru / folder.bru.
    pub(crate) fn settings_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.settings_target.is_none() {
            return;
        }
        let title = match &self.settings_target {
            Some(SettingsTarget::Collection) => tr("Collection settings").to_string(),
            Some(SettingsTarget::Folder(path)) => trf(
                "Folder settings: {name}",
                &[("name", &self.display_name(path))],
            ),
            None => return,
        };
        let scope_settings_note =
            if matches!(self.settings_target, Some(SettingsTarget::Collection)) {
                tr("Stored in the collection settings file.")
            } else {
                tr("Stored in the folder settings file.")
            };
        let mut save = false;
        let mut close = false;
        // A folder inheriting the collection's auth can jump to the collection
        // settings Auth tab from the read-only source label.
        let mut switch_to_collection_auth = false;
        let is_collection = matches!(self.settings_target, Some(SettingsTarget::Collection));
        let collection_root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone());
        ui.dialog("settings-dialog").title(title).children(|ui| {
            let tabs = settings_tabs(is_collection);
            scrollable_tabs(ui, &mut self.settings_tab, &tabs);
            ui.separator();
            let defaults = &mut self.settings_defaults;
            match self.settings_tab {
                0 => {
                    ui.text(tr("Name")).text_sm().muted().font_bold();
                    ui.text_input(&mut self.settings_name).w_fill();
                    if is_collection {
                        ui.separator();
                        ui.text(tr("Location")).text_sm().muted().font_bold();
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(self.settings_location.display().to_string())
                                .text_sm()
                                .muted()
                                .truncate();
                            if ui.button(tr("Copy path")).small().outline().clicked() {
                                ui.copy_text(self.settings_location.display().to_string());
                            }
                        });
                        ui.separator();
                        ui.text(tr("Metadata")).text_sm().muted().font_bold();
                        if let Some(collection) = self.collection.as_ref() {
                            let format =
                                if apicat_core::collection::yaml_collection_file(&collection.root)
                                    .is_some()
                                {
                                    "opencollection.yml"
                                } else {
                                    "bruno.json"
                                };
                            for (label, value) in [
                                (tr("Format"), format.to_string()),
                                (tr("Version"), collection.config.version.clone()),
                                (tr("Type"), collection.config.kind.clone()),
                            ] {
                                ui.row().w_fill().gap(8).children(|ui| {
                                    ui.text(label).text_sm().muted().w(120);
                                    ui.text(if value.is_empty() {
                                        "-".to_string()
                                    } else {
                                        value
                                    })
                                    .text_sm()
                                    .mono();
                                });
                            }
                        }
                        ui.separator();
                        let (requests, folders, envs) = self.settings_stats;
                        ui.row().w_fill().gap(28).children(|ui| {
                            for (label, value) in [
                                (tr("Requests"), requests),
                                (tr("Folders"), folders),
                                (tr("Environments"), envs),
                            ] {
                                ui.column().gap(2).children(|ui| {
                                    ui.text(format_args!("{value}")).font_bold();
                                    ui.text(label).text_sm().muted();
                                });
                            }
                        });
                        ui.separator();
                        ui.row().w_fill().items_center().children(|ui| {
                            ui.text(tr("Docs")).text_sm().muted().font_bold();
                            ui.spacer();
                            docs_toggle(ui, &mut self.settings_docs_preview);
                        });
                        if self.settings_docs_preview {
                            // 150px keeps the whole Overview dialog inside the
                            // window after the official 32px footer gap.
                            let editor_state = &mut self.settings_docs_editor;
                            ui.scroll().w_fill().h(150).children(|ui| {
                                docs_editor(ui, &mut defaults.docs, editor_state);
                            });
                        } else {
                            ui.text_input(&mut defaults.docs).multiline(8).w_fill();
                        }
                    } else {
                        ui.text(scope_settings_note).text_sm().muted();
                    }
                }
                1 => {
                    kv_table(ui, &mut defaults.headers, tr("Name"), tr("Value"));
                }
                2 => {
                    ui.text(if is_collection {
                        tr("Configures authentication for the entire collection. This applies to all requests using the Inherit option in the Auth tab.")
                    } else {
                        tr("Configures authentication for the entire folder. This applies to all requests using the Inherit option in the Auth tab.")
                    })
                    .text_size(11.0)
                    .muted()
                    .mb(16);
                    // The collection is the chain root: nothing to inherit
                    // from. A folder inherits the collection's auth.
                    let inherited = if is_collection {
                        None
                    } else {
                        self.collection.as_ref().map(|collection| {
                            let defaults = &collection.defaults;
                            InheritedAuthInfo {
                                source: tr("Collection").to_string(),
                                mode: if defaults.auth_mode == AuthMode::Inherit {
                                    AuthMode::None
                                } else {
                                    defaults.auth_mode
                                },
                                fields: defaults.auth_fields.clone(),
                                extra_auth: defaults.extra_auth.clone(),
                                folder_path: None,
                            }
                        })
                    };
                    let action = auth_editor(
                        ui,
                        &mut defaults.auth_mode,
                        &mut defaults.auth_fields,
                        &mut self.auth_visible,
                        &mut self.auth_oauth2_tab,
                        &mut self.auth_oauth1_advanced,
                        &mut defaults.extra_auth,
                        AuthEditorOptions {
                            inherited: inherited.as_ref(),
                            allowed: if is_collection {
                                Some(COLLECTION_AUTH_MODES.as_slice())
                            } else {
                                None
                            },
                            request_url: None,
                            websocket: false,
                        },
                    );
                    if action.open_settings && !is_collection {
                        switch_to_collection_auth = true;
                    }
                    if action.upload_oauth1_key {
                        ui.show_file_dialog(
                            "oauth1-key-settings",
                            FileDialog::open_file().title(tr("Select File")),
                        );
                    }
                }
                3 => {
                    ui.text(tr("Pre Request")).text_sm().muted().font_bold();
                    kv_table(ui, &mut defaults.vars_pre, tr("Name"), tr("Value"));
                    ui.separator();
                    ui.text(tr("Post Response")).text_sm().muted().font_bold();
                    kv_table(ui, &mut defaults.vars_post, tr("Name"), tr("Expr"));
                }
                4 => {
                    let tabs = vec![
                        (0usize, tr("Pre Request").to_string()),
                        (1, tr("Post Response").to_string()),
                    ];
                    ui.tabs(&mut self.settings_script_tab, &tabs).line();
                    match self.settings_script_tab {
                        0 => {
                            ui.text_input(&mut defaults.script_pre)
                                .multiline(12)
                                .w_fill();
                        }
                        _ => {
                            ui.text_input(&mut defaults.script_post)
                                .multiline(12)
                                .w_fill();
                        }
                    }
                }
                5 => {
                    ui.text_input(&mut defaults.tests).multiline(12).w_fill();
                }
                6 => {
                    // Docs open rendered, like the request Docs tab; the mode
                    // switch sits at the top right, as in the official pane.
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.spacer();
                        docs_toggle(ui, &mut self.settings_docs_preview);
                    });
                    if self.settings_docs_preview {
                        let editor_state = &mut self.settings_docs_editor;
                        ui.scroll().w_fill().h(320).children(|ui| {
                            docs_editor(ui, &mut defaults.docs, editor_state);
                        });
                    } else {
                        ui.text_input(&mut defaults.docs).multiline(14).w_fill();
                    }
                }
                _ => {
                    if is_collection {
                        network_settings(
                            ui,
                            &mut self.settings_http_version,
                            &self.settings.http_version,
                            &mut self.settings_proxy,
                            &mut self.settings_proxy_port,
                            &mut self.settings_certs,
                            &mut self.settings_cookies,
                            collection_root.as_deref(),
                        );
                    } else {
                        ui.text(tr("Configure settings for this folder."))
                            .text_sm()
                            .muted();
                        ui.text(tr("Tags")).text_sm().muted().font_bold();
                        tags_editor(
                            ui,
                            &mut self.settings_defaults.tags,
                            &mut self.settings_tag_input,
                        );
                    }
                }
            }
            ui.row().justify_end().gap(8).mt(16).children(|ui| {
                if ui.button(tr("Cancel")).ghost().clicked() {
                    close = true;
                }
                if ui
                    .button(tr("Save"))
                    .primary()
                    .icon(IconName::Save)
                    .clicked()
                {
                    save = true;
                }
            });
        });
        if switch_to_collection_auth {
            self.open_settings(ui, SettingsTarget::Collection);
            self.settings_tab = 2;
        }
        if save && self.save_settings() {
            self.settings_target = None;
            ui.close_dialog("settings-dialog");
        }
        if close {
            self.settings_target = None;
            ui.close_dialog("settings-dialog");
        }
    }

    pub(crate) fn preferences_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("preferences") {
            self.keybinding_edit = None;
            self.keybinding_conflict = None;
            self.prefs_themes_loaded = false;
            return;
        }
        let mut close = false;
        ui.dialog("preferences")
            .title(tr("Preferences"))
            .children(|ui| {
                let tabs = prefs_tabs();
                ui.tabs(&mut self.prefs_tab, &tabs).line();
                ui.separator();
                match self.prefs_tab {
                    // General is the tallest tab: scroll it inside a bounded
                    // body so the tabs and Close footer stay visible instead
                    // of scrolling the whole dialog.
                    0 => {
                        let body_h = (ui.window_size().1 - 260.0).max(200.0);
                        ui.scroll().w_fill().h(body_h).gap(16).children(|ui| {
                            self.prefs_general(ui);
                        });
                    }
                    1 => self.prefs_themes(ui),
                    2 => self.prefs_display(ui),
                    3 => self.prefs_keybindings(ui),
                    _ => self.prefs_about(ui),
                }
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Close")).ghost().clicked() {
                        close = true;
                    }
                });
            });
        self.record_keybinding(ui);
        if close {
            self.keybinding_edit = None;
            self.keybinding_conflict = None;
            ui.close_dialog("preferences");
        }
    }

    /// Reads the shortcut the user pressed while a binding is being
    /// recorded. Esc cancels, Backspace restores the default, and a
    /// combination another action already uses is refused.
    fn record_keybinding(&mut self, ui: &mut Ui<'_>) {
        let Some(action) = self.keybinding_edit else {
            return;
        };
        let Some(shortcut) = crate::keybindings::shortcut_from_input(ui.input()) else {
            return;
        };
        if shortcut.key == cpui::KeyCode::Named(cpui::Key::Escape) {
            self.keybinding_edit = None;
            self.keybinding_conflict = None;
            return;
        }
        if shortcut.key == cpui::KeyCode::Named(cpui::Key::Backspace) {
            self.settings.keybindings.reset(action);
            self.keybinding_edit = None;
            self.keybinding_conflict = None;
            let _ = self.settings.save();
            return;
        }
        let Some(text) = crate::keybindings::text(shortcut) else {
            return;
        };
        if let Some(other) = self.settings.keybindings.conflict(action, &text) {
            self.keybinding_conflict = Some(other);
            return;
        }
        self.settings.keybindings.set(action, &text);
        self.keybinding_edit = None;
        self.keybinding_conflict = None;
        let _ = self.settings.save();
    }

    pub(crate) fn prefs_general(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("General Settings")).text_sm().muted();
        prefs_group(ui, tr("Requests"), true, |ui| {
            ui.column().w_fill().children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("HTTP Version"));
                    ui.text(tr("Beta")).text_sm().muted();
                });
                ui.text(tr("Select the HTTP version to use for sending the request"))
                    .text_size(11.0)
                    .muted()
                    .mt(2);
                ui.row().w_fill().mt(6).items_center().children(|ui| {
                    let versions = ["auto", "1.1", "2"];
                    let labels: Vec<(usize, String)> = [
                        tr("Auto").to_string(),
                        "HTTP/1.1".to_string(),
                        "HTTP/2".to_string(),
                    ]
                    .into_iter()
                    .enumerate()
                    .collect();
                    let current =
                        apicat_core::model::normalize_http_version(&self.settings.http_version)
                            .unwrap_or("1.1");
                    let mut version_index = versions
                        .iter()
                        .position(|version| *version == current)
                        .unwrap_or(1);
                    if ui.select(&mut version_index, &labels).w(224).changed() {
                        self.settings.http_version = versions[version_index].to_string();
                        let _ = self.settings.save();
                    }
                });
            });
            prefs_field(ui, tr("Request Timeout (ms)"), None, |ui| {
                let mut timeout = self.settings.request_timeout_ms.to_string();
                if ui
                    .text_input(&mut timeout)
                    .placeholder("0")
                    .w(224)
                    .changed()
                {
                    if let Ok(value) = timeout.trim().parse::<u64>() {
                        self.settings.request_timeout_ms = value;
                        let _ = self.settings.save();
                    }
                }
            });
        });
        prefs_group(ui, tr("Certificates"), false, |ui| {
            let mut verify_tls = self.settings.verify_tls;
            if ui
                .switch(&mut verify_tls, tr("SSL/TLS Certificate Verification"))
                .changed()
            {
                self.settings.verify_tls = verify_tls;
                let _ = self.settings.save();
            }
        });
        prefs_group(ui, tr("Cookies & Authorization"), false, |ui| {
            let mut store_cookies = self.settings.store_cookies;
            if ui
                .switch(&mut store_cookies, tr("Store Cookies automatically"))
                .changed()
            {
                self.settings.store_cookies = store_cookies;
                let _ = self.settings.save();
            }
            let mut send_cookies = self.settings.send_cookies;
            if ui
                .switch(&mut send_cookies, tr("Send Cookies automatically"))
                .changed()
            {
                self.settings.send_cookies = send_cookies;
                let _ = self.settings.save();
            }
        });
        prefs_group(ui, tr("Auto Save"), false, |ui| {
            let mut auto_save = self.settings.auto_save;
            if ui.switch(&mut auto_save, tr("Enable Auto Save")).changed() {
                self.settings.auto_save = auto_save;
                let _ = self.settings.save();
            }
            let auto_save_enabled = self.settings.auto_save;
            prefs_field(ui, tr("Auto Save Delay (ms)"), None, |ui| {
                let mut delay = self.settings.auto_save_delay_ms.to_string();
                if ui
                    .text_input(&mut delay)
                    .placeholder("1500")
                    .w(224)
                    .disabled(!auto_save_enabled)
                    .changed()
                {
                    if let Ok(value) = delay.trim().parse::<u64>() {
                        self.settings.auto_save_delay_ms = value.clamp(200, 60_000);
                        let _ = self.settings.save();
                    }
                }
            });
        });
        prefs_group(ui, tr("Application"), false, |ui| {
            prefs_field(ui, tr("Language"), None, |ui| {
                let options: Vec<(UiLanguage, String)> = UiLanguage::ALL
                    .iter()
                    .map(|mode| {
                        (
                            *mode,
                            match mode {
                                UiLanguage::System => tr("System").to_string(),
                                UiLanguage::English => tr("English").to_string(),
                                UiLanguage::SimplifiedChinese => tr("简体中文").to_string(),
                                UiLanguage::TraditionalChinese => tr("繁體中文").to_string(),
                            },
                        )
                    })
                    .collect();
                if ui
                    .select(&mut self.settings.language, &options)
                    .w(224)
                    .changed()
                {
                    let _ = self.settings.save();
                }
            });
            let mut open_first = self.settings.open_first_request;
            if ui
                .switch(
                    &mut open_first,
                    tr("Open the first request when a collection loads"),
                )
                .changed()
            {
                self.settings.open_first_request = open_first;
                let _ = self.settings.save();
            }
            let data_dir = History::path()
                .parent()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            let stored = trf("Stored in {path}", &[("path", &data_dir)]);
            prefs_field(ui, tr("History"), Some(&stored), |ui| {
                if ui.button(tr("Clear request history")).danger().clicked() {
                    self.history.clear();
                    let _ = self.history.save();
                    self.set_status(tr("Request history cleared"), false);
                }
            });
        });
    }

    pub(crate) fn prefs_themes(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("Appearance")).text_sm().muted().font_bold();
        let options: Vec<(AppearanceMode, &str)> = AppearanceMode::ALL
            .iter()
            .map(|mode| (*mode, tr(mode.label())))
            .collect();
        if ui
            .select(&mut self.settings.appearance, &options)
            .w_fill()
            .changed()
        {
            let _ = self.settings.save();
        }
        ui.separator();
        // Load the theme files once when the tab opens, so newly dropped
        // files show up without a disk read on every frame.
        if !self.prefs_themes_loaded {
            self.theme_set = ThemeSet::load(&themes_dir());
            self.prefs_themes_loaded = true;
        }
        ui.text(tr("Light Theme")).text_sm().muted().font_bold();
        let light: Vec<(String, String)> = theme_entries(&self.theme_set, false)
            .into_iter()
            .map(|entry| (entry.id.clone(), entry.name.clone()))
            .collect();
        let light_ref: Vec<(String, &str)> = light
            .iter()
            .map(|(id, name)| (id.clone(), name.as_str()))
            .collect();
        if ui
            .select(&mut self.settings.light_theme, &light_ref)
            .w_fill()
            .changed()
        {
            self.theme_dirty = true;
            let _ = self.settings.save();
        }
        ui.text(tr("Dark Theme")).text_sm().muted().font_bold();
        let dark: Vec<(String, String)> = theme_entries(&self.theme_set, true)
            .into_iter()
            .map(|entry| (entry.id.clone(), entry.name.clone()))
            .collect();
        let dark_ref: Vec<(String, &str)> = dark
            .iter()
            .map(|(id, name)| (id.clone(), name.as_str()))
            .collect();
        if ui
            .select(&mut self.settings.dark_theme, &dark_ref)
            .w_fill()
            .changed()
        {
            self.theme_dirty = true;
            let _ = self.settings.save();
        }
        ui.separator();
        let dir = themes_dir();
        let effective_dark = ui.theme().is_dark();
        let slot_id = if effective_dark {
            self.settings.dark_theme.clone()
        } else {
            self.settings.light_theme.clone()
        };
        let slot_entry = self.theme_set.entry(&slot_id, effective_dark);
        if ui
            .button(tr("New theme file..."))
            .small()
            .outline()
            .icon(IconName::Plus)
            .clicked()
        {
            match create_theme_file(&dir, "My Theme", &slot_entry.id) {
                Ok((id, path)) => {
                    if effective_dark {
                        self.settings.dark_theme = id.clone();
                    } else {
                        self.settings.light_theme = id.clone();
                    }
                    let _ = self.settings.save();
                    self.theme_dirty = true;
                    self.prefs_themes_loaded = false;
                    self.set_status(
                        trf(
                            "Created theme file {path}",
                            &[("path", &path.display().to_string())],
                        ),
                        false,
                    );
                }
                Err(error) => self.set_status(
                    trf(
                        "Could not create theme: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                ),
            }
        }
        if ui
            .button(tr("Import VS Code theme..."))
            .small()
            .outline()
            .icon(IconName::FileOpen)
            .clicked()
        {
            ui.show_file_dialog(
                "import-theme",
                FileDialog::open_file()
                    .title(tr("Import VS Code theme"))
                    .filter("VS Code theme", &["json"]),
            );
        }
        ui.text(trf(
            "Themes folder: {path}",
            &[("path", &dir.display().to_string())],
        ))
        .text_sm()
        .muted();
        if ui.button(tr("Copy folder path")).small().ghost().clicked() {
            ui.copy_text(dir.display().to_string());
            self.set_status(tr("Themes folder path copied"), false);
        }
    }

    pub(crate) fn prefs_display(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("Display")).text_sm().muted();
        prefs_group(ui, tr("Layout"), true, |ui| {
            let mut horizontal = self.settings.horizontal_layout;
            if ui
                .checkbox(
                    &mut horizontal,
                    tr("Place the response beside the request (horizontal)"),
                )
                .changed()
            {
                self.settings.horizontal_layout = horizontal;
                self.layout_horizontal = horizontal;
                let _ = self.settings.save();
            }
        });
        // Reading the installed fonts opens every font file, so it runs once,
        // off the interface thread.
        if self.code_fonts.is_none() && self.code_font_rx.is_none() {
            let (sender, receiver) = mpsc::channel();
            self.code_font_rx = Some(receiver);
            let waker = ui.waker();
            std::thread::spawn(move || {
                let names: Vec<String> = cpui_render::installed_fonts()
                    .iter()
                    .filter(|family| family.monospaced)
                    .map(|family| family.name.clone())
                    .collect();
                let _ = sender.send(names);
                waker.wake();
            });
        }
        let fonts_read = self
            .code_font_rx
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok());
        if let Some(names) = fonts_read {
            self.code_fonts = Some(names);
            self.code_font_rx = None;
        }
        prefs_group(ui, tr("Font"), false, |ui| {
            prefs_field(ui, tr("Font Size"), None, |ui| {
                let font_size = &mut self.settings.font_size;
                if ui.slider(font_size, 12.0..=16.0).w(240).changed() {
                    self.theme_dirty = true;
                    let _ = self.settings.save();
                }
                ui.text(format_args!("{:.0} px", self.settings.font_size))
                    .text_sm()
                    .muted();
            });
            prefs_field(
                ui,
                tr("Code Editor Font"),
                Some(tr("The code font changes the next time the app starts.")),
                |ui| {
                    // The font in use stays listed even when it is gone from the
                    // system, so the picker keeps showing it.
                    let mut options: Vec<(String, String)> =
                        vec![(String::new(), tr("Default").to_string())];
                    for name in self.code_fonts.iter().flatten() {
                        options.push((name.clone(), name.clone()));
                    }
                    let in_use = self.settings.code_font.clone();
                    if !in_use.is_empty() && !options.iter().any(|(value, _)| *value == in_use) {
                        options.push((in_use.clone(), in_use));
                    }
                    if ui
                        .select(&mut self.settings.code_font, &options)
                        .w(240)
                        .changed()
                    {
                        let _ = self.settings.save();
                    }
                },
            );
        });
        prefs_group(ui, tr("Zoom"), false, |ui| {
            prefs_field(ui, tr("Interface Zoom"), None, |ui| {
                let mut zoom = self.settings.zoom;
                if ui.slider(&mut zoom, ZOOM_MIN..=ZOOM_MAX).w(240).changed() {
                    self.settings.zoom = Settings::clamp_zoom(zoom);
                    let _ = self.settings.save();
                }
                ui.text(format_args!("{:.0}%", self.settings.zoom * 100.0))
                    .text_sm()
                    .muted();
            });
        });
        ui.row().w_fill().justify_end().mt(16).children(|ui| {
            if ui.button(tr("Reset to defaults")).outline().clicked() {
                let defaults = Settings::default();
                self.settings.appearance = defaults.appearance;
                self.settings.language = defaults.language;
                self.settings.light_theme = defaults.light_theme;
                self.settings.dark_theme = defaults.dark_theme;
                self.settings.font_size = defaults.font_size;
                self.settings.horizontal_layout = defaults.horizontal_layout;
                self.settings.open_first_request = defaults.open_first_request;
                self.settings.auto_save = defaults.auto_save;
                self.settings.auto_save_delay_ms = defaults.auto_save_delay_ms;
                self.settings.zoom = defaults.zoom;
                self.settings.code_font = defaults.code_font.clone();
                self.layout_horizontal = defaults.horizontal_layout;
                self.theme_dirty = true;
                let _ = self.settings.save();
                self.set_status(tr("Preferences reset to defaults"), false);
            }
        });
    }

    pub(crate) fn prefs_keybindings(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.text(tr(
            "Click a shortcut to record a new combination. Esc cancels, Backspace restores the default.",
        ))
        .text_size(11.0)
        .muted();
        ui.separator();
        // Official keybindings table rhythm: 30px rows grouped by section,
        // scrolling inside a bounded list so the dialog tabs and the footer
        // stay in view.
        let body_h = (ui.window_size().1 - 370.0).max(180.0);
        ui.scroll().w_fill().h(body_h).gap(2).children(|ui| {
            let mut section = "";
            let mut first_section = true;
            for action in apicat_core::keybindings::Action::ALL {
                if action.section() != section {
                    section = action.section();
                    if !first_section {
                        ui.row().w_fill().h(8).children(|_| {});
                    }
                    first_section = false;
                    ui.text(tr(section)).text_sm().muted().font_bold().mt(6);
                }
                let binding = self.settings.keybindings.binding(action).to_string();
                let editing = self.keybinding_edit == Some(action);
                let label = tr(action.label()).to_string();
                ui.row()
                    .w_fill()
                    .gap(10)
                    .items_center()
                    .py(3)
                    .children(|ui| {
                        ui.text(label).text_sm().w(190);
                        if editing {
                            ui.text(tr("Press the new shortcut..."))
                                .text_sm()
                                .text_color(t.accent)
                                .w(150);
                        } else {
                            let shown = crate::keybindings::binding_text(&binding);
                            ui.text(if shown.is_empty() {
                                tr("Not set").to_string()
                            } else {
                                shown
                            })
                            .mono()
                            .text_sm()
                            .font_bold()
                            .w(150);
                        }
                        if editing {
                            if ui.button(tr("Cancel")).small().outline().clicked() {
                                self.keybinding_edit = None;
                                self.keybinding_conflict = None;
                            }
                        } else {
                            if ui.button(tr("Change")).small().outline().clicked() {
                                self.keybinding_edit = Some(action);
                                self.keybinding_conflict = None;
                            }
                            if self.settings.keybindings.is_customized(action)
                                && ui.button(tr("Reset")).small().ghost().clicked()
                            {
                                self.settings.keybindings.reset(action);
                                let _ = self.settings.save();
                            }
                        }
                    });
                if editing {
                    if let Some(other) = self.keybinding_conflict {
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            ui.text(format_args!(
                                "{} {}",
                                tr("Already used by:"),
                                tr(other.label())
                            ))
                            .text_sm()
                            .text_color(t.danger);
                        });
                    }
                }
            }
        });
        ui.row().w_fill().justify_end().mt(16).children(|ui| {
            if ui.button(tr("Reset all shortcuts")).outline().clicked() {
                self.settings.keybindings.reset_all();
                self.keybinding_edit = None;
                self.keybinding_conflict = None;
                let _ = self.settings.save();
            }
        });
    }

    pub(crate) fn prefs_about(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.row().gap(14).items_center().children(|ui| {
            ui.image(&self.logo).w(63.0).h(56.0);
            ui.column().gap(2).children(|ui| {
                ui.text("APICat").font_bold().text_size(t.font_size + 4.0);
                ui.text(trf(
                    "Version {version}",
                    &[("version", env!("CARGO_PKG_VERSION"))],
                ))
                .text_sm()
                .muted();
            });
        });
        ui.separator();
        ui.text(tr(
            "APICat is a desktop API client: requests, folders, environments, scripts, tests and the runner, compatible with the official Bruno .bru format and OpenCollection YAML.",
        ))
        .text_sm()
        .muted();
        ui.text(tr("What is inside:")).text_sm().font_bold();
        for feature in [
            tr("Collections and requests in .bru or YAML, with folders, tags and request defaults"),
            tr(
                "Environments, variables and {{variable}} interpolation, including system variables",
            ),
            tr("Scripts and tests in JavaScript, assertions, and the collection runner"),
            tr("Code generation for curl, fetch, axios, Python, Go, Rust, Java, C#, PHP and Ruby"),
            tr("Git integration, Markdown documentation export, request history and global search"),
            tr(
                "Themes, dark and light appearance, and English, Simplified and Traditional Chinese",
            ),
        ] {
            ui.row().gap(8).items_center().children(|ui| {
                ui.text("\u{2022}").text_color(t.accent);
                ui.text(feature).text_sm();
            });
        }
        ui.separator();
        const REPOSITORY: &str = "https://github.com/yunluo/APICat";
        ui.row().gap(6).items_center().children(|ui| {
            ui.text(tr("Repository")).text_sm().muted().w(110.0);
            ui.text(REPOSITORY).mono().text_sm();
            if ui
                .button("")
                .icon(IconName::Copy)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Copy"))
                .clicked()
            {
                ui.copy_text(REPOSITORY);
                self.set_status(tr("Copied to clipboard"), false);
            }
        });
        ui.row().gap(6).items_center().children(|ui| {
            ui.text(tr("Developer")).text_sm().muted().w(110.0);
            ui.text("Pein").mono().text_sm();
        });
        ui.row().gap(6).items_center().children(|ui| {
            ui.text(tr("License")).text_sm().muted().w(110.0);
            ui.text("MIT").mono().text_sm();
        });
        ui.row().gap(6).items_center().children(|ui| {
            ui.text(tr("Built with")).text_sm().muted().w(110.0);
            ui.text("Rust \u{00b7} CPUI").mono().text_sm();
        });
        ui.text(tr("In the spirit of the official Bruno, usebruno.com."))
            .text_sm()
            .muted();
    }

    pub(crate) fn close_tab_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("close-tab") {
            self.pending_close = None;
            // A batch close asks about dirty tabs one at a time. Opening the
            // next prompt in the same frame as closing the previous one can be
            // lost, so continue from the next frame once the dialog is closed.
            if !self.close_batch.is_empty() {
                self.close_batch_step(ui);
            }
            return;
        }
        let Some(index) = self.pending_close else {
            ui.close_dialog("close-tab");
            return;
        };
        let Some(name) = self.editors.get(index).map(|e| e.request.name.clone()) else {
            self.pending_close = None;
            ui.close_dialog("close-tab");
            return;
        };
        let mut choice = 0usize;
        ui.dialog("close-tab")
            .title(tr("Unsaved changes"))
            .children(|ui| {
                ui.text(tr("Save changes to {name} before closing?").replace("{name}", &name));
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        choice = 3;
                    }
                    if ui.button(tr("Discard")).danger().clicked() {
                        choice = 2;
                    }
                    if ui
                        .button(tr("Save and close"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        choice = 1;
                    }
                });
            });
        // Escape or a click on the scrim dismisses the prompt and cancels the
        // rest of the batch close, just like Cancel.
        if ui.dialog_dismissed("close-tab") {
            self.pending_close = None;
            self.close_batch.clear();
            self.close_batch_keep = None;
            return;
        }
        match choice {
            1 => {
                if self.save_editor_at(index) {
                    self.close_tab_now(index);
                    self.pending_close = None;
                    if !self.close_batch.is_empty() {
                        self.close_batch.remove(0);
                    }
                    ui.close_dialog("close-tab");
                    self.continue_close_batch(ui);
                }
            }
            2 => {
                self.close_tab_now(index);
                self.pending_close = None;
                if !self.close_batch.is_empty() {
                    self.close_batch.remove(0);
                }
                ui.close_dialog("close-tab");
                self.continue_close_batch(ui);
            }
            3 => {
                self.pending_close = None;
                self.close_batch.clear();
                self.close_batch_keep = None;
                ui.close_dialog("close-tab");
            }
            _ => {}
        }
    }

    /// Continues closing a batch of tabs after the user answered the unsaved
    /// changes prompt.
    fn continue_close_batch(&mut self, ui: &mut Ui<'_>) {
        if !self.close_batch.is_empty() {
            self.close_batch_step(ui);
        }
    }

    /// The footer of the new-item dialogs: the official Options menu with
    /// the filesystem name toggle on the left, Cancel and Create on the
    /// right. Returns whether either button was pressed.
    fn new_item_footer(&mut self, ui: &mut Ui<'_>) -> (bool, bool) {
        let mut create = false;
        let mut cancel = false;
        // Official footer: 32px above the rows (mt-8) with the Options action as
        // a text link instead of a bordered small button.
        ui.row().w_fill().mt(16).items_center().children(|ui| {
            let options = ui
                .button(tr("Options"))
                .link()
                .icon_end(IconName::ChevronDown)
                .response();
            ui.dropdown_menu(&options).children(|ui| {
                let label = if self.new_item_show_filename {
                    tr("Hide Filesystem Name")
                } else {
                    tr("Show Filesystem Name")
                };
                if ui.menu_item(label).clicked() {
                    self.new_item_show_filename = !self.new_item_show_filename;
                    if self.new_item_show_filename && self.new_item_filename.trim().is_empty() {
                        self.new_item_filename = self.synced_file_name();
                    }
                }
            });
            ui.spacer();
            if ui.button(tr("Cancel")).ghost().clicked() {
                cancel = true;
            }
            if ui.button(tr("Create")).primary().clicked() {
                create = true;
            }
        });
        (create, cancel)
    }

    /// The new-request and new-folder dialogs, laid out as in the official
    /// app: a type choice, the name, its URL with the method, and the
    /// optional file name, with Options, Cancel and Create in the footer.
    pub(crate) fn new_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-item") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        if self.new_item_kind == 1 {
            ui.dialog("new-item")
                .title(tr("New Folder"))
                .children(|ui| {
                    let name = ui
                        .field(tr("Folder Name"))
                        .when(
                            !self.new_item_error.is_empty()
                                && self.new_item_error_field == FIELD_NAME,
                            |field| field.error(self.new_item_error.clone()),
                        )
                        .children(|ui| {
                            ui.text_input(&mut self.new_item_name)
                                .placeholder(tr("Folder Name"))
                                .w_fill()
                                .response()
                        });
                    if name.changed() {
                        if self.new_item_error_field == FIELD_NAME {
                            self.new_item_error.clear();
                        }
                        if !self.new_item_filename_custom {
                            self.new_item_filename = self.synced_file_name();
                        }
                    }
                    if name.submitted() {
                        create = true;
                    }
                    if self.new_item_focus {
                        ui.focus(&name);
                        self.new_item_focus = false;
                    }
                    if self.new_item_show_filename {
                        let directory = ui
                            .field(tr("Folder Name (on filesystem)"))
                            .when(
                                !self.new_item_error.is_empty()
                                    && self.new_item_error_field == FIELD_FILE_NAME,
                                |field| field.error(self.new_item_error.clone()),
                            )
                            .children(|ui| {
                                ui.text_input(&mut self.new_item_filename)
                                    .w_fill()
                                    .response()
                            });
                        if directory.changed() {
                            self.new_item_filename_custom = true;
                            if self.new_item_error_field == FIELD_FILE_NAME {
                                self.new_item_error.clear();
                            }
                        }
                    }
                    let (footer_create, footer_cancel) = self.new_item_footer(ui);
                    create |= footer_create;
                    cancel = footer_cancel;
                });
        } else {
            ui.dialog("new-item")
                .title(tr("New Request"))
                .children(|ui| {
                    let t = ui.theme();
                    // Fields use the official mt-4 rhythm (CPUI's dialog gap is
                    // already 16px); the dialog grows with the content instead
                    // of reserving a fixed minimum that left a large gap above
                    // the footer in the HTTP/WebSocket modes.
                    ui.column().w_fill().gap(16.0).children(|ui| {
                        let type_changed = ui.field(tr("Type")).children(|ui| {
                            ui.radio_group(&mut self.new_item_kind)
                                .horizontal()
                                .children(|group| {
                                    group.item(0usize, "HTTP");
                                    group.item(2, "WebSocket");
                                    group.item(3, tr("From cURL"));
                                })
                        });
                        if type_changed {
                            self.new_item_error.clear();
                        }
                        let name = ui
                            .field(tr("Request Name"))
                            .when(
                                !self.new_item_error.is_empty()
                                    && self.new_item_error_field == FIELD_NAME,
                                |field| field.error(self.new_item_error.clone()),
                            )
                            .children(|ui| {
                                ui.text_input(&mut self.new_item_name)
                                    .placeholder(tr("Request Name"))
                                    .w_fill()
                                    .response()
                            });
                        if name.changed() {
                            if self.new_item_error_field == FIELD_NAME {
                                self.new_item_error.clear();
                            }
                            if !self.new_item_filename_custom {
                                self.new_item_filename = self.synced_file_name();
                            }
                        }
                        if name.submitted() {
                            create = true;
                        }
                        if self.new_item_focus {
                            ui.focus(&name);
                            self.new_item_focus = false;
                        }
                        if self.new_item_show_filename {
                            let file = ui
                                .field(tr("File Name (on filesystem)"))
                                .when(
                                    !self.new_item_error.is_empty()
                                        && self.new_item_error_field == FIELD_FILE_NAME,
                                    |field| field.error(self.new_item_error.clone()),
                                )
                                .children(|ui| {
                                    ui.text_input(&mut self.new_item_filename)
                                        .w_fill()
                                        .response()
                                });
                            if file.changed() {
                                self.new_item_filename_custom = true;
                                if self.new_item_error_field == FIELD_FILE_NAME {
                                    self.new_item_error.clear();
                                }
                            }
                        }
                        let ws = self.new_item_kind == 2;
                        let from_curl = self.new_item_kind == 3;
                        if from_curl {
                            // The pasted command replaces the URL row, as in the
                            // official From cURL dialog.
                            let command = ui
                                .field(tr("cURL Command"))
                                .when(
                                    !self.new_item_error.is_empty()
                                        && self.new_item_error_field == FIELD_COMMAND,
                                    |field| field.error(self.new_item_error.clone()),
                                )
                                .children(|ui| {
                                    ui.text_input(&mut self.new_item_command)
                                        .placeholder("curl https://api.example.com/users")
                                        .multiline(3)
                                        .w_fill()
                                        .response()
                                });
                            if command.changed() && self.new_item_error_field == FIELD_COMMAND {
                                self.new_item_error.clear();
                            }
                        } else {
                            let method = METHODS[self.new_item_method.min(METHODS.len() - 1)];
                            ui.field(tr("URL")).children(|ui| {
                                // Official NewRequest: one 2.1rem bordered row
                                // with the method selector joined to the URL
                                // input (no gap between two separate frames).
                                ui.row()
                                    .w_fill()
                                    .h(32)
                                    .items_center()
                                    .bg(t.background)
                                    .border(1, t.border)
                                    .rounded(t.radius_lg)
                                    .overflow_hidden()
                                    .children(|ui| {
                                        if !ws {
                                            let (_, trigger) = ui
                                                .row()
                                                .h_fill()
                                                .px(8)
                                                .gap(4)
                                                .items_center()
                                                .hover(|style| style.bg(t.muted))
                                                .children_with_response(|ui| {
                                                    ui.text(method)
                                                        .text_sm()
                                                        .font_bold()
                                                        .text_color(method_color(&t, method));
                                                    ui.icon(IconName::ChevronDown)
                                                        .size(14)
                                                        .text_color(t.muted_foreground);
                                                });
                                            ui.dropdown_menu(&trigger).children(|ui| {
                                                for (index, option) in METHODS.iter().enumerate() {
                                                    let selected = index == self.new_item_method;
                                                    if ui
                                                        .menu_item(option)
                                                        .when(selected, |item| {
                                                            item.icon(IconName::Check)
                                                        })
                                                        .clicked()
                                                    {
                                                        self.new_item_method = index;
                                                    }
                                                }
                                            });
                                            ui.vertical_separator();
                                        }
                                        let (url, row_response) = ui
                                            .row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .pl(8)
                                            .pr(8)
                                            .children_with_response(|ui| {
                                                ui.text_input(&mut self.new_item_url)
                                                    .placeholder(tr("Request URL"))
                                                    .unframed()
                                                    .w_fill()
                                                    .response()
                                            });
                                        if row_response.clicked() {
                                            ui.focus(&url);
                                        }
                                        // A pasted cURL command switches the dialog to
                                        // the From cURL type, as the official one does,
                                        // which tests `/^\s*curl\s/i`.
                                        let pasted = self.new_item_url.trim_start().to_string();
                                        let head: String = pasted.chars().take(4).collect();
                                        if url.pasted()
                                            && head.eq_ignore_ascii_case("curl")
                                            && pasted
                                                .chars()
                                                .nth(4)
                                                .is_some_and(|c| c.is_whitespace())
                                        {
                                            self.new_item_command =
                                                std::mem::take(&mut self.new_item_url);
                                            self.new_item_kind = 3;
                                            self.new_item_error.clear();
                                        }
                                        if url.submitted() {
                                            create = true;
                                        }
                                    });
                            });
                        }
                    });
                    let (footer_create, footer_cancel) = self.new_item_footer(ui);
                    create |= footer_create;
                    cancel = footer_cancel;
                });
        }
        if cancel {
            ui.close_dialog("new-item");
        }
        if create && self.create_new_item() {
            ui.close_dialog("new-item");
        }
    }

    /// The Import from URL dialog: one address field, then the download runs
    /// in the background and the fetched document goes through the OpenAPI
    /// importer like a local file.
    pub(crate) fn import_url_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("import-openapi-url") {
            return;
        }
        let mut cancel = false;
        let mut start = false;
        ui.dialog("import-openapi-url")
            .title(tr("Import OpenAPI from URL"))
            .children(|ui| {
                ui.text(tr("Paste the URL of an OpenAPI or Swagger document."))
                    .text_sm()
                    .muted();
                let response = ui
                    .text_input(&mut self.import_url)
                    .placeholder("https://example.com/openapi.yaml")
                    .w_fill();
                if response.submitted() {
                    start = true;
                }
                let target = self.import_output_dir();
                ui.text(trf(
                    "Will create a collection in {path}",
                    &[("path", &target.display().to_string())],
                ))
                .text_sm()
                .muted();
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Import")).primary().clicked() {
                        start = true;
                    }
                });
            });
        if cancel {
            ui.close_dialog("import-openapi-url");
            self.import_url.clear();
        }
        if start {
            self.start_import_url(ui);
        }
    }

    pub(crate) fn new_collection_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-collection") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        ui.dialog("new-collection")
            .title(tr("New collection"))
            .children(|ui| {
                ui.text(tr("Name")).text_sm().muted();
                ui.text_input(&mut self.new_collection_name).w_fill();
                ui.text(tr("Parent folder")).text_sm().muted();
                ui.text_input(&mut self.new_collection_parent).w_fill();
                ui.checkbox(
                    &mut self.new_collection_yaml,
                    tr("Use YAML (OpenCollection) format"),
                );
                let target = PathBuf::from(self.new_collection_parent.trim())
                    .join(self.new_collection_name.trim());
                ui.text(trf(
                    "Will create {path}",
                    &[("path", &target.display().to_string())],
                ))
                .text_sm()
                .muted();
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Create")).primary().clicked() {
                        create = true;
                    }
                });
            });
        if cancel {
            ui.close_dialog("new-collection");
        }
        if create && self.create_new_collection() {
            ui.close_dialog("new-collection");
        }
    }
}

impl ApicatApp {
    /// The cross-request global search modal.
    pub(crate) fn global_search_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.global_search_open {
            return;
        }
        let mut chosen: Option<PathBuf> = None;
        // Key the cached hits by the query they were computed for, before the
        // text input below can edit the live query during this frame.
        let searched_query = self.global_search_query.clone();
        // The scan runs once per query change, not once per frame.
        if searched_query.trim().is_empty() {
            self.global_search_hits = None;
        } else if self
            .global_search_hits
            .as_ref()
            .map(|(query, _)| query != &searched_query)
            .unwrap_or(true)
        {
            let hits = self
                .collection
                .as_ref()
                .map(|collection| search(collection, &searched_query))
                .unwrap_or_default();
            self.global_search_hits = Some((searched_query.clone(), hits));
        }
        let hits = self
            .global_search_hits
            .take()
            .map(|(_, hits)| hits)
            .unwrap_or_default();
        ui.dialog("global-search")
            .title(tr("Global search"))
            .children(|ui| {
                ui.text_input(&mut self.global_search_query)
                    .placeholder(tr("Search names, URLs, headers and bodies"))
                    .w_fill();
                if self.collection.is_none() {
                    ui.text(tr("Open a collection to search inside it."))
                        .text_sm()
                        .muted();
                    return;
                }
                if self.global_search_query.trim().is_empty() {
                    ui.text(tr("Type to search across every request in the collection."))
                        .text_sm()
                        .muted();
                    return;
                }
                if hits.is_empty() {
                    ui.text(tr("No matching requests.")).text_sm().muted();
                    return;
                }
                ui.scroll().h(360).w_fill().children(|ui| {
                    let t = ui.theme();
                    for hit in &hits {
                        let (_, response) = ui
                            .row()
                            .w_fill()
                            .p(6)
                            .gap(8)
                            .items_center()
                            .rounded(t.radius_sm)
                            .hover(|style| style.bg(t.muted))
                            .children_with_response(|ui| {
                                ui.text(hit.method.clone())
                                    .mono()
                                    .font_bold()
                                    .w(44)
                                    .text_color(method_color(&t, &hit.method));
                                ui.column().gap(1).children(|ui| {
                                    ui.text(hit.name.clone()).font_bold();
                                    ui.text(format_args!(
                                        "{}: {}",
                                        tr(hit.field.label()),
                                        hit.snippet
                                    ))
                                    .text_sm()
                                    .muted()
                                    .truncate();
                                });
                                ui.spacer();
                            });
                        if response.clicked() {
                            chosen = Some(hit.path.clone());
                        }
                    }
                });
            });
        // The cached hits go back for the next frame keyed by the query they
        // were computed for, so a query edited during rendering rescans next
        // frame instead of reusing stale results under the new key.
        self.global_search_hits = Some((searched_query, hits));
        if let Some(path) = chosen {
            ui.close_dialog("global-search");
            self.global_search_open = false;
            self.global_search_query.clear();
            self.global_search_hits = None;
            self.open_request(path);
        }
    }

    pub(crate) fn history_sheet(&mut self, ui: &mut Ui<'_>) {
        let mut chosen: Option<usize> = None;
        let entries = &self.history.entries;
        ui.sheet("history").title(tr("History")).children(|ui| {
            if entries.is_empty() {
                ui.text(tr("No requests sent yet.")).muted();
                return;
            }
            ui.scroll().h_fill().children(|ui| {
                for (index, entry) in entries.iter().take(100).enumerate() {
                    let t = ui.theme();
                    let (_, response) = ui
                        .row()
                        .w_fill()
                        .p(6)
                        .gap(8)
                        .items_center()
                        .rounded(t.radius_sm)
                        .hover(|style| style.bg(t.muted))
                        .children_with_response(|ui| {
                            ui.text(entry.method.clone())
                                .mono()
                                .font_bold()
                                .text_color(method_color(&t, &entry.method));
                            ui.column().gap(1).children(|ui| {
                                ui.text(entry.request_name.clone()).font_bold();
                                ui.text(entry.url.clone()).text_sm().muted().truncate();
                            });
                            ui.spacer();
                            let (label, color) = match entry.status {
                                Some(status) if (200..300).contains(&status) => {
                                    (format!("{status} {}", entry.status_text), t.success)
                                }
                                Some(status) => {
                                    (format!("{status} {}", entry.status_text), t.danger)
                                }
                                None => ("error".to_string(), t.danger),
                            };
                            ui.text(label).text_sm().text_color(color);
                        });
                    if response.clicked() {
                        chosen = Some(index);
                    }
                }
            });
        });
        if let Some(index) = chosen {
            if let Some(entry) = self.history.entries.get(index) {
                let root = entry.collection_root.clone();
                let request_path = entry.request_path.clone();
                ui.close_dialog("history");
                if self
                    .collection
                    .as_ref()
                    .is_some_and(|collection| collection.root == root)
                {
                    if self
                        .collection
                        .as_ref()
                        .is_some_and(|collection| collection.find(&request_path).is_some())
                    {
                        self.open_request(request_path);
                    }
                } else {
                    self.pending_request_after_collection = Some(request_path);
                    self.open_collection_path(&root);
                }
            }
        }
    }
}

pub(crate) fn network_settings(
    ui: &mut Ui<'_>,
    http_version: &mut String,
    app_http_version: &str,
    proxy: &mut ProxyConfig,
    proxy_port: &mut String,
    certs: &mut ClientCertificateSettings,
    stored_cookies: &mut Vec<cookies::CookieSummary>,
    collection_root: Option<&Path>,
) {
    ui.scroll().h(380).w_fill().children(|ui| {
        ui.text(tr("HTTP Version")).text_sm().muted().font_bold();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let versions = ["inherit", "auto", "1.1", "2"];
            let app_label = match apicat_core::model::normalize_http_version(app_http_version) {
                Some("auto") => "Auto",
                Some("2") => "HTTP/2",
                _ => "HTTP/1.1",
            };
            let labels: Vec<(usize, String)> = [
                format!("{} ({app_label})", tr("Inherit")),
                tr("Auto").to_string(),
                "HTTP/1.1".to_string(),
                "HTTP/2".to_string(),
            ]
            .into_iter()
            .enumerate()
            .collect();
            let normalized =
                apicat_core::model::normalize_http_version(http_version).unwrap_or("inherit");
            let mut version_index = versions
                .iter()
                .position(|version| *version == normalized)
                .unwrap_or(0);
            if ui.select(&mut version_index, &labels).w(190).changed() {
                *http_version = versions[version_index].to_string();
            }
        });
        ui.text(tr(
            "Choose the HTTP version for HTTP requests in this collection. Select Inherit to use the app default.",
        ))
        .text_sm()
        .muted();
        ui.separator();
        ui.text(tr("Proxy")).text_sm().muted().font_bold();
        // A checkbox is inline and would sit beside the title text; its own
        // row keeps it on the next line.
        ui.row().w_fill().children(|ui| {
            ui.checkbox(&mut proxy.enabled, tr("Use a proxy for requests"));
        });
        if proxy.enabled {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(tr("Protocol")).text_sm().muted();
                let protocols = ["http", "https", "socks4", "socks5"];
                let labels: Vec<(usize, &str)> = protocols
                    .iter()
                    .enumerate()
                    .map(|(index, protocol)| (index, *protocol))
                    .collect();
                let mut protocol_index = protocols
                    .iter()
                    .position(|protocol| protocol.eq_ignore_ascii_case(proxy.protocol.trim()))
                    .unwrap_or(0);
                if ui.select(&mut protocol_index, &labels).w(120).changed() {
                    proxy.protocol = protocols[protocol_index].to_string();
                }
                ui.text(tr("Host")).text_sm().muted();
                ui.text_input(&mut proxy.hostname)
                    .placeholder("127.0.0.1")
                    .w_fill();
                ui.text(tr("Port")).text_sm().muted();
                ui.text_input(proxy_port).placeholder("8080").w(80);
            });
            ui.checkbox(&mut proxy.auth.enabled, tr("Proxy authentication (Basic)"));
            if proxy.auth.enabled {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("Username")).text_sm().muted();
                    ui.text_input(&mut proxy.auth.username).w_fill();
                    ui.text(tr("Password")).text_sm().muted();
                    ui.text_input(&mut proxy.auth.password).password().w_fill();
                });
            }
            ui.text(tr("Bypass proxy for")).text_sm().muted();
            ui.text_input(&mut proxy.bypass_proxy)
                .placeholder("localhost, 127.0.0.1, *.internal")
                .w_fill();
        }
        ui.separator();
        ui.text(tr("Client certificates"))
            .text_sm()
            .muted()
            .font_bold();
        ui.row().w_fill().children(|ui| {
            ui.checkbox(
                &mut certs.enabled,
                tr("Send client certificates to matching hosts"),
            );
        });
        let mut remove_cert: Option<usize> = None;
        for (index, cert) in certs.certs.iter_mut().enumerate() {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("#{}", index + 1)).text_sm().muted().w(24);
                ui.text_input(&mut cert.domain)
                    .placeholder(tr("Host, e.g. api.example.com"))
                    .w(240);
                let kinds: Vec<(usize, &str)> =
                    vec![(0, tr("PEM (cert + key)")), (1, tr("PFX / PKCS#12"))];
                let mut kind_index = if cert.kind.eq_ignore_ascii_case("pfx") {
                    1
                } else {
                    0
                };
                if ui.select(&mut kind_index, &kinds).w(170).changed() {
                    cert.kind = if kind_index == 1 { "pfx" } else { "cert" }.to_string();
                }
                if ui
                    .button(tr("Remove"))
                    .small()
                    .ghost()
                    .icon(IconName::Trash)
                    .clicked()
                {
                    remove_cert = Some(index);
                }
            });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if cert.kind.eq_ignore_ascii_case("pfx") {
                    ui.text_input(&mut cert.pfx_file_path)
                        .placeholder(tr("PFX file path"))
                        .w_fill();
                    ui.text_input(&mut cert.passphrase)
                        .password()
                        .placeholder(tr("Passphrase"))
                        .w(190);
                } else {
                    ui.text_input(&mut cert.cert_file_path)
                        .placeholder(tr("Certificate PEM path"))
                        .w_fill();
                    ui.text_input(&mut cert.key_file_path)
                        .placeholder(tr("Private key PEM path"))
                        .w_fill();
                }
            });
            ui.separator();
        }
        if let Some(index) = remove_cert {
            certs.certs.remove(index);
        }
        ui.row().gap(8).children(|ui| {
            if ui
                .button(tr("Add certificate"))
                .small()
                .outline()
                .icon(IconName::Plus)
                .clicked()
            {
                certs.certs.push(ClientCertificate::default());
            }
            ui.text(tr("Relative paths resolve against the collection folder."))
                .text_sm()
                .muted();
        });
        ui.separator();
        ui.text(tr("Cookies")).text_sm().muted().font_bold();
        ui.row().gap(8).children(|ui| {
            if ui.button(tr("Refresh")).small().outline().clicked() {
                if let Some(root) = collection_root {
                    *stored_cookies = cookies::list(root);
                }
            }
            if ui
                .button(tr("Clear cookies"))
                .small()
                .outline()
                .icon(IconName::Trash)
                .clicked()
            {
                if let Some(root) = collection_root {
                    let _ = cookies::clear(root);
                }
                stored_cookies.clear();
            }
        });
        if stored_cookies.is_empty() {
            ui.text(tr("No cookies stored yet.")).text_sm().muted();
        } else {
            ui.scroll().h(140).w_fill().children(|ui| {
                for cookie in stored_cookies.iter() {
                    let mut value: String = cookie.value.chars().take(80).collect();
                    if cookie.value.chars().count() > 80 {
                        value.push('…');
                    }
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.text(cookie.domain.as_str()).mono().text_sm().w(180);
                        ui.text(cookie.name.as_str()).text_sm().w(140);
                        ui.text(value.as_str()).text_sm().muted();
                    });
                }
            });
        }
    });
}

/// Where a Set as Variable write lands.
#[derive(Clone)]
enum ScopeTarget {
    Request,
    Folder(PathBuf),
    Collection,
    Environment,
    Global,
}

impl ApicatApp {
    pub(crate) fn input_required_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("input-required") {
            // Leftover drafts are cleared whether the dialog was closed by a
            // button or dismissed with Esc.
            self.prompt_names.clear();
            self.prompt_values.clear();
            return;
        }
        if ui.dialog_dismissed("input-required") {
            self.prompt_names.clear();
            self.prompt_values.clear();
            return;
        }
        let mut send = false;
        ui.dialog("input-required")
            .title(tr("Input Required"))
            .children(|ui| {
                ui.text(tr("This request asks for variable values."))
                    .text_sm()
                    .muted();
                let names = self.prompt_names.clone();
                for (index, name) in names.into_iter().enumerate() {
                    while self.prompt_values.len() <= index {
                        self.prompt_values.push(String::new());
                    }
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.row().w(140).children(|ui| {
                            ui.text(name).text_sm();
                        });
                        ui.text_input(&mut self.prompt_values[index])
                            .placeholder(tr("Value"))
                            .w_fill();
                    });
                }
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    // Cancel keeps the request unsent, as in the official app.
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        self.prompt_names.clear();
                        self.prompt_values.clear();
                        ui.close_dialog("input-required");
                    }
                    if ui.button(tr("Continue")).primary().clicked() {
                        send = true;
                    }
                });
            });
        if send {
            let vars: Vec<(String, String)> = self
                .prompt_names
                .drain(..)
                .zip(self.prompt_values.drain(..))
                .map(|(name, value)| (format!("?{name}"), value))
                .collect();
            ui.close_dialog("input-required");
            let waker = ui.waker();
            self.start_send(vars, waker);
        }
    }

    /// The scopes the Set as Variable dialog offers: the request, each folder
    /// above it, the collection, and the active environment and global
    /// environment when one is selected.
    fn set_var_scopes(&self) -> Vec<(String, ScopeTarget)> {
        let mut scopes = vec![(tr("Request").to_string(), ScopeTarget::Request)];
        if let Some(collection) = &self.collection {
            if let Some(editor) = self.active_editor() {
                for (path, name, _) in ApicatApp::folder_chain(collection, &editor.path) {
                    scopes.push((
                        format!("{}: {}", tr("Folder"), name),
                        ScopeTarget::Folder(path),
                    ));
                }
            }
            scopes.push((tr("Collection").to_string(), ScopeTarget::Collection));
        }
        if let Some(name) = &self.environment {
            scopes.push((
                format!("{}: {}", tr("Environment"), name),
                ScopeTarget::Environment,
            ));
        }
        if let Some(env) = self.global_envs.active() {
            scopes.push((
                format!("{}: {}", tr("Global"), env.name),
                ScopeTarget::Global,
            ));
        }
        scopes
    }

    pub(crate) fn set_as_variable_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("set-as-variable") {
            self.set_var = None;
            return;
        }
        if ui.dialog_dismissed("set-as-variable") {
            self.set_var = None;
            return;
        }
        let mut state = match self.set_var.clone() {
            Some(state) => state,
            None => return,
        };
        let scopes = self.set_var_scopes();
        let scope = state.scope.min(scopes.len().saturating_sub(1));
        let labels: Vec<(usize, String)> = scopes
            .iter()
            .enumerate()
            .map(|(index, (label, _))| (index, label.clone()))
            .collect();
        let secret_supported = matches!(
            scopes.get(scope).map(|(_, target)| target),
            Some(ScopeTarget::Environment | ScopeTarget::Global)
        );
        // The warning and the Overwrite label mirror the official popover.
        let name = state.name.trim().to_string();
        let exists = !name.is_empty()
            && self
                .set_var_scopes()
                .get(scope)
                .map(|(_, target)| self.scope_has_key(target, &name))
                .unwrap_or(false);
        let mut save = false;
        let preview = ["{{", state.name.trim(), "}}"].concat();
        ui.dialog("set-as-variable")
            .title(tr("Set as variable"))
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Value")).text_sm();
                    });
                    ui.text_input(&mut state.value)
                        .placeholder(tr("Value"))
                        .w_fill();
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Variable name")).text_sm();
                    });
                    ui.text_input(&mut state.name).placeholder("name").w_fill();
                    ui.text(preview).mono().text_sm().muted();
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Add to")).text_sm();
                    });
                    ui.select(&mut state.scope, &labels).w_fill();
                });
                if secret_supported {
                    ui.row().w_fill().children(|ui| {
                        ui.checkbox(&mut state.secret, tr("Secret"));
                    });
                }
                if state.origin.is_some() {
                    ui.row().w_fill().children(|ui| {
                        ui.checkbox(
                            &mut state.replace,
                            tr("Replace the value with the variable"),
                        );
                    });
                }
                if exists {
                    ui.text(tr("Replaces the existing value."))
                        .text_sm()
                        .muted();
                }
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        ui.close_dialog("set-as-variable");
                    }
                    let label = if exists { tr("Overwrite") } else { tr("Save") };
                    if ui.button(label).primary().clicked() {
                        save = true;
                    }
                });
            });
        // The dialog edits a copy; only a confirmed save reaches the state.
        self.set_var = Some(state);
        if save {
            self.confirm_set_var();
        }
    }

    /// Whether a key is already defined in a scope.
    fn scope_has_key(&self, target: &ScopeTarget, key: &str) -> bool {
        match target {
            ScopeTarget::Request => self
                .active_editor()
                .is_some_and(|editor| editor.request.vars_pre.iter().any(|row| row.key == key)),
            ScopeTarget::Folder(path) => self
                .collection
                .as_ref()
                .and_then(|collection| collection.find(path))
                .is_some_and(|item| item.defaults.vars_pre.iter().any(|row| row.key == key)),
            ScopeTarget::Collection => self.collection.as_ref().is_some_and(|collection| {
                collection
                    .defaults
                    .vars_pre
                    .iter()
                    .any(|row| row.key == key)
            }),
            ScopeTarget::Environment => self
                .collection
                .as_ref()
                .and_then(|collection| {
                    self.environment
                        .as_ref()
                        .and_then(|name| collection.environment(name))
                })
                .is_some_and(|env| env.vars.iter().any(|row| row.key == key)),
            ScopeTarget::Global => self
                .global_envs
                .active()
                .is_some_and(|env| env.vars.iter().any(|row| row.key == key)),
        }
    }

    fn confirm_set_var(&mut self) {
        let Some(state) = self.set_var.clone() else {
            return;
        };
        let name = state.name.trim().to_string();
        if name.is_empty() || name.contains(['{', '}']) {
            self.set_status(tr("Enter a variable name without braces"), true);
            return;
        }
        let scopes = self.set_var_scopes();
        let Some((label, target)) = scopes.get(state.scope.min(scopes.len() - 1)) else {
            return;
        };
        let value = state.value.clone();
        let row = KeyValue::new(name.clone(), value.clone());
        match target {
            ScopeTarget::Request => {
                let Some(index) = self.active_tab else {
                    return;
                };
                let Some(editor) = self.editors.get_mut(index) else {
                    return;
                };
                match editor
                    .request
                    .vars_pre
                    .iter_mut()
                    .find(|existing| existing.key == name)
                {
                    Some(existing) => existing.value = value,
                    None => editor.request.vars_pre.push(row),
                }
                // The request scope lives in the open editor: the user saves
                // it with Ctrl+S, as with every other request edit.
                self.set_status(tr("Variable added to the request"), false);
            }
            ScopeTarget::Folder(path) => {
                let file = folder_file(path);
                let Some(collection) = self.collection.as_mut() else {
                    return;
                };
                let Some(item) = collection.find_mut(path) else {
                    return;
                };
                match item
                    .defaults
                    .vars_pre
                    .iter_mut()
                    .find(|existing| existing.key == name)
                {
                    Some(existing) => existing.value = value,
                    None => item.defaults.vars_pre.push(row),
                }
                let defaults = item.defaults.clone();
                match save_defaults(&file, &defaults, false) {
                    Ok(()) => self.set_status(format!("{}: {}", tr("Saved"), label), false),
                    Err(error) => self.set_status(
                        trf(
                            "Could not save folder: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
                }
            }
            ScopeTarget::Collection => {
                let file;
                let Some(collection) = self.collection.as_mut() else {
                    return;
                };
                file = collection_file(&collection.root);
                match collection
                    .defaults
                    .vars_pre
                    .iter_mut()
                    .find(|existing| existing.key == name)
                {
                    Some(existing) => existing.value = value,
                    None => collection.defaults.vars_pre.push(row),
                }
                let defaults = collection.defaults.clone();
                match save_defaults(&file, &defaults, true) {
                    Ok(()) => self.set_status(format!("{}: {}", tr("Saved"), label), false),
                    Err(error) => self.set_status(
                        trf(
                            "Could not save collection: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
                }
            }
            ScopeTarget::Environment => {
                let Some(env_name) = self.environment.clone() else {
                    return;
                };
                let Some(collection) = self.collection.as_mut() else {
                    return;
                };
                let Some(env) = collection.environment(&env_name) else {
                    return;
                };
                let mut env = env.clone();
                let root = collection.root.clone();
                match env.vars.iter_mut().find(|existing| existing.key == name) {
                    Some(existing) => existing.value = value,
                    None => env.vars.push(row),
                }
                if state.secret && !env.secrets.iter().any(|secret| secret.name == name) {
                    env.secrets.push(SecretVar {
                        name: name.clone(),
                        enabled: true,
                    });
                }
                match crate::env_editor::save_env_secrets(&mut env, &root) {
                    Ok(()) => {
                        self.reload_collection();
                        self.set_status(format!("{}: {}", tr("Saved"), label), false);
                    }
                    Err(error) => self.set_status(
                        trf(
                            "Could not save environment: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
                }
            }
            ScopeTarget::Global => {
                if !self.global_envs.set_var(&name, &value) {
                    self.set_status(tr("No active global environment"), true);
                    return;
                }
                if state.secret {
                    let active = self.global_envs.active.clone();
                    if let Some(env) = self
                        .global_envs
                        .environments
                        .iter_mut()
                        .find(|env| Some(&env.name) == active.as_ref())
                    {
                        if !env.secrets.iter().any(|secret| secret.name == name) {
                            env.secrets.push(SecretVar {
                                name: name.clone(),
                                enabled: true,
                            });
                        }
                    }
                }
                self.save_global_envs();
                self.set_status(format!("{}: {}", tr("Saved"), label), false);
            }
        }
        // The source cell becomes the {{name}} reference when asked.
        if state.replace {
            if let Some((path, row_index, table)) = state.origin {
                let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path)
                else {
                    return;
                };
                let rows = match table {
                    1 => &mut editor.request.headers,
                    _ => &mut editor.request.query,
                };
                if let Some(row) = rows.get_mut(row_index) {
                    row.value = ["{{", name.as_str(), "}}"].concat();
                }
            }
        }
        self.set_var = None;
    }

    /// Loads the global environments manager's draft.
    pub(crate) fn begin_global_edit(&mut self) {
        self.global_edit_index = self
            .global_edit_index
            .min(self.global_envs.environments.len().saturating_sub(1));
        self.load_global_edit();
    }

    fn load_global_edit(&mut self) {
        let (vars, secrets) = self
            .global_envs
            .environments
            .get(self.global_edit_index)
            .map(|env| split_secret_vars(&env.vars, &env.secrets))
            .unwrap_or_default();
        self.global_edit_vars = vars;
        self.global_edit_secrets = secrets;
        self.global_edit_name = self
            .global_envs
            .environments
            .get(self.global_edit_index)
            .map(|env| env.name.clone())
            .unwrap_or_default();
        self.global_secrets_shown = false;
    }

    pub(crate) fn global_envs_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("global-envs") {
            return;
        }
        if ui.dialog_dismissed("global-envs") {
            return;
        }
        let names: Vec<(usize, String)> = self
            .global_envs
            .environments
            .iter()
            .enumerate()
            .map(|(index, env)| (index, env.name.clone()))
            .collect();
        let mut create = false;
        let mut rename = false;
        let mut delete = false;
        let mut save = false;
        let mut close = false;
        let mut switched = false;
        ui.dialog("global-envs")
            .title(tr("Global environments"))
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    if names.is_empty() {
                        ui.text(tr("No global environments yet.")).text_sm().muted();
                    } else if ui
                        .select(&mut self.global_edit_index, &names)
                        .w_fill()
                        .changed()
                    {
                        switched = true;
                    }
                    if ui
                        .button("")
                        .icon(IconName::Plus)
                        .icon_only()
                        .outline()
                        .small()
                        .tooltip(tr("New global environment"))
                        .clicked()
                    {
                        create = true;
                    }
                    if ui
                        .button("")
                        .icon(IconName::Trash)
                        .icon_only()
                        .outline()
                        .small()
                        .tooltip(tr("Delete"))
                        .clicked()
                    {
                        delete = true;
                    }
                });
                if !names.is_empty() {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.row().w(90).children(|ui| {
                            ui.text(tr("Name")).text_sm();
                        });
                        ui.text_input(&mut self.global_edit_name).w_fill();
                        if ui.button(tr("Rename")).small().clicked() {
                            rename = true;
                        }
                    });
                    kv_editor(ui, &mut self.global_edit_vars, tr("Name"), tr("Value"));
                    crate::env_editor::secret_table(
                        ui,
                        &mut self.global_edit_secrets,
                        &mut self.global_secrets_shown,
                    );
                }
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Close")).ghost().clicked() {
                        close = true;
                    }
                    if ui
                        .button(tr("Save"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        // The select writes the chosen index; reload the draft for it.
        if switched {
            self.load_global_edit();
        }
        if create {
            let mut name = tr("Global environment").to_string();
            let mut number = 1;
            while self
                .global_envs
                .environments
                .iter()
                .any(|env| env.name == name)
            {
                number += 1;
                name = format!("{} {number}", tr("Global environment"));
            }
            self.global_envs
                .environments
                .push(apicat_core::Environment {
                    name,
                    ..apicat_core::Environment::default()
                });
            self.global_edit_index = self.global_envs.environments.len() - 1;
            self.save_global_envs();
            self.load_global_edit();
        }
        if rename {
            let name = self.global_edit_name.trim().to_string();
            if !name.is_empty() {
                if let Some(env) = self
                    .global_envs
                    .environments
                    .get_mut(self.global_edit_index)
                {
                    if self.global_envs.active.as_deref() == Some(env.name.as_str()) {
                        self.global_envs.active = Some(name.clone());
                    }
                    env.name = name;
                }
                self.save_global_envs();
            }
        }
        if delete {
            if self.global_edit_index < self.global_envs.environments.len() {
                let removed = self.global_envs.environments.remove(self.global_edit_index);
                if self.global_envs.active.as_deref() == Some(removed.name.as_str()) {
                    self.global_envs.active = None;
                }
                self.save_global_envs();
                self.global_edit_index = self
                    .global_edit_index
                    .min(self.global_envs.environments.len().saturating_sub(1));
                self.load_global_edit();
            }
        }
        if save {
            self.save_global_env_edit();
        }
        if close {
            ui.close_dialog("global-envs");
        }
    }

    fn save_global_env_edit(&mut self) {
        let Some(env) = self
            .global_envs
            .environments
            .get_mut(self.global_edit_index)
        else {
            return;
        };
        let mut vars = self.global_edit_vars.clone();
        vars.extend(self.global_edit_secrets.clone());
        env.vars = vars;
        env.secrets = self
            .global_edit_secrets
            .iter()
            .filter(|row| !row.key.is_empty())
            .map(|row| SecretVar {
                name: row.key.clone(),
                enabled: row.enabled,
            })
            .collect();
        self.save_global_envs();
        self.set_status(tr("Saved global environment"), false);
    }

    pub(crate) fn save_transient_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("save-transient") {
            return;
        }
        if ui.dialog_dismissed("save-transient") {
            return;
        }
        let folders = self.folder_options();
        let labels: Vec<(usize, String)> = folders
            .iter()
            .enumerate()
            .map(|(index, (_, name))| (index, name.clone()))
            .collect();
        let mut save = false;
        ui.dialog("save-transient")
            .title(tr("Save transient request"))
            .children(|ui| {
                ui.text(tr(
                    "Pick where to keep this request. The temp copy is deleted.",
                ))
                .text_sm()
                .muted();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Name")).text_sm();
                    });
                    ui.text_input(&mut self.save_transient_name).w_fill();
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Folder")).text_sm();
                    });
                    ui.select(&mut self.save_transient_folder, &labels).w_fill();
                });
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        ui.close_dialog("save-transient");
                    }
                    if ui
                        .button(tr("Save"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        if save {
            self.confirm_save_transient();
        }
    }

    /// Opens the save-example dialog for the active editor's last response.
    pub(crate) fn begin_save_example(&mut self, ui: &mut Ui<'_>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        if editor
            .response
            .as_ref()
            .and_then(|run| run.response.as_ref())
            .is_none()
        {
            self.set_status(tr("Send the request first"), true);
            return;
        }
        self.example_name = format!("{} example", editor.request.name);
        self.example_description.clear();
        ui.open_dialog("save-example");
    }

    pub(crate) fn save_example_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("save-example") {
            return;
        }
        if ui.dialog_dismissed("save-example") {
            return;
        }
        let mut save = false;
        ui.dialog("save-example")
            .title(tr("Save Response as Example"))
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Name")).text_sm();
                    });
                    ui.text_input(&mut self.example_name).w_fill();
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().w(90).children(|ui| {
                        ui.text(tr("Description")).text_sm();
                    });
                    ui.text_input(&mut self.example_description).w_fill();
                });
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        ui.close_dialog("save-example");
                    }
                    if ui
                        .button(tr("Save"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        if save {
            self.confirm_save_example(ui);
        }
    }

    /// Stores the current request/response pair on the request's examples.
    fn confirm_save_example(&mut self, ui: &mut Ui<'_>) {
        let name = self.example_name.trim().to_string();
        if name.is_empty() {
            self.set_status(tr("Enter an example name"), true);
            return;
        }
        let description = self.example_description.trim().to_string();
        let Some(editor) = self.active_editor_mut() else {
            return;
        };
        let Some(run) = editor.response.as_ref() else {
            return;
        };
        let Some(response) = run.response.as_ref() else {
            return;
        };
        let request = &editor.request;
        let body_content = if matches!(
            request.body_kind,
            BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql
        ) {
            Some(request.body_text.clone())
        } else {
            None
        };
        let body_form = if matches!(
            request.body_kind,
            BodyKind::FormUrlEncoded | BodyKind::MultipartForm | BodyKind::File
        ) {
            rows_without_blank_tail(&request.body_form)
        } else {
            Vec::new()
        };
        let content_type = response
            .headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case("content-type"))
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let body_type = if content_type.contains("json") {
            "json".to_string()
        } else if content_type.contains("xml") || content_type.contains("html") {
            "xml".to_string()
        } else {
            "text".to_string()
        };
        editor.request.examples.push(apicat_core::RequestExample {
            name,
            description: if description.is_empty() {
                None
            } else {
                Some(description)
            },
            request: apicat_core::ExampleRequest {
                url: request.url.clone(),
                method: request.method.to_ascii_lowercase(),
                mode: if request.body_kind == BodyKind::None {
                    None
                } else {
                    Some(request.body_kind.token().to_string())
                },
                query: rows_without_blank_tail(&request.query),
                path: rows_without_blank_tail(&request.path_params),
                headers: rows_without_blank_tail(&request.headers),
                body_text: body_content,
                body_form,
            },
            response: apicat_core::ExampleResponse {
                status: response.status,
                status_text: response.status_text.clone(),
                headers: response
                    .headers
                    .iter()
                    .map(|(key, value)| KeyValue::new(key.clone(), value.clone()))
                    .collect(),
                body_type,
                body: response.text.clone(),
            },
        });
        ui.close_dialog("save-example");
        let save = crate::keybindings::binding_text(
            self.settings
                .keybindings
                .binding(apicat_core::keybindings::Action::Save),
        );
        self.set_status(
            trf(
                "Example saved; {shortcut} writes the request file",
                &[("shortcut", &save)],
            ),
            false,
        );
    }

    fn confirm_save_transient(&mut self) {
        let name = self.save_transient_name.trim().to_string();
        if name.is_empty() {
            self.set_status(tr("Enter a name for the request"), true);
            return;
        }
        let folders = self.folder_options();
        let Some((dir, _)) = folders.get(self.save_transient_folder.min(folders.len() - 1)) else {
            return;
        };
        let path = dir.join(format!("{}.bru", sanitize_file_name(&name)));
        if path.exists() {
            self.set_status(
                trf(
                    "Already exists: {path}",
                    &[("path", &path.display().to_string())],
                ),
                true,
            );
            return;
        }
        let Some(index) = self.active_tab else {
            return;
        };
        let mut request = self.editors[index].request.clone();
        request.name = name.clone();
        match save_request(&path, &request) {
            Ok(()) => {
                // Closing the transient tab also deletes its temp file.
                self.close_tab_now(index);
                self.reload_collection();
                self.open_request(path);
                self.set_status(trf("Saved {name}", &[("name", &name)]), false);
            }
            Err(error) => self.set_status(
                trf(
                    "Could not save request: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            ),
        }
    }
}
