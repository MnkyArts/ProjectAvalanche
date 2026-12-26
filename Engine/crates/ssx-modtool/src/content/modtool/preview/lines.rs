use std::io::{BufRead, ErrorKind};

use super::request::MAX_LINE_BYTES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Text(Vec<u8>),
    TooLong(u64),
}

pub struct Lines<R> {
    input: R,
}

impl<R: BufRead> Lines<R> {
    pub fn new(input: R) -> Self {
        Lines { input }
    }

    pub fn next_line(&mut self) -> Result<Option<Line>, String> {
        let mut line = Vec::new();
        let mut length: u64 = 0;
        loop {
            let chunk = match self.input.fill_buf() {
                Ok(c) => c,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.to_string()),
            };
            if chunk.is_empty() {
                return Ok((length > 0).then(|| finish(line, length)));
            }
            let (part, done) = match chunk.iter().position(|&b| b == b'\n') {
                Some(i) => (&chunk[..i], Some(i + 1)),
                None => (chunk, None),
            };
            length = length.saturating_add(part.len() as u64);
            if length <= MAX_LINE_BYTES as u64 + 1 {
                line.extend_from_slice(part);
            }
            let used = done.unwrap_or(chunk.len());
            self.input.consume(used);
            if done.is_some() {
                return Ok(Some(finish(line, length)));
            }
        }
    }
}

fn finish(mut line: Vec<u8>, length: u64) -> Line {
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    let kept = line.len() as u64;
    if length > MAX_LINE_BYTES as u64 + 1 || kept > MAX_LINE_BYTES as u64 {
        return Line::TooLong(length);
    }
    Line::Text(line)
}
