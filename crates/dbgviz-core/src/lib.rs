//! Core of [dbgviz](https://crates.io/crates/dbgviz): reads Rust types marked
//! with `#[derive(dbgviz::Visualize)]` and turns them into debugger
//! visualizers for GDB, LLDB and natvis.
//!
//! The crate is split into small stages:
//!
//! * [`template`] parses summary strings such as `"{name} ({items.len} items)"`.
//! * [`attr`] reads `#[dbgviz(...)]` attributes from a single type definition.
//!   The `dbgviz` derive macro uses it to report mistakes at compile time.
//! * [`walk`] follows a crate's module tree from its root file and collects
//!   every marked type together with its full path.
//! * [`gen`] renders the collected types into the three output formats.

pub mod attr;
pub mod gen;
pub mod model;
pub mod template;
pub mod walk;

pub use model::{Field, TyHint, TypeKind, TypeSpec, Variant};
pub use template::{Segment, Template};
