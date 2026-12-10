//! A small built-in command line: each command runs in the configured shell,
//! in the current folder, and its output streams into the panel.
//!
//! A fresh process per command is what keeps output timely: an interactive
//! PowerShell with piped stdio buffers its last command's output until more
//! input arrives. The folder is carried between commands with a marker printed
//! by the wrapper script, so `cd` still works. The setting is a program or a
//! full command line; `pwsh` is the default and Windows PowerShell is used when
//! PowerShell Core is not installed.

use super::*;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

/// Scrollback kept for the output pane, in bytes.
const MAX_OUTPUT: usize = 300_000;
/// Marks the shell's working directory on the last line of its output.
const CWD_MARKER: &str = "__BRUNO_CWD__";

#[derive(Debug, Default)]
pub(crate) struct TerminalState {
    child: Option<Child>,
    output_rx: Option<Receiver<Vec<u8>>>,
    /// Decoded output, with ANSI escapes and carriage returns normalized.
    pub(crate) output: String,
    /// The command being typed.
    pub(crate) input: String,
    /// The folder commands run in, and follows `cd`.
    pub(crate) cwd: PathBuf,
    /// The executable selected for the setting, for the header.
    pub(crate) shell_label: String,
    /// Whether a command is still running.
    pub(crate) running: bool,
    /// UTF-8 bytes split across pipe reads.
    pending: Vec<u8>,
    /// State of an ANSI escape sequence split across reads.
    escape: Escape,
    /// Whether the previous character was a carriage return, so `\r\n` adds
    /// one line break rather than two.
    after_carriage_return: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Escape {
    #[default]
    None,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl TerminalState {
    /// Prepares a session in `cwd` without spawning anything yet. `requested`
    /// is a program or command line; a bare `pwsh` falls back to Windows
    /// PowerShell and then to `cmd.exe`.
    pub(crate) fn start(&mut self, cwd: PathBuf, requested: &str) -> Result<(), String> {
        self.stop();
        self.output.clear();
        self.pending.clear();
        self.escape = Escape::None;
        self.after_carriage_return = false;
        self.cwd = cwd;
        self.shell_label = resolve_shell(requested).program;
        Ok(())
    }

    pub(crate) fn restart(&mut self, requested: &str) -> Result<(), String> {
        let cwd = if self.cwd.as_os_str().is_empty() {
            std::env::current_dir().unwrap_or_default()
        } else {
            self.cwd.clone()
        };
        self.start(cwd, requested)
    }

    /// Stops the running command, if any.
    pub(crate) fn stop(&mut self) {
        self.output_rx = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.running = false;
        // A command killed after its wrapper printed the marker must not leave
        // the marker behind for the next command's output.
        self.take_cwd_marker();
    }

    /// Runs one command in the current folder.
    pub(crate) fn run(&mut self, command: &str, requested: &str) -> Result<(), String> {
        if self.running {
            return Err("A command is still running; stop it first".to_string());
        }
        let spec = resolve_shell(requested);
        self.shell_label = spec.program.clone();
        let (child, rx) = spawn_command(&spec, &self.cwd, command)
            .map_err(|error| format!("Could not start {}: {error}", spec.program))?;
        self.output.push('\n');
        self.output.push_str(&format!("{}> {}\n", self.cwd.display(), command));
        self.child = Some(child);
        self.output_rx = Some(rx);
        self.running = true;
        self.trim_output();
        Ok(())
    }

    /// Changes the folder commands run in, without clearing the scrollback.
    pub(crate) fn change_dir(&mut self, path: &Path) {
        self.cwd = path.to_path_buf();
    }

    /// Drains pipe output and notices when the command exits.
    pub(crate) fn poll(&mut self) {
        let mut chunks = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.output_rx {
            loop {
                match rx.try_recv() {
                    Ok(bytes) => chunks.push(bytes),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.output_rx = None;
        }
        for chunk in chunks {
            self.push_bytes(&chunk);
        }
        // The reader threads close the channel only after the process exited
        // and every byte was read, so the marker is complete by then.
        let finished = self.output_rx.is_none() && self.child.is_some();
        if finished {
            let status = self
                .child
                .as_mut()
                .and_then(|child| child.try_wait().ok().flatten());
            self.child = None;
            self.running = false;
            self.take_cwd_marker();
            if let Some(status) = status {
                if !status.success() {
                    self.push_bytes(format!("\n[exit: {status}]\n").as_bytes());
                }
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.output.clear();
        self.pending.clear();
        self.escape = Escape::None;
        self.after_carriage_return = false;
    }

    /// The output as shown: a working-directory marker still arriving is
    /// hidden until `poll` reads it.
    pub(crate) fn displayed_output(&self) -> &str {
        match self.output.rfind(CWD_MARKER) {
            Some(pos) => &self.output[..pos],
            None => &self.output,
        }
    }

    /// Reads the folder the wrapper script printed, and removes that line.
    fn take_cwd_marker(&mut self) {
        let Some(pos) = self.output.rfind(CWD_MARKER) else {
            return;
        };
        let rest = &self.output[pos + CWD_MARKER.len()..];
        let path = rest.lines().next().unwrap_or("").trim().to_string();
        if !path.is_empty() && Path::new(&path).is_dir() {
            self.cwd = PathBuf::from(path);
        }
        let start = self.output[..pos]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(pos);
        let end = self.output[pos..]
            .find('\n')
            .map(|index| pos + index + 1)
            .unwrap_or(self.output.len());
        self.output.replace_range(start..end, "");
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(text) => {
                    let text = text.to_string();
                    self.pending.clear();
                    self.push_text(&text);
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if valid > 0 {
                        let text =
                            std::str::from_utf8(&self.pending[..valid]).unwrap_or_default();
                        let text = text.to_string();
                        self.pending.drain(..valid);
                        self.push_text(&text);
                    }
                    match error.error_len() {
                        Some(len) => {
                            self.pending.drain(..len);
                            self.output.push('\u{fffd}');
                        }
                        // An incomplete character waits for the next read.
                        None => break,
                    }
                }
            }
        }
        self.trim_output();
    }

    /// Appends text, dropping ANSI escapes and normalizing line endings.
    fn push_text(&mut self, text: &str) {
        for ch in text.chars() {
            if self.after_carriage_return && ch != '\n' {
                self.after_carriage_return = false;
            }
            match self.escape {
                Escape::None => match ch {
                    '\u{1b}' => self.escape = Escape::Esc,
                    '\r' => {
                        self.output.push('\n');
                        self.after_carriage_return = true;
                    }
                    '\n' => {
                        if self.after_carriage_return {
                            self.after_carriage_return = false;
                        } else {
                            self.output.push('\n');
                        }
                    }
                    '\t' => self.output.push('\t'),
                    ch if ch.is_control() => {}
                    ch => self.output.push(ch),
                },
                Escape::Esc => {
                    self.escape = match ch {
                        '[' => Escape::Csi,
                        ']' => Escape::Osc,
                        _ => Escape::None,
                    };
                }
                Escape::Csi => {
                    if ('\u{40}'..='\u{7e}').contains(&ch) {
                        self.escape = Escape::None;
                    }
                }
                Escape::Osc => match ch {
                    '\u{7}' => self.escape = Escape::None,
                    '\u{1b}' => self.escape = Escape::OscEsc,
                    _ => {}
                },
                Escape::OscEsc => match ch {
                    '\\' => self.escape = Escape::None,
                    _ => self.escape = Escape::Osc,
                },
            }
        }
    }

    fn trim_output(&mut self) {
        if self.output.len() <= MAX_OUTPUT {
            return;
        }
        let mut cut = self.output.len() - MAX_OUTPUT;
        while cut < self.output.len() && !self.output.is_char_boundary(cut) {
            cut += 1;
        }
        self.output.drain(..cut);
    }
}

impl Drop for TerminalState {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone)]
struct ShellSpec {
    program: String,
    args: Vec<String>,
}

fn spawn_command(
    spec: &ShellSpec,
    cwd: &Path,
    command: &str,
) -> std::io::Result<(Child, Receiver<Vec<u8>>)> {
    let mut process = Command::new(&spec.program);
    let script: String;
    match shell_kind(&spec.program) {
        ShellKind::PowerShell => {
            let mut args = spec.args.clone();
            if !args.iter().any(|arg| arg.eq_ignore_ascii_case("-NoLogo")) {
                args.push("-NoLogo".to_string());
            }
            if !args.iter().any(|arg| arg.eq_ignore_ascii_case("-NoProfile")) {
                args.push("-NoProfile".to_string());
            }
            if !args.iter().any(|arg| {
                arg.eq_ignore_ascii_case("-Command") || arg.eq_ignore_ascii_case("-c")
            }) {
                args.push("-Command".to_string());
                args.push("-".to_string());
            }
            process.args(&args);
            // The script arrives over stdin, which Windows PowerShell reads
            // with the OEM code page. Transport the command as base64 (pure
            // ASCII) and decode it as UTF-8 inside the shell, so Chinese and
            // other non-ASCII commands survive.
            use base64::Engine;
            let encoded = base64::engine::general_purpose::STANDARD.encode(command);
            script = format!(
                "try {{ [Console]::OutputEncoding = [Text.Encoding]::UTF8 }} catch {{}}\n\
                 $OutputEncoding = [Text.Encoding]::UTF8\n\
                 $ErrorActionPreference = 'Continue'\n\
                 $brunoCommand = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{encoded}'))\n\
                 Invoke-Expression $brunoCommand\n\
                 Write-Output (\"{CWD_MARKER}\" + (Get-Location).Path)\n"
            );
        }
        ShellKind::Cmd => {
            if spec.args.is_empty() {
                process.args(["/D", "/Q"]);
            } else {
                process.args(&spec.args);
            }
            script = format!("chcp 65001 > nul\r\n{command}\r\necho {CWD_MARKER}%CD%\r\n");
        }
        ShellKind::Posix => {
            if spec.args.is_empty() {
                process.arg("-s");
            } else {
                process.args(&spec.args);
            }
            script = format!("{command}\nprintf '{CWD_MARKER}%s\\n' \"$PWD\"\n");
        }
        ShellKind::Other => {
            process.args(&spec.args);
            script = format!("{command}\n");
        }
    }
    process
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The app has no console; keep the shell from opening one.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = process.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
        let _ = stdin.flush();
        // Dropping stdin closes it; the wrapper script runs and exits.
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel();
    if let Some(stdout) = stdout {
        pump(stdout, tx.clone());
    }
    if let Some(stderr) = stderr {
        pump(stderr, tx);
    }
    Ok((child, rx))
}

fn pump(mut reader: impl Read + Send + 'static, tx: Sender<Vec<u8>>) {
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    if tx.send(buffer[..read].to_vec()).is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellKind {
    PowerShell,
    Cmd,
    Posix,
    Other,
}

fn shell_kind(program: &str) -> ShellKind {
    let name = program
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    match name {
        "pwsh" | "powershell" => ShellKind::PowerShell,
        "cmd" => ShellKind::Cmd,
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => ShellKind::Posix,
        _ => ShellKind::Other,
    }
}

/// The shell commands to try for a setting, best first.
fn shell_candidates(requested: &str) -> Vec<ShellSpec> {
    let requested = requested.trim();
    let requested = if requested.is_empty() { "pwsh" } else { requested };
    let parts = split_command_line(requested);
    let program = parts.first().cloned().unwrap_or_else(|| "pwsh".to_string());
    let lower = program.to_ascii_lowercase();
    let bare = lower
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(lower.as_str())
        .to_string();
    let powershell = matches!(
        bare.as_str(),
        "pwsh" | "pwsh.exe" | "powershell" | "powershell.exe"
    );
    // A custom argument list is passed through exactly; the fallbacks only
    // replace an install that is missing.
    if !powershell || parts.len() > 1 {
        return vec![ShellSpec {
            program,
            args: parts[1..].to_vec(),
        }];
    }
    let spec = |program: &str, args: &[&str]| ShellSpec {
        program: program.to_string(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
    };
    let mut candidates = Vec::new();
    if bare.starts_with("pwsh") {
        candidates.push(spec("pwsh", &["-NoLogo", "-NoProfile"]));
    }
    candidates.push(spec("powershell.exe", &["-NoLogo", "-NoProfile"]));
    candidates.push(spec("cmd.exe", &[]));
    candidates
}

/// The first candidate whose program exists, else the configured one.
fn resolve_shell(requested: &str) -> ShellSpec {
    let candidates = shell_candidates(requested);
    candidates
        .iter()
        .find(|spec| command_exists(&spec.program))
        .cloned()
        .or_else(|| candidates.into_iter().next())
        .unwrap_or_else(|| ShellSpec {
            program: "pwsh".to_string(),
            args: Vec::new(),
        })
}

fn command_exists(program: &str) -> bool {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return path.is_file();
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    let extensions: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat", ".com"]
    } else {
        &[""]
    };
    std::env::split_paths(&paths).any(|dir| {
        extensions.iter().any(|extension| {
            dir.join(format!("{program}{extension}")).is_file()
        })
    })
}

/// Splits a command line into a program and arguments, honoring single and
/// double quotes and backslash-escaped quotes.
pub(crate) fn split_command_line(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' | '\'' if quote == Some(ch) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(ch),
            ch if ch.is_whitespace() && quote.is_none() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            '\\' if quote.is_none() => match chars.peek() {
                Some('"') | Some('\'') | Some('\\') => {
                    current.push(chars.next().unwrap_or_default());
                }
                _ => current.push('\\'),
            },
            ch => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

impl BrunoApp {
    /// Shows the terminal panel in `dir`.
    pub(crate) fn open_terminal_at(&mut self, dir: PathBuf) {
        self.terminal_active = true;
        self.runner_active = false;
        self.env_editor_active = false;
        let dir = if dir.is_dir() {
            dir
        } else {
            dir.parent().map(Path::to_path_buf).unwrap_or(dir)
        };
        let shell = self.settings.terminal_shell.clone();
        if self.terminal.cwd.as_os_str().is_empty() || self.terminal.shell_label.is_empty() {
            if let Err(error) = self.terminal.start(dir, &shell) {
                self.set_status(error, true);
            }
        } else {
            self.terminal.change_dir(&dir);
        }
    }

    pub(crate) fn terminal_panel(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let shell = self.settings.terminal_shell.clone();
        let output = self.terminal.displayed_output().to_string();
        let cwd = self.terminal.cwd.display().to_string();
        let label = if self.terminal.shell_label.is_empty() {
            shell.clone()
        } else {
            self.terminal.shell_label.clone()
        };
        let running = self.terminal.running;
        ui.column()
            .w_fill()
            .h_fill()
            .bg(t.surface)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .h(38.0)
                    .px(10)
                    .gap(6)
                    .items_center()
                    .bg(t.muted)
                    .children(|ui| {
                        ui.icon(IconName::Terminal)
                            .size(15)
                            .text_color(t.muted_foreground);
                        ui.text(tr("Terminal")).font_bold();
                        ui.text(label.clone()).text_sm().muted();
                        if running {
                            ui.text(tr("Running..."))
                                .text_sm()
                                .text_color(t.accent);
                        }
                        ui.spacer();
                        ui.text(cwd.clone()).text_sm().muted().truncate();
                        if running {
                            if ui
                                .button(tr("Stop"))
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .clicked()
                            {
                                self.terminal.stop();
                            }
                        }
                        if ui
                            .button(tr("Clear"))
                            .small()
                            .ghost()
                            .icon(IconName::Trash)
                            .clicked()
                        {
                            self.terminal.clear();
                        }
                        if ui
                            .button(tr("Restart"))
                            .small()
                            .ghost()
                            .icon(IconName::Refresh)
                            .clicked()
                        {
                            if let Err(error) = self.terminal.restart(&shell) {
                                self.set_status(error, true);
                            }
                        }
                        if ui
                            .button("")
                            .icon(IconName::Gear)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Terminal settings"))
                            .clicked()
                        {
                            self.prefs_tab = 0;
                            ui.open_dialog("preferences");
                        }
                    });
                ui.column().w_fill().h(1).bg(t.border);
                ui.column()
                    .w_fill()
                    .h_fill()
                    .p(10)
                    .gap(6)
                    .children(|ui| {
                        ui.scroll()
                            .w_fill()
                            .h_fill()
                            .stick_to_end()
                            .children(|ui| {
                                if output.is_empty() {
                                    ui.column().gap(4).children(|ui| {
                                        ui.text(tr("Terminal is ready."))
                                            .text_sm()
                                            .muted();
                                        ui.text(format_args!(
                                            "{} \u{2014} {}",
                                            label, cwd
                                        ))
                                        .mono()
                                        .text_sm()
                                        .muted();
                                    });
                                } else {
                                    ui.text(output.clone())
                                        .mono()
                                        .text_size(t.font_size)
                                        .selectable();
                                }
                            });
                        ui.separator();
                        ui.row()
                            .w_fill()
                            .gap(6)
                            .items_center()
                            .children(|ui| {
                                ui.text("\u{203a}")
                                    .mono()
                                    .font_bold()
                                    .text_color(t.accent);
                                let input = ui
                                    .text_input(&mut self.terminal.input)
                                    .mono()
                                    .placeholder(tr("Enter a command"))
                                    .w_fill()
                                    .response();
                                let enter = ui.key_pressed_on(&input, Key::Enter);
                                let run = ui
                                    .button(tr("Run"))
                                    .small()
                                    .primary()
                                    .icon(IconName::Play)
                                    .clicked();
                                if enter || run {
                                    self.submit_terminal_command(&shell);
                                }
                            });
                    });
            });
    }

    fn submit_terminal_command(&mut self, shell: &str) {
        if self.terminal.running {
            self.set_status("A terminal command is still running", true);
            return;
        }
        let command = std::mem::take(&mut self.terminal.input);
        let command = command.trim().to_string();
        if command.is_empty() {
            return;
        }
        if let Err(error) = self.terminal.run(&command, shell) {
            self.set_status(error, true);
        }
    }
}

/// Opens the folder containing `path` in the system file manager.
pub(crate) fn reveal_in_folder(path: &Path) -> Result<(), String> {
    let target = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(target);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(target);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(target);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open the folder: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_shell_command_lines() {
        assert_eq!(split_command_line("pwsh"), ["pwsh"]);
        assert_eq!(
            split_command_line(r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#),
            [r"C:\Program Files\PowerShell\7\pwsh.exe", "-NoLogo"]
        );
        assert_eq!(
            split_command_line("bash -lc 'echo hi'"),
            ["bash", "-lc", "echo hi"]
        );
        assert_eq!(split_command_line("  cmd.exe   /K  "), ["cmd.exe", "/K"]);
    }

    #[test]
    fn default_pwsh_falls_back_to_powershell_then_cmd() {
        let candidates = shell_candidates("pwsh");
        assert!(candidates.iter().any(|spec| spec.program == "powershell.exe"));
        assert!(candidates.iter().any(|spec| spec.program == "cmd.exe"));
        let custom = shell_candidates("bash -l");
        assert_eq!(custom.len(), 1);
        assert_eq!(custom[0].program, "bash");
        assert_eq!(custom[0].args, ["-l"]);
    }

    #[test]
    fn recognizes_shell_kinds() {
        assert_eq!(shell_kind("pwsh.exe"), ShellKind::PowerShell);
        assert_eq!(shell_kind(r"C:\Windows\System32\cmd.exe"), ShellKind::Cmd);
        assert_eq!(shell_kind("/bin/bash"), ShellKind::Posix);
        assert_eq!(shell_kind("nu"), ShellKind::Other);
    }

    #[test]
    fn strips_ansi_and_normalizes_line_endings() {
        let mut terminal = TerminalState::default();
        terminal.push_bytes(b"\x1b[32mgreen\x1b[0m\r\nsecond\rthird");
        assert_eq!(terminal.output, "green\nsecond\nthird");
        // An escape split across pipe reads is still removed.
        terminal.clear();
        terminal.push_bytes(b"a\x1b[");
        terminal.push_bytes(b"31mb");
        assert_eq!(terminal.output, "ab");
    }

    #[test]
    fn incomplete_utf8_waits_for_the_next_chunk() {
        let mut terminal = TerminalState::default();
        let text = "中文".as_bytes();
        terminal.push_bytes(&text[..2]);
        assert!(terminal.output.is_empty());
        terminal.push_bytes(&text[2..]);
        assert_eq!(terminal.output, "中文");
    }

    #[test]
    fn reads_and_removes_the_cwd_marker() {
        let mut terminal = TerminalState::default();
        let cwd = std::env::temp_dir();
        let text = format!("done\n{CWD_MARKER}{}\n", cwd.display());
        terminal.push_bytes(text.as_bytes());
        terminal.take_cwd_marker();
        assert_eq!(terminal.output, "done\n");
        assert_eq!(terminal.cwd, cwd);
    }
}
