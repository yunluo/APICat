//! The WebSocket request pane: the live session, its message log, the saved
//! messages and the composer.

use super::*;
use crate::code_editor::code_editor;
use apicat_core::model::WsMessage;
use apicat_core::ws::{WsEvent, WsIncoming, WsSession};

/// How many log entries one request keeps; older ones are dropped.
const MAX_LOG: usize = 500;
/// How much of one message the log renders; longer payloads are cut short.
const MAX_ENTRY_CHARS: usize = 8_000;

/// Which way a log entry went.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WsDirection {
    Sent,
    Received,
    Info,
    Error,
}

/// One line of the message log.
pub(crate) struct WsEntry {
    direction: WsDirection,
    /// The frame kind shown as a badge: TEXT, BINARY, PING, PONG, INFO, ERROR.
    kind: &'static str,
    text: String,
    /// The wall-clock time of the entry, `HH:MM:SS`.
    at: String,
    /// The payload length in bytes.
    len: usize,
}

/// The WebSocket state of one open request.
#[derive(Default)]
pub(crate) struct WsState {
    /// The live session. Keeping it here is what keeps the connection open.
    pub session: Option<WsSession>,
    /// Events from the session's thread.
    pub rx: Option<Receiver<WsEvent>>,
    /// Whether the handshake is still running.
    pub connecting: bool,
    /// Whether the socket is open.
    pub connected: bool,
    /// The URL the open session connected to, after variable interpolation.
    pub connected_url: String,
    /// The request's URL as it was when the session opened; editing it ends
    /// the session, as the official URL bar does.
    pub connected_request_url: String,
    /// A saved message to send as soon as the handshake finishes.
    pending_send: Option<usize>,
    /// The prompt answers the connection was opened with, reused when a
    /// message is interpolated later.
    pub prompt_vars: Vec<(String, String)>,
    /// The message log, oldest first.
    log: Vec<WsEntry>,
    /// The saved message the Message tab edits.
    pub message_index: usize,
    /// The one-off message composer's draft.
    pub draft: String,
    /// The response pane's tab: 0 = messages, 1 = handshake headers.
    pub response_tab: usize,
    /// The handshake response's headers, for the Headers tab.
    handshake_headers: Vec<(String, String)>,
    /// The handshake response's status code.
    handshake_status: u16,
    /// How long the handshake took.
    handshake_ms: u128,
    /// A status line the last event wants shown, taken by the poll loop.
    status: Option<(String, bool)>,
}

/// The index of the message the main Send sends: the one marked selected,
/// falling back to the first, as the official pane does.
pub(crate) fn selected_message_index(request: &Request) -> usize {
    request
        .ws_messages
        .iter()
        .position(|message| message.selected)
        .unwrap_or(0)
}

/// Marks exactly one message as selected.
fn set_selected(messages: &mut [WsMessage], index: usize) {
    for (position, message) in messages.iter_mut().enumerate() {
        message.selected = position == index;
    }
}

impl WsState {
    /// The state for a freshly opened request: the Message tab edits the
    /// message the file marks selected.
    pub(crate) fn for_request(request: &Request) -> Self {
        Self {
            message_index: selected_message_index(request),
            ..Self::default()
        }
    }

    /// Discards the previous response, as a new connection does in the
    /// official app.
    fn reset_response(&mut self) {
        self.log.clear();
        self.handshake_headers.clear();
        self.handshake_status = 0;
        self.handshake_ms = 0;
        self.response_tab = 0;
    }

    fn push(&mut self, direction: WsDirection, kind: &'static str, text: String) {
        let len = text.len();
        let mut text = text;
        if text.chars().count() > MAX_ENTRY_CHARS {
            let cut: String = text.chars().take(MAX_ENTRY_CHARS).collect();
            text = format!("{cut}\n… ({} more bytes)", len - cut.len());
        }
        self.log.push(WsEntry {
            direction,
            kind,
            text,
            at: chrono::Local::now().format("%H:%M:%S").to_string(),
            len,
        });
        if self.log.len() > MAX_LOG {
            let excess = self.log.len() - MAX_LOG;
            self.log.drain(..excess);
        }
    }

