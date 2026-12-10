//! Modal dialogs: settings, preferences, imports, search, history, prompts.

use super::*;
use crate::markdown::{docs_preview, docs_toggle};
use crate::request::{auth_editor, kv_editor, method_color};
use crate::tabs::{keybindings, prefs_tabs};
use crate::sidebar::count_folders;
use crate::tabs::{scrollable_tabs, settings_tabs};

impl BrunoApp {
    pub(crate) fn open_settings(&mut self, target: SettingsTarget) {
        let (name, defaults, http_version, location, stats, proxy, certs, stored_cookies) =
            match &target {
                SettingsTarget::Collection => {
                    let Some(collection) = self.collection.as_ref() else {
                        return;
                    };
                    (
                        collection.config.name.clone(),
                        collection.defaults.clone(),
                        collection
                            .config
                            .http
                            .as_ref()
                            .and_then(|http| http.version.clone())
                            .unwrap_or_default(),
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
        self.settings_target = Some(target);
        self.settings_tab = 0;
        self.settings_docs_preview = true;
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
                let version = self.settings_http_version.trim().to_ascii_lowercase();
                config.http = match version.as_str() {
                    "http1" | "http2" => Some(bruno_core::model::HttpSettings {
                        version: Some(version),
                    }),
                    _ => None,
                };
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
                self.set_status("Settings saved", false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not save settings: {error}"), true);
                false
            }
        }
    }

}

impl BrunoApp {
    pub(crate) fn dialogs(&mut self, ui: &mut Ui<'_>) {
        self.new_item_dialog(ui);
        self.new_collection_dialog(ui);
        self.rename_env_dialog(ui);
        self.history_sheet(ui);
        self.global_search_dialog(ui);
        self.close_tab_dialog(ui);
        self.rename_item_dialog(ui);
        self.delete_item_dialog(ui);
        self.settings_dialog(ui);
        self.git_dialog(ui);
        self.preferences_dialog(ui);
        self.generate_code_dialog(ui);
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
            .or_else(|| {
                collection
                    .find(&path)
                    .and_then(|item| item.request.clone())
            });
        let Some(request) = request else {
            return;
        };
        let targets = bruno_core::codegen::Target::ALL;
        let target = targets[self.generate_code_target.min(targets.len() - 1)];
        self.generate_code_text = bruno_core::codegen::generate(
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
        let labels: Vec<(usize, String)> = bruno_core::codegen::Target::ALL
            .iter()
            .enumerate()
            .map(|(index, target)| (index, target.label().to_string()))
            .collect();
        let mut changed = false;
        let mut copy = false;
        let mut close = false;
        // A sheet instead of the small modal: the snippet needs room, and the
        // sheet spans the window height.
        ui.sheet("generate-code")
            .title(tr("Generate Code"))
            .size(620.0)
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
                let targets = bruno_core::codegen::Target::ALL;
                let kind = targets[self.generate_code_target.min(targets.len() - 1)]
                    .highlight_kind();
                crate::code_editor::code_preview(ui, &self.generate_code_text, kind);
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui
                        .button(tr("Copy"))
                        .small()
                        .icon(IconName::Copy)
                        .clicked()
                    {
                        copy = true;
                    }
                    if ui.button(tr("Close")).outline().clicked() {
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
        let kind = if is_folder { "folder" } else { "request" };
        let mut rename = false;
        let mut cancel = false;
        ui.dialog("rename-item")
            .title(format_args!("Rename {kind}"))
            .children(|ui| {
                ui.text_input(&mut self.rename_name).w_fill();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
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
        let kind = if is_folder { "folder" } else { "request" };
        let mut delete = false;
        let mut cancel = false;
        ui.dialog("delete-item")
            .title(format_args!("Delete {kind}"))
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
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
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
            Some(SettingsTarget::Folder(path)) => {
                format!("Folder settings: {}", self.display_name(path))
            }
            None => return,
        };
        let scope_label = if matches!(self.settings_target, Some(SettingsTarget::Collection)) {
            "collection"
        } else {
            "folder"
        };
        let mut save = false;
        let mut close = false;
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
                    } else {
                        ui.text(format_args!("Stored in the {scope_label} settings file."))
                            .text_sm()
                            .muted();
                    }
                }
                1 => {
                    ui.text(tr("Headers")).text_sm().muted().font_bold();
                    kv_editor(ui, &mut defaults.headers, "Header", tr("Value"));
                }
                2 => {
                    auth_editor(
                        ui,
                        &mut defaults.auth_mode,
                        &mut defaults.auth_fields,
                        &mut self.auth_visible,
                    );
                }
                3 => {
                    ui.text(tr("Pre-request variables"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    kv_editor(ui, &mut defaults.vars_pre, "Variable", tr("Value"));
                    ui.separator();
                    ui.text(tr("Post-response variables"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    kv_editor(ui, &mut defaults.vars_post, "Variable", tr("Value"));
                }
                4 => {
                    ui.text(tr("Pre-request script"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    ui.text_input(&mut defaults.script_pre)
                        .multiline(8)
                        .w_fill();
                    ui.separator();
                    ui.text(tr("Post-response script"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    ui.text_input(&mut defaults.script_post)
                        .multiline(8)
                        .w_fill();
                }
                5 => {
                    ui.text(tr("Tests")).text_sm().muted().font_bold();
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
                        ui.scroll().w_fill().h(320).children(|ui| {
                            docs_preview(ui, &defaults.docs);
                        });
                    } else {
                        ui.text_input(&mut defaults.docs).multiline(14).w_fill();
                    }
                }
                _ => {
                    network_settings(
                        ui,
                        &mut self.settings_http_version,
                        &mut self.settings_proxy,
                        &mut self.settings_proxy_port,
                        &mut self.settings_certs,
                        &mut self.settings_cookies,
                        collection_root.as_deref(),
                    );
                }
            }
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button(tr("Cancel")).outline().clicked() {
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
            return;
        }
        let mut close = false;
        // A sheet instead of the small modal: the sections sit in a tall
        // panel, like a desktop app's settings window.
        ui.sheet("preferences")
            .title("Preferences")
            .size(820.0)
            .children(|ui| {
                let t = ui.theme();
                let tabs = prefs_tabs();
                // The sections run down the left, as a desktop app's settings
                // window does, with the section's content beside it.
                ui.row().w_fill().gap(14).children(|ui| {
                    ui.column().w(190.0).gap(2).children(|ui| {
                        for (index, (_, label)) in tabs.iter().enumerate() {
                            let selected = self.prefs_tab == index;
                            let (_, row) = ui
                                .row()
                                .w_fill()
                                .px(10)
                                .h(30)
                                .gap(8)
                                .items_center()
                                .rounded(t.radius_sm)
                                .bg(if selected { t.muted } else { t.background })
                                .children_with_response(|ui| {
                                    ui.text(label.clone())
                                        .text_sm()
                                        .text_color(if selected {
                                            t.foreground
                                        } else {
                                            t.muted_foreground
                                        })
                                        .font_bold();
                                });
                            if row.clicked() {
                                self.prefs_tab = index;
                            }
                        }
                    });
                    ui.column().w(1).h_fill().bg(t.border);
                    ui.column().w_fill().gap(8).children(|ui| {
                        match self.prefs_tab {
                            0 => self.prefs_general(ui),
                            1 => self.prefs_themes(ui),
                            2 => self.prefs_display(ui),
                            3 => self.prefs_keybindings(ui),
                            _ => self.prefs_about(ui),
                        }
                    });
                });
                ui.separator();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Close")).outline().clicked() {
                        close = true;
                    }
                });
            });
        if close {
            ui.close_dialog("preferences");
        }
    }

    pub(crate) fn prefs_general(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("Language")).text_sm().muted().font_bold();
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
            .w_fill()
            .changed()
        {
            let _ = self.settings.save();
        }
        ui.separator();
        ui.text(tr("Startup")).text_sm().muted().font_bold();
        let mut open_first = self.settings.open_first_request;
        if ui
            .checkbox(
                &mut open_first,
                tr("Open the first request when a collection loads"),
            )
            .changed()
        {
            self.settings.open_first_request = open_first;
            let _ = self.settings.save();
        }
        ui.separator();
        ui.text(tr("History")).text_sm().muted().font_bold();
        let data_dir = History::path()
            .parent()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        ui.text(format_args!("Stored in {data_dir}"))
            .text_sm()
            .muted();
        if ui.button(tr("Clear request history")).danger().clicked() {
            self.history.clear();
            let _ = self.history.save();
            self.set_status("Request history cleared", false);
        }
    }

    pub(crate) fn prefs_themes(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("Appearance")).text_sm().muted().font_bold();
        let options: Vec<(AppearanceMode, &str)> = AppearanceMode::ALL
            .iter()
            .map(|mode| (*mode, mode.label()))
            .collect();
        if ui
            .select(&mut self.settings.appearance, &options)
            .w_fill()
            .changed()
        {
            let _ = self.settings.save();
        }
        ui.separator();
        // Reload user themes so newly dropped files show up.
        self.theme_set = ThemeSet::load(&themes_dir());
        ui.text(tr("Light theme")).text_sm().muted().font_bold();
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
        ui.text(tr("Dark theme")).text_sm().muted().font_bold();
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
            .button("New theme file...")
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
                    self.set_status(format!("Created theme file {}", path.display()), false);
                }
                Err(error) => self.set_status(format!("Could not create theme: {error}"), true),
            }
        }
        if ui
            .button("Import VS Code theme...")
            .small()
            .outline()
            .icon(IconName::FileOpen)
            .clicked()
        {
            ui.show_file_dialog(
                "import-theme",
                FileDialog::open_file()
                    .title("Import VS Code theme")
                    .filter("VS Code theme", &["json"]),
            );
        }
        ui.text(format_args!("Themes folder: {}", dir.display()))
            .text_sm()
            .muted();
        if ui.button("Copy folder path").small().ghost().clicked() {
            ui.copy_text(dir.display().to_string());
            self.set_status("Themes folder path copied", false);
        }
    }

    pub(crate) fn prefs_display(&mut self, ui: &mut Ui<'_>) {
        ui.text("Layout").text_sm().muted().font_bold();
        let mut horizontal = self.settings.horizontal_layout;
        if ui
            .checkbox(
                &mut horizontal,
                "Place the response beside the request (horizontal)",
            )
            .changed()
        {
            self.settings.horizontal_layout = horizontal;
            self.layout_horizontal = horizontal;
            let _ = self.settings.save();
        }
        ui.separator();
        ui.text(tr("Text size")).text_sm().muted().font_bold();
        ui.row().gap(10).items_center().children(|ui| {
            let font_size = &mut self.settings.font_size;
            if ui.slider(font_size, 12.0..=16.0).w(240).changed() {
                self.theme_dirty = true;
                let _ = self.settings.save();
            }
            ui.text(format_args!("{:.0} px", self.settings.font_size))
                .text_sm()
                .muted();
        });
        ui.separator();
        if ui.button(tr("Reset to defaults")).outline().clicked() {
            let defaults = Settings::default();
            self.settings.appearance = defaults.appearance;
            self.settings.language = defaults.language;
            self.settings.light_theme = defaults.light_theme;
            self.settings.dark_theme = defaults.dark_theme;
            self.settings.font_size = defaults.font_size;
            self.settings.horizontal_layout = defaults.horizontal_layout;
            self.settings.open_first_request = defaults.open_first_request;
            self.layout_horizontal = defaults.horizontal_layout;
            self.theme_dirty = true;
            let _ = self.settings.save();
            self.set_status("Preferences reset to defaults", false);
        }
    }

    pub(crate) fn prefs_keybindings(&mut self, ui: &mut Ui<'_>) {
        for (shortcut, description) in keybindings() {
            ui.row().w_fill().gap(16).items_center().children(|ui| {
                ui.text(shortcut).mono().text_sm().font_bold().w(140);
                ui.text(description).text_sm().muted();
            });
        }
    }

    pub(crate) fn prefs_about(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.row().gap(14).items_center().children(|ui| {
            ui.image(&self.logo).w(56.0).h(56.0);
            ui.column().gap(2).children(|ui| {
                ui.text("Bruno for Rust").font_bold().text_size(t.font_size + 4.0);
                ui.text(format_args!("Version {}", env!("CARGO_PKG_VERSION")))
                    .text_sm()
                    .muted();
            });
        });
        ui.separator();
        ui.text(tr(
            "An API client for the desktop: requests, folders, environments, scripts, tests and the runner, compatible with the official Bruno .bru format and OpenCollection YAML.",
        ))
        .text_sm()
        .muted();
        ui.text(tr("What is inside:"))
            .text_sm()
            .font_bold();
        for feature in [
            tr("Collections and requests in .bru or YAML, with folders, tags and request defaults"),
            tr("Environments, variables and {{variable}} interpolation, including system variables"),
            tr("Scripts and tests in JavaScript, assertions, and the collection runner"),
            tr("Code generation for curl, fetch, axios, Python, Go, Rust, Java, C#, PHP and Ruby"),
            tr("Git integration, Markdown documentation export, request history and global search"),
            tr("Themes, dark and light appearance, and English, Simplified and Traditional Chinese"),
        ] {
            ui.row().gap(8).items_center().children(|ui| {
                ui.text("\u{2022}").text_color(t.accent);
                ui.text(feature).text_sm();
            });
        }
        ui.separator();
        ui.row().gap(6).items_center().children(|ui| {
            ui.text(tr("Repository")).text_sm().muted().w(110.0);
            ui.text("https://gitee.com/yunluo/bruno").mono().text_sm();
            if ui
                .button("")
                .icon(IconName::Copy)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Copy"))
                .clicked()
            {
                ui.copy_text("https://gitee.com/yunluo/bruno");
                self.set_status(tr("Copied to clipboard"), false);
            }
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
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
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
        match choice {
            1 => {
                if self.save_editor_at(index) {
                    self.close_tab_now(index);
                    self.pending_close = None;
                    ui.close_dialog("close-tab");
                }
            }
            2 => {
                self.close_tab_now(index);
                self.pending_close = None;
                ui.close_dialog("close-tab");
            }
            3 => {
                self.pending_close = None;
                ui.close_dialog("close-tab");
            }
            _ => {}
        }
    }

    pub(crate) fn new_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-item") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        let title = if self.new_item_kind == 1 {
            tr("New folder")
        } else {
            tr("New request")
        };
        ui.dialog("new-item").title(title).children(|ui| {
            ui.tabs(
                &mut self.new_item_kind,
                &[(0usize, tr("Request")), (1, tr("Folder"))],
            );
            ui.text_input(&mut self.new_item_name)
                .placeholder(tr("Name"));
            ui.text(tr("in {}").replace("{}", &self.new_item_parent.display().to_string()))
                .text_sm()
                .muted();
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button(tr("Cancel")).outline().clicked() {
                    cancel = true;
                }
                if ui.button(tr("Create")).primary().clicked() {
                    create = true;
                }
            });
        });
        if cancel {
            ui.close_dialog("new-item");
        }
        if create && self.create_new_item() {
            ui.close_dialog("new-item");
        }
    }

    pub(crate) fn new_collection_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-collection") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        ui.dialog("new-collection")
            .title("New collection")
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
                ui.text(format_args!("Will create {}", target.display()))
                    .text_sm()
                    .muted();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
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

