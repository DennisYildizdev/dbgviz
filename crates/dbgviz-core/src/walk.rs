//! Follows a crate's module tree from its root file and collects every type
//! marked with `#[derive(Visualize)]`, together with its full path.
//!
//! The walk is purely syntactic: it does not expand macros or evaluate
//! `#[cfg]`, so a marked type inside a macro invocation is not seen, and a
//! type behind a disabled `cfg` is still generated (which is harmless).
//! Types declared inside function bodies are skipped, because rustc names
//! them after the function in debug info.

use std::fmt;
use std::path::{Path, PathBuf};

use syn::{Attribute, DeriveInput, Item};

use crate::attr::parse_type;
use crate::model::TypeSpec;

/// The derive that marks a type. Matched by its last path segment, so both
/// `Visualize` and `dbgviz::Visualize` work.
pub const DERIVE_NAME: &str = "Visualize";

/// One crate to scan: a library or binary target of a package.
#[derive(Debug, Clone)]
pub struct CrateRoot {
    /// The crate name as rustc sees it (dashes replaced by underscores).
    pub crate_name: String,
    /// `src/lib.rs`, `src/main.rs` or another target root.
    pub root_file: PathBuf,
}

#[derive(Debug, Default)]
pub struct WalkOutput {
    pub types: Vec<TypeSpec>,
    /// Problems that did not stop the walk, such as a module file that was
    /// not found.
    pub warnings: Vec<String>,
    /// Invalid `#[dbgviz]` attributes. The derive macro reports these at
    /// compile time too, so the crate would not build with them.
    pub errors: Vec<Diagnostic>,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.file.display(),
            self.line,
            self.column + 1,
            self.message
        )
    }
}

#[derive(Debug)]
pub enum WalkError {
    Io(PathBuf, std::io::Error),
    Parse(Diagnostic),
}

impl fmt::Display for WalkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WalkError::Io(path, e) => write!(f, "cannot read {}: {e}", path.display()),
            WalkError::Parse(d) => write!(f, "cannot parse {d}"),
        }
    }
}

impl std::error::Error for WalkError {}