    fn apply(&mut self, event: WsEvent) {
        match event {
            WsEvent::Connected {
                url,
                status,
                headers,
                duration_ms,
            } => {
                self.connecting = false;
                self.connected = true;
                self.connected_url = url.clone();
                self.handshake_status = status;
                self.handshake_headers = headers;
                self.handshake_ms = duration_ms;
                self.push(
                    WsDirection::Info,
                    "INFO",
                    trf(
                        "connected to {url} ({status}) in {duration_ms} ms",
                        &[
                            ("url", &url),
                            ("status", &status.to_string()),
                            ("duration_ms", &duration_ms.to_string()),
                        ],
                    ),
                );
                self.status = Some((trf("Connected to {url}", &[("url", &url)]), false));
            }
            WsEvent::Message(incoming) => {
                let kind = match &incoming {
                    WsIncoming::Text(_) => "TEXT",
                    WsIncoming::Binary(_) => "BINARY",
                    WsIncoming::Ping(_) => "PING",
                    WsIncoming::Pong(_) => "PONG",
                };
                let text = incoming.display();
                self.push(WsDirection::Received, kind, text);
            }
            WsEvent::Closed { code, reason } => {
                self.connecting = false;
                self.connected = false;
                self.pending_send = None;
                let detail = match (code, reason.trim().is_empty()) {
                    (Some(code), true) => format!("closed ({code})"),
                    (Some(code), false) => format!("closed ({code}): {reason}"),
                    (None, true) => "disconnected".to_string(),
                    (None, false) => format!("disconnected: {reason}"),
                };
                self.push(WsDirection::Info, "INFO", detail.clone());
                self.status = Some((trf("WebSocket {detail}", &[("detail", &detail)]), false));
            }
            WsEvent::Failed(error) => {
                self.connecting = false;
                self.connected = false;
                self.pending_send = None;
                self.push(WsDirection::Error, "ERROR", error.clone());
                self.status = Some((error, true));
            }
            WsEvent::Error(error) => {
                self.connecting = false;
                self.connected = false;
                self.pending_send = None;
                self.push(WsDirection::Error, "ERROR", error.clone());
                self.status = Some((error, true));
            }
        }
    }
}

/// Sends `text` over the open session and logs it, or logs why it could not.
fn send_over(state: &mut WsState, text: String) {
    let Some(session) = state.session.as_ref().filter(|_| state.connected) else {
        state.push(
            WsDirection::Error,
            "ERROR",
            "not connected".to_string(),
        );
        return;
    };
    match session.send_text(text.clone()) {
        Ok(()) => state.push(WsDirection::Sent, "TEXT", text),
        Err(error) => state.push(WsDirection::Error, "ERROR", format!("{error:#}")),
    }
}

impl ApicatApp {
    /// Opens a session for the active WebSocket request. `send_after` is the
    /// saved message to send once the handshake finishes, so the main Send
    /// connects and then sends, as in the official app.
    pub(crate) fn start_ws_connect(
        &mut self,
        prompt_vars: Vec<(String, String)>,
        waker: Waker,
        send_after: Option<usize>,
    ) {
        let Some(index) = self.active_tab else {
            return;
        };
        let (path, request, environment) = {
            let Some(editor) = self.editors.get(index) else {
                return;
            };
            if editor.ws.session.is_some() {
                // A second Send while the handshake runs queues the message
                // for the connection that is already opening.
                if let (Some(message), Some(editor)) = (send_after, self.editors.get_mut(index)) {
                    editor.ws.pending_send = Some(message);
                }
                return;
            }
            (
                editor.path.clone(),
                editor.request.clone(),
                self.environment.clone(),
            )
        };
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let runtime_vars = self.runtime_vars.clone();
        let options = RunOptions {
            environment: environment.clone(),
            runtime_vars,
            prompt_vars: prompt_vars.clone(),
            verify_tls: self.settings.verify_tls,
            ..RunOptions::default()
        };
        let prepared = apicat_core::runner::prepare_websocket(
            &collection,
            &path,
            &request,
            environment.as_deref(),
            &[],
            &options,
        );
        match prepared {
            Ok(connect) => {
                let (sender, receiver) = mpsc::channel();
                let session =
                    WsSession::connect(connect.clone(), sender, move || waker.wake());
                if let Some(editor) = self.editors.get_mut(index) {
                    editor.ws.reset_response();
                    editor.ws.session = Some(session);
                    editor.ws.rx = Some(receiver);
                    editor.ws.connecting = true;
                    editor.ws.connected = false;
                    editor.ws.connected_url = connect.url.clone();
                    editor.ws.connected_request_url = editor.request.url.clone();
                    editor.ws.pending_send = send_after;
                    editor.ws.prompt_vars = prompt_vars;
                    editor.ws.push(
                        WsDirection::Info,
                        "INFO",
                        trf("connecting to {url}", &[("url", &connect.url)]),
                    );
                }
                self.set_status(
                    trf("Connecting to {url}", &[("url", &connect.url)]),
                    false,
                );
            }
            Err(error) => {
                if let Some(editor) = self.editors.get_mut(index) {
                    editor.ws.push(WsDirection::Error, "ERROR", format!("{error:#}"));
                }
                self.set_status(format!("{error:#}"), true);
            }
        }
    }

