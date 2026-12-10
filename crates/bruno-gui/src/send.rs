//! Sending requests and polling results from the worker thread.

use super::*;
use crate::response::decode_response_image;

impl BrunoApp {
    pub(crate) fn send_current(&mut self, waker: Waker) {
        if self.sending {
            self.set_status("A request is already running", true);
            return;
        }
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let path = editor.path.clone();
        let request = editor.request.clone();
        let environment = self.environment.clone();
        let collection_root = collection.root.clone();
        let collection_name = collection.name().to_string();
        let (sender, receiver) = mpsc::channel();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel_flag));
        self.sending = true;
        self.sending_path = Some(path.clone());
        self.rx = Some(receiver);
        if let Some(editor) = self.editors.get_mut(index) {
            editor.response = None;
            editor.events.clear();
            editor.response_image = None;
        }
        self.set_status("Sending request...", false);
        std::thread::spawn(move || {
            let event_sender = sender.clone();
            let event_path = path.clone();
            let options = RunOptions {
                environment: environment.clone(),
                cancel: Some(cancel_flag),
                on_event: Some(Arc::new(move |event| {
                    let _ = event_sender.send(SendMessage::Event {
                        path: event_path.clone(),
                        event,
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
            let mut schema = None;
            let mut schema_error = None;
            if run.success && request.body_kind == BodyKind::Graphql {
                let http_options =
                    bruno_core::runner::http_options_for(&collection, &request, &options);
                match bruno_core::graphql::introspect(&run.url, &run.sent_headers, &http_options) {
                    Ok(parsed) => schema = Some(parsed),
                    Err(error) => schema_error = Some(error.to_string()),
                }
            }
            let _ = sender.send(SendMessage::Done {
                path,
                collection_root,
                collection_name,
                environment,
                schema,
                schema_error,
                run: Box::new(run),
            });
            waker.wake();
        });
    }

    /// Cancels the running request: asks the kernel to abort itself, unlocks
    /// the UI right away and discards any results that still arrive.
    pub(crate) fn cancel_send(&mut self) {
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.rx = None;
        self.sending = false;
        self.sending_path = None;
        self.set_status("Request cancelled", true);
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
                    count = editor.events.len();
                }
                if count > 0 {
                    self.set_status(format!("Streaming... {count} events"), false);
                }
            }
            Ok(SendMessage::Done {
                path,
                collection_root,
                collection_name,
                environment,
                schema,
                schema_error,
                run,
            }) => {
                self.rx = None;
                self.sending = false;
                self.sending_path = None;
                self.cancel_flag = None;
                if let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path) {
                    editor.response = Some((*run).clone());
                    editor.gql_schema = schema;
                    editor.gql_schema_error = schema_error;
                    editor.response_image = decode_response_image(&run.response);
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
                    let image = editor.response_image.is_some();
                    editor.response_format = if image {
                        ResponseFormat::Base64
                    } else {
                        ResponseFormat::for_content_type(&content_type)
                    };
                    editor.response_preview = image;
                    editor.response_expanded.clear();
                }
                let mut entry = HistoryEntry::new(
                    &collection_name,
                    collection_root,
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
                entry.environment = environment;
                self.history.push(entry);
                let _ = self.history.save();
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
                            .unwrap_or_else(|| "Request failed".to_string()),
                        true,
                    );
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.sending = false;
                self.sending_path = None;
                self.set_status("Request worker stopped", true);
            }
        }
    }

}

