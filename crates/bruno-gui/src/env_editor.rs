//! The environments editor tab and environment CRUD.

use super::*;
use crate::request::kv_table;

impl BrunoApp {
    pub(crate) fn apply_environment_selection(&mut self) {
        self.environment = self
            .env_index
            .checked_sub(1)
            .and_then(|index| self.collection.as_ref()?.environments.get(index))
            .map(|env| env.name.clone());
        self.history.last_environment = self.environment.clone();
        let _ = self.history.save();
    }

}

impl BrunoApp {
    pub(crate) fn begin_env_edit(&mut self) {
        let Some(collection) = &self.collection else {
            return;
        };
        self.env_edit_index = self
            .env_edit_index
            .min(collection.environments.len().saturating_sub(1));
        self.env_edit_vars = collection
            .environments
            .get(self.env_edit_index)
            .map(|env| env.vars.clone())
            .unwrap_or_default();
        // The environments editor is a main-area tab, as in the official app.
        self.env_editor_active = true;
        self.runner_active = false;
        self.terminal_active = false;
    }

    pub(crate) fn load_env_edit_vars(&mut self) {
        self.env_edit_vars = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environments.get(self.env_edit_index))
            .map(|env| env.vars.clone())
            .unwrap_or_default();
    }

    pub(crate) fn save_env_edit(&mut self) -> bool {
        let index = self.env_edit_index;
        let vars = self.env_edit_vars.clone();
        let Some(collection) = self.collection.as_mut() else {
            return false;
        };
        let Some(env) = collection.environments.get_mut(index) else {
            return false;
        };
        env.vars = vars;
        match save_environment(env) {
            Ok(()) => {
                let name = env.name.clone();
                self.reload_collection();
                self.set_status(format!("Saved environment {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not save environment: {error}"), true);
                false
            }
        }
    }

}

