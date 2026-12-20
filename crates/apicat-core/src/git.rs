//! Thin wrapper around the system `git` client.
//!
//! Nothing is reimplemented here: every operation shells out to the git
//! binary the user already has, with `-C <root>` so commands run inside the
//! collection folder.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use anyhow::{anyhow, Context, Result};

/// Keeps the console window a console child would otherwise open in a GUI
/// process from flashing up.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A git command that never opens a console window of its own. The quoted
/// path option is turned off, so a path a command prints (the conflict
/// list, for one) comes out readable instead of `"\346\226\207"`.
fn git_command() -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new("git");
    command.arg("-c").arg("core.quotepath=false");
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
    /// The old name of a renamed or copied file. The `-z` output carries
    /// the new name first and the old name as the next NUL-separated field
    /// (`R  new\0old\0`), which unchecking the box also has to restore.
    pub orig_path: Option<String>,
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
///
/// The `-z` format is read instead of the line-based one: entries are NUL
/// terminated and a rename or copy carries its old name as the next
/// NUL-terminated field (new name first, old name second, with no
/// ` -> ` arrow), so no path is quoted or escaped and no character in a
/// name can be mistaken for the separator.
pub fn status(root: &Path) -> Result<GitStatus> {
    let text = run(root, &["status", "--porcelain=v1", "-b", "-z"])?;
    let mut branch = String::new();
    let mut ahead = 0;
    let mut behind = 0;
    let mut entries = Vec::new();
    let mut fields = text.split('\0').peekable();
    if let Some(first) = fields.peek() {
        if let Some(rest) = first.strip_prefix("## ") {
            (branch, ahead, behind) = parse_branch_line(rest);
            fields.next();
        }
    }
    while let Some(field) = fields.next() {
        let bytes = field.as_bytes();
        // The two status columns are ASCII and the third byte is the
        // separating space, so slicing the path at byte 3 lands on a
        // character boundary. Anything else is not an entry: skip it
        // rather than slice through a character.
        if bytes.len() < 3 || !bytes[0].is_ascii() || !bytes[1].is_ascii() || bytes[2] != b' ' {
            continue;
        }
        let code = String::from_utf8_lossy(&bytes[..2]).into_owned();
        let Some(path) = field.get(3..) else {
            continue;
        };
        // A rename or copy row is followed by its old name as its own
        // field, with the R or C in either column: staged renames lead
        // with it (`R  new\0old\0`), worktree renames carry it second
        // (` R new\0old\0`). Only the new path is shown and staged, while
        // unchecking restores both.
        let mut origin = None;
        if code.bytes().any(|byte| byte == b'R' || byte == b'C') {
            origin = fields.next().map(str::to_string);
        }
        entries.push(GitEntry {
            // The two porcelain columns are kept apart: the first is the
            // staged state, the second the working tree one.
            status: code,
            path: path.to_string(),
            orig_path: origin,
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
    let top = worktree_top(root)?;
    run(&top, &["add", "-A"]).map(|_| ())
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

/// Fetches the remote's branches without merging them, which brings the
/// ahead/behind counts up to date.
pub fn fetch(root: &Path) -> Result<String> {
    run(root, &["fetch"])
}

/// The last `count` commits, one `hash subject` per line.
pub fn recent_log(root: &Path, count: usize) -> Result<Vec<String>> {
    let text = run(root, &["log", "--oneline", &format!("-{count}")])?;
    Ok(text.lines().map(str::to_string).collect())
}

/// Stages one file.
pub fn stage_file(root: &Path, path: &str) -> Result<()> {
    let top = worktree_top(root)?;
    run(&top, &["add", "--", path]).map(|_| ())
}

/// Removes files from the index, keeping the changes in the working tree.
/// A rename needs both names, or the deletion side stays staged.
pub fn unstage_paths(root: &Path, paths: &[&str]) -> Result<()> {
    let top = worktree_top(root)?;
    let mut args = vec!["restore", "--staged", "--"];
    args.extend(paths.iter().copied());
    run(&top, &args).map(|_| ())
}

/// Removes one file from the index, keeping the changes in the working tree.
pub fn unstage_file(root: &Path, path: &str) -> Result<()> {
    unstage_paths(root, &[path])
}

/// Throws the changes of a file away, both in the index and the working
/// tree.
pub fn discard_file(root: &Path, path: &str) -> Result<()> {
    let top = worktree_top(root)?;
    run(&top, &["restore", "--staged", "--worktree", "--", path]).map(|_| ())
}

/// The top of the work tree holding `root`. Git prints status paths relative
/// to the top, and reads pathspecs relative to the working directory, so
/// commands taking a path from status must run at the top: a collection can
/// live in a subfolder of a larger repository.
fn worktree_top(root: &Path) -> Result<PathBuf> {
    let top = run(root, &["rev-parse", "--show-toplevel"])?;
    let top = top.trim();
    if top.is_empty() {
        return Err(anyhow!("git did not report a working tree"));
    }
    Ok(PathBuf::from(top))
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
        "apicat-git-{}-{serial}",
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
    fn a_file_can_be_staged_and_discarded() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "hello").expect("write");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");

        std::fs::write(&file, "changed").expect("rewrite");
        stage_file(&dir, "notes.txt").expect("stage one");
        let st = status(&dir).expect("staged status");
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].status, "M ");

        unstage_file(&dir, "notes.txt").expect("unstage");
        let st = status(&dir).expect("unstaged status");
        assert_eq!(st.entries[0].status, " M");

        discard_file(&dir, "notes.txt").expect("discard");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "hello");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chinese_file_name_stays_readable() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        // The name stays escaped in the source, so no editor can mangle it.
        let name = "\u{63a5}\u{53e3}.bru";
        std::fs::write(dir.join(name), "hello").expect("write");
        let st = status(&dir).expect("status");
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].path, name);
        stage_file(&dir, name).expect("stage");
        let st = status(&dir).expect("staged status");
        assert_eq!(st.entries[0].path, name);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_collection_inside_a_larger_repo_stages_repo_paths() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let collection = dir.join("collection");
        std::fs::create_dir_all(&collection).expect("collection dir");
        std::fs::write(dir.join("README.md"), "root").expect("root file");
        std::fs::write(collection.join("request.bru"), "meta").expect("collection file");
        stage_all(&dir).expect("initial stage");
        commit(&dir, "initial commit").expect("initial commit");

        std::fs::write(dir.join("README.md"), "root changed").expect("rewrite root");
        std::fs::write(collection.join("request.bru"), "meta changed")
            .expect("rewrite collection file");

        // Status prints paths from the repository top, as the panel shows.
        let st = status(&collection).expect("status from subfolder");
        assert!(st
            .entries
            .iter()
            .any(|entry| entry.path == "README.md" && entry.status == " M"));
        assert!(st
            .entries
            .iter()
            .any(|entry| entry.path == "collection/request.bru" && entry.status == " M"));

        // Staging and unstaging run from the top, so both paths match.
        stage_file(&collection, "README.md").expect("stage root file");
        stage_file(&collection, "collection/request.bru").expect("stage nested file");
        let st = status(&collection).expect("staged status");
        assert!(st.entries.iter().all(|entry| entry.status == "M "));
        unstage_paths(&collection, &["README.md", "collection/request.bru"])
            .expect("unstage from subfolder");
        let st = status(&collection).expect("unstaged status");
        assert!(st.entries.iter().all(|entry| entry.status == " M"));

        // Discarding from the subfolder also resolves the repo-relative path.
        discard_file(&collection, "collection/request.bru").expect("discard nested file");
        assert_eq!(
            std::fs::read_to_string(collection.join("request.bru")).expect("read"),
            "meta"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_rename_names_both_sides() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let old = dir.join("notes.txt");
        std::fs::write(&old, "hello").expect("write");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");

        std::fs::rename(&old, dir.join("notes renamed.txt")).expect("rename");
        stage_all(&dir).expect("stage the rename");
        let st = status(&dir).expect("status");
        assert_eq!(st.entries.len(), 1);
        assert!(st.entries[0].status.starts_with('R'));
        assert_eq!(st.entries[0].path, "notes renamed.txt");
        assert_eq!(st.entries[0].orig_path.as_deref(), Some("notes.txt"));

        // Letting go of the box restores both names.
        unstage_paths(&dir, &["notes renamed.txt", "notes.txt"]).expect("unstage");
        let st = status(&dir).expect("unstaged status");
        assert_eq!(st.entries.len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_worktree_rename_keeps_its_old_name_apart() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let old = dir.join("old.txt");
        std::fs::write(&old, "hello").expect("write");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");

        // An intent-to-add new file plus a deleted old one is a rename in
        // the second (worktree) column: ` R new\0old\0`. The old field must
        // be consumed with it instead of being read as another entry.
        let new = dir.join("new.txt");
        std::fs::write(&new, "hello").expect("write");
        run(&dir, &["add", "-N", "new.txt"]).expect("intent to add");
        std::fs::remove_file(&old).expect("remove old");
        let st = status(&dir).expect("status");
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].status, " R");
        assert_eq!(st.entries[0].path, "new.txt");
        assert_eq!(st.entries[0].orig_path.as_deref(), Some("old.txt"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_worktree_rename_with_a_chinese_old_name_does_not_panic() {
        if !git_available() {
            return;
        }
        let dir = temp_repo();
        let old_name = "\u{65e7}\u{6587}\u{4ef6}.txt";
        let new_name = "\u{65b0}\u{6587}\u{4ef6}.txt";
        let old = dir.join(old_name);
        std::fs::write(&old, "hello").expect("write");
        stage_all(&dir).expect("stage");
        commit(&dir, "first commit").expect("commit");

        let new = dir.join(new_name);
        std::fs::write(&new, "hello").expect("write");
        run(&dir, &["add", "-N", new_name]).expect("intent to add");
        std::fs::remove_file(&old).expect("remove old");
        let st = status(&dir).expect("status");
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].path, new_name);
        assert_eq!(st.entries[0].orig_path.as_deref(), Some(old_name));
        std::fs::remove_dir_all(&dir).ok();
    }
}
