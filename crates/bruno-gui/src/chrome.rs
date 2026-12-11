//! Window chrome: title bar, collection toolbar, welcome page, status bar.

use super::*;

impl BrunoApp {
    pub(crate) fn title_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();

        ui.row()
            .w_fill()
            .h(TITLE_BAR_HEIGHT)
            .bg(t.muted)
            .items_center()
            .drag_window()
            .children(|ui| {
                // Left: app menu, as in the official title bar.
                ui.row().pl(6).gap(6).items_center().children(|ui| {
                    let trigger = ui
                        .button("")
                        .icon(IconName::Menu)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Menu"))
                        .response();
                    ui.dropdown_menu(&trigger).children(|ui| {
                        if ui.menu_item(tr("Open collection...")).clicked() {
                            ui.show_file_dialog(
                                "open-collection",
                                FileDialog::open_folder().title("Open Bruno collection"),
                            );
                        }
                        if ui.menu_item(tr("New collection...")).clicked() {
                            ui.open_dialog("new-collection");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("New request")).clicked() {
                            self.begin_new_item(false);
                            ui.open_dialog("new-item");
                        }
                        if ui.menu_item(tr("New folder")).clicked() {
                            self.begin_new_item(true);
                            ui.open_dialog("new-item");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Save request")).clicked() {
                            self.save_editor(ui);
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("History")).clicked() {
                            ui.open_dialog("history");
                        }
                        if ui.menu_item(tr("Environments")).clicked() {
                            self.begin_env_edit();
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Preferences...")).clicked() {
                            self.prefs_tab = 0;
                            ui.open_dialog("preferences");
                        }
                        if ui.menu_item(tr("About Bruno")).clicked() {
                            self.prefs_tab = 4;
                            ui.open_dialog("preferences");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Quit")).danger().clicked() {
                            ui.quit();
                        }
                    });
                    ui.image(&self.logo).w(20).h(20);
                });
                // Center: branding, as in the official title bar.
                ui.spacer();
                ui.text("BRUNO")
                    .text_sm()
                    .font_bold()
                    .text_color(t.muted_foreground);
                ui.spacer();
                // Right: settings, theme, history and window controls.
                ui.row().gap(2).items_center().pr(4).children(|ui| {
                    if ui
                        .button("")
                        .icon(IconName::Gear)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("Preferences")
                        .clicked()
                    {
                        ui.open_dialog("preferences");
                    }
                    let effective_dark = ui.theme().is_dark();
                    if ui
                        .button("")
                        .icon(if effective_dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        })
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Toggle light/dark"))
                        .clicked()
                    {
                        self.settings.appearance = if effective_dark {
                            AppearanceMode::Light
                        } else {
                            AppearanceMode::Dark
                        };
                        let _ = self.settings.save();
                    }
                    if ui
                        .button("")
                        .icon(IconName::History)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("History"))
                        .clicked()
                    {
                        ui.open_dialog("history");
                    }
                    if ui
                        .button("")
                        .icon(IconName::Minus)
                        .icon_only()
                        .ghost()
                        .small()
                        .w(40)
                        .tooltip(tr("Minimize"))
                        .clicked()
                    {
                        ui.minimize_window();
                    }
                    let maximized = ui.window_maximized();
                    if ui
                        .button("")
                        .icon(if maximized {
                            IconName::WindowRestore
                        } else {
                            IconName::WindowMaximize
                        })
                        .icon_only()
                        .ghost()
                        .small()
                        .w(40)
                        .tooltip(if maximized {
                            tr("Restore")
                        } else {
                            tr("Maximize")
                        })
                        .clicked()
                    {
                        ui.set_window_maximized(!maximized);
                    }
                    if ui
                        .button("")
                        .icon(IconName::Close)
                        .icon_only()
                        .ghost()
                        .small()
                        .w(40)
                        .tooltip(tr("Close"))
                        .clicked()
                    {
                        ui.close_window();
                    }
                });
            });
    }

    /// Collection toolbar between the title bar and the panes, mirroring the
    /// official app: the collection menu on the left, runner, git and the
    /// environment selector on the right.
    pub(crate) fn collection_toolbar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let collection_name = self
            .collection
            .as_ref()
            .map(|collection| collection.name().to_string())
            .unwrap_or_else(|| "Collection".to_string());
        let collection_root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.display().to_string())
            .unwrap_or_default();

        ui.row()
            .w_fill()
            .h(34.0)
            .px(10)
            .gap(4)
            .items_center()
            .bg(t.muted)
            .children(|ui| {
                // Left: collection menu with a chevron, as in the official bar.
                let trigger = ui
                    .button(truncate_chars(&collection_name, 28))
                    .ghost()
                    .small()
                    .icon_end(IconName::ChevronDown)
                    .tooltip(collection_root)
                    .response();
                ui.dropdown_menu(&trigger).children(|ui| {
                    if ui.menu_item(tr("New request")).clicked() {
                        self.begin_new_item(false);
                        ui.open_dialog("new-item");
                    }
                    if ui.menu_item(tr("New folder")).clicked() {
                        self.begin_new_item(true);
                        ui.open_dialog("new-item");
                    }
                    ui.menu_separator();
                    if ui.menu_item(tr("Collection settings")).clicked() {
                        self.open_settings(SettingsTarget::Collection);
                    }
                    if ui.menu_item(tr("Import Postman collection...")).clicked() {
                        ui.show_file_dialog(
                            "import-postman",
                            FileDialog::open_file()
                                .title("Import Postman collection")
                                .filter("Postman collection", &["json"]),
                        );
                    }
                    if ui.menu_item(tr("Import OpenAPI document...")).clicked() {
                        ui.show_file_dialog(
                            "import-openapi",
                            FileDialog::open_file()
                                .title("Import OpenAPI document")
                                .filter("OpenAPI document", &["json", "yaml", "yml"]),
                        );
                    }
                    if ui.menu_item(tr("Import OpenAPI from URL...")).clicked() {
                        self.import_url.clear();
                        ui.open_dialog("import-openapi-url");
                    }
                    if ui.menu_item(tr("Import Insomnia collection...")).clicked() {
                        ui.show_file_dialog(
                            "import-insomnia",
                            FileDialog::open_file()
                                .title("Import Insomnia collection")
                                .filter("Insomnia collection", &["json", "yaml", "yml"]),
                        );
                    }
                    if ui.menu_item(tr("Import Postman environment...")).clicked() {
                        ui.show_file_dialog(
                            "import-postman-env",
                            FileDialog::open_file()
                                .title("Import Postman environment")
                                .filter("Postman environment", &["json"]),
                        );
                    }
                    ui.menu_separator();
                    if ui.menu_item(tr("Run collection")).clicked() {
                        let target = self
                            .collection
                            .as_ref()
                            .map(|collection| collection.root.clone());
                        if let Some(target) = target {
                            let label = self
                                .collection
                                .as_ref()
                                .map(|collection| collection.name().to_string())
                                .unwrap_or_else(|| "Collection".to_string());
                            self.open_run_config(ui, target, label);
                        }
                    }
                    if ui.menu_item(tr("Export documentation...")).clicked() {
                        self.export_docs(ui);
                    }
                    if ui.menu_item(tr("Export HTML documentation...")).clicked() {
                        self.export_docs_html(ui);
                    }
                    if ui.menu_item(tr("Export Postman collection...")).clicked() {
                        self.export_postman(ui);
                    }
                    if ui.menu_item(tr("Export OpenAPI spec...")).clicked() {
                        self.export_openapi(ui);
                    }
                    if ui.menu_item(tr("History")).clicked() {
                        ui.open_dialog("history");
                    }
                    if ui.menu_item(tr("Environments")).clicked() {
                        self.begin_env_edit();
                    }
                    ui.menu_separator();
                    if ui.menu_item(tr("Git...")).clicked() {
                        self.git_loaded = false;
                        self.git_error = None;
                        self.git_status = None;
                        ui.open_dialog("git");
                    }
                });
                ui.spacer();
                // Right: variables sidebar, runner, git, environment selector.
                if ui
                    .button("")
                    .icon(IconName::Braces)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Variables"))
                    .clicked()
                {
                    self.vars_sidebar_open = !self.vars_sidebar_open;
                }
                if ui
                    .button(tr("Runner"))
                    .ghost()
                    .small()
                    .icon(IconName::Play)
                    .clicked()
                {
                    let target = self
                        .collection
                        .as_ref()
                        .map(|collection| collection.root.clone());
                    if let Some(target) = target {
                        let label = self
                            .collection
                            .as_ref()
                            .map(|collection| collection.name().to_string())
                            .unwrap_or_else(|| "Collection".to_string());
                        self.open_run_config(ui, target, label);
                    }
                }
                if ui
                    .button("")
                    .icon(IconName::GitBranch)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Git..."))
                    .clicked()
                {
                    self.git_loaded = false;
                    self.git_error = None;
                    self.git_status = None;
                    ui.open_dialog("git");
                }
                let env_label = self
                    .environment
                    .clone()
                    .unwrap_or_else(|| tr("No environment").to_string());
                let env_trigger = ui
                    .button(truncate_chars(&env_label, 24))
                    .ghost()
                    .small()
                    .icon_end(IconName::ChevronDown)
                    .response();
                ui.dropdown_menu(&env_trigger).children(|ui| {
                    let mut options: Vec<(usize, String)> =
                        vec![(0, tr("No environment").to_string())];
                    if let Some(collection) = self.collection.as_ref() {
                        for (index, env) in collection.environments.iter().enumerate() {
                            options.push((index + 1, env.name.clone()));
                        }
                    }
                    for (index, name) in &options {
                        let marker = if self.env_index == *index { "✓  " } else { "" };
                        if ui
                            .menu_item(format_args!("{marker}{name}"))
                            .clicked()
                        {
                            self.env_index = *index;
                            self.apply_environment_selection();
                        }
                    }
                    // The app-wide global environments, as in the official
                    // selector's Global tab.
                    ui.menu_separator();
                    if ui.menu_item(tr("No global environment")).clicked() {
                        self.global_envs.active = None;
                        self.save_global_envs();
                    }
                    let active_global = self.global_envs.active.clone();
                    let global_names: Vec<String> = self
                        .global_envs
                        .environments
                        .iter()
                        .map(|env| env.name.clone())
                        .collect();
                    for name in global_names {
                        let marker = if active_global.as_deref() == Some(name.as_str()) {
                            "✓  "
                        } else {
                            ""
                        };
                        if ui.menu_item(format_args!("{marker}{name}")).clicked() {
                            self.global_envs.active = Some(name);
                            self.save_global_envs();
                        }
                    }
                    ui.menu_separator();
                    if ui.menu_item(tr("Edit environments")).clicked() {
                        self.begin_env_edit();
                    }
                    if ui.menu_item(tr("Manage global environments")).clicked() {
                        self.begin_global_edit();
                        ui.open_dialog("global-envs");
                    }
                });
            });
    }

    pub(crate) fn welcome(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let recent: Vec<PathBuf> = self.history.recent_collections.clone();
        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.column()
                    .w(560)
                    .p(28)
                    .gap(14)
                    .bg(t.surface)
                    .border(1, t.border)
                    .rounded(t.radius_lg)
                    .children(|ui| {
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.image(&self.logo).w(56).h(56);
                            ui.title("Bruno");
                        });
                        ui.text(
                            "A fast, offline-first API client. Your collection stays plain text.",
                        )
                        .muted();
                        ui.row().gap(8).children(|ui| {
                            if ui
                                .button("Open collection")
                                .primary()
                                .icon(IconName::Folder)
                                .clicked()
                            {
                                ui.show_file_dialog(
                                    "open-collection",
                                    FileDialog::open_folder().title("Open Bruno collection"),
                                );
                            }
                            if ui
                                .button("New collection")
                                .outline()
                                .icon(IconName::Plus)
                                .clicked()
                            {
                                ui.open_dialog("new-collection");
                            }
                        });
                        ui.separator();
                        ui.text("Recent collections").text_sm().muted().font_bold();
                        if recent.is_empty() {
                            ui.text("No collections opened yet.").muted().text_sm();
                        }
                        for path in &recent {
                            let label = path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("Collection");
                            if ui
                                .button(format_args!("{label}    {}", path.display()))
                                .outline()
                                .w_fill()
                                .clicked()
                            {
                                self.open_collection_path(path);
                            }
                        }
                        ui.text("You can also start the app with a path: bruno <collection>")
                            .text_sm()
                            .muted();
                    });
            });
    }

}

