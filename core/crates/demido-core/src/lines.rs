//! Reads lines from what arrives in pieces.
//!
//! A piece from the network may end anywhere: in the middle of a line, and in the middle of a letter of more than one
//! byte (à, ș, 中, an emoji). So the bytes are kept as they came and cut only where a line ends, which is never inside
//! a letter, and a line is made text only when it is whole. Turned into text piece by piece, both halves of such a
//! letter became signs that stand for nothing, and stayed so in the kept answer.
//!
//! One reader for the three places that read news line by line: the model runtime's answers, its news about its
//! models, and the answers of the providers.

/// The bytes that arrived and are not a whole line yet.
#[derive(Default)]
pub(crate) struct Lines {
    kept: Vec<u8>,
    /// Where the first line not given yet begins in `kept`.
    from: usize,
    /// Up to where `kept` was looked through for the end of a line, so that a long line is not looked through again
    /// with each piece of it.
    looked: usize,
}

impl Lines {
    /// Takes what arrived. The lines it completes are given by `next_line`.
    pub(crate) fn push(&mut self, piece: &[u8]) {
        if self.from > 0 {
            self.kept.drain(..self.from);
            self.looked = self.looked.saturating_sub(self.from);
            self.from = 0;
        }
        self.kept.extend_from_slice(piece);
    }

    /// The next whole line, without its end. `None` until more has arrived.
    pub(crate) fn next_line(&mut self) -> Option<String> {
        let from = self.looked.max(self.from);
        let Some(at) = self.kept[from..].iter().position(|b| *b == b'\n').map(|i| from + i) else {
            self.looked = self.kept.len();
            return None;
        };
        let line = text_of(&self.kept[self.from..at]);
        self.from = at + 1;
        self.looked = self.from;
        Some(line)
    }

    /// What is left when nothing more will arrive: a last line that was not ended. `None` when there is none.
    pub(crate) fn rest(&mut self) -> Option<String> {
        let left = text_of(&self.kept[self.from..]);
        *self = Self::default();
        (!left.trim().is_empty()).then_some(left)
    }
}

fn text_of(line: &[u8]) -> String {
    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
}

/// What a line of Server-Sent Events carries: the text after `data:`. `None` for any other line.
pub(crate) fn data_in(line: &str) -> Option<&str> {
    line.trim().strip_prefix("data:").map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "data: {\"text\": \"città, știință, 中文, 👩‍🚀\"}\r\n\r\n: a comment\ndata: [DONE]\nleft over ù";

    fn all(size: usize) -> Vec<String> {
        let (mut lines, mut out) = (Lines::default(), Vec::new());
        for piece in SAID.as_bytes().chunks(size) {
            lines.push(piece);
            while let Some(line) = lines.next_line() {
                out.push(line);
            }
        }
        out.extend(lines.rest());
        assert_eq!(lines.rest(), None, "it is given once");
        out
    }

    #[test]
    fn lines_are_the_same_however_they_were_cut_on_the_way() {
        let whole = vec!["data: {\"text\": \"città, știință, 中文, 👩‍🚀\"}", "", ": a comment", "data: [DONE]", "left over ù"];
        for size in 1..=SAID.len() {
            assert_eq!(all(size), whole, "in pieces of {size} bytes");
        }
        assert_eq!(whole.iter().filter_map(|l| data_in(l)).collect::<Vec<_>>(), ["{\"text\": \"città, știință, 中文, 👩‍🚀\"}", "[DONE]"]);
    }
}
