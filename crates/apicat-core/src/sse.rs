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
#[derive(Debug)]
pub struct SseParser {
    buffer: Vec<u8>,
    data: String,
    event: String,
    id: Option<String>,
    retry: Option<u64>,
    comment: Option<String>,
    has_data: bool,
    /// The first chunk still may start with a UTF-8 BOM, and a chunk ending
    /// in `\r` may be followed by the `\n` of a split CRLF.
    first_chunk: bool,
    skip_leading_lf: bool,
}

impl Default for SseParser {
    fn default() -> Self {
        Self {
            buffer: Vec::new(),
            data: String::new(),
            event: String::new(),
            id: None,
            retry: None,
            comment: None,
            has_data: false,
            first_chunk: true,
            skip_leading_lf: false,
        }
    }
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds a chunk of bytes and returns the events it completed. Line
    /// endings follow the official parser: `\r\n`, lone `\n` and lone `\r`,
    /// including a CRLF split across chunks, and a leading UTF-8 BOM is
    /// skipped.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        let mut data = std::mem::take(&mut self.buffer);
        data.extend_from_slice(bytes);
        if self.first_chunk {
            const BOM: &[u8] = b"\xEF\xBB\xBF";
            if data.starts_with(BOM) {
                data.drain(..BOM.len());
                self.first_chunk = false;
            } else if !data.is_empty() && !BOM.starts_with(&data) {
                self.first_chunk = false;
            }
        }
        if self.skip_leading_lf {
            self.skip_leading_lf = false;
            if data.first() == Some(&b'\n') {
                data.remove(0);
            }
        }
        let mut events = Vec::new();
        let mut start = 0usize;
        let mut index = 0usize;
        while index < data.len() {
            let line_end = match data[index] {
                b'\n' => {
                    let end = index;
                    index += 1;
                    Some((end, end + 1))
                }
                b'\r' => {
                    let end = index;
                    if index + 1 < data.len() {
                        let next = if data[index + 1] == b'\n' {
                            index + 2
                        } else {
                            index + 1
                        };
                        index = next;
                        Some((end, next))
                    } else {
                        // The LF of a split CRLF may start the next chunk.
                        self.skip_leading_lf = true;
                        index += 1;
                        Some((end, index))
                    }
                }
                _ => {
                    index += 1;
                    None
                }
            };
            let Some((end, next)) = line_end else {
                continue;
            };
            if let Some(event) = self.process_line(&String::from_utf8_lossy(&data[start..end])) {
                events.push(event);
            }
            start = next;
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
            if let Some(event) = self.process_line(&String::from_utf8_lossy(&line)) {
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

    #[test]
    fn handles_bom_cr_only_and_split_crlf_line_endings() {
        let mut parser = SseParser::new();
        // A UTF-8 BOM is skipped, and a lone CR ends a line.
        let events = parser.push(b"\xEF\xBB\xBFdata: one\r\rdata: two\r\r");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "one");
        assert_eq!(events[1].data, "two");
        // A CRLF split across chunks is one line ending, and the LF half of
        // that CRLF is not read as a blank line of its own.
        assert!(parser.push(b"data: three\r").is_empty());
        let events = parser.push(b"\ndata: four\r\n\r\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "three\nfour");
        assert!(parser.flush().is_empty());
    }
}
