//! The environments editor tab and environment CRUD.

use super::*;
use crate::request::{bare_checkbox, kv_table};
use apicat_core::model::Environment;
use apicat_core::secrets::SecretsStore;

impl ApicatApp {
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

impl ApicatApp {
    pub(crate) fn begin_env_edit(&mut self) {
        let Some(collection) = &self.collection else {
            return;
        };
        self.env_edit_index = self
            .env_edit_index
            .min(collection.environments.len().saturating_sub(1));
        let (vars, secrets) = collection
            .environments
            .get(self.env_edit_index)
            .map(|env| split_secret_vars(&env.vars, &env.secrets))
            .unwrap_or_default();
        self.env_edit_vars = vars;
        self.env_edit_secrets = secrets;
        // A fresh environment starts masked again.
        self.env_secrets_shown = false;
        // The environments editor is a main-area tab, as in the official app.
        self.env_editor_active = true;
        self.runner_active = false;
    }

    pub(crate) fn load_env_edit_vars(&mut self) {
        let (vars, secrets) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environments.get(self.env_edit_index))
            .map(|env| split_secret_vars(&env.vars, &env.secrets))
            .unwrap_or_default();
        self.env_edit_vars = vars;
        self.env_edit_secrets = secrets;
        // A fresh environment starts masked again.
        self.env_secrets_shown = false;
    }

