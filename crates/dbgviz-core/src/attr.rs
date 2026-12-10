//! Reads `#[dbgviz(...)]` attributes from one type definition.
//!
//! Supported attributes:
//!
//! | Where              | Attribute                    | Meaning                                   |
//! |--------------------|------------------------------|-------------------------------------------|
//! | struct             | `#[dbgviz(summary = "...")]` | One-line summary shown next to the value. |
//! | enum variant       | `#[dbgviz(summary = "...")]` | Summary for values of that variant.       |
//! | field              | `#[dbgviz(skip)]`            | Hide the field from the expanded view.    |
//!
//! Every mistake is reported as a [`syn::Error`] pointing at the offending
//! tokens, so the derive macro can surface it as a compile error.

use syn::spanned::Spanned;
use syn::{Attribute, Data, DeriveInput, Fields, GenericParam, LitStr};

use crate::model::{Field, TyHint, TypeKind, TypeSpec};
use crate::template::Template;
use crate::Variant;

const ATTR: &str = "dbgviz";

/// Parses a type definition into a [`TypeSpec`] whose `path` is the bare type
/// name. Callers that know the module path replace it.
pub fn parse_type(input: &DeriveInput) -> syn::Result<TypeSpec> {
    let mut errors = Errors::default();
    let generic = input
        .generics
        .params
        .iter()
        .any(|p| !matches!(p, GenericParam::Lifetime(_)));

    let container = errors.take(parse_summary_attrs(&input.attrs, "a struct"));

    let kind = match &input.data {
        Data::Struct(data) => {
            let fields = errors.take(parse_fields(&data.fields)).unwrap_or_default();
            let summary = container.flatten();
            if let Some((template, lit)) = &summary {
                errors.add(check_template(template, lit, &fields));
            }
            TypeKind::Struct {
                summary: summary.map(|(t, _)| t),
                fields,
            }
        }
        Data::Enum(data) => {
            if let Some(Some((_, lit))) = &container {
                errors.push(syn::Error::new(
                    lit.span(),
                    "`summary` on an enum is not supported yet; put it on each variant",
                ));
            }
            let mut variants = Vec::new();
            for variant in &data.variants {
                let fields = errors
                    .take(parse_fields(&variant.fields))
                    .unwrap_or_default();
                let summary = errors
                    .take(parse_summary_attrs(&variant.attrs, "an enum variant"))
                    .flatten();
                if let Some((template, lit)) = &summary {
                    errors.add(check_template(template, lit, &fields));
                }
                variants.push(Variant {
                    name: variant.ident.to_string(),
                    summary: summary.map(|(t, _)| t),
                    fields,
                });
            }
            TypeKind::Enum { variants }
        }
        Data::Union(data) => {
            errors.push(syn::Error::new(
                data.union_token.span(),
                "dbgviz does not support unions",
            ));
            TypeKind::Struct {
                summary: None,
                fields: Vec::new(),
            }
        }
    };

    errors.finish()?;
    Ok(TypeSpec {
        path: input.ident.to_string(),
        generic,
        kind,
    })
}

/// Reads `summary = "..."` from container or variant attributes.
fn parse_summary_attrs(
    attrs: &[Attribute],
    place: &str,
) -> syn::Result<Option<(Template, LitStr)>> {
    let mut summary = None;
    for attr in attrs.iter().filter(|a| a.path().is_ident(ATTR)) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("summary") {
                let lit: LitStr = meta.value()?.parse()?;
                if summary.is_some() {
                    return Err(meta.error("duplicate `summary`"));
                }
                let template = Template::parse(&lit.value())
                    .map_err(|e| syn::Error::new(lit.span(), e.message))?;
                summary = Some((template, lit));
                Ok(())
            } else if meta.path.is_ident("skip") {
                Err(meta.error(format!("`skip` goes on a field, not on {place}")))
            } else {
                Err(meta.error(format!(
                    "unknown dbgviz attribute on {place}; expected `summary = \"...\"`"
                )))
            }
        })?;
    }
    Ok(summary)
}

fn parse_fields(fields: &Fields) -> syn::Result<Vec<Field>> {
    let mut errors = Errors::default();
    let mut out = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        let ident = match &field.ident {
            Some(ident) => ident.to_string().trim_start_matches("r#").to_string(),
            None => index.to_string(),
        };
        let mut hidden = false;
        for attr in field.attrs.iter().filter(|a| a.path().is_ident(ATTR)) {
            errors.add(attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("skip") {
                    hidden = true;
                    Ok(())
                } else if meta.path.is_ident("summary") {
                    Err(meta.error("`summary` goes on a struct or an enum variant, not on a field"))
                } else {
                    Err(meta.error("unknown dbgviz attribute on a field; expected `skip`"))
                }
            }));
        }
        out.push(Field {
            debug_name: Field::debug_name_for(&ident),
            ident,
            hidden,
            ty_hint: ty_hint(&field.ty),
        });
    }
    errors.finish()?;
    Ok(out)
}