impl BrunoApp {
    pub(crate) fn empty_state(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.icon(IconName::File)
                    .size(36)
                    .text_color(t.muted_foreground);
                ui.text("No request open").muted();
                ui.text("Select a request from the sidebar, or create one with the + button.")
                    .text_sm()
                    .muted();
            });
    }

    pub(crate) fn status_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let color = if self.status_error {
            t.danger
        } else {
            t.muted_foreground
        };
        let status = self.status.clone();
        let count = self
            .collection
            .as_ref()
            .map(|collection| all_requests(collection).len())
            .unwrap_or(0);
        ui.row()
            .w_fill()
            .h(STATUS_BAR_HEIGHT)
            .px(10)
            .gap(8)
            .items_center()
            .bg(t.muted)
            .children(|ui| {
                ui.text(status).text_sm().text_color(color).truncate();
                ui.spacer();
                if self.sending {
                    ui.text(tr("Sending...")).text_sm().muted();
                }
                if count > 0 {
                    ui.text(format_args!("{count} requests")).text_sm().muted();
                }
                let layout_icon = if self.layout_horizontal {
                    IconName::PanelBottom
                } else {
                    IconName::PanelRight
                };
                if ui
                    .button("")
                    .icon(layout_icon)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Toggle request/response layout"))
                    .clicked()
                {
                    self.layout_horizontal = !self.layout_horizontal;
                    self.settings.horizontal_layout = self.layout_horizontal;
                    let _ = self.settings.save();
                }
                ui.text(format_args!("v{}", env!("CARGO_PKG_VERSION")))
                    .text_sm()
                    .muted();
            });
    }

}

