//! A small Server-Sent Events reader: feed it bytes as they arrive and it
//! returns each complete event. Lines may end in `\n` or `\r\n`, a chunk may
//! split a line (or a UTF-8 character) anywhere, and comment lines are skipped.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
}

#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
    event: String,
    data: Vec<String>,
}

impl SseParser {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(offset) = self.buf[start..].iter().position(|b| *b == b'\n') {
            let end = start + offset;
            let mut line = &self.buf[start..end];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            let line = String::from_utf8_lossy(line).into_owned();
            start = end + 1;
            if line.is_empty() {
                if !self.data.is_empty() || !self.event.is_empty() {
                    out.push(SseEvent { event: std::mem::take(&mut self.event), data: self.data.join("\n") });
                    self.data.clear();
                }
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.find(':') {
                Some(i) => (&line[..i], line[i + 1..].strip_prefix(' ').unwrap_or(&line[i + 1..])),
                None => (line.as_str(), ""),
            };
            match field {
                "event" => self.event = value.to_string(),
                "data" => self.data.push(value.to_string()),
                _ => {}
            }
        }
        self.buf.drain(..start);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events_split_anywhere() {
        let stream = "event: message_start\r\ndata: {\"a\":1}\r\n\r\n: keep-alive\n\nevent: ping\ndata: {}\n\ndata: line one\ndata: line two\n\n";
        let bytes = stream.as_bytes();
        // Every split point gives the same events.
        for cut in 0..bytes.len() {
            let mut parser = SseParser::default();
            let mut events = parser.push(&bytes[..cut]);
            events.extend(parser.push(&bytes[cut..]));
            assert_eq!(
                events,
                vec![
                    SseEvent { event: "message_start".into(), data: "{\"a\":1}".into() },
                    SseEvent { event: "ping".into(), data: "{}".into() },
                    SseEvent { event: String::new(), data: "line one\nline two".into() },
                ],
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn keeps_multibyte_text_whole() {
        let text = "data: caf\u{e9} \u{2713}\n\n".as_bytes();
        let mut parser = SseParser::default();
        let mut events = Vec::new();
        for b in text {
            events.extend(parser.push(std::slice::from_ref(b)));
        }
        assert_eq!(events[0].data, "caf\u{e9} \u{2713}");
    }
}