    pub(crate) fn ws_disconnect(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        let mut closing = None;
        if let Some(editor) = self.editors.get_mut(index) {
            if let Some(session) = &editor.ws.session {
                session.close();
                closing = Some(editor.ws.connected_url.clone());
                editor
                    .ws
                    .push(WsDirection::Info, "INFO", tr("disconnecting").to_string());
            }
        }
        if let Some(url) = closing {
            self.set_status(trf("Disconnecting {url}", &[("url", &url)]), false);
        }
    }

    /// The main Send for a WebSocket request: send the selected saved
    /// message, opening the connection first when needed.
    pub(crate) fn ws_send_selected(&mut self, waker: Waker) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        if editor.request.ws_messages.is_empty() {
            self.set_status(tr("Add a message before sending"), true);
            return;
        }
        let message = selected_message_index(&editor.request);
        if editor.ws.connected {
            self.ws_send_message(index, message, None);
            return;
        }
        if editor.ws.session.is_some() {
            // Connecting: the message goes out as soon as the socket opens.
            if let Some(editor) = self.editors.get_mut(index) {
                editor.ws.pending_send = Some(message);
            }
            return;
        }
        self.start_ws_connect(Vec::new(), waker, Some(message));
    }

    /// Sends one saved message, interpolating its variables first, and opens
    /// the connection when the request has none yet.
    pub(crate) fn ws_send_saved(&mut self, message: usize, waker: Waker) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        if message >= editor.request.ws_messages.len() {
            return;
        }
        if editor.ws.connected {
            self.ws_send_message(index, message, None);
            return;
        }
        if editor.ws.session.is_some() {
            if let Some(editor) = self.editors.get_mut(index) {
                editor.ws.pending_send = Some(message);
            }
            return;
        }
        self.start_ws_connect(Vec::new(), waker, Some(message));
    }

    /// Interpolates and sends one message over an open session. `prompts`
    /// carries the answers of a prompt dialog that opened just before; the
    /// connection's own answers are used otherwise.
    fn ws_send_message(
        &mut self,
        index: usize,
        message: usize,
        prompts: Option<Vec<(String, String)>>,
    ) {
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        let Some(content) = editor
            .request
            .ws_messages
            .get(message)
            .map(|saved| saved.content.clone())
        else {
            return;
        };
        let path = editor.path.clone();
        let request = editor.request.clone();
        let environment = self.environment.clone();
        let prompt_vars = prompts.unwrap_or_else(|| editor.ws.prompt_vars.clone());
        let options = RunOptions {
            environment: environment.clone(),
            runtime_vars: self.runtime_vars.clone(),
            prompt_vars,
            verify_tls: self.settings.verify_tls,
            ..RunOptions::default()
        };
        let text = apicat_core::runner::interpolate_websocket_message(
            &collection,
            &path,
            &request,
            environment.as_deref(),
            &[],
            &options,
            &content,
        );
        if let Some(editor) = self.editors.get_mut(index) {
            send_over(&mut editor.ws, text);
        }
    }

    /// Drains the session events of every open request, including the ones
    /// whose tabs are in the background.
    pub(crate) fn poll_ws(&mut self) {
        let active_path = self.active_editor().map(|editor| editor.path.clone());
        let mut statuses: Vec<(String, bool)> = Vec::new();
        for editor in &mut self.editors {
            // Editing the URL ends the connection: the next Send opens one
            // against the new address, as the official URL bar does.
            if editor.ws.session.is_some()
                && !editor.ws.connected_request_url.is_empty()
                && editor.request.url != editor.ws.connected_request_url
            {
                if let Some(session) = &editor.ws.session {
                    session.close();
                }
                editor.ws.connected_request_url.clear();
                editor.ws.connecting = false;
                editor
                    .ws
                    .push(WsDirection::Info, "INFO", tr("URL changed; closing").to_string());
            }
            // The receiver is taken out so applying an event can mutably
            // borrow the same state; it goes back unless the thread ended.
            let Some(receiver) = editor.ws.rx.take() else {
                continue;
            };
            let mut ended = false;
            // A bounded drain keeps a flood of messages from stalling a
            // frame; the rest arrive on the next one.
            for _ in 0..256 {
                match receiver.try_recv() {
                    Ok(event) => editor.ws.apply(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended = true;
                        break;
                    }
                }
            }
            if !ended {
                editor.ws.rx = Some(receiver);
            }
            // The session's thread ends when the socket closes; from then on
            // there is nothing left to disconnect.
            if editor
                .ws
                .session
                .as_ref()
                .is_some_and(|session| !session.is_open())
            {
                editor.ws.session = None;
                editor.ws.rx = None;
                editor.ws.connecting = false;
                editor.ws.connected = false;
            }
            // The status bar follows the active tab's connection only; a
            // background request must not overwrite what the user is doing.
            if active_path.as_ref() == Some(&editor.path) {
                if let Some(status) = editor.ws.status.take() {
                    statuses.push(status);
                }
            }
        }
        for (message, error) in statuses {
            self.set_status(message, error);
        }
        // Messages queued while the handshake ran go out now that it did.
        let pending: Vec<(usize, usize)> = self
            .editors
            .iter_mut()
            .enumerate()
            .filter_map(|(index, editor)| {
                if editor.ws.connected {
                    editor.ws.pending_send.take().map(|message| (index, message))
                } else {
                    None
                }
            })
            .collect();
        for (index, message) in pending {
            self.ws_send_message(index, message, None);
        }
    }

    /// Sends the selected message with the answers of a prompt dialog: the
    /// connection opens with them or, when already open, the message goes
    /// out at once.
    pub(crate) fn ws_send_after_prompts(
        &mut self,
        prompts: Vec<(String, String)>,
        waker: Waker,
    ) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        if editor.request.ws_messages.is_empty() {
            self.set_status(tr("Add a message before sending"), true);
            return;
        }
        let message = selected_message_index(&editor.request);
        if editor.ws.connected {
            self.ws_send_message(index, message, Some(prompts));
            return;
        }
        self.start_ws_connect(prompts, waker, Some(message));
    }

    pub(crate) fn ws_add_message(&mut self) {
        let Some(editor) = self.active_editor_mut() else {
            return;
        };
        let index = editor.request.ws_messages.len();
        editor
            .request
            .ws_messages
            .push(WsMessage::new(format!("message {}", index + 1), ""));
        set_selected(&mut editor.request.ws_messages, index);
        editor.ws.message_index = index;
    }

    pub(crate) fn ws_delete_message(&mut self, index: usize) {
        let Some(editor) = self.active_editor_mut() else {
            return;
        };
        if index >= editor.request.ws_messages.len() {
            return;
        }
        editor.request.ws_messages.remove(index);
        let last = editor.request.ws_messages.len().saturating_sub(1);
        editor.ws.message_index = editor.ws.message_index.min(last);
    }
}

