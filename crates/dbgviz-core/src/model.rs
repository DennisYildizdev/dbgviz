//! The language-neutral description of a type that the generators consume.

use crate::template::Template;

/// One type marked with `#[derive(Visualize)]`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeSpec {
    /// Full path as it appears in debug info, for example `my_crate::shop::Order`.
    ///
    /// The attribute parser fills in only the bare type name; [`crate::walk`]
    /// prefixes the crate and module path.
    pub path: String,
    /// Whether the type has type or const parameters. Debug info spells each
    /// instantiation as `Name<...>`, so generic types are matched by prefix.
    pub generic: bool,
    pub kind: TypeKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeKind {
    Struct {
        summary: Option<Template>,
        fields: Vec<Field>,
    },
    Enum {
        variants: Vec<Variant>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub name: String,
    pub summary: Option<Template>,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The name used in Rust source: an identifier, or an index for tuple fields.
    pub ident: String,
    /// The member name rustc writes into debug info: the identifier, or `__N`
    /// for tuple field `N`.
    pub debug_name: String,
    /// Hidden from the expanded view with `#[dbgviz(skip)]`.
    pub hidden: bool,
    /// A rough idea of the field's type, used where a backend cannot find out
    /// at debug time (natvis has no scripting).
    pub ty_hint: TyHint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TyHint {
    String,
    Vec,
    Other,
}

impl TypeSpec {
    /// The last path segment, i.e. the type's own name.
    pub fn name(&self) -> &str {
        self.path.rsplit("::").next().unwrap_or(&self.path)
    }
}

impl Field {
    /// Builds the debug-info member name for a source field name.
    pub fn debug_name_for(ident: &str) -> String {
        if ident.bytes().all(|b| b.is_ascii_digit()) {
            format!("__{ident}")
        } else {
            ident.to_string()
        }
    }
}
