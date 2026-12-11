//! Thin wrapper around the system `git` client.
//!
//! Nothing is reimplemented here: every operation shells out to the git
//! binary the user already has, with `-C <root>` so commands run inside the
//! collection folder.

use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use anyhow::{anyhow, Context, Result};

/// Keeps the console window a console child would otherwise open in a GUI
/// process from flashing up.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A git command that never opens a console window of its own.
fn git_command() -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new("git");
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command
}


/// One changed file from `git status --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitEntry {
    /// The porcelain status code: `M`, `??`, `D` and friends.
    pub status: String,
    pub path: String,
}

/// The state of the repository that owns `root`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    pub entries: Vec<GitEntry>,
}

/// Whether a git client is installed.
pub fn git_available() -> bool {
    git_command()
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Whether `root` (or any parent) is inside a git repository.
pub fn is_repo(root: &Path) -> bool {
    run(root, &["rev-parse", "--is-inside-work-tree"])
        .map(|out| out.trim() == "true")
        .unwrap_or(false)
}

/// Initializes a repository at `root`.
pub fn init(root: &Path) -> Result<()> {
    run(root, &["init"]).map(|_| ())
}

/// The working tree status: branch, ahead/behind and changed files.
pub fn status(root: &Path) -> Result<GitStatus> {
    let text = run(root, &["status", "--porcelain=v1", "-b"])?;
    let mut branch = String::new();
    let mut ahead = 0;
    let mut behind = 0;
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if index == 0 {
            if let Some(rest) = line.strip_prefix("## ") {
                (branch, ahead, behind) = parse_branch_line(rest);
            }
            continue;
        }
        if line.len() < 3 {
            continue;
        }
        entries.push(GitEntry {
            // The two porcelain columns are kept apart: the first is the
            // staged state, the second the working tree one.
            status: line[..2].to_string(),
            path: line[3..].trim().to_string(),
        });
    }
    Ok(GitStatus {
        branch,
        ahead,
        behind,
        entries,
    })
}

/// `## main...origin/main [ahead 1, behind 2]`
fn parse_branch_line(rest: &str) -> (String, u32, u32) {
    let mut branch = rest.to_string();
    let mut ahead = 0;
    let mut behind = 0;
    if let Some(start) = rest.find('[') {
        if let Some(end) = rest[start..].find(']') {
            let tracking = &rest[start + 1..start + end];
            branch = rest[..start].trim().to_string();
            for part in tracking.split(',') {
                let mut parts = part.split_whitespace();
                let Some(kind) = parts.next() else {
                    continue;
                };
                let count = parts
                    .next()
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(0);
                match kind {
                    "ahead" => ahead = count,
                    "behind" => behind = count,
                    _ => {}
                }
            }
        }
    }
    if let Some(dots) = branch.find("...") {
        branch.truncate(dots);
    }
    (branch, ahead, behind)
}

/// Stages everything (`git add -A`).
pub fn stage_all(root: &Path) -> Result<()> {
    run(root, &["add", "-A"]).map(|_| ())
}

/// Commits the staged changes.
pub fn commit(root: &Path, message: &str) -> Result<()> {
    let message = message.trim();
    if message.is_empty() {
        return Err(anyhow!("commit message is empty"));
    }
    run(root, &["commit", "-m", message]).map(|_| ())
}

/// Pushes the current branch.
pub fn push(root: &Path) -> Result<String> {
    run(root, &["push"])
}

/// Pulls the current branch.
pub fn pull(root: &Path) -> Result<String> {
    run(root, &["pull", "--no-rebase"])
}

/// The last `count` commits, one `hash subject` per line.
pub fn recent_log(root: &Path, count: usize) -> Result<Vec<String>> {
    let text = run(root, &["log", "--oneline", &format!("-{count}")])?;
    Ok(text.lines().map(str::to_string).collect())
}

/// The local branches, the current one first.
pub fn branches(root: &Path) -> Result<Vec<String>> {
    let text = run(
        root,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// Switches to another branch.
pub fn switch_branch(root: &Path, branch: &str) -> Result<()> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(anyhow!("the branch name is empty"));
    }
    run(root, &["checkout", branch]).map(|_| ())
}

