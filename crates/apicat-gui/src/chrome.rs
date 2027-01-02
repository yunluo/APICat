//! Window chrome: title bar, welcome page, status bar.

use super::*;

/// DWM draws the active window frame 1/9 of the way from the system accent
/// towards the gray of its brightest channel. Matching that tint lets the
/// top edge blend into the frame Windows paints on the other three edges.
#[cfg(any(windows, test))]
fn accent_frame_rgb(accent: u32) -> u32 {
    let r = (accent >> 16) & 0xff;
    let g = (accent >> 8) & 0xff;
    let b = accent & 0xff;
    let peak = r.max(g).max(b);
    let tint = |channel: u32| (8 * channel + peak + 4) / 9;
    (tint(r) << 16) | (tint(g) << 8) | tint(b)
}

/// The active window frame color Windows draws on the left, right and bottom
/// edges. CPUI removes the top non-client border, so the title bar draws a
/// matching 1px line when this window is in front.
#[cfg(windows)]
fn active_window_border(ui: &Ui<'_>) -> Option<Color> {
    use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetSysColor(index: i32) -> u32;
    }
    const COLOR_HIGHLIGHT: i32 = 13;
    let window = ui.window_handle().ok()?;
    let RawWindowHandle::Win32(handle) = window.as_raw() else {
        return None;
    };
    let hwnd = handle.hwnd.get() as *mut c_void;
    if unsafe { GetForegroundWindow() } != hwnd {
        return None;
    }
    // GetSysColor returns 0x00BBGGRR.
    let accent = unsafe { GetSysColor(COLOR_HIGHLIGHT) };
    let rgb = ((accent & 0xff) << 16) | (accent & 0xff00) | ((accent >> 16) & 0xff);
    Some(Color::hex(accent_frame_rgb(rgb)))
}

impl ApicatApp {
    pub(crate) fn title_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();