fn ty_hint(ty: &syn::Type) -> TyHint {
    match ty {
        syn::Type::Path(p) => match p.path.segments.last() {
            Some(seg) if seg.ident == "String" => TyHint::String,
            Some(seg) if seg.ident == "Vec" => TyHint::Vec,
            _ => TyHint::Other,
        },
        _ => TyHint::Other,
    }
}

fn check_template(template: &Template, lit: &LitStr, fields: &[Field]) -> syn::Result<()> {
    for root in template.root_fields() {
        if !fields.iter().any(|f| f.ident == root) {
            let known: Vec<&str> = fields.iter().map(|f| f.ident.as_str()).collect();
            let hint = if known.is_empty() {
                "it has no fields".to_string()
            } else {
                format!("its fields are: {}", known.join(", "))
            };
            return Err(syn::Error::new(
                lit.span(),
                format!("summary refers to unknown field `{root}`; {hint}"),
            ));
        }
    }
    Ok(())
}

/// Collects several errors so the user sees all of them at once.
#[derive(Default)]
struct Errors(Option<syn::Error>);

impl Errors {
    fn push(&mut self, error: syn::Error) {
        match &mut self.0 {
            Some(e) => e.combine(error),
            None => self.0 = Some(error),
        }
    }

    fn add(&mut self, result: syn::Result<()>) {
        if let Err(e) = result {
            self.push(e);
        }
    }

    fn take<T>(&mut self, result: syn::Result<T>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                self.push(e);
                None
            }
        }
    }

    fn finish(self) -> syn::Result<()> {
        match self.0 {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> syn::Result<TypeSpec> {
        parse_type(&syn::parse_str::<DeriveInput>(src).unwrap())
    }

    #[test]
    fn struct_with_summary_and_skip() {
        let spec = parse(
            r#"
            #[dbgviz(summary = "{name} ({items.len})")]
            struct Cart<'a, T> { name: String, items: Vec<T>, #[dbgviz(skip)] cache: &'a u8 }
            "#,
        )
        .unwrap();
        assert!(spec.generic);
        let TypeKind::Struct { summary, fields } = spec.kind else {
            panic!("expected struct")
        };
        assert!(summary.is_some());
        let hidden: Vec<_> = fields
            .iter()
            .map(|f| (f.ident.as_str(), f.hidden))
            .collect();
        assert_eq!(hidden, [("name", false), ("items", false), ("cache", true)]);
        assert_eq!(fields[0].ty_hint, TyHint::String);
        assert_eq!(fields[1].ty_hint, TyHint::Vec);
    }

    #[test]
    fn lifetime_only_generics_are_not_generic() {
        let spec = parse("struct Borrow<'a> { s: &'a str }").unwrap();
        assert!(!spec.generic);
    }

    #[test]
    fn tuple_fields_use_debug_names() {
        let spec =
            parse(r#"#[dbgviz(summary = "{0}")] struct M(f64, #[dbgviz(skip)] u8);"#).unwrap();
        let TypeKind::Struct { fields, .. } = spec.kind else {
            panic!()
        };
        assert_eq!(fields[0].debug_name, "__0");
        assert!(fields[1].hidden);
    }

    #[test]
    fn enum_variants() {
        let spec =
            parse(r#"enum S { #[dbgviz(summary = "r={radius}")] Circle { radius: f64 }, Empty }"#)
                .unwrap();
        let TypeKind::Enum { variants } = spec.kind else {
            panic!()
        };
        assert_eq!(variants.len(), 2);
        assert!(variants[0].summary.is_some());
        assert!(variants[1].summary.is_none());
    }

    #[test]
    fn reports_mistakes() {
        let cases = [
            (
                r#"#[dbgviz(summary = "{nope}")] struct A { x: u8 }"#,
                "unknown field `nope`",
            ),
            (
                r#"#[dbgviz(colour = "red")] struct A { x: u8 }"#,
                "unknown dbgviz attribute",
            ),
            (r#"struct A { #[dbgviz(hide)] x: u8 }"#, "expected `skip`"),
            (
                r#"#[dbgviz(summary = "x")] enum E { A }"#,
                "put it on each variant",
            ),
            (r#"#[dbgviz(summary = "{")] struct A;"#, "unclosed"),
            (r#"union U { a: u8 }"#, "unions"),
        ];
        for (src, expected) in cases {
            let message = parse(src).unwrap_err().to_string();
            assert!(message.contains(expected), "{src}: got {message:?}");
        }
    }
}
