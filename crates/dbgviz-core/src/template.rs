//! Summary templates such as `"{name} ({items.len} items)"`.
//!
//! A template is plain text with `{path}` placeholders. A path is a dot
//! separated list of field names or tuple indices, starting at a field of the
//! annotated type. A final `len` segment that is not a real field gives the
//! length of a collection or string. `{{` and `}}` are literal braces.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    Field(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateError {
    pub message: String,
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TemplateError {}

fn err(message: impl Into<String>) -> TemplateError {
    TemplateError {
        message: message.into(),
    }
}

impl Template {
    pub fn parse(source: &str) -> Result<Self, TemplateError> {
        let mut segments = Vec::new();
        let mut text = String::new();
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                    text.push('{');
                }
                '}' if chars.peek() == Some(&'}') => {
                    chars.next();
                    text.push('}');
                }
                '}' => {
                    return Err(err(
                        "unmatched `}` in summary; write `}}` for a literal brace",
                    ))
                }
                '{' => {
                    let mut inner = String::new();
                    let mut closed = false;
                    for c in chars.by_ref() {
                        if c == '}' {
                            closed = true;
                            break;
                        }
                        inner.push(c);
                    }
                    if !closed {
                        return Err(err(
                            "unclosed `{` in summary; write `{{` for a literal brace",
                        ));
                    }
                    let path = parse_path(inner.trim())?;
                    if !text.is_empty() {
                        segments.push(Segment::Text(std::mem::take(&mut text)));
                    }
                    segments.push(Segment::Field(path));
                }
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            segments.push(Segment::Text(text));
        }
        Ok(Template { segments })
    }

    /// The first path segment of every placeholder, i.e. the fields of the
    /// annotated type that the template reads.
    pub fn root_fields(&self) -> impl Iterator<Item = &str> {
        self.segments.iter().filter_map(|s| match s {
            Segment::Field(path) => path.first().map(String::as_str),
            Segment::Text(_) => None,
        })
    }
}

fn parse_path(inner: &str) -> Result<Vec<String>, TemplateError> {
    if inner.is_empty() {
        return Err(err(
            "empty `{}` in summary; name a field, like `{len}` or `{0}`",
        ));
    }
    inner
        .split('.')
        .map(|part| {
            let part = part.trim();
            if is_ident(part) || (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())) {
                Ok(part.to_string())
            } else {
                Err(err(format!(
                    "`{part}` in `{{{inner}}}` is not a field name or tuple index"
                )))
            }
        })
        .collect()
}

fn is_ident(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b) if b == b'_' || b.is_ascii_alphabetic())
        && bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(path: &[&str]) -> Segment {
        Segment::Field(path.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn parses_text_and_fields() {
        let t = Template::parse("{name} ({items.len} items)").unwrap();
        assert_eq!(
            t.segments,
            vec![
                field(&["name"]),
                Segment::Text(" (".into()),
                field(&["items", "len"]),
                Segment::Text(" items)".into()),
            ]
        );
    }

    #[test]
    fn tuple_indices_and_whitespace() {
        let t = Template::parse("({ 0 }, {1.inner.2})").unwrap();
        assert_eq!(t.root_fields().collect::<Vec<_>>(), vec!["0", "1"]);
    }

    #[test]
    fn escaped_braces() {
        let t = Template::parse("{{literal}} {x}").unwrap();
        assert_eq!(
            t.segments,
            vec![Segment::Text("{literal} ".into()), field(&["x"])]
        );
    }

    #[test]
    fn rejects_bad_input() {
        for bad in ["{", "}", "{}", "{a b}", "{a..b}", "{a-b}", "{x"] {
            assert!(Template::parse(bad).is_err(), "{bad:?} should fail");
        }
    }
}