/// Scans one crate.
pub fn collect(root: &CrateRoot) -> Result<WalkOutput, WalkError> {
    let mut out = WalkOutput::default();
    let mod_dir = root
        .root_file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let module = vec![root.crate_name.clone()];
    walk_file(&root.root_file, &mod_dir, &module, &mut out)?;
    out.types.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn walk_file(
    file: &Path,
    mod_dir: &Path,
    module: &[String],
    out: &mut WalkOutput,
) -> Result<(), WalkError> {
    let source = std::fs::read_to_string(file).map_err(|e| WalkError::Io(file.to_path_buf(), e))?;
    let parsed = syn::parse_file(&source)
        .map_err(|e| WalkError::Parse(diagnostic(file, e.span(), e.to_string())))?;
    walk_items(&parsed.items, file, mod_dir, module, out)
}

fn walk_items(
    items: &[Item],
    file: &Path,
    mod_dir: &Path,
    module: &[String],
    out: &mut WalkOutput,
) -> Result<(), WalkError> {
    for item in items {
        match item {
            Item::Struct(s) if has_derive(&s.attrs) => {
                record(DeriveInput::from(s.clone()), file, module, out)
            }
            Item::Enum(e) if has_derive(&e.attrs) => {
                record(DeriveInput::from(e.clone()), file, module, out)
            }
            Item::Union(u) if has_derive(&u.attrs) => {
                record(DeriveInput::from(u.clone()), file, module, out)
            }
            Item::Mod(m) => {
                let name = m.ident.to_string();
                let name = name.trim_start_matches("r#").to_string();
                let mut child = module.to_vec();
                child.push(name.clone());
                let path_attr = path_attribute(&m.attrs);
                match &m.content {
                    Some((_, items)) => {
                        let dir = match &path_attr {
                            Some(p) => mod_dir.join(p),
                            None => mod_dir.join(&name),
                        };
                        walk_items(items, file, &dir, &child, out)?;
                    }
                    None => {
                        let found = match &path_attr {
                            // `#[path]` on a file module is relative to the
                            // directory of the file that declares it.
                            Some(p) => {
                                let base = file.parent().unwrap_or(Path::new(""));
                                Some(base.join(p)).filter(|p| p.is_file())
                            }
                            None => find_module_file(mod_dir, &name),
                        };
                        match found {
                            Some(child_file) => {
                                let child_dir = child_mod_dir(&child_file, &name);
                                walk_file(&child_file, &child_dir, &child, out)?;
                            }
                            None => out.warnings.push(format!(
                                "{}: module `{}` not found, skipping it",
                                file.display(),
                                child.join("::")
                            )),
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn record(input: DeriveInput, file: &Path, module: &[String], out: &mut WalkOutput) {
    match parse_type(&input) {
        Ok(mut spec) => {
            spec.path = format!("{}::{}", module.join("::"), spec.path);
            out.types.push(spec);
        }
        Err(errors) => {
            for e in errors {
                out.errors.push(diagnostic(file, e.span(), e.to_string()));
            }
        }
    }
}

fn diagnostic(file: &Path, span: proc_macro2::Span, message: String) -> Diagnostic {
    let start = span.start();
    Diagnostic {
        file: file.to_path_buf(),
        line: start.line,
        column: start.column,
        message,
    }
}

/// `mod foo;` declared in a file whose child modules live in `mod_dir`.
fn find_module_file(mod_dir: &Path, name: &str) -> Option<PathBuf> {
    [
        mod_dir.join(format!("{name}.rs")),
        mod_dir.join(name).join("mod.rs"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// Where the children of a module loaded from `file` live.
fn child_mod_dir(file: &Path, name: &str) -> PathBuf {
    let dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
    if file.file_name().is_some_and(|f| f == "mod.rs") {
        dir
    } else {
        dir.join(name)
    }
}

fn has_derive(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("derive"))
        .any(|attr| {
            let mut found = false;
            let _ = attr.parse_nested_meta(|meta| {
                if meta
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == DERIVE_NAME)
                {
                    found = true;
                }
                Ok(())
            });
            found
        })
}

fn path_attribute(attrs: &[Attribute]) -> Option<String> {
    attrs.iter().find_map(|attr| {
        if !attr.path().is_ident("path") {
            return None;
        }
        match &attr.meta.require_name_value().ok()?.value {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(lit),
                ..
            }) => Some(lit.value()),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, contents: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn follows_modules_and_builds_paths() {
        let dir = std::env::temp_dir().join(format!("dbgviz-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(
            &dir,
            "src/lib.rs",
            r#"
            mod a;
            mod b;
            pub mod inline { #[derive(dbgviz::Visualize)] pub struct InInline; pub mod deeper; }
            #[derive(Visualize)] pub struct Top { x: u8 }
            #[derive(Debug)] pub struct Unmarked;
            fn f() { #[derive(Visualize)] struct Local; }
            mod missing;
            #[path = "elsewhere/renamed.rs"] mod renamed;
            "#,
        );
        write(
            &dir,
            "src/a.rs",
            "mod nested; #[derive(Clone, Visualize)] pub enum InA { X }",
        );
        write(
            &dir,
            "src/a/nested.rs",
            "#[derive(Visualize)] pub struct InNested;",
        );
        write(
            &dir,
            "src/b/mod.rs",
            "mod c; #[derive(Visualize)] pub struct InB;",
        );
        write(&dir, "src/b/c.rs", "#[derive(Visualize)] pub struct InC;");
        write(
            &dir,
            "src/inline/deeper.rs",
            "#[derive(Visualize)] pub struct InDeeper;",
        );
        write(
            &dir,
            "src/elsewhere/renamed.rs",
            "#[derive(Visualize)] pub struct InRenamed;",
        );

        let out = collect(&CrateRoot {
            crate_name: "my_crate".into(),
            root_file: dir.join("src/lib.rs"),
        })
        .unwrap();
        let paths: Vec<_> = out.types.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "my_crate::Top",
                "my_crate::a::InA",
                "my_crate::a::nested::InNested",
                "my_crate::b::InB",
                "my_crate::b::c::InC",
                "my_crate::inline::InInline",
                "my_crate::inline::deeper::InDeeper",
                "my_crate::renamed::InRenamed",
            ]
        );
        assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
        assert!(out.warnings[0].contains("my_crate::missing"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reports_attribute_errors_with_location() {
        let dir = std::env::temp_dir().join(format!("dbgviz-walk-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(
            &dir,
            "src/main.rs",
            "\n#[derive(Visualize)]\n#[dbgviz(summary = \"{nope}\")]\nstruct A { x: u8 }\n",
        );
        let out = collect(&CrateRoot {
            crate_name: "bin".into(),
            root_file: dir.join("src/main.rs"),
        })
        .unwrap();
        assert!(out.types.is_empty());
        assert_eq!(out.errors.len(), 1);
        assert_eq!(out.errors[0].line, 3);
        assert!(out.errors[0].message.contains("unknown field `nope`"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
