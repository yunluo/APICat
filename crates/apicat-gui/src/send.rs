//! Sending requests and polling results from the worker thread.

use super::*;

/// How many streamed events one tab keeps; older ones are dropped, like the
/// WebSocket log's own cap, so a long stream cannot pile up without bound.
const MAX_EVENTS: usize = 500;

impl ApicatApp {
    pub(crate) fn send_current(&mut self, ui: &mut Ui<'_>) {
        // A WebSocket Send sends the selected saved message, opening the
        // connection first when needed, as the official URL bar does.
        let ws = self
            .active_editor()
            .map(|editor| editor.request.is_websocket())
            .unwrap_or(false);
        if ws {
            let has_messages = self
                .active_editor()
                .map(|editor| !editor.request.ws_messages.is_empty())
                .unwrap_or(false);
            if !has_messages {
                self.set_status(tr("Add a message before sending"), true);
                return;
            }
            let prompts = self
                .active_editor()
                .map(|editor| apicat_core::vars::prompt_variables_of_request(&editor.request))
                .unwrap_or_default();
            if prompts.is_empty() {
                let waker = ui.waker();
                self.ws_send_selected(waker);
                return;
            }
            self.prompt_names = prompts;
            self.prompt_values = vec![String::new(); self.prompt_names.len()];
            ui.open_dialog("input-required");
            return;
        }
        if self.sending {
            self.set_status(tr("A request is already running"), true);
            return;
        }
        let Some(editor) = self.active_editor() else {
            return;
        };
        // The request's {{?prompt}} variables ask for values before the send;
        // cancelling keeps the request unsent, as in the official app.
        let prompts = apicat_core::vars::prompt_variables_of_request(&editor.request);
        if prompts.is_empty() {
            let waker = ui.waker();
            self.start_send(Vec::new(), waker);
            return;
        }
        self.prompt_names = prompts;
        self.prompt_values = vec![String::new(); self.prompt_names.len()];
        ui.open_dialog("input-required");
    }