/// The Message tab of a WebSocket request: the saved message list, the
/// selected message's fields and its Send button.
pub(crate) fn ws_messages_tab(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    code_rows: u32,
    find_want: bool,
) -> EditorAction {
    let mut action = EditorAction::None;
    let t = ui.theme();
    if editor.request.ws_messages.is_empty() {
        ui.column().gap(8).children(|ui| {
            ui.text(tr("No messages yet")).muted();
            if ui.button(tr("Add message")).small().clicked() {
                action = EditorAction::WsAddMessage;
            }
        });
        return action;
    }

    let last = editor.request.ws_messages.len() - 1;
    if editor.ws.message_index > last {
        editor.ws.message_index = last;
    }
    let chips: Vec<(usize, String)> = editor
        .request
        .ws_messages
        .iter()
        .enumerate()
        .map(|(index, message)| (index, message.label(index)))
        .collect();
    ui.row().w_fill().gap(6).items_center().children(|ui| {
        ui.column().w_fill().children(|ui| {
            let mut current = editor.ws.message_index;
            ui.tabs(&mut current, &chips).line();
            if current != editor.ws.message_index {
                editor.ws.message_index = current;
                // Picking a message also makes it the main Send's message,
                // as the official pane's selection does.
                set_selected(&mut editor.request.ws_messages, current);
            }
        });
        if ui
            .button("")
            .icon(IconName::Plus)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Add message"))
            .clicked()
        {
            action = EditorAction::WsAddMessage;
        }
        if ui
            .button("")
            .icon(IconName::Trash)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Delete message"))
            .clicked()
        {
            action = EditorAction::WsDeleteMessage(editor.ws.message_index);
        }
        let formattable = editor.request.ws_messages.iter().any(|message| {
            matches!(
                message.kind.to_ascii_lowercase().as_str(),
                "json" | "xml"
            )
        });
        if ui
            .button("")
            .icon(IconName::Braces)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Prettify"))
            .disabled(!formattable)
            .clicked()
        {
            prettify_messages(&mut editor.request.ws_messages);
        }
    });

    let index = editor.ws.message_index.min(last);
    let message = &mut editor.request.ws_messages[index];
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text(tr("Name")).text_sm().muted();
        ui.text_input(&mut message.name).w(220);
        ui.text(tr("Type")).text_sm().muted();
        let label = match message.kind.to_ascii_lowercase().as_str() {
            "json" => "json",
            "xml" => "xml",
            _ => "text",
        };
        let trigger = ui.button(label).small().ghost().response();
        ui.dropdown_menu(&trigger).children(|ui| {
            for kind in ["json", "xml", "text"] {
                let selected = label == kind;
                if ui
                    .menu_item(kind)
                    .when(selected, |item| item.icon(IconName::Check))
                    .clicked()
                {
                    message.kind = kind.to_string();
                }
            }
        });
        ui.spacer();
        if ui
            .button(tr("Send message"))
            .primary()
            .icon(IconName::Send)
            .clicked()
        {
            action = EditorAction::WsSend(index);
        }
        ui.text(if editor.ws.connected {
            tr("Connected")
        } else {
            tr("Not connected")
        })
        .text_sm()
        .text_color(if editor.ws.connected {
            t.success
        } else {
            t.muted_foreground
        });
    });

    let kind = match message.kind.to_ascii_lowercase().as_str() {
        "json" => highlight::HighlightKind::Json,
        "xml" => highlight::HighlightKind::Markup,
        _ => highlight::HighlightKind::Plain,
    };
    let error = if kind == highlight::HighlightKind::Json
        && !message.content.trim().is_empty()
    {
        apicat_core::body::validate(BodyKind::Json, &message.content).err()
    } else {
        None
    };
    code_editor(
        ui,
        &mut message.content,
        code_rows,
        kind,
        "ws_message",
        &mut editor.code_scroll,
        &mut editor.find,
        find_want,
    );
    if let Some(error) = error {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            ui.icon(IconName::Warning)
                .size(13)
                .text_color(t.danger);
            ui.text(format_args!("{error}")).text_sm().text_color(t.danger);
        });
    }
    action
}