    pub(crate) fn save_env_edit(&mut self) -> bool {
        let index = self.env_edit_index;
        let mut vars = self.env_edit_vars.clone();
        vars.extend(self.env_edit_secrets.clone());
        // The tables always keep one blank placeholder row at the bottom;
        // it is an invitation to add a pair, not a variable to write out.
        vars.retain(|row| !(row.key.is_empty() && row.value.is_empty()));
        let secrets = self
            .env_edit_secrets
            .iter()
            .filter(|row| !row.key.is_empty())
            .map(|row| SecretVar {
                name: row.key.clone(),
                enabled: row.enabled,
            })
            .collect();
        let Some(collection) = self.collection.as_mut() else {
            return false;
        };
        let root = collection.root.clone();
        let Some(env) = collection.environments.get_mut(index) else {
            return false;
        };
        env.vars = vars;
        env.secrets = secrets;
        match save_env_secrets(env, &root) {
            Ok(()) => {
                let name = env.name.clone();
                self.reload_collection();
                self.set_status(trf("Saved environment {name}", &[("name", &name)]), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not save environment: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }
}

/// Writes an environment the way the official app does: secret values go
/// into the app-level encrypted store and the file keeps only their names.
pub(crate) fn save_env_secrets(env: &mut Environment, root: &Path) -> anyhow::Result<()> {
    apicat_core::secrets::move_values_out(env, &SecretsStore::app_default(), root)?;
    save_environment(env)
}

/// Splits an environment's rows into ordinary variables and the rows whose
/// names appear in its secret list. A secret with no row in `vars` — the
/// official app keeps secret values out of the file — is materialized as an
/// empty editable row, so saving cannot silently drop its name.
pub(crate) fn split_secret_vars(
    vars: &[KeyValue],
    secrets: &[SecretVar],
) -> (Vec<KeyValue>, Vec<KeyValue>) {
    let secret_names: HashSet<&str> = secrets.iter().map(|secret| secret.name.as_str()).collect();
    let mut plain = Vec::new();
    let mut secret_rows = Vec::new();
    for row in vars {
        if !row.key.is_empty() && secret_names.contains(row.key.as_str()) {
            secret_rows.push(row.clone());
        } else {
            plain.push(row.clone());
        }
    }
    for secret in secrets {
        if !secret_rows.iter().any(|row| row.key == secret.name) {
            secret_rows.push(KeyValue {
                key: secret.name.clone(),
                value: String::new(),
                enabled: secret.enabled,
                description: None,
                local: false,
                kind: None,
                content_type: None,
            });
        }
    }
    (plain, secret_rows)
}

/// The `.env*` files of a collection root, in file-name order.
pub(crate) fn dotenv_files(root: &Path) -> Vec<PathBuf> {
    apicat_core::dotenv::dotenv_file_list(root)
}

/// The secrets table: like the variables table, but the values are dots
/// until the header's eye button reveals them, as in the official editor.
pub(crate) fn secret_table(ui: &mut Ui<'_>, rows: &mut Vec<KeyValue>, shown: &mut bool) {
    let t = ui.theme();
    // Keep one blank row at the bottom for the next pair.
    let blank = rows
        .last()
        .map(|row| row.key.is_empty() && row.value.is_empty())
        .unwrap_or(false);
    if !blank {
        rows.push(KeyValue::new("", ""));
    }
    let last_index = rows.len();
    ui.row()
        .w_fill()
        .h(34)
        .gap(6)
        .items_center()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            ui.row().w(28).children(|_| {});
            ui.row().w(104).px(6).children(|ui| {
                ui.text(tr("Name")).text_sm().font_bold();
            });
            ui.row().w_fill().px(6).children(|ui| {
                ui.text(tr("Value")).text_sm().font_bold();
            });
            let icon = if *shown {
                IconName::EyeOff
            } else {
                IconName::Eye
            };
            if ui
                .button("")
                .icon(icon)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Show values"))
                .clicked()
            {
                *shown = !*shown;
            }
            ui.row().w(36).children(|_| {});
        });
    let mut remove = None;
    for (index, row) in rows.iter_mut().enumerate() {
        let blank_row = index + 1 == last_index;
        ui.row()
            .w_fill()
            .h(36)
            .gap(6)
            .items_center()
            .children(|ui| {
                ui.row().w(28).center().children(|ui| {
                    bare_checkbox(ui, &mut row.enabled, false);
                });
                ui.text_input(&mut row.key).placeholder(tr("Name")).w(104);
                let mut input = ui
                    .text_input(&mut row.value)
                    .placeholder(tr("Value"))
                    .w_fill();
                if !*shown {
                    input = input.password();
                }
                drop(input);
                if blank_row {
                    ui.row().w(36).children(|_| {});
                } else if ui
                    .button("")
                    .icon(IconName::Trash)
                    .icon_only()
                    .ghost()
                    .small()
                    .w(36)
                    .tooltip(tr("Delete"))
                    .clicked()
                {
                    remove = Some(index);
                }
            });
    }
    if let Some(index) = remove {
        rows.remove(index);
    }
}

impl ApicatApp {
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
        let mut envfile = false;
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
                            ui.text(tr("Environments")).text_sm().muted().font_bold();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Create environment"))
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
                            ui.text(tr("No environments")).muted().text_sm();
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
                            // Declared every frame: the framework keeps only
                            // the menus that are declared in the current frame.
                            ui.context_menu(&response).children(|ui| {
                                if ui.menu_item(tr("Rename")).clicked() {
                                    rename = true;
                                }
                                if ui.menu_item(tr("Delete")).clicked() {
                                    delete = true;
                                }
                            });
                        }
                    });
                    ui.spacer();
                    ui.separator();
                    // Footer: .env files block, as in the official editor.
                    // The files live in the collection root and feed
                    // {{process.env.NAME}}.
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
                                .tooltip(if self.envfiles_open {
                                    tr("Collapse")
                                } else {
                                    tr("Expand")
                                })
                                .clicked()
                            {
                                self.envfiles_open = !self.envfiles_open;
                            }
                            ui.text(tr(".env Files")).text_sm().muted();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Create .env file"))
                                .clicked()
                            {
                                envfile = true;
                            }
                        });
                    if self.envfiles_open {
                        let root = self.collection.as_ref().map(|c| c.root.clone());
                        ui.column().w_fill().px(10).pb(6).gap(2).children(|ui| {
                            let files = root
                                .as_deref()
                                .map(crate::env_editor::dotenv_files)
                                .unwrap_or_default();
                            if files.is_empty() {
                                ui.text(tr("No .env files"))
                                    .muted()
                                    .text_sm();
                            }
                            for file in &files {
                                let name = file
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or(".env")
                                    .to_string();
                                let (_, response) = ui
                                    .row()
                                    .w_fill()
                                    .h(24)
                                    .px(6)
                                    .gap(6)
                                    .items_center()
                                    .rounded(t.radius_sm)
                                    .hover(|style| style.bg(t.background))
                                    .children_with_response(|ui| {
                                        ui.icon(IconName::File)
                                            .size(12)
                                            .text_color(t.muted_foreground);
                                        ui.text(name).text_sm().truncate();
                                    });
                                if response.clicked() {
                                    if let Err(error) = crate::sidebar::reveal_in_folder(file) {
                                        self.set_status(error, true);
                                    }
                                }
                            }
                        });
                    }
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
                        "Secret values are stored outside the collection, encrypted for this Windows account.",
                    ))
                    .muted()
                    .text_sm();
                    secret_table(ui, &mut self.env_edit_secrets, &mut self.env_secrets_shown);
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
        if envfile {
            self.create_env_file();
        }
        if rename {
            self.env_rename_name = names.get(self.env_edit_index).cloned().unwrap_or_default();
            ui.open_dialog("rename-env");
        }
        if delete {
            self.env_delete_index = Some(self.env_edit_index);
            ui.open_dialog("delete-env");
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
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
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

    /// Confirmation dialog for deleting an environment from the environments
    /// editor, matching the official delete modal.
    pub(crate) fn delete_env_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("delete-env") {
            self.env_delete_index = None;
            return;
        }
        let Some(index) = self.env_delete_index else {
            ui.close_dialog("delete-env");
            return;
        };
        let name = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environments.get(index))
            .map(|env| env.name.clone());
        let Some(name) = name else {
            self.env_delete_index = None;
            ui.close_dialog("delete-env");
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        ui.dialog("delete-env")
            .title(tr("Delete environment"))
            .children(|ui| {
                ui.text(trf("Delete the environment {name}?", &[("name", &name)]));
                ui.text(tr("This cannot be undone.")).muted().text_sm();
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
            self.env_delete_index = None;
            ui.close_dialog("delete-env");
        }
        if confirm {
            self.env_edit_index = index;
            self.env_delete_index = None;
            self.delete_selected_env();
            ui.close_dialog("delete-env");
        }
    }

    pub(crate) fn selected_env_path(&self) -> Option<PathBuf> {
        let collection = self.collection.as_ref()?;
        let env = collection.environments.get(self.env_edit_index)?;
        Some(env.path.clone())
    }

    /// Creates an empty `.env` in the collection root, the file behind
    /// `{{process.env.NAME}}` pairs.
    pub(crate) fn create_env_file(&mut self) {
        let Some(root) = self.collection.as_ref().map(|c| c.root.clone()) else {
            return;
        };
        let path = root.join(".env");
        if path.exists() {
            self.set_status(tr(".env already exists in the collection root"), true);
            return;
        }
        match std::fs::write(&path, "# KEY=VALUE pairs, read into {{process.env.KEY}}\n") {
            Ok(()) => {
                self.set_status(tr("Created .env in the collection root"), false);
                apicat_core::vars::set_dotenv(apicat_core::dotenv::load_dotenv_files(&root));
            }
            Err(error) => self.set_status(
                trf(
                    "Could not create .env: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            ),
        }
    }

    pub(crate) fn create_env_from_input(&mut self) -> bool {
        let Some(collection) = self.collection.as_ref() else {
            return false;
        };
        let root = collection.root.clone();
        let name = self.env_manage_name.trim().to_string();
        if name.is_empty() {
            self.set_status(tr("Enter a name for the environment"), true);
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
                self.set_status(trf("Environment {name} created", &[("name", &name)]), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not create the environment: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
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
            self.set_status(tr("Enter the new environment name"), true);
            return false;
        }
        let root = self.collection.as_ref().map(|c| c.root.clone());
        let old_name = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environments.get(self.env_edit_index))
            .map(|env| env.name.clone());
        match rename_environment(&path, &name) {
            Ok(_) => {
                // The stored secret values follow the environment name.
                if let (Some(root), Some(old_name)) = (&root, &old_name) {
                    if old_name != &name {
                        if let Err(error) =
                            SecretsStore::app_default().rename_environment(root, old_name, &name)
                        {
                            self.set_status(
                                trf(
                                    "Could not move the stored secret values: {error}",
                                    &[("error", &error.to_string())],
                                ),
                                true,
                            );
                        }
                    }
                }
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
                self.set_status(
                    trf("Environment renamed to {name}", &[("name", &name)]),
                    false,
                );
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not rename the environment: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }

    pub(crate) fn delete_selected_env(&mut self) -> bool {
        let Some(path) = self.selected_env_path() else {
            return false;
        };
        let root = self.collection.as_ref().map(|c| c.root.clone());
        let name = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environments.get(self.env_edit_index))
            .map(|env| env.name.clone());
        match delete_environment(&path) {
            Ok(()) => {
                // Stored secret values of a deleted environment are dropped
                // too; a failure here only leaves an unused entry behind.
                if let (Some(root), Some(name)) = (&root, &name) {
                    let _ = SecretsStore::app_default().delete_environment(root, name);
                }
                self.reload_collection();
                self.env_edit_index = 0;
                self.load_env_edit_vars();
                self.set_status(tr("Environment deleted"), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not delete the environment: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }
}
