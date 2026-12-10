# Prototypes

Hand-written visualizers for two types of `examples/demo`: the `Cart` struct
and the `Shape` enum. They were written before the generator, to learn what
each debugger needs, and they stay here as a small, readable reference for
contributors. The generated files in `examples/demo/dbgviz/` do the same work
for any annotated type.

What each debugger shows of a Rust value, and what that means for us:

| | GDB (Python) | LLDB (Python) | natvis (XML) |
|---|---|---|---|
| Struct fields | `value["field"]` | `GetChildMemberWithName("field")` | field name in an expression |
| Tuple field `0` | member `__0` | member `__0` | member `__0` |
| Active enum variant | not exposed; parse GDB's own raw output, then `value["Variant"]` | `$variants$` → `$variant$N` whose `$discr$` is `N` → `value` | rustc emits `enum2$<...>` types (not covered yet) |
| Field-less enum | C-like enum | C-like enum | C-like enum |
| How it is loaded | embedded with `#![debugger_visualizer(gdb_script_file = ...)]` | `command script import`, nothing is embedded | embedded with `#![debugger_visualizer(natvis_file = ...)]` |

Try them:

```sh
cargo build -p dbgviz-demo
rust-gdb -iex "set auto-load safe-path /dev/null" -ex "source prototypes/gdb_cart_shape.py" \
  -ex "break dbgviz_demo::checkpoint" -ex run -ex "print *cart" -ex "print *shapes" target/debug/dbgviz-demo
rust-lldb -O "command script import prototypes/lldb_cart_shape.py" \
  -o "b dbgviz_demo::checkpoint" -o run -o "v *cart" -o "v *shapes" target/debug/dbgviz-demo
```

The GDB command turns off auto-loading so the generated printers embedded in
the demo binary do not take over.