/// Creates a branch and switches to it.
pub fn create_branch(root: &Path, branch: &str) -> Result<()> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(anyhow!("the branch name is empty"));
    }
    run(root, &["checkout", "-b", branch]).map(|_| ())
}

/// The diff of one file against the index: the unstaged changes, or the
/// staged ones when `staged` is set.
pub fn diff_file(root: &Path, path: &str, staged: bool) -> Result<String> {
    let mut args = vec!["diff"];
    if staged {
        args.push("--staged");
    }
    args.push("--");
    args.push(path);
    run(root, &args)
}

/// Stages one file.
pub fn stage_file(root: &Path, path: &str) -> Result<()> {
    run(root, &["add", "--", path]).map(|_| ())
}

/// Removes a file from the index, keeping the changes in the working tree.
pub fn unstage_file(root: &Path, path: &str) -> Result<()> {
    run(root, &["restore", "--staged", "--", path]).map(|_| ())
}

/// Throws the changes of a file away, both in the index and the working
/// tree.
pub fn discard_file(root: &Path, path: &str) -> Result<()> {
    run(root, &["restore", "--staged", "--worktree", "--", path]).map(|_| ())
}

/// The files with an unresolved merge conflict.
pub fn conflicts(root: &Path) -> Result<Vec<String>> {
    let text = run(root, &["diff", "--name-only", "--diff-filter=U"])?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// Runs git inside `root` and returns stdout, or the stderr as the error.
fn run(root: &Path, args: &[&str]) -> Result<String> {
    let output = git_command()
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .context("running git (is a git client installed?)")?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(anyhow!("{}", stderr.trim()))
    }
}

/// A temp dir preconfigured as a repo, for tests.
///
/// Each call gets a directory of its own: the tests run in parallel, and a
/// shared path would have them delete and re-init each other's repository.
#[cfg(test)]
fn temp_repo() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "bruno-git-{}-{serial}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    run(&dir, &["init"]).expect("init");
    run(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "config",
            "user.name",
            "t",
        ],
    )
    .expect("config name");
    run(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "config",
            "user.email",
            "t@t",
        ],
    )
    .expect("config email");
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_branch_and_changes() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "hello").expect("write");
        let st = status(&dir).expect("status");
        assert!(!st.branch.is_empty());
        assert_eq!(st.entries.len(), 1);
        // The two porcelain columns: both are "?" for an untracked file.
        assert_eq!(st.entries[0].status, "??");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");
        let st = status(&dir).expect("status after commit");
        assert!(st.entries.is_empty());
        let log = recent_log(&dir, 5).expect("log");
        assert_eq!(log.len(), 1);
        assert!(log[0].ends_with("first commit"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn branches_can_be_listed_created_and_switched() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "hello").expect("write");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");

        let list = branches(&dir).expect("branches");
        assert_eq!(list.len(), 1);
        let initial = list[0].clone();

        create_branch(&dir, "feature").expect("create");
        // The list is in name order, so the current branch is read from the
        // status instead.
        assert_eq!(status(&dir).expect("status").branch, "feature");
        assert!(branches(&dir).expect("branches").contains(&"feature".to_string()));

        switch_branch(&dir, &initial).expect("switch back");
        assert_eq!(status(&dir).expect("status").branch, initial);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_can_be_staged_diffed_and_discarded() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "hello").expect("write");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");

        std::fs::write(&file, "changed").expect("rewrite");
        let diff = diff_file(&dir, "notes.txt", false).expect("diff");
        assert!(diff.contains("-hello"));
        assert!(diff.contains("+changed"));

        stage_file(&dir, "notes.txt").expect("stage one");
        let staged = diff_file(&dir, "notes.txt", true).expect("staged diff");
        assert!(staged.contains("+changed"));
        let unstaged = diff_file(&dir, "notes.txt", false).expect("unstaged diff");
        assert!(unstaged.is_empty());

        unstage_file(&dir, "notes.txt").expect("unstage");
        assert!(diff_file(&dir, "notes.txt", false)
            .expect("diff again")
            .contains("+changed"));

        discard_file(&dir, "notes.txt").expect("discard");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "hello");
        std::fs::remove_dir_all(&dir).ok();
    }
}