impl BrunoApp {
    /// The environments editor shown as a main-area tab, mirroring the
    /// official app: environment list on the left, variable table on the
    /// right, with Variables and Secrets panes.
    pub(crate) fn environments_panel(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let names: Vec<String> = self
            .collection
            .as_ref()
            .map(|collection| {
                collection
                    .environments
                    .iter()
                    .map(|env| env.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        if !names.is_empty() {
            self.env_edit_index = self.env_edit_index.min(names.len() - 1);
        }
        let mut switched = false;
        let mut save = false;
        let mut reset = false;
        let mut create = false;
        let mut rename = false;
        let mut delete = false;
        ui.row().w_fill().h_fill().children(|ui| {
            // Left: the environment list, as in the official editor.
            ui.column()
                .w(240)
                .h_fill()
                .bg(t.muted)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .px(10)
                        .pt(10)
                        .pb(4)
                        .gap(4)
                        .items_center()
                        .children(|ui| {
                            ui.text(tr("ENVIROMENTS")).text_sm().muted().font_bold();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("New environment"))
                                .clicked()
                            {
                                create = true;
                            }
                        });
                    ui.row().w_fill().px(8).pb(6).gap(6).children(|ui| {
                        ui.text_input(&mut self.env_manage_name)
                            .placeholder(tr("New environment"))
                            .w_fill();
                        if ui
                            .button(tr("Create"))
                            .small()
                            .outline()
                            .clicked()
                        {
                            create = true;
                        }
                    });
                    ui.scroll().h_fill().px(6).children(|ui| {
                        if names.is_empty() {
                            ui.text(tr("No environments found. Create one above."))
                                .muted()
                                .text_sm();
                        }
                        for (index, name) in names.iter().enumerate() {
                            let selected = self.env_edit_index == index;
                            let (_, response) = ui
                                .row()
                                .w_fill()
                                .h(30)
                                .px(8)
                                .gap(6)
                                .items_center()
                                .rounded(t.radius_sm)
                                .when(selected, |row| {
                                    row.bg(t.background).border(1, t.border)
                                })
                                .when(!selected, |row| {
                                    row.hover(|style| style.bg(t.background))
                                })
                                .children_with_response(|ui| {
                                    ui.text(name).truncate();
                                    ui.spacer();
                                    if selected {
                                        ui.icon(IconName::Check)
                                            .size(14)
                                            .text_color(t.success);
                                    }
                                });
                            if response.clicked() && !selected {
                                self.env_edit_index = index;
                                switched = true;
                            }
                            if response.secondary_clicked() {
                                ui.context_menu(&response).children(|ui| {
                                    if ui.menu_item(tr("Rename")).clicked() {
                                        rename = true;
                                    }
                                    if ui.menu_item(tr("Delete")).clicked() {
                                        delete = true;
                                    }
                                });
                            }
                        }
                    });
                    ui.spacer();
                    ui.separator();
                    // Footer: .env files block, as in the official editor.
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(6)
                        .gap(6)
                        .items_center()
                        .children(|ui| {
                            let chevron = if self.envfiles_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            };
                            if ui
                                .button("")
                                .icon(chevron)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Toggle .env files"))
                                .clicked()
                            {
                                self.envfiles_open = !self.envfiles_open;
                            }
                            ui.text(tr(".ENV FILES")).text_sm().muted();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Add .env file"))
                                .clicked()
                            {
                                self.set_status(
                                    ".env files are not implemented in the Rust version yet.",
                                    true,
                                );
                            }
                        });
                });
            ui.column().w(1).h_fill().bg(t.border);
            // Right: the selected environment's variable table.
            ui.column().w_fill().h_fill().p(14).gap(10).children(|ui| {
                let env_name = names
                    .get(self.env_edit_index)
                    .cloned()
                    .unwrap_or_default();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.title(env_name.as_str());
                    ui.spacer();
                    if ui.button(tr("Rename")).small().outline().clicked() {
                        rename = true;
                    }
                    if ui
                        .button(tr("Delete"))
                        .small()
                        .outline()
                        .danger()
                        .clicked()
                    {
                        delete = true;
                    }
                });
                let tabs: Vec<(usize, String)> = vec![
                    (0, tr("Variables").to_string()),
                    (1, tr("Secrets").to_string()),
                ];
                ui.tabs(&mut self.env_editor_tab, &tabs).line();
                if self.env_editor_tab == 0 {
                    kv_table(ui, &mut self.env_edit_vars, tr("Name"), tr("Value"));
                } else {
                    ui.text(tr(
                        "Secrets live in the vars:secret section of the environment file.",
                    ))
                    .muted()
                    .text_sm();
                }
                ui.spacer();
                ui.row().gap(8).children(|ui| {
                    if ui
                        .button(tr("Save"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        save = true;
                    }
                    if ui.button(tr("Reset")).outline().clicked() {
                        reset = true;
                    }
                });
            });
        });
        if switched {
            self.load_env_edit_vars();
        }
        if create {
            self.create_env_from_input();
        }
        if rename {
            self.env_rename_name = names.get(self.env_edit_index).cloned().unwrap_or_default();
            ui.open_dialog("rename-env");
        }
        if delete {
            self.delete_selected_env();
            return;
        }
        if reset {
            self.load_env_edit_vars();
        }
        if save && self.save_env_edit() {
            self.load_env_edit_vars();
        }
    }

    /// Small prompt dialog backing the Rename action in the environments
    /// editor tab.
    pub(crate) fn rename_env_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("rename-env") {
            return;
        }
        let mut confirm = false;
        let mut cancel = false;
        ui.dialog("rename-env")
            .title(tr("Rename environment"))
            .children(|ui| {
                ui.text_input(&mut self.env_rename_name).w_fill();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Rename")).primary().clicked() {
                        confirm = true;
                    }
                });
            });
        if cancel {
            ui.close_dialog("rename-env");
        }
        if confirm {
            self.rename_selected_env();
            ui.close_dialog("rename-env");
        }
    }

    pub(crate) fn selected_env_path(&self) -> Option<PathBuf> {
        let collection = self.collection.as_ref()?;
        let env = collection.environments.get(self.env_edit_index)?;
        Some(env.path.clone())
    }

    pub(crate) fn create_env_from_input(&mut self) -> bool {
        let Some(collection) = self.collection.as_ref() else {
            return false;
        };
        let root = collection.root.clone();
        let name = self.env_manage_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter a name for the environment", true);
            return false;
        }
        match create_environment(&root, &name) {
            Ok(_) => {
                self.env_manage_name.clear();
                self.reload_collection();
                if let Some(collection) = self.collection.as_ref() {
                    if let Some(index) = collection
                        .environments
                        .iter()
                        .position(|env| env.name == name)
                    {
                        self.env_edit_index = index;
                    }
                }
                self.load_env_edit_vars();
                self.set_status(format!("Environment {name} created"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not create the environment: {error}"), true);
                false
            }
        }
    }

    pub(crate) fn rename_selected_env(&mut self) -> bool {
        let Some(path) = self.selected_env_path() else {
            return false;
        };
        let name = self.env_rename_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter the new environment name", true);
            return false;
        }
        match rename_environment(&path, &name) {
            Ok(_) => {
                self.env_rename_name.clear();
                self.reload_collection();
                if let Some(collection) = self.collection.as_ref() {
                    if let Some(index) = collection
                        .environments
                        .iter()
                        .position(|env| env.name == name)
                    {
                        self.env_edit_index = index;
                    }
                }
                self.load_env_edit_vars();
                self.set_status(format!("Environment renamed to {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not rename the environment: {error}"), true);
                false
            }
        }
    }

    pub(crate) fn delete_selected_env(&mut self) -> bool {
        let Some(path) = self.selected_env_path() else {
            return false;
        };
        match delete_environment(&path) {
            Ok(()) => {
                self.reload_collection();
                self.env_edit_index = 0;
                self.load_env_edit_vars();
                self.set_status("Environment deleted", false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not delete the environment: {error}"), true);
                false
            }
        }
    }

}

