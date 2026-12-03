//! Newline-delimited reading with a size cap, shared by stdin and the socket.

use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineRead {
    /// A line is in the buffer, without its newline. A last line without a
    /// newline at end of input also counts.
    Line,
    /// The line was longer than the cap. It was read to its end and dropped.
    TooLong,
    /// End of input.
    Eof,
}

/// Reads one line into `buf` (cleared first), keeping at most `max` bytes.
pub fn read_line_capped<R: BufRead + ?Sized>(
    r: &mut R,
    max: usize,
    buf: &mut Vec<u8>,
) -> io::Result<LineRead> {
    buf.clear();
    let mut too_long = false;
    let mut got_any = false;
    loop {
        let available = match r.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(if too_long {
                LineRead::TooLong
            } else if got_any {
                LineRead::Line
            } else {
                LineRead::Eof
            });
        }
        got_any = true;
        let newline = available.iter().position(|&b| b == b'\n');
        let chunk = &available[..newline.unwrap_or(available.len())];
        if !too_long {
            if buf.len() + chunk.len() > max {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(chunk);
            }
        }
        let used = newline.map_or(available.len(), |i| i + 1);
        r.consume(used);
        if newline.is_some() {
            return Ok(if too_long {
                LineRead::TooLong
            } else {
                LineRead::Line
            });
        }
    }
}

/// Drops a trailing carriage return and surrounding spaces and tabs.
pub fn trim(line: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\r');
    let start = line.iter().position(|b| !is_space(b)).unwrap_or(line.len());
    let end = line
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |i| i + 1);
    &line[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    #[test]
    fn reads_lines_caps_long_ones_and_keeps_going() {
        let data = b"{\"a\":1}\r\nxxxxxxxxxxxxxxxxxxxx\nlast".to_vec();
        let mut r = BufReader::with_capacity(4, Cursor::new(data));
        let mut buf = Vec::new();
        assert_eq!(
            read_line_capped(&mut r, 10, &mut buf).unwrap(),
            LineRead::Line
        );
        assert_eq!(trim(&buf), b"{\"a\":1}");
        assert_eq!(
            read_line_capped(&mut r, 10, &mut buf).unwrap(),
            LineRead::TooLong
        );
        assert!(buf.is_empty());
        assert_eq!(
            read_line_capped(&mut r, 10, &mut buf).unwrap(),
            LineRead::Line
        );
        assert_eq!(buf, b"last");
        assert_eq!(
            read_line_capped(&mut r, 10, &mut buf).unwrap(),
            LineRead::Eof
        );
        assert_eq!(trim(b"  \t \r"), b"");
    }
}
