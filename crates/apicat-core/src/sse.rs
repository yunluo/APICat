//! Server-sent events: an incremental parser for the `text/event-stream` format.
//!
//! The parser follows the WHATWG event stream rules: fields are separated by
//! newlines, a blank line dispatches the buffered event and comments (lines
//! starting with a colon) are ignored but kept for display.

use std::sync::Arc;

/// One dispatched server-sent event.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SseEvent {
    /// The event name, `message` when the stream did not set one.
    pub event: String,
    /// The accumulated `data` payload.
    pub data: String,
    /// The last `id` field seen on the stream.
    pub id: Option<String>,
    /// The reconnection delay advertised with `retry`.
    pub retry: Option<u64>,
    /// The comment that preceded this event, if any.
    pub comment: Option<String>,
}

impl SseEvent {
    /// True when the event only carries a comment.
    pub fn is_comment(&self) -> bool {
        self.data.is_empty() && self.comment.is_some()
    }
}

/// Receives events while a stream is consumed.
pub type EventSink = Arc<dyn Fn(SseEvent) + Send + Sync>;

/// Incremental parser for the event stream format.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data: String,
    event: String,
    id: Option<String>,
    retry: Option<u64>,
    comment: Option<String>,
    has_data: bool,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds a chunk of bytes and returns the events it completed.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        // Scan from the start of the new chunk only and drop the consumed
        // prefix once, instead of scanning from zero and draining per line.
        let mut data = std::mem::take(&mut self.buffer);
        data.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut start = 0usize;
        while let Some(offset) = data[start..].iter().position(|byte| *byte == b'\n') {
            let end = start + offset;
            let mut line = &data[start..end];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            if let Some(event) = self.process_line(&String::from_utf8_lossy(line)) {
                events.push(event);
            }
            start = end + 1;
        }
        if start < data.len() {
            self.buffer = data.split_off(start);
        }
        events
    }

    /// Flushes the parser at the end of a stream.
    pub fn flush(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if !self.buffer.is_empty() {
            let line: Vec<u8> = std::mem::take(&mut self.buffer);
            let mut line = &line[..];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            if let Some(event) = self.process_line(&String::from_utf8_lossy(line)) {
                events.push(event);
            }
        }
        if let Some(event) = self.dispatch() {
            events.push(event);
        }
        events
    }

    fn process_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.dispatch();
        }
        if let Some(comment) = line.strip_prefix(':') {
            self.comment = Some(comment.trim_start().to_string());
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value),
            None => (line, ""),
        };
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => {
                self.event = value.to_string();
            }
            "data" => {
                self.data.push_str(value);
                self.data.push('\n');
                self.has_data = true;
            }
            "id" => {
                if !value.contains('\0') {
                    self.id = Some(value.to_string());
                }
            }
            "retry" => {
                if let Ok(retry) = value.trim().parse::<u64>() {
                    self.retry = Some(retry);
                }
            }
            _ => {}
        }
        None
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        if !self.has_data {
            self.event.clear();
            self.comment = None;
            return None;
        }
        let data = self.data.trim_end_matches('\n').to_string();
        let event = if self.event.is_empty() {
            "message".to_string()
        } else {
            std::mem::take(&mut self.event)
        };
        let comment = self.comment.take();
        let id = self.id.clone();
        let retry = self.retry;
        self.data.clear();
        self.has_data = false;
        Some(SseEvent {
            event,
            data,
            id,
            retry,
            comment,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_simple_event() {
        let mut parser = SseParser::new();
        let events = parser.push(b"data: hello\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "message");
        assert_eq!(events[0].data, "hello");
    }

    #[test]
    fn keeps_fields_across_chunk_boundaries() {
        let mut parser = SseParser::new();
        assert!(parser.push(b"event: tick\ndata: 1").is_empty());
        let events = parser.push(b"\ndata: 2\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "tick");
        assert_eq!(events[0].data, "1\n2");
        assert!(parser.flush().is_empty());
    }

    #[test]
    fn reads_ids_retries_and_comments() {
        let mut parser = SseParser::new();
        let events = parser.push(b": keep-alive\nid: 42\nretry: 5000\ndata: ping\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id.as_deref(), Some("42"));
        assert_eq!(events[0].retry, Some(5000));
        assert_eq!(events[0].comment.as_deref(), Some("keep-alive"));
    }

    #[test]
    fn ignores_blocks_without_data() {
        let mut parser = SseParser::new();
        assert!(parser.push(b"event: ping\n\n").is_empty());
        assert!(parser.flush().is_empty());
    }
}
