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
                Ok((None, Vec::new(), Vec::new(), Vec::new()))
            } else {
                match git::status(&root) {
                    Ok(status) => {
                        let log = git::recent_log(&root, 5).unwrap_or_default();
                        let branches = git::branches(&root).unwrap_or_default();
                        let conflicts = git::conflicts(&root).unwrap_or_default();
                        Ok((Some(status), log, branches, conflicts))
                    }
                    Err(error) => Err(error.to_string()),
                }
            };
            let _ = sender.send(GitJob::Refreshed(result));
            waker.wake();
        });
    }

    /// Loads the diff of one file into the git panel.
    fn load_git_diff(&mut self, waker: Waker, path: &str) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        let path = path.to_string();
        self.git_diff_file = Some(path.clone());
        self.git_diff = String::new();
        let (sender, receiver) = mpsc::channel();
        self.git_rx = Some(receiver);
        self.git_busy = true;
        std::thread::spawn(move || {
            let result = git::diff_file(&root, &path, false).map_err(|error| error.to_string());
            let _ = sender.send(GitJob::Diff(result));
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
                    Ok((status, log, branches, conflicts)) => {
                        self.git_status = status;
                        self.git_log = log;
                        self.git_branches = branches;
                        self.git_conflicts = conflicts;
                        self.git_error = None;
                    }
                    Err(error) => {
                        self.git_status = None;
                        self.git_log.clear();
                        self.git_branches.clear();
                        self.git_conflicts.clear();
                        self.git_error = Some(error);
                    }
                }
                self.git_loaded = true;
            }
            Ok(GitJob::Diff(result)) => {
                self.git_rx = None;
                self.git_busy = false;
                match result {
                    Ok(diff) => self.git_diff = diff,
                    Err(error) => {
                        self.git_diff = String::new();
                        self.set_status(format!("Could not read the diff: {error}"), true);
                    }
                }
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
                    // The branch row: the current branch, a picker for the
                    // others and a field for a new one.
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(IconName::GitBranch)
                            .size(14)
                            .text_color(t.muted_foreground);
                        let branches = self.git_branches.clone();
                        let current = status.branch.clone();
                        let (_, trigger) = ui
                            .row()
                            .px(8)
                            .h(28)
                            .gap(4)
                            .items_center()
                            .rounded(t.radius_sm)
                            .hover(|style| style.bg(t.muted))
                            .children_with_response(|ui| {
                                ui.text(current.clone()).mono();
                                ui.icon(IconName::ChevronDown)
                                    .size(12)
                                    .text_color(t.muted_foreground);
                            });
                        ui.dropdown_menu(&trigger).children(|ui| {
                            for branch in &branches {
                                let marker = if *branch == current { "✓  " } else { "" };
                                if ui
                                    .menu_item(format_args!("{marker}{branch}"))
                                    .clicked()
                                {
                                    let branch = branch.clone();
                                    let root = root.clone();
                                    self.start_git_job(ui.waker(), "checkout", move || {
                                        git::switch_branch(&root, &branch)
                                            .map(|_| String::new())
                                            .map_err(|e| e.to_string())
                                    });
                                }
                            }
                        });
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
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        ui.text_input(&mut self.git_new_branch)
                            .placeholder(tr("New branch"))
                            .w(180);
                        if ui
                            .button(tr("Create and switch"))
                            .small()
                            .outline()
                            .disabled(self.git_busy || self.git_new_branch.trim().is_empty())
                            .clicked()
                        {
                            let name = self.git_new_branch.trim().to_string();
                            self.git_new_branch.clear();
                            let root = root.clone();
                            self.start_git_job(ui.waker(), "branch", move || {
                                git::create_branch(&root, &name)
                                    .map(|_| String::new())
                                    .map_err(|e| e.to_string())
                            });
                        }
                    });
                    ui.separator();
                    // A merge conflict is worth pointing out: the file has
                    // to be resolved by hand.
                    if !self.git_conflicts.is_empty() {
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            ui.icon(IconName::Warning)
                                .size(13)
                                .text_color(t.danger);
                            ui.text(
                                tr("These files have unresolved conflicts: {files}")
                                    .replace("{files}", &self.git_conflicts.join(", ")),
                            )
                            .text_sm()
                            .text_color(t.danger);
                        });
                        ui.separator();
                    }
                    // The changed files: each row stages or unstages it, and
                    // clicking it shows the diff.
                    ui.scroll().h_fill().children(|ui| {
                        if status.entries.is_empty() {
                            ui.text(tr("Working tree clean.")).muted().text_sm();
                        }
                        for entry in status.entries.iter().take(200) {
                            // The porcelain status is two columns: the staged
                            // one first, the working tree one second.
                            let mut columns = entry.status.chars();
                            let staged_code = columns.next().unwrap_or(' ');
                            let worktree_code = columns.next().unwrap_or(' ');
                            let color = if staged_code == 'D' || worktree_code == 'D' {
                                t.danger
                            } else if staged_code == '?' || worktree_code == '?' {
                                t.muted_foreground
                            } else {
                                t.warning
                            };
                            let path = entry.path.clone();
                            let staged = staged_code != ' ' && staged_code != '?';
                            let is_open = self.git_diff_file.as_deref() == Some(path.as_str());
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text(format_args!("{staged_code}{worktree_code}"))
                                    .mono()
                                    .text_sm()
                                    .font_bold()
                                    .text_color(color)
                                    .w(28);
                                if ui
                                    .button(path.clone())
                                    .ghost()
                                    .small()
                                    .w_fill()
                                    .clicked()
                                {
                                    if is_open {
                                        self.git_diff_file = None;
                                        self.git_diff.clear();
                                    } else {
                                        self.load_git_diff(ui.waker(), &path);
                                    }
                                }
                                if staged {
                                    if ui
                                        .button(tr("Unstage"))
                                        .small()
                                        .outline()
                                        .disabled(self.git_busy)
                                        .clicked()
                                    {
                                        let root = root.clone();
                                        let path = path.clone();
                                        self.start_git_job(ui.waker(), "unstage", move || {
                                            git::unstage_file(&root, &path)
                                                .map(|_| String::new())
                                                .map_err(|e| e.to_string())
                                        });
                                    }
                                } else if ui
                                    .button(tr("Stage"))
                                    .small()
                                    .outline()
                                    .disabled(self.git_busy)
                                    .clicked()
                                {
                                    let root = root.clone();
                                    let path = path.clone();
                                    self.start_git_job(ui.waker(), "stage", move || {
                                        git::stage_file(&root, &path)
                                            .map(|_| String::new())
                                            .map_err(|e| e.to_string())
                                    });
                                }
                                // Throwing the changes away needs a
                                // confirmation, so it goes through the
                                // discard dialog.
                                if !staged
                                    && ui
                                        .button(tr("Discard"))
                                        .small()
                                        .ghost()
                                        .disabled(self.git_busy)
                                        .clicked()
                                {
                                    self.pending_discard = Some(path.clone());
                                    ui.open_dialog("discard-changes");
                                }
                            });
                            if is_open {
                                // The diff of the file, with the added and
                                // removed lines in colour.
                                let diff = self.git_diff.clone();
                                ui.column().w_fill().gap(0).children(|ui| {
                                    for line in diff.lines() {
                                        let (color, text) = if let Some(rest) =
                                            line.strip_prefix('+')
                                        {
                                            (t.success, format!("+{rest}"))
                                        } else if let Some(rest) = line.strip_prefix('-') {
                                            (t.danger, format!("-{rest}"))
                                        } else {
                                            (t.muted_foreground, line.to_string())
                                        };
                                        ui.text(text)
                                            .mono()
                                            .text_sm()
                                            .text_color(color)
                                            .w_fill();
                                    }
                                });
                            }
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

    /// Asks before the changes of a file are thrown away.
    pub(crate) fn discard_changes_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("discard-changes") {
            self.pending_discard = None;
            return;
        }
        let Some(path) = self.pending_discard.clone() else {
            ui.close_dialog("discard-changes");
            return;
        };
        let mut discard = false;
        let mut cancel = false;
        ui.dialog("discard-changes")
            .title(tr("Discard changes"))
            .children(|ui| {
                ui.text(tr("Throw the changes of {path} away?").replace("{path}", &path));
                ui.text(tr("This cannot be undone.")).muted().text_sm();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Discard")).danger().clicked() {
                        discard = true;
                    }
                });
            });
        if cancel {
            self.pending_discard = None;
            ui.close_dialog("discard-changes");
        }
        if discard {
            let Some(root) = self
                .collection
                .as_ref()
                .map(|collection| collection.root.clone())
            else {
                self.pending_discard = None;
                ui.close_dialog("discard-changes");
                return;
            };
            self.pending_discard = None;
            ui.close_dialog("discard-changes");
            self.start_git_job(ui.waker(), "discard", move || {
                git::discard_file(&root, &path)
                    .map(|_| String::new())
                    .map_err(|e| e.to_string())
            });
        }
    }
}

