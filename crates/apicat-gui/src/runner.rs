//! The collection runner tab and background runs.

use super::*;
use crate::request::method_color;

fn split_runner_tags(text: &str) -> Vec<String> {
    text.split(',')
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty())
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn make_runner_record(
    collection: &Path,
    target: &Path,
    name: &str,
    environment: Option<String>,
    iterations: u32,
    delay_ms: u64,
    data_file: Option<PathBuf>,
    include_tags: Vec<String>,
    exclude_tags: Vec<String>,
) -> RunnerConfigRecord {
    let (collection, relative) = RunnerConfigs::target_key(collection, target);
    RunnerConfigRecord {
        name: name.to_string(),
        collection,
        target: relative,
        environment,
        iterations,
        delay_ms,
        data_file,
        include_tags,
        exclude_tags,
    }
}

/// Builds the collection-local preset for a target, keeping a data file that
/// lives inside the collection as a relative path.
#[allow(clippy::too_many_arguments)]
fn make_preset(
    root: &Path,
    target: &Path,
    name: &str,
    environment: Option<String>,
    iterations: u32,
    delay_ms: u64,
    data_file: Option<PathBuf>,
    include_tags: Vec<String>,
    exclude_tags: Vec<String>,
) -> RunnerPreset {
    let record = make_runner_record(
        root,
        target,
        name,
        environment,
        iterations,
        delay_ms,
        data_file,
        include_tags,
        exclude_tags,
    );
    CollectionPresets::from_record(root, &record)
}

/// The run dialog's environment selection: a saved record restores its
/// environment (`0` when it saved "No environment" or the name is gone); only
/// a target with no saved record falls back to the toolbar's current choice.
fn restored_env_index(
    environments: &[apicat_core::model::Environment],
    last: Option<&RunnerConfigRecord>,
    current: usize,
) -> usize {
    match last {
        Some(record) => record
            .environment
            .as_ref()
            .and_then(|name| {
                environments
                    .iter()
                    .position(|environment| &environment.name == name)
                    .map(|index| index + 1)
            })
            .unwrap_or(0),
        None => current,
    }
}

impl ApicatApp {
    /// Loads the target's presets from the collection. The first time a
    /// collection is opened, presets an older version kept in the app data
    /// directory are moved into the collection so they stop depending on the
    /// absolute collection path.
    fn load_collection_presets(&mut self, root: &Path, target: &str) -> Vec<RunnerPreset> {
        if !CollectionPresets::exists(root) {
            self.migrate_legacy_presets(root);
        }
        let (presets, error) = CollectionPresets::load(root);
        if let Some(error) = error {
            self.set_status(
                trf(
                    "Could not load runner presets: {error}",
                    &[("error", &error)],
                ),
                true,
            );
        }
        presets.presets_for(target).into_iter().cloned().collect()
    }

