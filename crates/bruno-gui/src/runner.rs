//! The collection runner tab and background runs.

use super::*;
use crate::request::method_color;

impl BrunoApp {
    pub(crate) fn start_runner(&mut self, target: PathBuf, label: String, waker: Waker) {
        if self.runner.as_ref().is_some_and(|runner| runner.running) {
            self.set_status("A run is already in progress", true);
            return;
        }
        let environment = self.environment.clone();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.runner = Some(RunnerState {
            target: target.clone(),
            label,
            environment: environment.clone(),
            running: true,
            cancel_flag: Some(Arc::clone(&cancel_flag)),
            summary: None,
            error: None,
        });
        self.runner_active = true;
        self.terminal_active = false;
        self.env_editor_active = false;
        let (sender, receiver) = mpsc::channel();
        self.runner_rx = Some(receiver);
        self.set_status("Running...", false);
        std::thread::spawn(move || {
            let options = RunOptions {
                environment: environment.clone(),
                cancel: Some(cancel_flag),
                ..RunOptions::default()
            };
            let result = run_path(&target, &options).map_err(|error| error.to_string());
            let _ = sender.send(result);
            waker.wake();
        });
    }

    pub(crate) fn poll_runner(&mut self) {
        let Some(receiver) = &self.runner_rx else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(summary)) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                    runner.cancel_flag = None;
                    runner.summary = Some(summary);
                }
                self.set_status("Run finished", false);
            }
            Ok(Err(error)) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                    runner.error = Some(error.clone());
                }
                self.set_status(format!("Run failed: {error}"), true);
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

impl BrunoApp {
    /// The Runner tab: summary and per-request results of a run.
    pub(crate) fn runner_panel(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let running = self.runner.as_ref().is_some_and(|runner| runner.running);
        let mut cancel_requested = false;
        let rerun = ui.column().w_fill().h_fill().bg(t.surface).children(|ui| {
            let Some(runner) = self.runner.as_ref() else {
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
                        ui.text("Running...").text_sm().muted();
                    }
                    if let Some(environment) = &runner.environment {
                        ui.text(environment).text_sm().muted();
                    }
                    ui.spacer();
                    if running && ui.button(tr("Cancel")).small().outline().clicked() {
                        cancel_requested = true;
                    }
                });
            if let Some(error) = &runner.error {
                ui.row().w_fill().px(10).children(|ui| {
                    ui.text(error.clone()).text_sm().text_color(t.danger);
                });
            }
            if let Some(summary) = &runner.summary {
                ui.row()
                    .w_fill()
                    .px(10)
                    .gap(12)
                    .items_center()
                    .children(|ui| {
                        ui.text(format_args!("Passed {}", summary.passed()))
                            .text_sm()
                            .text_color(t.success);
                        ui.text(format_args!("Failed {}", summary.failed()))
                            .text_sm()
                            .text_color(if summary.failed() > 0 {
                                t.danger
                            } else {
                                t.muted_foreground
                            });
                        ui.text(format_args!("Skipped {}", summary.skipped()))
                            .text_sm()
                            .muted();
                        ui.text(format_args!("{} ms", summary.duration_ms))
                            .text_sm()
                            .muted();
                        ui.spacer();
                    });
                ui.separator();
                ui.scroll().h_fill().px(10).children(|ui| {
                    for run in &summary.runs {
                        let status_label = if run.skipped {
                            "SKIP".to_string()
                        } else if let Some(status) = run.status {
                            format!("{status} {}", run.status_text)
                        } else {
                            "ERR".to_string()
                        };
                        let status_color = if run.skipped {
                            t.muted_foreground
                        } else if run.success {
                            t.success
                        } else {
                            t.danger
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
                                ui.text(run.method.clone())
                                    .text_sm()
                                    .mono()
                                    .font_bold()
                                    .text_color(method_color(&t, &run.method));
                                ui.text(run.name.clone()).truncate();
                                ui.spacer();
                                if failures > 0 {
                                    ui.text(format_args!("{failures} failed"))
                                        .text_sm()
                                        .text_color(t.danger);
                                }
                                ui.text(status_label)
                                    .text_sm()
                                    .mono()
                                    .text_color(status_color);
                                ui.text(format_args!("{} ms", run.duration_ms))
                                    .text_sm()
                                    .muted();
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
            } else if running {
                ui.spacer();
                ui.text("Running the requests. Results appear when the run finishes.")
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
                    ui.button(tr("Run again"))
                        .small()
                        .outline()
                        .icon(IconName::Play)
                        .disabled(running)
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
            self.set_status("Cancelling the run...", false);
        }
        if rerun {
            if let Some(runner) = self.runner.as_ref() {
                let target = runner.target.clone();
                let label = runner.label.clone();
                let waker = ui.waker();
                self.start_runner(target, label, waker);
            }
        }
        let _ = running;
    }

}

