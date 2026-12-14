//! A parser for the Lua table literals in pfQuest's database files.
//!
//! They look like `pfDB["items"]["data"] = { [45] = { ["U"] = { [5623] = 0.02, }, }, }`.
//! Only bracketed integer and string keys, positional values, numbers and nested tables.

/// A key: `[123]` or `["U"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// `[123]`.
    Int(u32),
    /// `["U"]`.
    Str(String),
}

/// A value: a number or a table of keyed fields, in file order.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A number.
    Num(f64),
    /// A table.
    Table(Vec<(Key, Self)>),
}

/// Parses the first `{ ... }` after the first `=` in `text`.
///
/// # Errors
/// A message naming the byte offset of the first thing it does not understand.
pub fn parse_assignment(text: &str) -> Result<Value, String> {
    let mut p = Parser {
        s: text.as_bytes(),
        pos: 0,
    };
    p.skip();
    while p.peek().is_some_and(|c| c != b'=') {
        p.pos += 1;
        if p.peek() == Some(b'-') {
            p.skip();
        }
    }
    p.expect(b'=')?;
    p.skip();
    if p.peek() != Some(b'{') {
        return Err(p.err("a table"));
    }
    p.value()
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn err(&self, wanted: &str) -> String {
        format!("expected {wanted} at byte {}", self.pos)
    }

    /// Skips whitespace and `--` line comments.
    fn skip(&mut self) {
        loop {
            while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.pos += 1;
            }
            if self.s.get(self.pos..self.pos + 2) == Some(b"--") {
                while self.peek().is_some_and(|c| c != b'\n') {
                    self.pos += 1;
                }
            } else {
                return;
            }
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.err(&format!("'{}'", char::from(c))))
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip();
        if self.peek() == Some(b'{') {
            self.pos += 1;
            self.table()
        } else {
            self.number().map(Value::Num)
        }
    }

    fn table(&mut self) -> Result<Value, String> {
        let mut fields = Vec::new();
        let mut next_index: u32 = 1;
        loop {
            self.skip();
            let field = match self.peek() {
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Table(fields));
                }
                Some(b'[') => {
                    self.pos += 1;
                    let key = self.key()?;
                    self.skip();
                    self.expect(b']')?;
                    self.skip();
                    self.expect(b'=')?;
                    (key, self.value()?)
                }
                Some(c) if c == b'{' || c == b'-' || c == b'.' || c.is_ascii_digit() => {
                    // A positional value: Lua numbers these 1, 2, ...
                    let key = Key::Int(next_index);
                    next_index = next_index.saturating_add(1);
                    (key, self.value()?)
                }
                _ => return Err(self.err("'[', a value or '}'")),
            };
            fields.push(field);
            self.skip();
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else if self.peek() != Some(b'}') {
                return Err(self.err("',' or '}'"));
            }
        }
    }

    fn key(&mut self) -> Result<Key, String> {
        self.skip();
        if self.peek() == Some(b'"') {
            self.pos += 1;
            let start = self.pos;
            while self.peek().is_some_and(|c| c != b'"') {
                self.pos += 1;
            }
            let text = self
                .s
                .get(start..self.pos)
                .and_then(|b| std::str::from_utf8(b).ok())
                .ok_or_else(|| self.err("a string key"))?
                .to_owned();
            self.expect(b'"')?;
            Ok(Key::Str(text))
        } else {
            let start = self.pos;
            let digits = self.take(|c| c.is_ascii_digit());
            digits
                .parse()
                .map(Key::Int)
                .map_err(|_| format!("expected an integer key at byte {start}"))
        }
    }

    fn take(&mut self, keep: impl Fn(u8) -> bool) -> String {
        let start = self.pos;
        while self.peek().is_some_and(&keep) {
            self.pos += 1;
        }
        self.s
            .get(start..self.pos)
            .map_or_else(String::new, |b| String::from_utf8_lossy(b).into_owned())
    }

    fn number(&mut self) -> Result<f64, String> {
        let start = self.pos;
        let text =
            self.take(|c| c.is_ascii_digit() || matches!(c, b'-' | b'.' | b'e' | b'E' | b'+'));
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("expected a number at byte {start}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(fields: Vec<(Key, Value)>) -> Value {
        Value::Table(fields)
    }

    #[test]
    fn nested_tables_with_both_key_kinds() {
        let text = r#"pfDB["items"]["data"] = {
  [17] = {},
  [45] = {
    ["U"] = {
      [5623] = 0.02,
      [639] = 100,
    },
  },
}
"#;
        assert_eq!(
            parse_assignment(text),
            Ok(t(vec![
                (Key::Int(17), t(vec![])),
                (
                    Key::Int(45),
                    t(vec![(
                        Key::Str("U".into()),
                        t(vec![
                            (Key::Int(5623), Value::Num(0.02)),
                            (Key::Int(639), Value::Num(100.0)),
                        ])
                    )])
                ),
            ]))
        );
    }

    #[test]
    fn trailing_commas_are_optional_and_comments_skipped() {
        assert_eq!(
            parse_assignment("-- header\nx = { [1] = 5 -- five\n , [2] = -1.5 }"),
            Ok(t(vec![
                (Key::Int(1), Value::Num(5.0)),
                (Key::Int(2), Value::Num(-1.5))
            ]))
        );
    }

    #[test]
    fn positional_values_get_lua_indices() {
        // pfQuest's items.lua has `["R"] = { 100 },` for item 17306.
        assert_eq!(
            parse_assignment("x = { [\"R\"] = { 100, {}, }, [7] = 1 }"),
            Ok(t(vec![
                (
                    Key::Str("R".into()),
                    t(vec![
                        (Key::Int(1), Value::Num(100.0)),
                        (Key::Int(2), t(vec![]))
                    ])
                ),
                (Key::Int(7), Value::Num(1.0)),
            ]))
        );
    }

    #[test]
    fn malformed_input_names_the_offset() {
        for bad in [
            "x = { [1] = }",
            "x = { [1] = 2",
            "x = { [a] = 2 }",
            "no table here",
            "x = { [1] 2 }",
        ] {
            let e = parse_assignment(bad).unwrap_err();
            assert!(e.contains("byte"), "{bad}: {e}");
        }
    }
}