    fn migrate_legacy_presets(&mut self, root: &Path) {
        let legacy = self.runner_configs.take_presets_for(root);
        if legacy.is_empty() {
            return;
        }
        let mut presets = CollectionPresets::default();
        for record in &legacy {
            presets.save_preset(CollectionPresets::from_record(root, record));
        }
        if let Err(error) = presets.save(root) {
            self.set_status(
                trf(
                    "Could not save runner presets: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            );
            return;
        }
        if let Err(error) = self.runner_configs.save() {
            self.set_status(
                trf(
                    "Could not save runner presets: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            );
        }
    }

    /// Opens the run dialog for a target, as the official runner does before
    /// it starts.
    pub(crate) fn open_run_config(&mut self, ui: &mut Ui<'_>, target: PathBuf, label: String) {
        if self.runner.as_ref().is_some_and(|runner| runner.running) {
            self.set_status(tr("A run is already in progress"), true);
            return;
        }
        let root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone());
        let (last, presets) = match root.as_ref() {
            Some(root) => {
                let (_, relative) = RunnerConfigs::target_key(root, &target);
                let presets = self.load_collection_presets(root, &relative);
                (
                    self.runner_configs.last_for(root, &relative).cloned(),
                    presets,
                )
            }
            None => (None, Vec::new()),
        };
        let environments = self
            .collection
            .as_ref()
            .map(|collection| collection.environments.as_slice())
            .unwrap_or_default();
        let env_index = restored_env_index(environments, last.as_ref(), self.env_index);
        let iterations = last
            .as_ref()
            .map(|record| record.iterations.max(1).to_string())
            .unwrap_or_else(|| "1".to_string());
        let delay_ms = last
            .as_ref()
            .map(|record| record.delay_ms.to_string())
            .unwrap_or_else(|| "0".to_string());
        let data_file = last.as_ref().and_then(|record| record.data_file.clone());
        let tags = last
            .as_ref()
            .map(|record| TagFilterDraft {
                include: record.include_tags.join(", "),
                exclude: record.exclude_tags.join(", "),
            })
            .unwrap_or_default();
        // The selection list mirrors the official panel: every request of the
        // target, all ticked, in the order a run without a selection takes
        // them.
        let requests = match apicat_core::runner::list_targets(&target, true) {
            Ok(targets) => targets
                .into_iter()
                .enumerate()
                .map(|(order, target)| RunnerChoice {
                    path: target.path,
                    name: target.name,
                    method: target.method,
                    folder: target.folder,
                    selected: true,
                    order,
                })
                .collect(),
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not list the requests: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                Vec::new()
            }
        };
        self.run_config = Some(RunConfigState {
            target,
            label,
            env_index,
            iterations,
            delay_ms,
            data_file,
            tags,
            requests,
            concurrency: "1".to_string(),
            presets,
            preset_name: String::new(),
            selected_preset: None,
        });
        ui.open_dialog("run-config");
    }

    pub(crate) fn start_runner(
        &mut self,
        target: PathBuf,
        label: String,
        config: RunConfig,
        waker: Waker,
    ) {
        if self.runner.as_ref().is_some_and(|runner| runner.running) {
            self.set_status(tr("A run is already in progress"), true);
            return;
        }
        // A single-request re-run still in flight belongs to the finished
        // run; starting a new one drops it rather than letting it land in
        // the wrong result list.
        self.rerun_rx = None;
        let environment = config.environment.clone();
        let iterations = config.iterations;
        let delay_ms = config.delay_ms;
        let data_file = config.data_file.clone();
        let include_tags = config.include_tags.clone();
        let exclude_tags = config.exclude_tags.clone();
        let selected_paths = config.selected_paths.clone();
        let concurrency = config.concurrency;
        let runtime_vars = self.runtime_vars.clone();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.runner = Some(RunnerState {
            target: target.clone(),
            label,
            environment: environment.clone(),
            running: true,
            cancel_flag: Some(Arc::clone(&cancel_flag)),
            summary: None,
            error: None,
            config,
            filter: String::new(),
            response: RunnerResponseState::default(),
        });
        self.runner_active = true;
        self.env_editor_active = false;
        let (sender, receiver) = mpsc::channel();
        self.runner_rx = Some(receiver);
        self.set_status(tr("Running..."), false);
        let verify_tls = self.settings.verify_tls;
        let timeout_ms = Some(self.settings.request_timeout_ms);
        let http_version = Some(self.settings.http_version.clone());
        let store_cookies = self.settings.store_cookies;
        let send_cookies = self.settings.send_cookies;
        std::thread::spawn(move || {
            let options = RunOptions {
                environment: environment.clone(),
                runtime_vars,
                verify_tls,
                timeout_ms,
                http_version,
                store_cookies,
                send_cookies,
                cancel: Some(cancel_flag),
                iterations,
                delay_ms,
                data_file,
                include_tags,
                exclude_tags,
                selected_paths,
                concurrency,
                ..RunOptions::default()
            };
            let result = run_path(&target, &options).map_err(|error| error.to_string());
            let _ = sender.send(result);
            waker.wake();
        });
    }

    /// Runs one request of a finished run again, with the run's environment,
    /// and replaces its result when it comes back. A request asking for
    /// prompt variables runs from its tab, where the values can be typed.
    pub(crate) fn rerun_request(&mut self, index: usize, waker: Waker) {
        let Some(runner) = self.runner.as_ref() else {
            return;
        };
        if runner.running || self.rerun_rx.is_some() {
            return;
        }
        let Some(run) = runner
            .summary
            .as_ref()
            .and_then(|summary| summary.runs.get(index))
        else {
            return;
        };
        let path = run.path.clone();
        let environment = runner.environment.clone();
        let runtime_vars = self.runtime_vars.clone();
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let Ok(request) = read_request(&path) else {
            self.set_status(tr("Could not read the request to run it again"), true);
            return;
        };
        if !apicat_core::vars::prompt_variables_of_request(&request).is_empty() {
            self.set_status(
                tr("This request asks for prompt variables; send it from its tab"),
                true,
            );
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.rerun_rx = Some(receiver);
        self.set_status(trf("Running {name}...", &[("name", &request.name)]), false);
        let verify_tls = self.settings.verify_tls;
        let timeout_ms = Some(self.settings.request_timeout_ms);
        let http_version = Some(self.settings.http_version.clone());
        let store_cookies = self.settings.store_cookies;
        let send_cookies = self.settings.send_cookies;
        std::thread::spawn(move || {
            let options = RunOptions {
                environment: environment.clone(),
                runtime_vars,
                verify_tls,
                timeout_ms,
                http_version,
                store_cookies,
                send_cookies,
                ..RunOptions::default()
            };
            let run = run_single(
                &collection,
                &path,
                &request,
                environment.as_deref(),
                &[],
                &options,
            );
            let _ = sender.send((index, run));
            waker.wake();
        });
    }

    /// Takes a finished single-request re-run and replaces the result it
    /// belongs to, so the counts follow.
    pub(crate) fn poll_rerun(&mut self) {
        let Some(receiver) = &self.rerun_rx else {
            return;
        };
        match receiver.try_recv() {
            Ok((index, run)) => {
                self.rerun_rx = None;
                let name = run.name.clone();
                // The re-run is a real request: its runtime variables feed
                // the sidebar and the next run, as a full run's do.
                for (key, value) in &run.runtime_vars {
                    match self.runtime_vars.iter_mut().find(|(name, _)| name == key) {
                        Some(slot) => slot.1 = value.clone(),
                        None => self.runtime_vars.push((key.clone(), value.clone())),
                    }
                }
                let replaced = self
                    .runner
                    .as_mut()
                    .and_then(|runner| runner.summary.as_mut())
                    .and_then(|summary| summary.runs.get_mut(index))
                    .map(|slot| {
                        *slot = run;
                    })
                    .is_some();
                if replaced {
                    // A re-run may answer with a different content type, so the
                    // right half re-reads the result it shows.
                    if let Some(runner) = self.runner.as_mut() {
                        if let Some(run) = runner
                            .summary
                            .as_ref()
                            .and_then(|summary| summary.runs.get(index))
                        {
                            runner.response.refresh(index, run);
                        }
                    }
                    self.set_status(trf("Re-ran {name}", &[("name", &name)]), false);
                } else {
                    self.set_status(
                        trf(
                            "{name} ran again, but its result is gone",
                            &[("name", &name)],
                        ),
                        false,
                    );
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.rerun_rx = None;
            }
        }
    }

    pub(crate) fn poll_runner(&mut self) {
        let Some(receiver) = &self.runner_rx else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(summary)) => {
                self.runner_rx = None;
                // The run's runtime variables feed the sidebar and the next
                // run, like the official app keeps them on the collection.
                for run in &summary.runs {
                    for (key, value) in &run.runtime_vars {
                        match self.runtime_vars.iter_mut().find(|(name, _)| name == key) {
                            Some(slot) => slot.1 = value.clone(),
                            None => self.runtime_vars.push((key.clone(), value.clone())),
                        }
                    }
                }
                self.global_envs = apicat_core::globals::shared();
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                    runner.cancel_flag = None;
                    runner.summary = Some(summary);
                    // A new run brings its own results, so the right half
                    // starts empty again.
                    runner.response = RunnerResponseState::default();
                }
                self.set_status(tr("Run finished"), false);
            }
            Ok(Err(error)) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                    runner.error = Some(error.clone());
                }
                self.set_status(trf("Run failed: {error}", &[("error", &error)]), true);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                }
            }
        }
    }
}

