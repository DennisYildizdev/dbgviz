# dbgviz

Readable Rust values in GDB, LLDB and natvis debuggers, generated from your
types.

In the [Rust Debugging Survey 2026](https://blog.rust-lang.org/2026/09/07/rust-debugging-survey-2026-results/),
poor representation of values was the most common pain point, at slightly
over 74%, and nearly 62% of respondents were library authors who did not know
about the `debugger_visualizer` attribute. Writing visualizers by hand means
learning three scripting systems. dbgviz turns a few attributes into all of
them.

```rust
use dbgviz::Visualize;

#[derive(Visualize)]
#[dbgviz(summary = "{name} ({items.len} items, {total_cents} cents)")]
pub struct Cart {
    pub name: String,
    pub items: Vec<Item>,
    #[dbgviz(skip)]
    pub cache: Vec<u64>,
    pub total_cents: u64,
}

#[derive(Visualize)]
pub enum Shape {
    #[dbgviz(summary = "circle r={radius}")]
    Circle { radius: f64 },
    #[dbgviz(summary = "point ({0}, {1})")]
    Point(i32, i32),
    Empty,
}
```

Before, with Rust 1.97 and LLDB 18.1, `rust-lldb` prints a Python traceback
for every `Shape` value (its own enum formatter calls an API that LLDB 18
lacks), and a `Cart` lists every field, including the cache. After `cargo dbgviz generate`:

```text
(lldb) frame variable *cart
(dbgviz_demo::Cart) *cart = groceries (2 items, 1299 cents) {
  name = "groceries"
  items = size=2 { ... }
  total_cents = 1299
}
(lldb) frame variable *shapes
(dbgviz_demo::Shape[4]) *shapes = {
  [0] = circle r=1.5 { radius = 1.5 }
  [1] = rect 2x3 { w = 2 h = 3 }
  [2] = point (4, 5) { 0 = 4 1 = 5 }
  [3] = Empty
}
```

```text
(gdb) print *cart
$1 = groceries (2 items, 1299 cents) = {name = "groceries", items = Vec(size=2) = {...}, total_cents = 1299}
```

The full, tested output is in
[`crates/cargo-dbgviz/tests/snapshots`](crates/cargo-dbgviz/tests/snapshots).

## Status

This is an early version (0.1, not yet published to crates.io).

| Debugger | Structs | Enums | Tested |
|---|---|---|---|
| GDB | yes | yes | GDB 15.1 on Linux |
| LLDB | yes | yes | LLDB 18.1 on Linux |
| natvis (Visual Studio, WinDbg) | yes | not yet | generated and XML-checked, not yet tried on Windows |

## Quick start

1. Add the derive and mark your types:

   ```toml
   [dependencies]
   dbgviz = "0.1"
   ```

2. Install the cargo subcommand and generate:

   ```sh
   cargo install cargo-dbgviz
   cargo dbgviz generate
   ```

   This writes `dbgviz/<crate>_gdb.py`, `dbgviz/<crate>_lldb.py` and
   `dbgviz/<crate>.natvis` next to your `Cargo.toml`. Commit them.

3. Embed the GDB and natvis files in your binary. `generate` prints the
   exact lines for your crate root, for example:

   ```rust
   #![debugger_visualizer(gdb_script_file = "../dbgviz/my_crate_gdb.py")]
   #![debugger_visualizer(natvis_file = "../dbgviz/my_crate.natvis")]
   ```

   Everyone who depends on your crate now gets the visualizers in GDB and
   the Windows debuggers with no extra steps.

4. LLDB cannot load scripts from a binary, so use the launcher. It loads the
   LLDB visualizers of your package and of every dependency that ships them:

   ```sh
   cargo dbgviz lldb -- target/debug/my-program
   ```

   GDB only runs embedded scripts from trusted directories;
   `cargo dbgviz gdb -- target/debug/my-program` adds your target directory
   to GDB's safe path for you.

## Attributes

| Where | Attribute | Effect |
|---|---|---|
| struct, enum variant | `#[dbgviz(summary = "...")]` | One-line text shown next to the value. |
| field | `#[dbgviz(skip)]` | Hide the field when the value is expanded. A summary can still use it. |

In a summary, `{field}` inserts a field, `{field.inner}` follows a path,
`{0}` is a tuple field, and a final `.len` gives the length of a `Vec`,
`String`, `HashMap`, slice or other collection. `{{` and `}}` are literal
braces. Strings are shown without quotes in GDB and LLDB summaries.

The derive generates no code. It checks the attributes, so a summary that
names a missing field is a compile error.

Generic types work: one visualizer covers every instantiation of `Pair<T>`.

## Commands

| Command | What it does |
|---|---|
| `cargo dbgviz generate [-p PKG] [--check]` | Write visualizer files. `--check` fails if they are missing or stale, for CI. |
| `cargo dbgviz lldb [--dry-run] -- <lldb args>` | Start `rust-lldb` (or `lldb`) with all LLDB visualizers in the dependency graph loaded. |
| `cargo dbgviz gdb [--dry-run] -- <gdb args>` | Start `rust-gdb` (or `gdb`) allowed to load embedded visualizers from your target directory. |

## How it works

`cargo dbgviz generate` parses your crate with `syn`, follows its module tree
to learn each type's full path (`my_crate::shop::Order`), and writes:

* For GDB and LLDB, a Python file with a table describing your types and a
  small runtime that reads values at debug time.
* For natvis, XML with `DisplayString` and `Expand` entries.

[`prototypes/`](prototypes/) has the hand-written visualizers this grew out
of, with a table of how each debugger represents Rust values.

Known limits of this version:

* Types defined by macros, or inside function bodies, are not found.
* `#[cfg]` is not evaluated, so a disabled type still gets a visualizer
  (harmless).
* natvis: enums are skipped, and strings keep their quotes.
* LLDB needs version 18 or newer for data-carrying enums.

## Repository layout

| Path | Contents |
|---|---|
| `crates/dbgviz` | The `Visualize` derive macro users depend on. |
| `crates/dbgviz-core` | Attribute parsing, module walking, and the generators. |
| `crates/cargo-dbgviz` | The `cargo dbgviz` command and the end-to-end debugger tests. |
| `examples/demo` | A program with annotated types, used by the tests. |
| `prototypes` | Hand-written reference visualizers. |

## Development

```sh
cargo test --workspace
```

The end-to-end tests build `examples/demo`, run it under GDB and LLDB in
batch mode and compare the output with `crates/cargo-dbgviz/tests/snapshots`.
A test whose debugger is missing is skipped. After an intended change,
refresh the snapshots:

```sh
DBGVIZ_BLESS=1 cargo test -p cargo-dbgviz --test debuggers
```

After changing the demo's attributes, run
`cargo run -p cargo-dbgviz -- dbgviz generate -p dbgviz-demo`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this project by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
