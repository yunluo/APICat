//! The git panel and background git jobs.

use super::*;

impl BrunoApp {
    /// Loads (or reloads) the git status and recent log on a background
    /// thread, so a slow repository never freezes the window.
    pub(crate) fn refresh_git(&mut self, waker: Waker) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        if self.git_busy {
            return;
        }
        self.git_busy = true;
        let (sender, receiver) = mpsc::channel();
        self.git_rx = Some(receiver);
        std::thread::spawn(move || {
            let result = if !git::is_repo(&root) {
                Ok((None, Vec::new()))
            } else {
                match git::status(&root) {
                    Ok(status) => {
                        let log = git::recent_log(&root, 5).unwrap_or_default();
                        Ok((Some(status), log))
                    }
                    Err(error) => Err(error.to_string()),
                }
            };
            let _ = sender.send(GitJob::Refreshed(result));
            waker.wake();
        });
    }

    /// Runs a git operation on a background thread; poll_git picks it up.
    pub(crate) fn start_git_job<F>(&mut self, waker: Waker, kind: &'static str, job: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.git_busy {
            return;
        }
        self.git_busy = true;
        let (sender, receiver) = mpsc::channel();
        self.git_rx = Some(receiver);
        std::thread::spawn(move || {
            let result = job();
            let _ = sender.send(GitJob::Action { kind, result });
            waker.wake();
        });
    }

    pub(crate) fn poll_git(&mut self) {
        let Some(receiver) = &self.git_rx else {
            return;
        };
        let outcome = receiver.try_recv();
        match outcome {
            Ok(GitJob::Refreshed(result)) => {
                self.git_rx = None;
                self.git_busy = false;
                match result {
                    Ok((status, log)) => {
                        self.git_status = status;
                        self.git_log = log;
                        self.git_error = None;
                    }
                    Err(error) => {
                        self.git_status = None;
                        self.git_log.clear();
                        self.git_error = Some(error);
                    }
                }
                self.git_loaded = true;
            }
            Ok(GitJob::Action { kind, result }) => {
                self.git_rx = None;
                self.git_busy = false;
                match result {
                    Ok(text) => {
                        if kind == "commit" {
                            self.git_message.clear();
                        }
                        if !text.trim().is_empty() {
                            self.set_status(
                                format!("git {kind}: {}", text.trim().lines().next().unwrap_or("")),
                                false,
                            );
                        } else {
                            self.set_status(format!("git {kind} done"), false);
                        }
                    }
                    Err(error) => {
                        self.set_status(format!("git {kind} failed: {error}"), true);
                    }
                }
                // The dialog starts the refresh on its next frame, keeping the
                // status query off this thread too.
                self.git_loaded = false;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.git_rx = None;
                self.git_busy = false;
            }
        }
    }

    /// The git dialog: status, changed files, staging, commit, push, pull.
    pub(crate) fn git_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("git") {
            self.git_status = None;
            self.git_log = Vec::new();
            self.git_loaded = false;
            self.git_error = None;
            // A job from an earlier visit is ignored: its receiver is dropped.
            self.git_rx = None;
            self.git_busy = false;
            return;
        }
        let t = ui.theme();
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            ui.close_dialog("git");
            return;
        };
        if !self.git_loaded && !self.git_busy {
            self.refresh_git(ui.waker());
        }
        let mut close = false;
        ui.dialog("git").title("Git").children(|ui| {
            if let Some(error) = &self.git_error {
                ui.text(error.clone()).text_sm().text_color(t.danger);
            }
            let git_status = self.git_status.clone();
            match git_status {
                Some(status) => {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(IconName::GitBranch)
                            .size(14)
                            .text_color(t.muted_foreground);
                        ui.text(status.branch.clone()).mono().font_bold();
                        if status.ahead > 0 {
                            ui.text(format_args!("↑{}", status.ahead))
                                .text_sm()
                                .text_color(t.warning);
                        }
                        if status.behind > 0 {
                            ui.text(format_args!("↓{}", status.behind))
                                .text_sm()
                                .text_color(t.warning);
                        }
                        ui.spacer();
                        if ui
                            .button("")
                            .icon(IconName::Refresh)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Refresh"))
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.refresh_git(ui.waker());
                        }
                    });
                    ui.scroll().h_fill().children(|ui| {
                        if status.entries.is_empty() {
                            ui.text(tr("Working tree clean.")).muted().text_sm();
                        }
                        for entry in status.entries.iter().take(200) {
                            let color = match entry.status.as_str() {
                                "??" => t.muted_foreground,
                                "D" => t.danger,
                                _ => t.warning,
                            };
                            ui.row().w_fill().gap(8).children(|ui| {
                                ui.text(entry.status.clone())
                                    .mono()
                                    .text_sm()
                                    .font_bold()
                                    .text_color(color)
                                    .w(24);
                                ui.text(entry.path.clone())
                                    .mono()
                                    .text_sm()
                                    .truncate();
                            });
                        }
                    });
                    ui.separator();
                    ui.text(tr("Commit message")).text_sm().muted().font_bold();
                    // A commit message is usually more than one line.
                    ui.textarea(&mut self.git_message)
                        .placeholder(tr("What changed?"))
                        .mono()
                        .multiline(5)
                        .w_fill();
                    ui.row().w_fill().gap(6).children(|ui| {
                        if ui
                            .button(tr("Stage all"))
                            .small()
                            .outline()
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job(ui.waker(), "stage", {
                                let root = root.clone();
                                move || git::stage_all(&root).map(|_| String::new()).map_err(|e| e.to_string())
                            });
                        }
                        if ui
                            .button(tr("Commit"))
                            .small()
                            .primary()
                            .icon(IconName::Commit)
                            .disabled(self.git_busy || self.git_message.trim().is_empty())
                            .clicked()
                        {
                            let message = self.git_message.trim().to_string();
                            self.start_git_job(ui.waker(), "commit", {
                                let root = root.clone();
                                move || git::commit(&root, &message).map(|_| String::new()).map_err(|e| e.to_string())
                            });
                        }
                        ui.spacer();
                        if ui
                            .button(tr("Pull"))
                            .small()
                            .outline()
                            .icon(IconName::ArrowDownLeft)
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job(ui.waker(), "pull", {
                                let root = root.clone();
                                move || git::pull(&root).map_err(|e| e.to_string())
                            });
                        }
                        if ui
                            .button(tr("Push"))
                            .small()
                            .outline()
                            .icon(IconName::ArrowUpRight)
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job(ui.waker(), "push", {
                                let root = root.clone();
                                move || git::push(&root).map_err(|e| e.to_string())
                            });
                        }
                    });
                    if !self.git_log.is_empty() {
                        ui.separator();
                        ui.text(tr("Recent commits")).text_sm().muted().font_bold();
                        for line in &self.git_log {
                            ui.text(line.clone()).mono().text_sm().muted().truncate();
                        }
                    }
                }
                None if self.git_busy => {
                    ui.text(tr("Loading repository status...")).muted();
                }
                None => {
                    ui.text(tr("This folder is not a git repository yet.")).muted();
                    ui.text("Initializing adds a .git folder here; you still need a remote (git remote add origin ...) before Push works.")
                        .text_sm()
                        .muted();
                    if ui
                        .button(tr("Initialize repository"))
                        .primary()
                        .icon(IconName::GitBranch)
                        .disabled(self.git_busy)
                        .clicked()
                    {
                        self.start_git_job(ui.waker(), "init", {
                            let root = root.clone();
                            move || git::init(&root).map(|_| String::new()).map_err(|e| e.to_string())
                        });
                    }
                }
            }
            if self.git_busy {
                ui.text(tr("Working...")).text_sm().muted();
            }
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button(tr("Close")).outline().clicked() {
                    close = true;
                }
            });
        });
        if close {
            ui.close_dialog("git");
        }
    }

}