/// Formats every JSON and XML saved message, as the official Prettify All
/// button does; messages that do not parse stay untouched.
fn prettify_messages(messages: &mut [WsMessage]) {
    for message in messages {
        match message.kind.to_ascii_lowercase().as_str() {
            "json" => {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&message.content) {
                    if let Ok(text) = serde_json::to_string_pretty(&value) {
                        message.content = text;
                    }
                }
            }
            "xml" => {
                if let Some(text) = apicat_core::body::format_xml(&message.content) {
                    message.content = text;
                }
            }
            _ => {}
        }
    }
}

/// The response pane of a WebSocket request: the message log, the handshake
/// headers and a composer for one-off messages.
pub(crate) fn ws_response_panel(ui: &mut Ui<'_>, editor: &mut Editor) -> ResponseAction {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .h_fill()
        .p(10)
        .gap(6)
        .bg(t.surface)
        .children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if editor.ws.connecting {
                    ui.text(tr("Connecting...")).text_sm().muted();
                } else if editor.ws.connected {
                    ui.text(tr("Connected")).text_sm().text_color(t.success);
                } else {
                    ui.text(tr("Disconnected")).text_sm().muted();
                }
                if editor.ws.handshake_ms > 0 {
                    ui.text(format_args!("{} ms", editor.ws.handshake_ms))
                        .text_sm()
                        .muted();
                }
                ui.spacer();
                if ui
                    .button("")
                    .icon(IconName::Trash)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Clear response"))
                    .disabled(editor.ws.log.is_empty() && editor.ws.handshake_headers.is_empty())
                    .clicked()
                {
                    editor.ws.reset_response();
                }
            });
            let tabs = [
                (0usize, tr("Messages")),
                (1, tr("Headers")),
            ];
            ui.tabs(&mut editor.ws.response_tab, &tabs).line();
            match editor.ws.response_tab {
                1 => ws_headers_tab(ui, &editor.ws.handshake_headers, editor.ws.handshake_status),
                _ => {
                    // The log follows the newest message until the reader
                    // scrolls away.
                    ui.scroll()
                        .w_fill()
                        .h_fill()
                        .stick_to_end()
                        .children(|ui| {
                            if editor.ws.log.is_empty() {
                                ui.text(tr("No messages yet")).muted();
                            }
                            for entry in &editor.ws.log {
                                ws_entry(ui, entry);
                            }
                        });
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        let input = ui
                            .text_input(&mut editor.ws.draft)
                            .placeholder(tr("Type a message"))
                            .w_fill();
                        let submitted = input.submitted();
                        let clicked = ui
                            .button(tr("Send"))
                            .primary()
                            .icon(IconName::Send)
                            .disabled(!editor.ws.connected)
                            .clicked();
                        if (clicked || submitted) && !editor.ws.draft.trim().is_empty() {
                            let text = std::mem::take(&mut editor.ws.draft);
                            send_over(&mut editor.ws, text);
                        }
                    });
                }
            }
        });
    ResponseAction::None
}

