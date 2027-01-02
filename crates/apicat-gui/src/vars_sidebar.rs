//! The variables sidebar docked right of the request pane.
//!
//! Like the official app's VariablesSidebar it lists every variable scope the
//! active request sees, highest precedence first, and lets values be edited
//! in place. The "Used in request" view shows only the `{{references}}` the
//! request actually makes, each in the scope that wins.

use super::*;
use crate::env_editor::split_secret_vars;

/// One variable row of a section.
struct VarRow {
    key: String,
    value: String,
    secret: bool,
    read_only: bool,
}

/// Which store a section edits. Folder targets one folder's defaults.
#[derive(Clone)]
enum SectionKind {
    Runtime,
    Request,
    Folder(PathBuf),
    Environment,
    Collection,
    Global,
    /// The collection's `.env` pairs behind `{{process.env.NAME}}`.
    ProcessEnv,
}

struct Section {
    title: String,
    /// Stable key for the secrets-shown map and the used-view resolution.
    name: String,
    kind: SectionKind,
    rows: Vec<VarRow>,
}

impl Section {
    fn new(title: impl Into<String>, name: impl Into<String>, kind: SectionKind) -> Self {
        Self {
            title: title.into(),
            name: name.into(),
            kind,
            rows: Vec::new(),
        }
    }
}

impl ApicatApp {
    /// The active editor's request, for reference scanning.
    fn vars_request(&self) -> Option<&Request> {
        self.active_editor().map(|editor| &editor.request)
    }

    /// Every scope in precedence order, highest first. Disabled and blank
    /// rows are left out, as in the official sidebar.
    fn var_sections(&self) -> Vec<Section> {
        let mut sections = Vec::new();
        let mut runtime = Section::new(tr("Runtime Variable"), "runtime", SectionKind::Runtime);
        for (key, value) in &self.runtime_vars {
            runtime.rows.push(VarRow {
                key: key.clone(),
                value: value.clone(),
                secret: false,
                read_only: false,
            });
        }
        sections.push(runtime);
        if let Some(editor) = self.active_editor() {
            let mut request = Section::new(tr("Request Variable"), "request", SectionKind::Request);
            for row in &editor.request.vars_pre {
                if row.enabled && !row.key.is_empty() {
                    request.rows.push(VarRow {
                        key: row.key.clone(),
                        value: row.value.clone(),
                        secret: false,
                        read_only: false,
                    });
                }
            }
            sections.push(request);
            // One section per folder above the request, root first.
            if let Some(collection) = &self.collection {
                for (path, name, vars) in Self::folder_chain(collection, &editor.path) {
                    let mut section = Section::new(
                        format!("{} · {}", tr("Folder Variable"), name),
                        format!("folder:{}", path.display()),
                        SectionKind::Folder(path),
                    );
                    for row in vars {
                        if row.enabled && !row.key.is_empty() {
                            section.rows.push(VarRow {
                                key: row.key.clone(),
                                value: row.value.clone(),
                                secret: false,
                                read_only: false,
                            });
                        }
                    }
                    sections.push(section);
                }
            }
        }
        if let Some(collection) = &self.collection {
            if let Some(name) = &self.environment {
                if let Some(env) = collection.environment(name) {
                    let (plain, secrets) = split_secret_vars(&env.vars, &env.secrets);
                    let mut section = Section::new(
                        tr("Collection Environment"),
                        "environment",
                        SectionKind::Environment,
                    );
                    for row in plain.iter().chain(secrets.iter()) {
                        if row.enabled && !row.key.is_empty() {
                            section.rows.push(VarRow {
                                key: row.key.clone(),
                                value: row.value.clone(),
                                secret: secrets.iter().any(|secret| secret.key == row.key),
                                read_only: false,
                            });
                        }
                    }
                    sections.push(section);
                }
            }
            let mut collection_section = Section::new(
                tr("Collection Variable"),
                "collection",
                SectionKind::Collection,
            );
            for row in &collection.defaults.vars_pre {
                if row.enabled && !row.key.is_empty() {
                    collection_section.rows.push(VarRow {
                        key: row.key.clone(),
                        value: row.value.clone(),
                        secret: false,
                        read_only: false,
                    });
                }
            }
            sections.push(collection_section);
        }
        if let Some(env) = self.global_envs.active() {
            let (plain, secrets) = split_secret_vars(&env.vars, &env.secrets);
            let mut section = Section::new(tr("Global Environment"), "global", SectionKind::Global);
            for row in plain.iter().chain(secrets.iter()) {
                if row.enabled && !row.key.is_empty() {
                    section.rows.push(VarRow {
                        key: row.key.clone(),
                        value: row.value.clone(),
                        secret: secrets.iter().any(|secret| secret.key == row.key),
                        read_only: false,
                    });
                }
            }
            sections.push(section);
        }
        let mut process =
            Section::new(tr("Process Env (.env)"), "process", SectionKind::ProcessEnv);
        for (key, value) in apicat_core::vars::dotenv_snapshot() {
            process.rows.push(VarRow {
                key,
                value,
                secret: true,
                read_only: true,
            });
        }
        sections.push(process);
        sections.retain(|section| !section.rows.is_empty());
        sections
    }

