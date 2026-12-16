//! Bounded, hardware-independent queue of log lines waiting to reach the backend.
//!
//! Lines stay queued until the backend acknowledges their sequence number, so a
//! failed upload is simply retried with the next heartbeat. When the queue is
//! full the oldest line is dropped and counted. Phone numbers are masked on the
//! way in: caller IDs never leave the device in full.

use std::collections::VecDeque;

pub const CAPACITY: usize = 300;
pub const MAX_MESSAGE_CHARS: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Starts at 1 on every boot.
    pub seq: u64,
    pub uptime_ms: u64,
    pub level: char,
    pub target: String,
    pub msg: String,
}

#[derive(Debug)]
pub struct LogBuffer {
    lines: VecDeque<Line>,
    capacity: usize,
    next_seq: u64,
    /// Lines discarded since boot because the backend could not be reached.
    pub dropped: u64,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::with_capacity(CAPACITY)
    }
}

impl LogBuffer {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            lines: VecDeque::with_capacity(capacity),
            capacity,
            next_seq: 1,
            dropped: 0,
        }
    }

    pub fn push(&mut self, uptime_ms: u64, level: char, target: &str, msg: &str) {
        if self.lines.len() == self.capacity {
            self.lines.pop_front();
            self.dropped += 1;
        }
        let msg: String = msg
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_MESSAGE_CHARS)
            .collect();
        self.lines.push_back(Line {
            seq: self.next_seq,
            uptime_ms,
            level,
            target: target.into(),
            msg: mask_phone_numbers(&msg),
        });
        self.next_seq += 1;
    }

    /// Up to `max` of the oldest unacknowledged lines.
    pub fn pending(&self, max: usize) -> Vec<Line> {
        self.lines.iter().take(max).cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// The backend now holds every line up to and including `seq`.
    pub fn ack(&mut self, seq: u64) {
        while self.lines.front().is_some_and(|l| l.seq <= seq) {
            self.lines.pop_front();
        }
    }
}

/// Masks every run of 7+ digits except its last two, e.g. `+491701234567` →
/// `+**********67`. Short numbers (signal, heap, AT codes) pass unchanged.
pub fn mask_phone_numbers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i - start >= 7 {
                out.extend(std::iter::repeat_n('*', i - start - 2));
                out.extend(&chars[i - 2..i]);
            } else {
                out.extend(&chars[start..i]);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_ids_are_masked_before_queueing() {
        let mut buffer = LogBuffer::default();
        buffer.push(1, 'I', "modem", "< +CLIP: \"+491701234567\",145,,,,0");
        buffer.push(2, 'I', "app", "SIM READY CSQ:23");
        let lines = buffer.pending(10);
        assert_eq!(lines[0].msg, "< +CLIP: \"+**********67\",145,,,,0");
        assert_eq!(lines[1].msg, "SIM READY CSQ:23");
    }

    #[test]
    fn unacknowledged_lines_are_resent_and_acked_lines_removed() {
        let mut buffer = LogBuffer::default();
        for i in 0..5 {
            buffer.push(i, 'I', "app", &format!("line {i}"));
        }
        let first = buffer.pending(3);
        assert_eq!(first.iter().map(|l| l.seq).collect::<Vec<_>>(), [1, 2, 3]);
        // Upload failed: nothing acked, the same lines go again.
        assert_eq!(buffer.pending(3), first);
        buffer.ack(3);
        assert_eq!(
            buffer.pending(10).iter().map(|l| l.seq).collect::<Vec<_>>(),
            [4, 5]
        );
        buffer.ack(5);
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn full_buffer_drops_oldest_and_counts_it() {
        let mut buffer = LogBuffer::with_capacity(3);
        for i in 0..5 {
            buffer.push(i, 'W', "app", "x");
        }
        assert_eq!(buffer.dropped, 2);
        assert_eq!(buffer.pending(10)[0].seq, 3);
    }

    #[test]
    fn long_and_multiline_messages_are_bounded() {
        let mut buffer = LogBuffer::default();
        buffer.push(0, 'E', "app", &format!("a\nb{}", "x".repeat(1000)));
        let line = &buffer.pending(1)[0];
        assert!(line.msg.starts_with("a b"));
        assert_eq!(line.msg.chars().count(), MAX_MESSAGE_CHARS);
    }
}