/// The handshake's response headers, as the official WS Heads tab lists them.
fn ws_headers_tab(ui: &mut Ui<'_>, headers: &[(String, String)], status: u16) {
    let t = ui.theme();
    if headers.is_empty() && status == 0 {
        ui.text(tr("No handshake response headers yet")).muted();
        return;
    }
    ui.scroll().w_fill().h_fill().children(|ui| {
        if status != 0 {
            ui.row().w_fill().gap(8).py(3).children(|ui| {
                ui.text(":status")
                    .mono()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .w(220.0);
                ui.text(format_args!("{status}"))
                    .mono()
                    .text_sm()
                    .text_color(t.foreground);
            });
        }
        for (name, value) in headers {
            ui.row().w_fill().gap(8).py(3).children(|ui| {
                ui.text(name.clone())
                    .mono()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .w(220.0);
                ui.text(value.clone())
                    .mono()
                    .text_sm()
                    .text_color(t.foreground);
            });
        }
    });
}

/// One line of the message log: time, direction arrow, frame kind, length and
/// the payload.
fn ws_entry(ui: &mut Ui<'_>, entry: &WsEntry) {
    let t = ui.theme();
    let (icon, color) = match entry.direction {
        WsDirection::Sent => (IconName::ArrowUp, t.accent),
        WsDirection::Received => (IconName::ArrowDown, t.success),
        WsDirection::Info => (IconName::Info, t.muted_foreground),
        WsDirection::Error => (IconName::Error, t.danger),
    };
    ui.column().w_fill().gap(2).py(3).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.icon(icon).size(12).text_color(color);
            ui.text(entry.at.as_str()).text_sm().mono().muted();
            ui.text(entry.kind)
                .text_sm()
                .mono()
                .text_color(color);
            ui.text(format_args!("{} B", entry.len))
                .text_sm()
                .muted();
        });
        ui.text(entry.text.as_str())
            .mono()
            .text_sm()
            .text_color(t.foreground);
    });
}