    /// The folders above a request, root first, with (path, name, vars).
    pub(crate) fn folder_chain(
        collection: &Collection,
        path: &Path,
    ) -> Vec<(PathBuf, String, Vec<KeyValue>)> {
        fn walk(
            items: &[Item],
            path: &Path,
            chain: &mut Vec<(PathBuf, String, Vec<KeyValue>)>,
        ) -> bool {
            for item in items {
                if !item.is_folder() {
                    if item.path == path {
                        return true;
                    }
                    continue;
                }
                chain.push((
                    item.path.clone(),
                    item.name.clone(),
                    item.defaults.vars_pre.clone(),
                ));
                if walk(&item.children, path, chain) {
                    return true;
                }
                chain.pop();
            }
            false
        }
        let mut chain = Vec::new();
        walk(&collection.items, path, &mut chain);
        chain
    }

    /// The `{{references}}` of the active request, in every field the official
    /// app scans.
    fn used_references(&self) -> Vec<String> {
        let Some(request) = self.vars_request() else {
            return Vec::new();
        };
        let mut texts: Vec<&str> = vec![request.url.as_str(), request.body_text.as_str()];
        for rows in [
            &request.query,
            &request.path_params,
            &request.headers,
            &request.body_form,
            &request.auth_fields,
            &request.vars_pre,
            &request.asserts,
        ] {
            for row in rows {
                texts.push(row.key.as_str());
                texts.push(row.value.as_str());
            }
        }
        let mut out = Vec::new();
        for text in texts {
            for name in apicat_core::vars::extract_references(text) {
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        out
    }

    /// The used-in-request view: each reference resolved into the section
    /// that wins, plus a "Not defined" section for the rest.
    fn used_sections(&self) -> Vec<Section> {
        let all = self.var_sections();
        let mut used: Vec<Section> = all
            .iter()
            .map(|section| {
                Section::new(
                    section.title.clone(),
                    section.name.clone(),
                    section.kind.clone(),
                )
            })
            .collect();
        let mut undefined = Section::new(tr("Not defined"), "undefined", SectionKind::Request);
        for name in self.used_references() {
            let mut placed = false;
            for (index, section) in all.iter().enumerate() {
                if let Some(row) = section.rows.iter().find(|row| row.key == name) {
                    used[index].rows.push(VarRow {
                        key: row.key.clone(),
                        value: row.value.clone(),
                        secret: row.secret,
                        read_only: true,
                    });
                    placed = true;
                    break;
                }
            }
            if !placed {
                undefined.rows.push(VarRow {
                    key: name,
                    value: String::new(),
                    secret: false,
                    read_only: true,
                });
            }
        }
        used.retain(|section| !section.rows.is_empty());
        if !undefined.rows.is_empty() {
            used.push(undefined);
        }
        used
    }

    pub(crate) fn vars_sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let used_sections = self.used_sections();
        let all_sections = self.var_sections();
        let used_count: usize = used_sections.iter().map(|section| section.rows.len()).sum();
        let all_count: usize = all_sections.iter().map(|section| section.rows.len()).sum();
        ui.column().w_fill().h_fill().bg(t.muted).children(|ui| {
            ui.row()
                .w_fill()
                .px(8)
                .pt(6)
                .pb(2)
                .gap(4)
                .items_center()
                .children(|ui| {
                    ui.icon(IconName::Braces)
                        .size(14)
                        .text_color(t.muted_foreground);
                    ui.text(tr("Variables")).text_sm().font_bold();
                    ui.spacer();
                    if ui
                        .button("")
                        .icon(IconName::Close)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Close"))
                        .clicked()
                    {
                        self.vars_sidebar_open = false;
                    }
                });
            ui.row().w_fill().px(8).py(4).gap(4).children(|ui| {
                for (tab, label, count) in [
                    (
                        0,
                        format!("{} {used_count}", tr("Used in request")),
                        used_count,
                    ),
                    (1, format!("{} {all_count}", tr("All variables")), all_count),
                ] {
                    let _ = count;
                    let clicked = if self.vars_sidebar_tab == tab {
                        ui.button(label).small().primary().clicked()
                    } else {
                        ui.button(label).small().ghost().clicked()
                    };
                    if clicked {
                        self.vars_sidebar_tab = tab;
                    }
                }
            });
            let sections: &[Section] = match self.vars_sidebar_tab {
                0 => used_sections.as_slice(),
                _ => all_sections.as_slice(),
            };
            let mut set_var_open: Option<(String, String)> = None;
            let mut runtime_remove: Option<String> = None;
            ui.scroll().h_fill().children(|ui| {
                for section in sections {
                    ui.row()
                        .w_fill()
                        .px(8)
                        .pt(8)
                        .pb(2)
                        .gap(4)
                        .items_center()
                        .children(|ui| {
                            ui.text(format!("{} ({})", section.title, section.rows.len()))
                                .text_sm()
                                .muted()
                                .font_bold();
                        });
                    let shown = self.vars_shown.get(&section.name).copied().unwrap_or(false);
                    for row in &section.rows {
                        let mut value = row.value.clone();
                        ui.row()
                            .w_fill()
                            .px(8)
                            .py(1)
                            .gap(4)
                            .items_center()
                            .children(|ui| {
                                ui.row().w(110).children(|ui| {
                                    ui.text(short_name(&row.key)).text_sm();
                                });
                                let mut input =
                                    ui.text_input(&mut value).placeholder("value").w_fill();
                                if row.read_only {
                                    input = input.read_only();
                                }
                                if row.secret && !shown {
                                    input = input.password();
                                }
                                drop(input);
                                if row.secret
                                    && ui
                                        .button("")
                                        .icon(if shown {
                                            IconName::EyeOff
                                        } else {
                                            IconName::Eye
                                        })
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(tr("Show values"))
                                        .clicked()
                                {
                                    let entry = self
                                        .vars_shown
                                        .entry(section.name.clone())
                                        .or_insert(false);
                                    *entry = !*entry;
                                }
                                if section.name == "undefined"
                                    && ui
                                        .button("")
                                        .icon(IconName::Plus)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(tr("Set as variable"))
                                        .clicked()
                                {
                                    set_var_open = Some((row.key.clone(), String::new()));
                                }
                                if section.name == "runtime"
                                    && ui
                                        .button("")
                                        .icon(IconName::Trash)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(tr("Delete"))
                                        .clicked()
                                {
                                    runtime_remove = Some(row.key.clone());
                                }
                            });
                        // The edited value lands back in its scope.
                        if !row.read_only && value != row.value {
                            self.apply_var_edit(&section.kind, &row.key, value);
                        }
                    }
                }
                if sections.is_empty() {
                    ui.row().w_fill().px(8).py(10).children(|ui| {
                        ui.text(if self.vars_sidebar_tab == 0 {
                            tr("This request does not use any variables")
                        } else {
                            tr("No variables available")
                        })
                        .text_sm()
                        .muted();
                    });
                }
            });
            if let Some(key) = runtime_remove {
                self.runtime_vars.retain(|(name, _)| name != &key);
            }
            if let Some((name, value)) = set_var_open {
                self.set_var = Some(SetVarState {
                    value,
                    name,
                    scope: 0,
                    secret: false,
                    replace: false,
                    origin: None,
                });
                ui.open_dialog("set-as-variable");
            }
        });
    }

    /// Writes an edited value back to the scope it came from.
    fn apply_var_edit(&mut self, kind: &SectionKind, key: &str, value: String) {
        match kind {
            SectionKind::Runtime => {
                if let Some(slot) = self.runtime_vars.iter_mut().find(|(name, _)| name == key) {
                    slot.1 = value;
                }
            }
            SectionKind::Request => {
                let Some(index) = self.active_tab else {
                    return;
                };
                let Some(editor) = self.editors.get_mut(index) else {
                    return;
                };
                if let Some(row) = editor
                    .request
                    .vars_pre
                    .iter_mut()
                    .find(|row| row.key == key)
                {
                    row.value = value;
                }
            }
            SectionKind::Folder(dir) => {
                let file = folder_file(dir);
                let Some(collection) = self.collection.as_mut() else {
                    return;
                };
                let Some(item) = collection.find_mut(dir) else {
                    return;
                };
                let Some(row) = item.defaults.vars_pre.iter_mut().find(|row| row.key == key) else {
                    return;
                };
                row.value = value;
                let defaults = item.defaults.clone();
                if let Err(error) = save_defaults(&file, &defaults, false) {
                    self.set_status(
                        trf(
                            "Could not save folder: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    );
                }
            }
            SectionKind::Environment => {
                let Some(name) = self.environment.clone() else {
                    return;
                };
                let Some(collection) = self.collection.as_mut() else {
                    return;
                };
                let Some(env) = collection.environment(&name) else {
                    return;
                };
                let mut env = env.clone();
                let root = collection.root.clone();
                if let Some(row) = env.vars.iter_mut().find(|row| row.key == key) {
                    row.value = value;
                }
                // Keep the in-memory copy in sync instead of reloading the
                // whole collection on every keystroke.
                if let Some(slot) = collection
                    .environments
                    .iter_mut()
                    .find(|slot| slot.name == name)
                {
                    slot.vars = env.vars.clone();
                }
                if let Err(error) = crate::env_editor::save_env_secrets(&mut env, &root) {
                    self.set_status(
                        trf(
                            "Could not save environment: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    );
                }
            }
            SectionKind::Collection => {
                let Some(collection) = self.collection.as_mut() else {
                    return;
                };
                if let Some(row) = collection
                    .defaults
                    .vars_pre
                    .iter_mut()
                    .find(|row| row.key == key)
                {
                    row.value = value.clone();
                }
                let root = collection.root.clone();
                let defaults = collection.defaults.clone();
                if let Err(error) = save_defaults(&collection_file(&root), &defaults, true) {
                    self.set_status(
                        trf(
                            "Could not save collection: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    );
                }
            }
            SectionKind::Global => {
                if self.global_envs.set_var(key, &value) {
                    self.save_global_envs();
                }
            }
            SectionKind::ProcessEnv => {}
        }
    }

    /// Persists the global environments and refreshes the runner's snapshot.
    pub(crate) fn save_global_envs(&mut self) {
        let store = self.global_envs.clone();
        apicat_core::globals::set_shared(store.clone());
        if let Err(error) = store.save() {
            self.set_status(
                trf(
                    "Could not save global environments: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            );
        }
    }
}

/// Shortens a variable name for the narrow name column.
fn short_name(name: &str) -> String {
    if name.chars().count() <= 14 {
        return name.to_string();
    }
    format!("{}…", name.chars().take(13).collect::<String>())
}