        #[cfg(windows)]
        let top_border = if ui.window_maximized() {
            None
        } else {
            active_window_border(ui)
        };
        ui.row()
            .w_fill()
            .h(TITLE_BAR_HEIGHT)
            .bg(t.muted)
            .items_center()
            .drag_window()
            .children(|ui| {
                // Left: app menu and collection menu, as in the official title
                // bar.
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
                                FileDialog::open_folder().title(tr("Open collection")),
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
                        if ui.menu_item(tr("About APICat")).clicked() {
                            self.prefs_tab = 4;
                            ui.open_dialog("preferences");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Quit")).danger().clicked() {
                            ui.quit();
                        }
                    });
                    // The collection's menu, where the official title bar has
                    // the workspace.
                    if self.collection.is_some() {
                        self.collection_menu(ui);
                    }
                });
                // Center: the logo before the name, as in the official title
                // bar.
                ui.spacer();
                ui.row().gap(6).items_center().children(|ui| {
                    // The logo is the same image the executable carries as
                    // its icon, so the title bar, the window, the taskbar and
                    // Explorer all show one cat.
                    let size = t.font_size + 2.0;
                    ui.image(&self.logo).w(size * 1.125).h(size);
                    ui.text("APICAT")
                        .text_sm()
                        .font_bold()
                        .text_color(t.muted_foreground);
                });
                ui.spacer();
                // Right: settings, theme, history and window controls.
                ui.row().gap(2).items_center().pr(4).children(|ui| {
                    if ui
                        .button("")
                        .icon(IconName::Gear)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Preferences"))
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
                    // Official AppTitleBar keeps the response layout toggle
                    // among the title-bar actions, next to the window controls.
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
                    // A hairline keeps the window controls apart from the app
                    // actions beside them.
                    ui.row()
                        .w(1)
                        .h(16)
                        .ml(4)
                        .mr(2)
                        .bg(t.border)
                        .children(|_| {});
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
                #[cfg(windows)]
                if let Some(color) = top_border {
                    ui.row()
                        .absolute()
                        .top(0)
                        .inset_x(0)
                        .h(1.0)
                        .bg(color)
                        .children(|_| {});
                }
            });
    }

    /// The collection menu, in the title bar beside the app menu: the name of
    /// the collection with a chevron, where the official title bar has the
    /// workspace.
    fn collection_menu(&mut self, ui: &mut Ui<'_>) {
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

        ui.row().items_center().children(|ui| {
            // The collection's name with a chevron, as the official title
            // bar shows the workspace.
            let trigger = ui
                .button(truncate_chars(&collection_name, 28))
                .ghost()
                .small()
                .icon_end(IconName::ChevronDown)
                .tooltip(collection_root)
                .response();
            ui.dropdown_menu(&trigger).children(|ui| {
                if ui.menu_item(tr("Open collection...")).clicked() {
                    ui.show_file_dialog(
                        "open-collection",
                        FileDialog::open_folder().title(tr("Open collection")),
                    );
                }
                if ui.menu_item(tr("New collection...")).clicked() {
                    ui.open_dialog("new-collection");
                }
                ui.menu_separator();
                let recent = self.history.recent_collections.clone();
                let active_root = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.root.clone());
                let _ = ui.submenu(tr("Recent collections")).children(|ui| {
                    if recent.is_empty() {
                        ui.text(tr("No collections opened yet.")).text_sm().muted();
                    }
                    for path in recent {
                        let name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("Collection");
                        let parent = path
                            .parent()
                            .and_then(Path::file_name)
                            .and_then(|name| name.to_str())
                            .unwrap_or("");
                        let entry = truncate_chars(&format!("{name}  —  {parent}"), 48);
                        let is_active = active_root.as_ref() == Some(&path);
                        if ui
                            .menu_item(entry)
                            .when(is_active, |item| item.icon(IconName::Check))
                            .clicked()
                        {
                            self.open_collection_path(&path);
                        }
                    }
                });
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
                if ui.menu_item(tr("Collection settings")).clicked() {
                    self.open_settings(ui, SettingsTarget::Collection);
                }
                ui.menu_separator();
                // Imports and exports live in submenus, so the collection
                // menu stays a short list instead of sixteen flat rows.
                let _ = ui.submenu(tr("Import")).children(|ui| {
                    if ui.menu_item(tr("Import Postman collection...")).clicked() {
                        ui.show_file_dialog(
                            "import-postman",
                            FileDialog::open_file()
                                .title(tr("Import Postman collection"))
                                .filter("Postman collection", &["json"]),
                        );
                    }
                    if ui.menu_item(tr("Import OpenAPI document...")).clicked() {
                        ui.show_file_dialog(
                            "import-openapi",
                            FileDialog::open_file()
                                .title(tr("Import OpenAPI document"))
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
                                .title(tr("Import Insomnia collection"))
                                .filter("Insomnia collection", &["json", "yaml", "yml"]),
                        );
                    }
                    if ui.menu_item(tr("Import HAR file...")).clicked() {
                        ui.show_file_dialog(
                            "import-har",
                            FileDialog::open_file()
                                .title(tr("Import HAR file"))
                                .filter("HAR file", &["har", "json"]),
                        );
                    }
                    if ui.menu_item(tr("Import Postman environment...")).clicked() {
                        ui.show_file_dialog(
                            "import-postman-env",
                            FileDialog::open_file()
                                .title(tr("Import Postman environment"))
                                .filter("Postman environment", &["json"]),
                        );
                    }
                });
                let _ = ui.submenu(tr("Export")).children(|ui| {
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
                });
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
                if ui.menu_item(tr("History")).clicked() {
                    ui.open_dialog("history");
                }
                if ui.menu_item(tr("Environments")).clicked() {
                    self.begin_env_edit();
                }
                ui.menu_separator();
                if ui.menu_item(tr("Git...")).clicked() {
                    self.open_git_dialog(ui);
                }
            });
        });
    }

    /// The variables sidebar and runner buttons, in the left group of the
    /// status bar.
    fn collection_actions(&mut self, ui: &mut Ui<'_>) {
        if ui
            .button("")
            .icon(IconName::Braces)
            .icon_only()
            .ghost()
            .tooltip(tr("Variables"))
            .clicked()
        {
            self.vars_sidebar_open = !self.vars_sidebar_open;
        }
        if ui
            .button("")
            .icon(IconName::KeyValue)
            .icon_only()
            .ghost()
            .tooltip(tr("Cookies"))
            .clicked()
        {
            self.open_cookie_manager(ui);
        }
        if ui
            .button(tr("Runner"))
            .ghost()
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
    }

    /// The Git button, in the right group of the status bar beside the
    /// request count and version.
    fn git_action(&mut self, ui: &mut Ui<'_>) {
        if ui
            .button("")
            .icon(IconName::GitBranch)
            .icon_only()
            .ghost()
            .tooltip(tr("Git..."))
            .clicked()
        {
            self.open_git_dialog(ui);
        }
    }

    /// The environment selector, at the left of the status bar as in the
    /// official app: the collection's environments, then the app-wide global
    /// ones, then the commands.
    fn environment_picker(&mut self, ui: &mut Ui<'_>) {
        let env_label = self
            .environment
            .clone()
            .unwrap_or_else(|| tr("No environment").to_string());
        let env_trigger = ui
            .button(truncate_chars(&env_label, 24))
            .ghost()
            .icon(IconName::Layers)
            .icon_end(IconName::ChevronDown)
            .tooltip(tr("Environment"))
            .response();
        ui.dropdown_menu(&env_trigger).children(|ui| {
            let mut options: Vec<(usize, String)> = vec![(0, tr("No environment").to_string())];
            if let Some(collection) = self.collection.as_ref() {
                for (index, env) in collection.environments.iter().enumerate() {
                    options.push((index + 1, env.name.clone()));
                }
            }
            ui.menu_label(tr("Collection environments"));
            for (index, name) in &options {
                let selected = self.env_index == *index;
                if ui
                    .menu_item(name)
                    .when(selected, |item| item.icon(IconName::Check))
                    .clicked()
                {
                    self.env_index = *index;
                    self.apply_environment_selection();
                }
            }
            // The app-wide global environments, as in the official
            // selector's Global tab.
            ui.menu_separator();
            ui.menu_label(tr("Global environments (app-wide)"));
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
                let selected = active_global.as_deref() == Some(name.as_str());
                if ui
                    .menu_item(&name)
                    .when(selected, |item| item.icon(IconName::Check))
                    .clicked()
                {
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
                            ui.image(&self.logo).w(63).h(56);
                            ui.title("APICat");
                        });
                        ui.text(tr(
                            "A fast, offline-first API client. Your collection stays plain text.",
                        ))
                        .muted();
                        ui.row().gap(8).children(|ui| {
                            if ui
                                .button(tr("Open collection"))
                                .primary()
                                .icon(IconName::Folder)
                                .clicked()
                            {
                                ui.show_file_dialog(
                                    "open-collection",
                                    FileDialog::open_folder().title(tr("Open collection")),
                                );
                            }
                            if ui
                                .button(tr("New collection"))
                                .outline()
                                .icon(IconName::Plus)
                                .clicked()
                            {
                                ui.open_dialog("new-collection");
                            }
                        });
                        ui.separator();
                        ui.text(tr("Recent collections"))
                            .text_sm()
                            .muted()
                            .font_bold();
                        if recent.is_empty() {
                            ui.text(tr("No collections opened yet.")).muted().text_sm();
                        }
                        for path in &recent {
                            let label = path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("Collection");
                            let entry =
                                truncate_chars(&format!("{label}    {}", path.display()), 64);
                            if ui.button(entry).outline().w_fill().clicked() {
                                self.open_collection_path(path);
                            }
                        }
                        ui.text(tr(
                            "You can also start the app with a path: apicat <collection>",
                        ))
                        .text_sm()
                        .muted();
                    });
            });
    }
}

