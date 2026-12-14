//! Discord's text limit across all text displays in a message.

/// Text left to spend in one message, counted in UTF-16 code units
/// (what Discord's JavaScript-side length checks count; never fewer than chars).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextBudget {
    remaining: usize,
}

/// Length as Discord counts it.
pub fn text_len(s: &str) -> usize {
    s.encode_utf16().count()
}

impl TextBudget {
    /// Characters of text a Components V2 message may hold.
    pub const MESSAGE: usize = 4000;

    /// A budget of `limit`.
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        Self { remaining: limit }
    }

    /// Spends `s` if it fits, returning it; `None` (and nothing spent) if not.
    pub fn take(&mut self, s: String) -> Option<String> {
        let len = text_len(&s);
        if len > self.remaining {
            return None;
        }
        self.remaining -= len;
        Some(s)
    }

    /// What is left.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.remaining
    }
}

/// `s` cut to at most `max` characters, ending with `…` when cut.
#[must_use]
pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}