    pub(crate) fn start_send(&mut self, prompt_vars: Vec<(String, String)>, waker: Waker) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        if editor.request.is_websocket() {
            // The prompt dialog funnels both kinds of request through here.
            self.ws_send_after_prompts(prompt_vars, waker);
            return;
        }
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let path = editor.path.clone();
        let request = editor.request.clone();
        let environment = self.environment.clone();
        let runtime_vars = self.runtime_vars.clone();
        let collection_root = collection.root.clone();
        let collection_name = collection.name().to_string();
        let (sender, receiver) = mpsc::channel();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel_flag));
        self.sending = true;
        self.sending_path = Some(path.clone());
        self.rx = Some(receiver);
        if let Some(editor) = self.editors.get_mut(index) {
            // The previous response stays on screen while the request runs,
            // so the pane keeps its layout instead of jumping around.
            editor.events.clear();
            editor.events_total = 0;
            editor.clear_stream();
        }
        self.set_status(tr("Sending request..."), false);
        let verify_tls = self.settings.verify_tls;
        let timeout_ms = Some(self.settings.request_timeout_ms);
        let http_version = Some(self.settings.http_version.clone());
        let store_cookies = self.settings.store_cookies;
        let send_cookies = self.settings.send_cookies;
        std::thread::spawn(move || {
            let event_sender = sender.clone();
            let event_path = path.clone();
            let body_sender = sender.clone();
            let body_path = path.clone();
            let options = RunOptions {
                environment: environment.clone(),
                runtime_vars,
                prompt_vars,
                verify_tls,
                timeout_ms,
                http_version,
                store_cookies,
                send_cookies,
                cancel: Some(cancel_flag),
                on_event: Some(Arc::new(move |event| {
                    let _ = event_sender.send(SendMessage::Event {
                        path: event_path.clone(),
                        event,
                    });
                })),
                on_body: Some(Arc::new(move |text| {
                    let _ = body_sender.send(SendMessage::Chunk {
                        path: body_path.clone(),
                        text: text.to_string(),
                    });
                })),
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
            let _ = sender.send(SendMessage::Done {
                path,
                collection_root,
                collection_name,
                environment,
                run: Box::new(run),
            });
            waker.wake();
        });
    }

    pub(crate) fn poll_send(&mut self) {
        let Some(receiver) = &self.rx else {
            return;
        };
        let result = receiver.try_recv();
        match result {
            Ok(SendMessage::Event { path, event }) => {
                let mut count = 0;
                if let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path) {
                    editor.events.push(event);
                    // The counter keeps the true total for the status line;
                    // the log itself drops the oldest past the cap.
                    editor.events_total += 1;
                    if editor.events.len() > MAX_EVENTS {
                        let excess = editor.events.len() - MAX_EVENTS;
                        editor.events.drain(..excess);
                    }
                    count = editor.events_total;
                }
                if count > 0 {
                    // Progress that repeats per event must not toast, or the
                    // corner piles up with a toast per event.
                    self.set_status_quiet(
                        trf(
                            "Streaming... {count} events",
                            &[("count", &count.to_string())],
                        ),
                        false,
                    );
                }
            }
            Ok(SendMessage::Chunk { path, text }) => {
                if let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path) {
                    editor.push_stream_text(&text);
                    // The status line reports progress without a toast per
                    // chunk, matching the event stream's quiet counter.
                    self.set_status_quiet(tr("Receiving response..."), false);
                }
            }
            Ok(SendMessage::Done {
                path,
                collection_root,
                collection_name,
                environment,
                run,
            }) => {
                self.rx = None;
                self.sending = false;
                self.sending_path = None;
                self.cancel_flag = None;
                let mut run = *run;
                // A long stream is capped like the WebSocket log, so a tab
                // does not keep every event it ever saw.
                if run.events.len() > MAX_EVENTS {
                    let excess = run.events.len() - MAX_EVENTS;
                    run.events.drain(..excess);
                }
                // Share the finished run through an Arc instead of deep-copying
                // it: the response pane only reads it.
                let run = Arc::new(run);
                // A transient request has no stable identity inside the
                // collection, so its responses are not kept.
                let mut keeps_response = false;
                if let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path) {
                    keeps_response = !editor.transient;
                    editor.response = Some(Arc::clone(&run));
                    // Folds are kept by line number, which says nothing about
                    // the response that just replaced the old one.
                    editor.folded.clear();
                    // The finished response replaces its live preview.
                    editor.clear_stream();
                    // The sidebar shows the run's runtime variables until the
                    // next send; scripts may also have written the global
                    // environment store.
                    self.runtime_vars = run.runtime_vars.clone();
                    self.global_envs = apicat_core::globals::shared();
                    let content_type = run
                        .response
                        .as_ref()
                        .and_then(|response| {
                            response
                                .headers
                                .iter()
                                .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                                .map(|(_, value)| value.clone())
                        })
                        .unwrap_or_default();
                    editor.response_format = ResponseFormat::for_content_type(&content_type);
                }
                let mut entry = HistoryEntry::new(
                    &collection_name,
                    collection_root.clone(),
                    &run.name,
                    path.clone(),
                    &run.method,
                    &run.url,
                );
                entry.status = run.status;
                entry.status_text = run.status_text.clone();
                entry.duration_ms = run.duration_ms;
                entry.response_size = run.response_size;
                entry.success = run.success;
                entry.error = run.error.clone();
                let environment_name = environment.clone();
                entry.environment = environment;
                self.history.push(entry);
                let _ = self.history.save();
                // Keep this response for the request's History tab. The key
                // is the request file inside the collection, so the record
                // still matches after a restart.
                let mut history_error: Option<String> = None;
                if keeps_response {
                    let key = apicat_core::response_history::request_key(&collection_root, &path);
                    if let Some(record) = apicat_core::response_history::ResponseRecord::from_run(
                        &key,
                        environment_name.as_deref(),
                        &run,
                    ) {
                        self.response_history.append(record);
                        if let Err(error) = self.response_history.save(&collection_root) {
                            history_error = Some(trf(
                                "Could not save response history: {error}",
                                &[("error", &error.to_string())],
                            ));
                        }
                    }
                }
                if run.success {
                    self.set_status(
                        format!(
                            "{} {} in {} ms",
                            run.method, run.status_text, run.duration_ms
                        ),
                        false,
                    );
                } else {
                    self.set_status(
                        run.error
                            .clone()
                            .unwrap_or_else(|| tr("Request failed").to_string()),
                        true,
                    );
                }
                // A failed history write takes over the status: the response
                // itself is already on screen, so the write error is the only
                // thing the user cannot see.
                if let Some(message) = history_error {
                    self.set_status(message, true);
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.sending = false;
                self.sending_path = None;
                self.set_status(tr("Request worker stopped"), true);
            }
        }
    }
}