impl ApicatApp {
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
                ui.text(tr("No request open")).muted();
                ui.text(tr(
                    "Select a request from the sidebar, or create one with the + button.",
                ))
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
        let status = if self.status == "Ready" {
            tr("Ready").to_string()
        } else {
            self.status.clone()
        };
        let count = self
            .collection
            .as_ref()
            .map(|collection| all_requests(collection).len())
            .unwrap_or(0);
        // Official StatusBar: sidebar.bg (mantle in light themes, base in dark
        // ones), a top hairline, 1rem side padding and a divider before the
        // version. The interface zoom lives only in Preferences → Display, and
        // the request/response layout toggle sits in the title bar.
        let bar_bg = if t.is_dark() { t.background } else { t.muted };
        ui.column().w_fill().children(|ui| {
            ui.row().w_fill().h(1).bg(t.border).children(|_| {});
            ui.row()
                .w_fill()
                .h(STATUS_BAR_HEIGHT - 1.0)
                .px(16)
                .gap(8)
                .items_center()
                .bg(bar_bg)
                .children(|ui| {
                    // Left group: environment, collection tools and the
                    // transient status text, mirroring the official status
                    // bar's left action group.
                    if self.collection.is_some() {
                        self.environment_picker(ui);
                    }
                    // The variables sidebar and runner, where the collection
                    // toolbar used to hold them.
                    if self.collection.is_some() {
                        self.collection_actions(ui);
                    }
                    if !status.is_empty() {
                        ui.text(status).text_sm().text_color(color).truncate();
                    }
                    ui.spacer();
                    // Right group: Git, request count, divider and version.
                    if self.collection.is_some() {
                        self.git_action(ui);
                    }
                    if count > 0 {
                        ui.text(format_args!("{count} {}", tr("requests")))
                            .text_sm()
                            .muted();
                    }
                    ui.row()
                        .w(1)
                        .h(16)
                        .ml(4)
                        .mr(2)
                        .bg(t.border)
                        .children(|_| {});
                    ui.text(format_args!("v{}", env!("CARGO_PKG_VERSION")))
                        .text_sm()
                        .muted();
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_frame_matches_the_windows_border_tint() {
        assert_eq!(accent_frame_rgb(0x0078d7), 0x1883d7);
    }
}
