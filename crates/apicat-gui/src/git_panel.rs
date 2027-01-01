//! The git panel and background git jobs.

use super::*;
use crate::request::bare_checkbox;

/// Whether a porcelain status is an unresolved merge conflict.
fn is_unmerged(status: &str) -> bool {
    matches!(status, "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU")
}

/// Whether a porcelain status is ready to commit: the first column says
/// staged and the file is not an unresolved conflict. A conflicted file
/// must never be treated as staged, or unticking it would run
/// `restore --staged`, quietly clearing the conflict in the index while
/// the markers stay in the working tree.
fn is_staged(status: &str) -> bool {
    if is_unmerged(status) {
        return false;
    }
    let staged_code = status.chars().next().unwrap_or(' ');
    staged_code != ' ' && staged_code != '?'
}

impl ApicatApp {
    /// Opens the Git dialog with a fresh status load, as the title bar
    /// menu, the sidebar menu and the status bar button do.
    pub(crate) fn open_git_dialog(&mut self, ui: &mut Ui<'_>) {
        self.git_loaded = false;
        self.git_error = None;
        self.git_status = None;
        ui.open_dialog("git");
    }

    /// Runs a Git operation triggered by a shortcut (`pull` for Update
    /// Project, `fetch` or `push`) on the background thread. The result is
    /// reported by `poll_git` through the status bar and toast, exactly as
    /// a button in the Git dialog does.
    pub(crate) fn run_git_shortcut(&mut self, ui: &mut Ui<'_>, kind: &'static str) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            self.set_status(tr("Open a collection first"), true);
            return;
        };
        if self.git_busy {
            self.set_status(tr("A git operation is already in progress"), true);
            return;
        }
        self.set_status_quiet(trf("Running git {kind}...", &[("kind", tr(kind))]), false);
        self.start_git_job(ui.waker(), kind, move || {
            if !git::is_repo(&root) {
                return Err(tr("This folder is not a git repository yet.").to_string());
            }
            let result = match kind {
                "fetch" => git::fetch(&root),
                "push" => git::push(&root),
                _ => git::pull(&root),
            };
            result.map_err(|error| error.to_string())
        });
    }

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
                Ok((None, Vec::new(), Vec::new()))
            } else {
                match git::status(&root) {
                    Ok(status) => {
                        let log = git::recent_log(&root, 5).unwrap_or_default();
                        let conflicts = git::conflicts(&root).unwrap_or_default();
                        Ok((Some(status), log, conflicts))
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
                    Ok((status, log, conflicts)) => {
                        self.git_status = status;
                        self.git_log = log;
                        self.git_conflicts = conflicts;
                        self.git_error = None;
                    }
                    Err(error) => {
                        self.git_status = None;
                        self.git_log.clear();
                        self.git_conflicts.clear();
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
                        let kind_label = tr(kind);
                        if !text.trim().is_empty() {
                            self.set_status(
                                trf(
                                    "git {kind}: {output}",
                                    &[
                                        ("kind", kind_label),
                                        ("output", text.trim().lines().next().unwrap_or("")),
                                    ],
                                ),
                                false,
                            );
                        } else {
                            self.set_status(trf("git {kind} done", &[("kind", kind_label)]), false);
                        }
                    }
                    Err(error) => {
                        self.set_status(
                            trf(
                                "git {kind} failed: {error}",
                                &[("kind", tr(kind)), ("error", &error.to_string())],
                            ),
                            true,
                        );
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

    /// The git dialog: status, changed files, staging, commit, fetch, pull
    /// and push. Branches are not managed here.
    pub(crate) fn git_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("git") {
            self.git_status = None;
            self.git_log = Vec::new();
            self.git_loaded = false;
            self.git_error = None;
            self.git_focus_commit = false;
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
                    // The branch row: the current branch and how far it is
                    // from its remote. Branches are managed outside the app.
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(IconName::GitBranch)
                            .size(14)
                            .text_color(t.muted_foreground);
                        ui.text(status.branch.clone()).mono();
                        if status.ahead > 0 {
                            ui.icon(IconName::ArrowUp)
                                .size(12)
                                .text_color(t.warning);
                            ui.text(status.ahead)
                                .text_sm()
                                .text_color(t.warning);
                        }
                        if status.behind > 0 {
                            ui.icon(IconName::ArrowDown)
                                .size(12)
                                .text_color(t.warning);
                            ui.text(status.behind)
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
                    // The changed files: the checkbox is the staging area,
                    // and the commit takes exactly what it picked. Count
                    // every entry, not only the rows drawn below, so a long
                    // list still enables the commit button.
                    let staged_count = status
                        .entries
                        .iter()
                        .filter(|entry| is_staged(&entry.status))
                        .count();
                    // A dialog is as tall as its content, so h_fill would
                    // collapse the list to nothing; a fixed height per row
                    // keeps a short list snug and a long one scrolling.
                    let rows = status.entries.len().clamp(1, 6) as f32;
                    let list_height = rows * 30.0 + 8.0;
                    ui.scroll().w_fill().h(list_height).children(|ui| {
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
                            let origin = entry.orig_path.clone();
                            let unmerged = is_unmerged(&entry.status);
                            let staged = is_staged(&entry.status);
                            // An untracked file is not in the index, so
                            // `git restore` cannot throw it away.
                            let untracked = staged_code == '?' && worktree_code == '?';
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                // An unresolved conflict shows unchecked:
                                // ticking it stages the resolved content with
                                // `git add`, and it never offers an unstage.
                                let mut checked = staged;
                                bare_checkbox(ui, &mut checked, self.git_busy);
                                if checked != staged {
                                    let root = root.clone();
                                    let path = path.clone();
                                    if checked {
                                        self.start_git_job(ui.waker(), "stage", move || {
                                            git::stage_file(&root, &path)
                                                .map(|_| String::new())
                                                .map_err(|e| e.to_string())
                                        });
                                    } else {
                                        // A rename stages the deletion of its
                                        // old name too, so both are restored.
                                        let origin = origin.clone();
                                        self.start_git_job(ui.waker(), "unstage", move || {
                                            let mut names = vec![path.as_str()];
                                            if let Some(origin) = &origin {
                                                names.push(origin.as_str());
                                            }
                                            git::unstage_paths(&root, &names)
                                                .map(|_| String::new())
                                                .map_err(|e| e.to_string())
                                        });
                                    }
                                }
                                ui.text(format_args!("{staged_code}{worktree_code}"))
                                    .mono()
                                    .text_sm()
                                    .font_bold()
                                    .text_color(color)
                                    .w(28);
                                ui.text(path.clone()).mono().text_sm().w_fill().truncate();
                                // Throwing the changes away needs a
                                // confirmation, so it goes through the
                                // discard dialog.
                                if !staged
                                    && !unmerged
                                    && !untracked
                                    && ui
                                        .button(tr("Discard"))
                                        .small()
                                        .ghost()
                                        .danger()
                                        .disabled(self.git_busy)
                                        .clicked()
                                {
                                    self.pending_discard = Some(path.clone());
                                    ui.open_dialog("discard-changes");
                                }
                            });
                        }
                    });
                    ui.separator();
                    ui.text(tr("Commit message")).text_sm().muted().font_bold();
                    // A commit message is usually more than one line. The
                    // Show Commit Window shortcut focuses it once the status
                    // has loaded and the box first appears.
                    let focus_message = std::mem::take(&mut self.git_focus_commit);
                    let mut message = ui
                        .textarea(&mut self.git_message)
                        .placeholder(tr("What changed?"))
                        .mono()
                        .multiline(5)
                        .w_fill();
                    if focus_message {
                        message = message.autofocus();
                    }
                    drop(message);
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
                        let commit_hint = if staged_count == 0 {
                            tr("Tick the files to commit")
                        } else if self.git_message.trim().is_empty() {
                            tr("Enter a commit message")
                        } else {
                            tr("Commit staged changes")
                        };
                        if ui
                            .button(tr("Commit"))
                            .small()
                            .primary()
                            .icon(IconName::Commit)
                            .disabled(
                                self.git_busy
                                    || self.git_message.trim().is_empty()
                                    || staged_count == 0,
                            )
                            .tooltip(commit_hint)
                            .clicked()
                        {
                            let message = self.git_message.trim().to_string();
                            self.start_git_job(ui.waker(), "commit", {
                                let root = root.clone();
                                move || git::commit(&root, &message).map(|_| String::new()).map_err(|e| e.to_string())
                            });
                        }
                        ui.spacer();
                        // Fetch only brings the remote's state down, so the
                        // ahead/behind counts are right without touching the
                        // working tree; the status reloads once it is done.
                        if ui
                            .button(tr("Fetch"))
                            .small()
                            .outline()
                            .icon(IconName::Cloud)
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job(ui.waker(), "fetch", {
                                let root = root.clone();
                                move || git::fetch(&root).map_err(|e| e.to_string())
                            });
                        }
                        if ui
                            .button(tr("Pull"))
                            .small()
                            .outline()
                            .icon(IconName::ArrowDown)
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
                            .icon(IconName::ArrowUp)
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
                    ui.text(tr("Initializing adds a .git folder here; you still need a remote (git remote add origin ...) before Push works."))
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
            // The busy note shares the Close row: the row keeps the
            // button's height whether the note shows or not, so the dialog
            // stays the same height and does not jump as jobs come and go.
            // Before the first status arrives, the body already says
            // "Loading repository status...", so the note waits for it.
            ui.row().w_fill().items_center().gap(8).mt(16).children(|ui| {
                if self.git_busy && self.git_status.is_some() {
                    ui.text(tr("Working...")).text_sm().muted();
                }
                ui.spacer();
                if ui.button(tr("Close")).ghost().clicked() {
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
                ui.row().justify_end().gap(8).mt(16).children(|ui| {
                    if ui.button(tr("Cancel")).ghost().clicked() {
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