impl ApicatApp {
    /// The dialog behind the Run actions: environment, iterations, the delay
    /// between requests and an optional CSV or JSON data file.
    pub(crate) fn run_config_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("run-config") {
            return;
        }
        // Esc or a click on the scrim discards the draft as well.
        if ui.dialog_dismissed("run-config") {
            self.run_config = None;
            return;
        }
        let environments: Vec<String> = self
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
        let mut start = false;
        let mut cancel = false;
        let mut load_preset: Option<String> = None;
        let mut save_preset = false;
        let mut delete_preset = false;
        let Some(state) = self.run_config.as_mut() else {
            return;
        };
        ui.dialog("run-config")
            .title(tr("Run collection"))
            .children(|ui| {
                ui.text(state.label.clone()).muted().text_sm();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("Presets")).text_sm().muted();
                    let preset_label = state
                        .selected_preset
                        .as_deref()
                        .map(|name| truncate_chars(name, 18))
                        .unwrap_or_else(|| tr("No preset").to_string());
                    let trigger = ui
                        .button(preset_label)
                        .outline()
                        .small()
                        .w(150.0)
                        .response();
                    ui.dropdown_menu(&trigger).children(|ui| {
                        if ui.menu_item(tr("No preset")).clicked() {
                            load_preset = Some(String::new());
                        }
                        for preset in &state.presets {
                            if ui.menu_item(preset.name.clone()).clicked() {
                                load_preset = Some(preset.name.clone());
                            }
                        }
                    });
                    ui.text_input(&mut state.preset_name)
                        .placeholder(tr("Preset name"))
                        .w_fill();
                    if ui.button(tr("Save preset")).small().outline().clicked() {
                        save_preset = true;
                    }
                    if state.selected_preset.is_some()
                        && ui.button(tr("Delete")).small().ghost().clicked()
                    {
                        delete_preset = true;
                    }
                });
                // The environment, a dropdown like the toolbar's.
                let label = state
                    .env_index
                    .checked_sub(1)
                    .and_then(|index| environments.get(index))
                    .cloned()
                    .unwrap_or_else(|| tr("No environment").to_string());
                ui.text(tr("Environment")).text_sm().muted();
                let env_trigger = ui.button(label).outline().small().response();
                ui.dropdown_menu(&env_trigger).children(|ui| {
                    if ui.menu_item(tr("No environment")).clicked() {
                        state.env_index = 0;
                    }
                    for (index, name) in environments.iter().enumerate() {
                        if ui.menu_item(name.clone()).clicked() {
                            state.env_index = index + 1;
                        }
                    }
                });
                ui.row().gap(8).children(|ui| {
                    ui.column().gap(4).children(|ui| {
                        ui.text(tr("Iterations")).text_sm().muted();
                        ui.text_input(&mut state.iterations).w(120.0);
                    });
                    ui.column().gap(4).children(|ui| {
                        ui.text(tr("Delay between requests (ms)")).text_sm().muted();
                        ui.text_input(&mut state.delay_ms).w(160.0);
                    });
                    // APICat extension: the official runner sends one request at
                    // a time, so the field is labelled as an addition.
                    ui.column().gap(4).children(|ui| {
                        ui.text(tr("Concurrency")).text_sm().muted();
                        ui.text_input(&mut state.concurrency).w(80.0);
                    });
                });
                ui.text(tr(
                    "Concurrency above 1 sends requests in parallel; the delay, setNextRequest and stopExecution only apply to a sequential run.",
                ))
                .text_sm()
                .muted();
                ui.row().gap(8).children(|ui| {
                    ui.column().gap(4).children(|ui| {
                        ui.text(tr("Include Tags")).text_sm().muted();
                        ui.text_input(&mut state.tags.include)
                            .placeholder(tr("e.g. Production ready"))
                            .w(200.0);
                    });
                    ui.column().gap(4).children(|ui| {
                        ui.text(tr("Exclude Tags")).text_sm().muted();
                        ui.text_input(&mut state.tags.exclude)
                            .placeholder(tr("e.g. Work in progress"))
                            .w(200.0);
                    });
                });
                ui.text(tr("Data file")).text_sm().muted();
                ui.row().gap(8).items_center().children(|ui| {
                    if ui.button(tr("Choose file...")).small().outline().clicked() {
                        ui.show_file_dialog(
                            "run-data-file",
                            FileDialog::open_file()
                                .title(tr("Choose a data file"))
                                .filter("Data file", &["csv", "json"]),
                        );
                    }
                    if let Some(file) = &state.data_file {
                        let name = file
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("");
                        ui.text(name).text_sm().truncate();
                        if ui
                            .button("")
                            .icon(IconName::Close)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Remove"))
                            .clicked()
                        {
                            state.data_file = None;
                        }
                    }
                });
                ui.separator();
                // The request selection, as the official panel lists it: a tick
                // per request, the count of ticked ones and the ordering
                // actions. CPUI has no drag and drop, so the arrows move a row
                // instead of a drag handle, which the official panel has.
                let mut toggle_all = false;
                let mut reset_selection = false;
                let mut move_row: Option<(usize, isize)> = None;
                let total = state.requests.len();
                let selected = state.requests.iter().filter(|row| row.selected).count();
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.text(tr("Requests")).text_sm().muted();
                    ui.text(trf(
                        "{selected} of {total} selected",
                        &[
                            ("selected", &selected.to_string()),
                            ("total", &total.to_string()),
                        ],
                    ))
                    .text_sm();
                    ui.spacer();
                    let label = if selected == total {
                        tr("Deselect All")
                    } else {
                        tr("Select All")
                    };
                    if ui.button(label).ghost().small().clicked() {
                        toggle_all = true;
                    }
                    if ui
                        .button(tr("Reset"))
                        .ghost()
                        .small()
                        .tooltip(tr("Reset selection and order"))
                        .clicked()
                    {
                        reset_selection = true;
                    }
                });
                let list_height = (ui.window_size().1 - 600.0).clamp(120.0, 260.0);
                ui.scroll().w_fill().h(list_height).children(|ui| {
                    let t = ui.theme();
                    if state.requests.is_empty() {
                        ui.text(tr("No requests found in this collection."))
                            .muted()
                            .text_sm();
                    }
                    for (index, row) in state.requests.iter_mut().enumerate() {
                        ui.row()
                            .w_fill()
                            .p(2)
                            .gap(6)
                            .items_center()
                            .hover(|style| style.bg(t.muted))
                            .children(|ui| {
                                crate::request::bare_checkbox(ui, &mut row.selected, false);
                                ui.text(row.method.clone())
                                    .text_sm()
                                    .mono()
                                    .font_bold()
                                    .text_color(method_color(&t, &row.method))
                                    .w(46.0);
                                ui.text(row.name.clone()).truncate();
                                if !row.folder.is_empty() {
                                    ui.text(row.folder.clone()).text_sm().muted().truncate();
                                }
                                ui.spacer();
                                if ui
                                    .button("")
                                    .icon(IconName::ArrowUp)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Move up"))
                                    .disabled(index == 0)
                                    .clicked()
                                {
                                    move_row = Some((index, -1));
                                }
                                if ui
                                    .button("")
                                    .icon(IconName::ArrowDown)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Move down"))
                                    .disabled(index + 1 == total)
                                    .clicked()
                                {
                                    move_row = Some((index, 1));
                                }
                            });
                    }
                });
                if toggle_all {
                    let tick = selected != total;
                    for row in &mut state.requests {
                        row.selected = tick;
                    }
                }
                if reset_selection {
                    state.requests.sort_by_key(|row| row.order);
                    for row in &mut state.requests {
                        row.selected = true;
                    }
                }
                if let Some((index, delta)) = move_row {
                    let target = index as isize + delta;
                    if target >= 0 && (target as usize) < state.requests.len() {
                        state.requests.swap(index, target as usize);
                    }
                }
                let selected = state.requests.iter().filter(|row| row.selected).count();
                let run_label = if selected == 1 {
                    trf("Run {count} Request", &[("count", "1")])
                } else {
                    trf("Run {count} Requests", &[("count", &selected.to_string())])
                };
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(run_label)
                        .primary()
                        .icon(IconName::Play)
                        .disabled(selected == 0)
                        .clicked()
                    {
                        start = true;
                    }
                });
            });
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("run-data-file") {
            if let Some(state) = self.run_config.as_mut() {
                state.data_file = paths.first().cloned();
            }
        }
        let root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone());
        if let Some(name) = load_preset {
            if let Some(state) = self.run_config.as_mut() {
                if name.is_empty() {
                    state.selected_preset = None;
                    state.preset_name.clear();
                } else if let Some(preset) = state
                    .presets
                    .iter()
                    .find(|preset| preset.name == name)
                    .cloned()
                {
                    state.env_index = preset
                        .environment
                        .as_ref()
                        .and_then(|environment| {
                            environments
                                .iter()
                                .position(|candidate| candidate == environment)
                                .map(|index| index + 1)
                        })
                        .unwrap_or(0);
                    state.iterations = preset.iterations.max(1).to_string();
                    state.delay_ms = preset.delay_ms.to_string();
                    state.data_file = root.as_ref().and_then(|root| {
                        CollectionPresets::resolve_data_file(root, preset.data_file.as_deref())
                    });
                    state.tags.include = preset.include_tags.join(", ");
                    state.tags.exclude = preset.exclude_tags.join(", ");
                    state.preset_name = preset.name.clone();
                    state.selected_preset = Some(preset.name);
                }
            }
        }
        if save_preset {
            let draft = self.run_config.as_ref().map(|state| {
                let name = state.preset_name.trim().to_string();
                let environment = state
                    .env_index
                    .checked_sub(1)
                    .and_then(|index| environments.get(index))
                    .cloned();
                let iterations = state
                    .iterations
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|count| *count > 0)
                    .unwrap_or(1);
                let delay_ms = state.delay_ms.trim().parse::<u64>().unwrap_or(0);
                (
                    state.target.clone(),
                    name,
                    environment,
                    iterations,
                    delay_ms,
                    state.data_file.clone(),
                    split_runner_tags(&state.tags.include),
                    split_runner_tags(&state.tags.exclude),
                )
            });
            if let (
                Some(root),
                Some((
                    target,
                    name,
                    environment,
                    iterations,
                    delay_ms,
                    data_file,
                    include_tags,
                    exclude_tags,
                )),
            ) = (root.as_ref(), draft)
            {
                if name.is_empty() {
                    self.set_status(tr("Enter a preset name"), true);
                } else {
                    let preset = make_preset(
                        root,
                        &target,
                        &name,
                        environment,
                        iterations,
                        delay_ms,
                        data_file,
                        include_tags,
                        exclude_tags,
                    );
                    let (mut presets, load_error) = CollectionPresets::load(root);
                    if let Some(error) = load_error {
                        self.set_status(
                            trf(
                                "Could not load runner presets: {error}",
                                &[("error", &error)],
                            ),
                            true,
                        );
                    }
                    presets.save_preset(preset);
                    match presets.save(root) {
                        Ok(()) => {
                            let (_, relative) = RunnerConfigs::target_key(root, &target);
                            let target_presets = presets
                                .presets_for(&relative)
                                .into_iter()
                                .cloned()
                                .collect();
                            if let Some(state) = self.run_config.as_mut() {
                                state.presets = target_presets;
                                state.selected_preset = Some(name.clone());
                                state.preset_name = name.clone();
                            }
                            self.set_status(trf("Preset saved: {name}", &[("name", &name)]), false);
                        }
                        Err(error) => self.set_status(
                            trf(
                                "Could not save runner presets: {error}",
                                &[("error", &error.to_string())],
                            ),
                            true,
                        ),
                    }
                }
            }
        }
        if delete_preset {
            let draft = self.run_config.as_ref().and_then(|state| {
                let name = state
                    .selected_preset
                    .clone()
                    .unwrap_or_else(|| state.preset_name.trim().to_string());
                if name.is_empty() {
                    None
                } else {
                    Some((state.target.clone(), name))
                }
            });
            if let (Some(root), Some((target, name))) = (root.as_ref(), draft) {
                let (_, relative) = RunnerConfigs::target_key(root, &target);
                let (mut presets, load_error) = CollectionPresets::load(root);
                if let Some(error) = load_error {
                    self.set_status(
                        trf(
                            "Could not load runner presets: {error}",
                            &[("error", &error)],
                        ),
                        true,
                    );
                }
                presets.delete(&relative, &name);
                match presets.save(root) {
                    Ok(()) => {
                        let target_presets = presets
                            .presets_for(&relative)
                            .into_iter()
                            .cloned()
                            .collect();
                        if let Some(state) = self.run_config.as_mut() {
                            state.presets = target_presets;
                            state.selected_preset = None;
                        }
                        self.set_status(trf("Preset deleted: {name}", &[("name", &name)]), false);
                    }
                    Err(error) => self.set_status(
                        trf(
                            "Could not save runner presets: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
                }
            }
        }
        if cancel {
            self.run_config = None;
            ui.close_dialog("run-config");
        }
        if start {
            self.launch_run(ui);
            ui.close_dialog("run-config");
        }
    }

    /// Validates the dialog's draft and starts the run.
    fn launch_run(&mut self, ui: &mut Ui<'_>) {
        let Some(state) = self.run_config.take() else {
            return;
        };
        let iterations = match state.iterations.trim().parse::<u32>() {
            Ok(count) if count > 0 => count,
            _ => {
                if !state.iterations.trim().is_empty() {
                    self.set_status(tr("Invalid iteration count; running once"), true);
                }
                1
            }
        };
        let delay_ms = match state.delay_ms.trim().parse::<u64>() {
            Ok(delay) => delay,
            _ => {
                if !state.delay_ms.trim().is_empty() {
                    self.set_status(tr("Invalid delay; running without pauses"), true);
                }
                0
            }
        };
        let environment = state.env_index.checked_sub(1).and_then(|index| {
            self.collection
                .as_ref()?
                .environments
                .get(index)
                .map(|env| env.name.clone())
        });
        let concurrency = match state.concurrency.trim().parse::<u32>() {
            Ok(count) if count > 0 => count,
            _ => {
                if !state.concurrency.trim().is_empty() {
                    self.set_status(
                        tr("Invalid concurrency; running one request at a time"),
                        true,
                    );
                }
                1
            }
        };
        // Comma-separated tag filters, as typed in the dialog.
        let config = RunConfig {
            environment,
            iterations,
            delay_ms,
            data_file: state.data_file.clone(),
            include_tags: split_runner_tags(&state.tags.include),
            exclude_tags: split_runner_tags(&state.tags.exclude),
            selected_paths: state
                .requests
                .iter()
                .filter(|row| row.selected)
                .map(|row| row.path.clone())
                .collect(),
            concurrency,
        };
        if let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        {
            let record = make_runner_record(
                &root,
                &state.target,
                "",
                config.environment.clone(),
                config.iterations,
                config.delay_ms,
                config.data_file.clone(),
                config.include_tags.clone(),
                config.exclude_tags.clone(),
            );
            self.runner_configs.remember_last(record);
            if let Err(error) = self.runner_configs.save() {
                self.set_status(
                    trf(
                        "Could not save runner presets: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
            }
        }
        let waker = ui.waker();
        self.start_runner(state.target, state.label, config, waker);
    }

    /// The Runner tab: summary and per-request results of a run.
    pub(crate) fn runner_panel(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let running = self.runner.as_ref().is_some_and(|runner| runner.running);
        let mut cancel_requested = false;
        let mut rerun_index: Option<usize> = None;
        let mut focus: Option<usize> = None;
        let mut export_report: Option<ReportFormat> = None;
        let rerun = ui.column().w_fill().h_fill().bg(t.surface).children(|ui| {
            let Some(runner) = self.runner.as_mut() else {
                return false;
            };
            ui.row()
                .w_fill()
                .p(10)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui.icon(IconName::Play).size(16).text_color(t.success);
                    ui.text(tr("Runner")).font_bold();
                    ui.text(runner.label.clone()).muted().truncate();
                    if runner.running {
                        ui.text(tr("Running...")).text_sm().muted();
                    }
                    if let Some(environment) = &runner.environment {
                        ui.text(environment).text_sm().muted();
                    }
                    ui.spacer();
                    if running
                        && ui
                            .button(tr("Cancel Execution"))
                            .small()
                            .outline()
                            .clicked()
                    {
                        cancel_requested = true;
                    }
                });
            if let Some(error) = &runner.error {
                ui.row().w_fill().px(10).children(|ui| {
                    ui.text(error.clone()).text_sm().text_color(t.danger);
                });
            }
            if let Some(summary) = &runner.summary {
                let iterated = summary.runs.iter().any(|run| run.iteration > 1);
                ui.row()
                    .w_fill()
                    .px(10)
                    .gap(12)
                    .items_center()
                    .children(|ui| {
                        ui.text(trf(
                            "Passed {count}",
                            &[("count", &summary.passed().to_string())],
                        ))
                        .text_sm()
                        .text_color(t.success);
                        ui.text(trf(
                            "Failed {count}",
                            &[("count", &summary.failed().to_string())],
                        ))
                        .text_sm()
                        .text_color(if summary.failed() > 0 {
                            t.danger
                        } else {
                            t.muted_foreground
                        });
                        ui.text(trf(
                            "Skipped {count}",
                            &[("count", &summary.skipped().to_string())],
                        ))
                        .text_sm()
                        .muted();
                        ui.text(crate::response::format_duration(summary.duration_ms))
                            .text_sm()
                            .muted();
                        ui.spacer();
                        ui.text(tr("Filter by:")).text_sm().muted();
                        for (key, label, count) in [
                            ("all", tr("All"), summary.runs.len()),
                            (
                                "passed",
                                tr("Passed"),
                                summary
                                    .runs
                                    .iter()
                                    .filter(|run| run.success && !run.skipped)
                                    .count(),
                            ),
                            (
                                "failed",
                                tr("Failed"),
                                summary
                                    .runs
                                    .iter()
                                    .filter(|run| !run.success && !run.skipped)
                                    .count(),
                            ),
                            ("skipped", tr("Skipped"), summary.skipped()),
                        ] {
                            let active =
                                runner.filter.is_empty() && key == "all" || runner.filter == key;
                            let button = ui.button(format!("{label} {count}")).small();
                            let button = if active {
                                button.primary()
                            } else {
                                button.outline()
                            };
                            if button.clicked() {
                                runner.filter = if key == "all" {
                                    String::new()
                                } else {
                                    key.to_string()
                                };
                            }
                        }
                    });
                // A request name, or the passed / failed / skipped bucket.
                let query = runner.filter.trim().to_lowercase();
                let matches_filter = |run: &RequestRun| {
                    if query.is_empty() {
                        return true;
                    }
                    // The buckets win over the name: a request called
                    // "failed login" must not appear under failed.
                    match query.as_str() {
                        "passed" => run.success && !run.skipped,
                        "failed" => !run.success && !run.skipped,
                        "skipped" => run.skipped,
                        _ => run.name.to_lowercase().contains(&query),
                    }
                };
                ui.separator();
                // The official results page: the list on the left half and the
                // picked request's response on the right.
                ui.row().w_fill().h_fill().gap(12).children(|ui| {
                    ui.column().w_fill().h_fill().px(10).children(|ui| {
                        ui.scroll().h_fill().children(|ui| {
                            for (index, run) in summary.runs.iter().enumerate() {
                                if !matches_filter(run) {
                                    continue;
                                }
                                let status_label = if run.skipped {
                                    "SKIP".to_string()
                                } else if let Some(status) = run.status {
                                    format!("{status} {}", run.status_text)
                                } else {
                                    "ERR".to_string()
                                };
                                let failures = run.assertion_failures() + run.test_failures();
                                ui.row()
                                    .w_fill()
                                    .p(4)
                                    .gap(8)
                                    .items_center()
                                    .rounded(t.radius_sm)
                                    .hover(|style| style.bg(t.muted))
                                    .children(|ui| {
                                        if iterated {
                                            ui.text(format_args!("#{}", run.iteration))
                                                .text_sm()
                                                .mono()
                                                .text_color(t.muted_foreground)
                                                .w(34.0);
                                        }
                                        ui.text(run.method.clone())
                                            .text_sm()
                                            .mono()
                                            .font_bold()
                                            .text_color(method_color(&t, &run.method));
                                        ui.text(run.name.clone()).truncate();
                                        ui.spacer();
                                        if failures > 0 {
                                            ui.text(trf(
                                                "{count} failed",
                                                &[("count", &failures.to_string())],
                                            ))
                                            .text_sm()
                                            .text_color(t.danger);
                                        }
                                        // The status code opens the response,
                                        // as the official link does.
                                        if ui.button(status_label).link().small().clicked() {
                                            focus = Some(index);
                                        }
                                        ui.text(crate::response::format_duration(run.duration_ms))
                                            .text_sm()
                                            .muted();
                                        if !running
                                            && self.rerun_rx.is_none()
                                            && ui
                                                .button("")
                                                .icon(IconName::Refresh)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip(tr("Run this request again"))
                                                .clicked()
                                        {
                                            rerun_index = Some(index);
                                        }
                                    });
                                if let Some(error) = &run.error {
                                    ui.row().w_fill().pl(40).children(|ui| {
                                        ui.text(error.clone())
                                            .text_sm()
                                            .text_color(t.danger)
                                            .truncate();
                                    });
                                }
                            }
                            if summary.runs.is_empty() {
                                ui.text(tr("No requests were run.")).muted().text_sm();
                            }
                        });
                    });
                    ui.column().w_fill().h_fill().children(|ui| {
                        match runner
                            .response
                            .selected
                            .and_then(|index| summary.runs.get(index))
                        {
                            Some(run) => runner_response_pane(ui, run, &mut runner.response),
                            None => runner_response_empty(ui),
                        }
                    });
                });
                if let Some(index) = focus {
                    runner.response.focus(index, summary);
                }
            } else if running {
                ui.spacer();
                ui.text(tr(
                    "Running the requests. Results appear when the run finishes.",
                ))
                .muted()
                .text_sm();
                ui.spacer();
            }
            ui.spacer();
            let rerun = ui
                .row()
                .w_fill()
                .px(10)
                .pb(10)
                .justify_end()
                .gap(8)
                .children(|ui| {
                    if !running && runner.summary.is_some() {
                        let trigger = ui
                            .button(tr("Export report"))
                            .small()
                            .outline()
                            .icon(IconName::Download)
                            .response();
                        ui.dropdown_menu(&trigger).children(|ui| {
                            if ui.menu_item("JUnit XML").clicked() {
                                export_report = Some(ReportFormat::JUnit);
                            }
                            if ui.menu_item("JSON").clicked() {
                                export_report = Some(ReportFormat::Json);
                            }
                            if ui.menu_item("HTML").clicked() {
                                export_report = Some(ReportFormat::Html);
                            }
                        });
                    }
                    ui.button(tr("Run Again"))
                        .small()
                        .outline()
                        .icon(IconName::Play)
                        .disabled(running || self.rerun_rx.is_some())
                        .clicked()
                });
            rerun
        });
        if cancel_requested {
            if let Some(flag) = self
                .runner
                .as_ref()
                .and_then(|runner| runner.cancel_flag.as_ref())
            {
                flag.store(true, Ordering::Relaxed);
            }
            self.set_status(tr("Cancelling the run..."), false);
        }
        if rerun {
            if let Some(runner) = self.runner.as_ref() {
                let target = runner.target.clone();
                let label = runner.label.clone();
                let config = runner.config.clone();
                let waker = ui.waker();
                self.start_runner(target, label, config, waker);
            }
        }
        if let Some(format) = export_report {
            self.pending_report = Some(format);
            let file_name = match format {
                ReportFormat::JUnit => "run-report.xml",
                ReportFormat::Json => "run-report.json",
                ReportFormat::Html => "run-report.html",
            };
            ui.show_file_dialog(
                "runner-report",
                FileDialog::save_file()
                    .title(tr("Export run report"))
                    .file_name(file_name),
            );
        }
        if let Some(index) = rerun_index {
            let waker = ui.waker();
            self.rerun_request(index, waker);
        }
        let _ = running;
    }

    pub(crate) fn write_runner_report(&mut self, path: &Path, format: ReportFormat) {
        let Some(summary) = self
            .runner
            .as_ref()
            .and_then(|runner| runner.summary.as_ref())
        else {
            self.set_status(tr("No run results to export"), true);
            return;
        };
        let text = match format {
            ReportFormat::JUnit => apicat_core::report::junit_xml(summary),
            ReportFormat::Json => apicat_core::report::json_report(summary),
            ReportFormat::Html => apicat_core::report::html_report(summary),
        };
        match apicat_core::fsutil::write_atomic(path, text.as_bytes()) {
            Ok(()) => self.set_status(
                trf(
                    "Run report saved to {path}",
                    &[("path", &path.display().to_string())],
                ),
                false,
            ),
            Err(error) => self.set_status(
                trf(
                    "Could not save run report: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            ),
        }
    }
}

impl RunnerResponseState {
    /// Points the right half at result `index`: the format follows its content
    /// type, as the request pane's does on send, and the body cache rebuilds.
    fn focus(&mut self, index: usize, summary: &RunSummary) {
        self.selected = Some(index);
        self.tab = 0;
        self.epoch = self.epoch.wrapping_add(1);
        self.search.clear();
        self.filter_expanded = false;
        self.format = summary
            .runs
            .get(index)
            .and_then(|run| run.response.as_ref())
            .map(|response| {
                crate::response::ResponseFormat::for_content_type(
                    response.header("content-type").unwrap_or(""),
                )
            })
            .unwrap_or(crate::response::ResponseFormat::Raw);
    }

    /// Re-reads the picked response after it changed, keeping the tab.
    fn refresh(&mut self, index: usize, run: &RequestRun) {
        if self.selected != Some(index) {
            return;
        }
        self.epoch = self.epoch.wrapping_add(1);
        self.format = run
            .response
            .as_ref()
            .map(|response| {
                crate::response::ResponseFormat::for_content_type(
                    response.header("content-type").unwrap_or(""),
                )
            })
            .unwrap_or(crate::response::ResponseFormat::Raw);
    }
}

/// The official empty state of the right half, shown until a status code is
/// clicked.
fn runner_response_empty(ui: &mut Ui<'_>) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .h_fill()
        .items_center()
        .justify_center()
        .gap(16)
        .children(|ui| {
            ui.icon(IconName::ExternalLink)
                .size(64)
                .text_color(if t.is_dark() {
                    t.border_strong
                } else {
                    t.border
                });
            ui.text(tr("Click on the status code to view the response"))
                .muted();
        });
}

/// One result's response: the official four tabs with the status, time and size
/// on the right of the tab row, and the request pane's own body, headers,
/// timeline and test views underneath.
fn runner_response_pane(ui: &mut Ui<'_>, run: &RequestRun, state: &mut RunnerResponseState) {
    let t = ui.theme();
    let RunnerResponseState {
        selected,
        tab,
        format,
        cache,
        epoch,
        search,
        filter_expanded,
        folded,
    } = state;
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        ui.text(run.name.clone()).font_bold().truncate();
        if run.skipped {
            ui.icon(IconName::Ban)
                .size(18)
                .text_color(t.muted_foreground);
        } else if run.success {
            ui.icon(IconName::Success).size(18).text_color(t.success);
        } else {
            ui.icon(IconName::Error).size(18).text_color(t.danger);
        }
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
            *selected = None;
        }
    });
    if run.skipped {
        ui.text(tr("This request was skipped.")).muted().text_sm();
        return;
    }
    let headers_count = run.response.as_ref().map(|r| r.headers.len()).unwrap_or(0);
    let tests_total = run.assertions.len() + run.tests.len();
    let tests_failed = run.assertion_failures() + run.test_failures();
    let tabs = crate::tabs::runner_response_tabs(headers_count, tests_total, tests_failed);
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        let visible = crate::tabs::fit_tab_count(ui, &tabs, 0.0);
        crate::tabs::overflow_tabs(ui, tab, &tabs, visible, |_ui| {});
        ui.spacer();
        ui.row().gap(8).items_center().children(|ui| {
            if let Some(status) = run.status {
                let center = format!("{status} {}", run.status_text);
                ui.text(center.trim_end().to_string())
                    .text_sm()
                    .font_bold()
                    .text_color(if (100..300).contains(&status) {
                        t.success
                    } else {
                        t.danger
                    });
            }
            ui.text(crate::response::format_duration(run.duration_ms))
                .text_sm()
                .muted();
            ui.text(crate::response::human_size(run.response_size))
                .text_sm()
                .muted();
        });
    });
    ui.separator();
    match *tab {
        0 => {
            match &run.response {
                Some(response) => {
                    cache.ensure(*epoch, *format, response);
                    cache.ensure_filter(*format, search);
                }
                None => cache.clear(),
            }
            crate::response::response_body(
                ui,
                run,
                cache,
                *format,
                search,
                filter_expanded,
                folded,
            );
        }
        1 => crate::response::response_headers(ui, run),
        2 => crate::response::response_timeline(ui, run),
        _ => crate::response::response_tests(ui, run),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use apicat_core::model::Environment;

    fn env(name: &str) -> Environment {
        Environment {
            name: name.to_string(),
            path: PathBuf::new(),
            vars: Vec::new(),
            secrets: Vec::new(),
            extra_yml: None,
        }
    }

    fn record(environment: Option<&str>) -> RunnerConfigRecord {
        RunnerConfigRecord {
            environment: environment.map(str::to_string),
            ..RunnerConfigRecord::default()
        }
    }

    #[test]
    fn saved_no_environment_restores_as_none() {
        let environments = [env("Dev"), env("Prod")];
        assert_eq!(restored_env_index(&environments, Some(&record(None)), 2), 0);
        assert_eq!(
            restored_env_index(&environments, Some(&record(Some("Prod"))), 0),
            2
        );
        assert_eq!(
            restored_env_index(&environments, Some(&record(Some("Gone"))), 1),
            0
        );
        assert_eq!(restored_env_index(&environments, None, 2), 2);
    }
}
