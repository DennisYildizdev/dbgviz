//! Writes [`TypeSpec`]s as Python literals for the runtimes to read.
//!
//! Shape of one entry:
//!
//! ```python
//! {"path": "my_crate::Cart", "generic": False, "kind": "struct",
//!  "summary": [["name"], " (", ["items", "len"], " items)"],
//!  "fields": [("name", "name", False), ("cache", "cache", True)]}
//! ```
//!
//! A summary is a list whose items are literal strings or field paths (lists
//! of member names). A field is `(debug_name, display_name, hidden)`.
//! Enums carry `"variants": {"Name": {"summary": ..., "fields": [...]}}`.

use std::fmt::Write;

use crate::model::{Field, TypeKind, TypeSpec};
use crate::template::{Segment, Template};

pub fn types(types: &[TypeSpec]) -> String {
    let mut out = String::from("[\n");
    for spec in types {
        out.push_str("    {\n");
        let _ = writeln!(out, "        \"path\": {},", string(&spec.path));
        let _ = writeln!(out, "        \"generic\": {},", boolean(spec.generic));
        match &spec.kind {
            TypeKind::Struct { summary, fields } => {
                out.push_str("        \"kind\": \"struct\",\n");
                let _ = writeln!(out, "        \"summary\": {},", template(summary.as_ref()));
                let _ = writeln!(out, "        \"fields\": {},", field_list(fields));
            }
            TypeKind::Enum { variants } => {
                out.push_str("        \"kind\": \"enum\",\n");
                out.push_str("        \"variants\": {\n");
                for v in variants {
                    let _ = writeln!(
                        out,
                        "            {}: {{\"summary\": {}, \"fields\": {}}},",
                        string(&v.name),
                        template(v.summary.as_ref()),
                        field_list(&v.fields)
                    );
                }
                out.push_str("        },\n");
            }
        }
        out.push_str("    },\n");
    }
    out.push(']');
    out
}

fn template(t: Option<&Template>) -> String {
    let Some(t) = t else {
        return "None".into();
    };
    let items: Vec<String> = t
        .segments
        .iter()
        .map(|s| match s {
            Segment::Text(text) => string(text),
            Segment::Field(path) => list(path.iter().map(|p| debug_member(p))),
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// Placeholders name fields as written in source; debug info names tuple
/// fields `__N`.
fn debug_member(segment: &str) -> String {
    string(&Field::debug_name_for(segment))
}

fn field_list(fields: &[Field]) -> String {
    let items: Vec<String> = fields
        .iter()
        .map(|f| {
            format!(
                "({}, {}, {})",
                string(&f.debug_name),
                string(&f.ident),
                boolean(f.hidden)
            )
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(", "))
}

fn boolean(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

/// A Python string literal. Non-ASCII text is kept as is (Python 3 source
/// files are UTF-8); control characters are escaped.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_strings() {
        assert_eq!(string("a\"b\\c\n\u{1}é"), r#""a\"b\\c\n\x01é""#);
    }

    #[test]
    fn tuple_placeholders_become_debug_names() {
        let t = Template::parse("({0}, {1.len})").unwrap();
        assert_eq!(
            template(Some(&t)),
            r#"["(", ["__0"], ", ", ["__1", "len"], ")"]"#
        );
    }
}