impl BrunoApp {
    /// The cross-request global search modal.
    pub(crate) fn global_search_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.global_search_open {
            return;
        }
        let mut chosen: Option<PathBuf> = None;
        ui.dialog("global-search")
            .title(tr("Global search"))
            .children(|ui| {
                ui.text_input(&mut self.global_search_query)
                    .placeholder(tr("Search names, URLs, headers and bodies"))
                    .w_fill();
                let Some(collection) = self.collection.as_ref() else {
                    ui.text(tr("Open a collection to search inside it."))
                        .text_sm()
                        .muted();
                    return;
                };
                let hits = search(collection, &self.global_search_query);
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
        if let Some(path) = chosen {
            ui.close_dialog("global-search");
            self.global_search_open = false;
            self.global_search_query.clear();
            self.open_request(path);
        }
    }

    pub(crate) fn history_sheet(&mut self, ui: &mut Ui<'_>) {
        let mut chosen: Option<usize> = None;
        let entries = &self.history.entries;
        ui.sheet("history").title(tr("History")).children(|ui| {
            if entries.is_empty() {
                ui.text("No requests sent yet.").muted();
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
                self.open_collection_path(&root);
                if self
                    .collection
                    .as_ref()
                    .is_some_and(|collection| collection.find(&request_path).is_some())
                {
                    self.open_request(request_path);
                }
            }
        }
    }
}

pub(crate) fn network_settings(
    ui: &mut Ui<'_>,
    http_version: &mut String,
    proxy: &mut ProxyConfig,
    proxy_port: &mut String,
    certs: &mut ClientCertificateSettings,
    stored_cookies: &mut Vec<cookies::CookieSummary>,
    collection_root: Option<&Path>,
) {
    ui.scroll().h(380).w_fill().children(|ui| {
        ui.text(tr("HTTP version")).text_sm().muted().font_bold();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let versions = ["auto", "http1", "http2"];
            let labels: Vec<(usize, String)> = [
                tr("Auto (negotiate)").to_string(),
                "HTTP/1.1".to_string(),
                "HTTP/2".to_string(),
            ]
            .into_iter()
            .enumerate()
            .collect();
            let mut version_index = versions
                .iter()
                .position(|version| version.eq_ignore_ascii_case(http_version.trim()))
                .unwrap_or(0);
            if ui.select(&mut version_index, &labels).w(190).changed() {
                *http_version = versions[version_index].to_string();
            }
        });
        ui.text(tr(
            "The HTTP protocol version used for requests in this collection.",
        ))
        .text_sm()
        .muted();
        ui.separator();
        ui.text(tr("Proxy")).text_sm().muted().font_bold();
        ui.checkbox(&mut proxy.enabled, tr("Use a proxy for requests"));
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
        ui.checkbox(
            &mut certs.enabled,
            tr("Send client certificates to matching hosts"),
        );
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

