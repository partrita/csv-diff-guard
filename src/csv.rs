//! CSV helpers for csv-diff-guard: Python-compatible `splitlines`, a non-strict
//! CSV reader for `text.splitlines()` input, and a delimiter sniffer modelled on
//! `csv.Sniffer` for the `,;\t|` candidates.

use std::io::{self, BufRead, Cursor};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvError {
    Utf8 {
        position: usize,
        byte: u8,
        reason: &'static str,
    },
}

impl std::fmt::Display for CsvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CsvError::Utf8 {
                position,
                byte,
                reason,
            } => write!(
                f,
                "'utf-8' codec can't decode byte 0x{:02x} in position {}: {}",
                byte, position, reason
            ),
        }
    }
}

impl std::error::Error for CsvError {}

/// Python `str.splitlines()` — splits on \n, \r, \r\n, \v, \f, \x1c-\x1e, \x85, \u2028, \u2029.
pub fn splitlines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let mut term_len = 0usize;
        match b {
            b'\n' | 0x0b | 0x0c | 0x1c | 0x1d | 0x1e => term_len = 1,
            b'\r' => {
                term_len = if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    2
                } else {
                    1
                }
            }
            0xc2 if i + 1 < bytes.len() && bytes[i + 1] == 0x85 => term_len = 2,
            0xe2 if i + 2 < bytes.len()
                && bytes[i + 1] == 0x80
                && (bytes[i + 2] == 0xa8 || bytes[i + 2] == 0xa9) =>
            {
                term_len = 3
            }
            _ => {}
        }
        if term_len > 0 {
            lines.push(&text[start..i]);
            i += term_len;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

struct ByteSource<R: BufRead> {
    reader: R,
    peeked: Option<u8>,
    eof: bool,
    taken: usize,
}

impl<R: BufRead> ByteSource<R> {
    fn new(reader: R) -> Self {
        ByteSource {
            reader,
            peeked: None,
            eof: false,
            taken: 0,
        }
    }

    fn refill(&mut self) {
        if self.peeked.is_some() || self.eof {
            return;
        }
        loop {
            match self.reader.fill_buf() {
                Ok(buf) => {
                    if buf.is_empty() {
                        self.eof = true;
                        return;
                    }
                    self.peeked = Some(buf[0]);
                    self.reader.consume(1);
                    return;
                }
                Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.eof = true;
                    return;
                }
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.refill();
        self.peeked
    }

    fn take(&mut self) -> Option<u8> {
        self.refill();
        let byte = self.peeked.take();
        if byte.is_some() {
            self.taken += 1;
        }
        byte
    }
}

/// Non-strict CSV reader over a byte stream (Python `csv.reader` defaults).
pub struct CsvReader<R: BufRead> {
    src: ByteSource<R>,
    delimiter: u8,
}

impl<R: BufRead> CsvReader<R> {
    pub fn new(reader: R, delimiter: u8) -> Self {
        CsvReader {
            src: ByteSource::new(reader),
            delimiter,
        }
    }

    fn finish_field(bytes: Vec<u8>, start: usize) -> Result<String, CsvError> {
        match String::from_utf8(bytes) {
            Ok(text) => Ok(text),
            Err(err) => {
                let utf8 = err.utf8_error();
                let bad_index = utf8.valid_up_to();
                let bad = *err.as_bytes().get(bad_index).unwrap_or(&0);
                let reason = if utf8.error_len().is_none() {
                    "unexpected end of data"
                } else if bad < 0x80 || (0xc2..=0xf4).contains(&bad) {
                    "invalid continuation byte"
                } else {
                    "invalid start byte"
                };
                Err(CsvError::Utf8 {
                    position: start + bad_index,
                    byte: bad,
                    reason,
                })
            }
        }
    }

    pub fn next_record(&mut self) -> Result<Option<Vec<String>>, CsvError> {
        let Some(first) = self.src.peek() else {
            return Ok(None);
        };
        let mut fields: Vec<String> = Vec::new();
        if first == b'\n' || first == b'\r' {
            if let Some(b) = self.src.take() {
                if b == b'\r' && self.src.peek() == Some(b'\n') {
                    self.src.take();
                }
            }
            return Ok(Some(fields));
        }
        loop {
            let start = self.src.taken;
            let mut bytes: Vec<u8> = Vec::new();
            let mut end_record = false;
            if self.src.peek() == Some(b'"') {
                self.src.take();
                loop {
                    match self.src.take() {
                        None => break,
                        Some(b'"') => {
                            if self.src.peek() == Some(b'"') {
                                self.src.take();
                                bytes.push(b'"');
                            } else {
                                break;
                            }
                        }
                        Some(c) => bytes.push(c),
                    }
                }
                loop {
                    match self.src.peek() {
                        None => {
                            end_record = true;
                            break;
                        }
                        Some(c) if c == self.delimiter => {
                            self.src.take();
                            break;
                        }
                        Some(b'\n') | Some(b'\r') => {
                            if let Some(b) = self.src.take() {
                                if b == b'\r' && self.src.peek() == Some(b'\n') {
                                    self.src.take();
                                }
                            }
                            end_record = true;
                            break;
                        }
                        Some(_) => {
                            bytes.push(self.src.take().unwrap());
                        }
                    }
                }
            } else {
                loop {
                    match self.src.peek() {
                        None => {
                            end_record = true;
                            break;
                        }
                        Some(c) if c == self.delimiter => {
                            self.src.take();
                            break;
                        }
                        Some(b'\n') | Some(b'\r') => {
                            if let Some(b) = self.src.take() {
                                if b == b'\r' && self.src.peek() == Some(b'\n') {
                                    self.src.take();
                                }
                            }
                            end_record = true;
                            break;
                        }
                        Some(_) => {
                            bytes.push(self.src.take().unwrap());
                        }
                    }
                }
            }
            fields.push(Self::finish_field(bytes, start)?);
            if end_record {
                break;
            }
        }
        Ok(Some(fields))
    }
}

/// Parse a whole text the way `csv.reader(text.splitlines(), delimiter=...)` does.
/// Line endings are normalised to `\n` between split lines (including inside quoted fields).
pub fn parse_csv_text(text: &str, delimiter: u8) -> Result<Vec<Vec<String>>, CsvError> {
    let lines = splitlines(text);
    let mut joined = String::with_capacity(text.len() + lines.len());
    for line in &lines {
        joined.push_str(line);
        joined.push('\n');
    }
    let mut reader = CsvReader::new(Cursor::new(joined.into_bytes()), delimiter);
    let mut out = Vec::new();
    while let Some(record) = reader.next_record()? {
        out.push(record);
    }
    Ok(out)
}

/// Delimiter sniffer over `,`, `\t`, `;` and `|` (modelled on `csv.Sniffer`).
///
/// Each candidate is parsed with quote awareness; a candidate qualifies when at
/// least ~95 % of its records agree on one field count (> 1). Among qualifying
/// candidates the most consistent wins, ties broken by Python's preference order
/// (`,`, `\t`, `;`, `|`). Falls back to `,` when nothing qualifies.
pub fn sniff_delimiter(text: &str) -> u8 {
    let sample: String = text.chars().take(16384).collect();
    let normalized = sample.replace("\r\n", "\n").replace('\r', "\n");
    let mut best: Option<(f64, u8)> = None;
    for delimiter in *b",\t;|" {
        let Ok(records) = parse_csv_text(&normalized, delimiter) else {
            continue;
        };
        let counts: Vec<usize> = records
            .into_iter()
            .filter(|r| !r.is_empty() && !(r.len() == 1 && r[0].is_empty()))
            .map(|r| r.len())
            .collect();
        if counts.is_empty() {
            continue;
        }
        let total = counts.len() as f64;
        let mut mode_value = 0usize;
        let mut mode_count = 0usize;
        for &value in &counts {
            let freq = counts.iter().filter(|&&x| x == value).count();
            if freq > mode_count || (freq == mode_count && value > mode_value) {
                mode_count = freq;
                mode_value = value;
            }
        }
        if mode_value <= 1 {
            continue;
        }
        let adjusted = (2.0 * mode_count as f64 - total) / total;
        if adjusted >= 0.9 {
            let better = match best {
                None => true,
                Some((score, _)) => adjusted > score,
            };
            if better {
                best = Some((adjusted, delimiter));
            }
        }
    }
    best.map(|(_, d)| d).unwrap_or(b',')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_cases() {
        assert_eq!(splitlines("a,b\n"), vec!["a,b"]);
        assert_eq!(splitlines("a\n\n"), vec!["a", ""]);
        assert_eq!(splitlines(""), Vec::<&str>::new());
        assert_eq!(splitlines("a\r\nb\rc"), vec!["a", "b", "c"]);
        assert_eq!(splitlines("a\nb"), vec!["a", "b"]);
    }

    #[test]
    fn parse_csv_text_matches_python_reader_on_splitlines() {
        assert_eq!(
            parse_csv_text("id,value\nA,1\nB,2\n", b',').unwrap(),
            vec![
                vec!["id".to_string(), "value".to_string()],
                vec!["A".to_string(), "1".to_string()],
                vec!["B".to_string(), "2".to_string()],
            ]
        );
        // CRLF line endings are normalised to \n, even inside a quoted field.
        assert_eq!(
            parse_csv_text("a,b\r\n1,\"x\r\ny\"\r\n", b',').unwrap(),
            vec![
                vec!["a".to_string(), "b".to_string()],
                vec!["1".to_string(), "x\ny".to_string()],
            ]
        );
        assert_eq!(
            parse_csv_text("id,value\n\nA,1,extra\n   \nB,2\n", b',')
                .unwrap()
                .len(),
            5
        );
        assert_eq!(
            parse_csv_text("\u{feff}id,text\n A ,\"hello, world\"\n", b',').unwrap()[1],
            vec![" A ".to_string(), "hello, world".to_string()]
        );
    }

    #[test]
    fn sniffer_cases() {
        assert_eq!(sniff_delimiter("id,value\nA,1\n"), b',');
        assert_eq!(sniff_delimiter("id;value\nA;1\n"), b';');
        assert_eq!(sniff_delimiter("id|value\nA|1\n"), b'|');
        assert_eq!(sniff_delimiter("id\tvalue\nA\t1\n"), b'\t');
        assert_eq!(sniff_delimiter("id\nA\n"), b',');
        assert_eq!(sniff_delimiter("id,value\nA,1,2\n"), b',');
        assert_eq!(sniff_delimiter("a,b\n'x;y',2\n"), b',');
        assert_eq!(sniff_delimiter("id,\"a;b\"\n1,\"x;y\"\n"), b',');
        assert_eq!(sniff_delimiter("h1;h2\n1;2\n3;4\n"), b';');
        assert_eq!(sniff_delimiter("{\"id\": 1}\n{\"id\": 2}\n"), b',');
        assert_eq!(sniff_delimiter("a;b;c\n1;2;3\n"), b';');
    }
}
