//! Mark types for [`cargo dbgviz`](https://crates.io/crates/cargo-dbgviz),
//! which generates GDB, LLDB and natvis visualizers from them.
//!
//! ```
//! use dbgviz::Visualize;
//!
//! #[derive(Visualize)]
//! #[dbgviz(summary = "{name} ({items.len} items)")]
//! pub struct Cart {
//!     name: String,
//!     items: Vec<u32>,
//!     #[dbgviz(skip)]
//!     cache: Vec<u64>,
//! }
//!
//! #[derive(Visualize)]
//! pub enum Shape {
//!     #[dbgviz(summary = "circle r={radius}")]
//!     Circle { radius: f64 },
//!     #[dbgviz(summary = "point ({0}, {1})")]
//!     Point(i32, i32),
//!     Empty,
//! }
//! ```
//!
//! The derive generates no code. It registers the `#[dbgviz(...)]` helper
//! attribute and checks it, so a typo in a summary is a compile error rather
//! than a broken visualizer. `cargo dbgviz generate` then reads the same
//! attributes from your source files.
//!
//! # Attributes
//!
//! * `#[dbgviz(summary = "...")]` on a struct or an enum variant: the one-line
//!   text a debugger shows next to the value. `{field}` inserts a field,
//!   `{field.inner}` follows a path, `{0}` is a tuple field, and a final
//!   `.len` gives the length of a collection or string. Write `{{` and `}}`
//!   for literal braces.
//! * `#[dbgviz(skip)]` on a field: hide it when the value is expanded. A
//!   summary may still use it.

use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};

/// Marks a type for debugger visualizer generation. See the crate docs.
#[proc_macro_derive(Visualize, attributes(dbgviz))]
pub fn derive_visualize(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match dbgviz_core::attr::parse_type(&input) {
        Ok(_) => TokenStream::new(),
        Err(e) => e.to_compile_error().into(),
    }
}

/// Mistakes in the attributes are compile errors:
///
/// ```compile_fail
/// #[derive(dbgviz::Visualize)]
/// #[dbgviz(summary = "{missing} items")]
/// struct Cart {
///     items: Vec<u32>,
/// }
/// ```
#[cfg(doctest)]
struct CompileFailTests;
