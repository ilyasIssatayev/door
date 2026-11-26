//! Bounded, hardware-independent layout for the 128x64 OLED.

use std::collections::VecDeque;

pub const COLUMNS: usize = 21;
pub const LOG_ROWS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub status: String,
    pub rows: VecDeque<String>,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            status: "A7670E starting".into(),
            rows: VecDeque::with_capacity(LOG_ROWS),
        }
    }
}

impl Screen {
    pub fn set_status(&mut self, status: &str) {
        self.status = ascii(status).take(COLUMNS).collect();
    }

    pub fn append(&mut self, level: char, message: &str) {
        // A single verbose response cannot take over the entire screen.
        let mut chars = ascii(message).peekable();
        for row in 0..3 {
            let prefix = if row == 0 {
                format!("{level} ")
            } else {
                "  ".into()
            };
            let mut line = prefix;
            line.extend(chars.by_ref().take(COLUMNS - 2));
            if row == 2 && chars.peek().is_some() {
                line.pop();
                line.push('~');
            }
            if self.rows.len() == LOG_ROWS {
                self.rows.pop_front();
            }
            self.rows.push_back(line);
            if chars.peek().is_none() {
                break;
            }
        }
    }
}

fn ascii(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().map(|c| {
        if c.is_ascii_graphic() || c == ' ' {
            c
        } else {
            '?'
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_wrap_scroll_and_stay_inside_screen() {
        let mut screen = Screen::default();
        screen.append('I', "older message");
        screen.append('I', "1234567890123456789012345");
        assert_eq!(screen.rows[1], "I 1234567890123456789");
        assert_eq!(screen.rows[2], "  012345");
        screen.append('E', &"x".repeat(1000));
        assert_eq!(screen.rows.len(), LOG_ROWS);
        assert!(screen.rows.iter().all(|r| r.len() <= COLUMNS));
        assert!(screen.rows.back().unwrap().ends_with('~'));
        assert!(!screen.rows.iter().any(|r| r.contains("older")));
    }

    #[test]
    fn unsupported_glyphs_and_long_status_are_safe() {
        let mut screen = Screen::default();
        screen.set_status("Ready 📞 with a very long message");
        screen.append('W', "bad\ntext 📞");
        assert_eq!(screen.status.len(), COLUMNS);
        assert_eq!(screen.rows[0], "W bad?text ?");
    }
}
