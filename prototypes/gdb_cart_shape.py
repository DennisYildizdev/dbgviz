# Hand-written GDB pretty-printers for `Cart` and `Shape` from examples/demo.
#
# This is the prototype that the generated runtime grew out of. It is kept
# small and explicit on purpose, to show what a GDB visualizer has to do.
# Load it with:  rust-gdb -ex "source prototypes/gdb_cart_shape.py" <binary>

import gdb


def string_text(value):
    """Reads an alloc::string::String: String { vec: Vec<u8> { buf, len } }."""
    vec = value["vec"]
    pointer = vec["buf"]["inner"]["ptr"]["pointer"]["pointer"]  # layout of Rust 1.8x/1.9x
    length = int(vec["len"])
    return bytes(gdb.selected_inferior().read_memory(int(pointer), length)).decode("utf-8")


class CartPrinter:
    """Summary "name (N items)", and hides the `cache` field."""

    def __init__(self, value):
        self.value = value

    def to_string(self):
        return "%s (%d items)" % (string_text(self.value["name"]), int(self.value["items"]["len"]))

    def children(self):
        for name in ("name", "items", "total_cents"):
            yield name, self.value[name]


class ShapePrinter:
    """GDB's Python API does not say which enum variant is active, but GDB's
    own Rust printer does: its raw output starts with `crate::Shape::Variant`."""

    def __init__(self, value):
        self.value = value
        raw = value.format_string(raw=True, max_depth=1)
        self.variant = raw.split("::")[-1].split("{")[0].split("(")[0]

    def to_string(self):
        if self.variant == "Circle":
            return "circle r=%s" % self.value["Circle"]["radius"]
        return self.variant

    def children(self):
        if self.variant in ("Circle", "Rect", "Point"):
            payload = self.value[self.variant]
            for field in payload.type.fields():
                yield field.name, payload[field.name]


def lookup(value):
    name = value.type.strip_typedefs().name
    if name == "dbgviz_demo::Cart":
        return CartPrinter(value)
    if name == "dbgviz_demo::Shape":
        return ShapePrinter(value)
    return None


gdb.current_progspace().pretty_printers.insert(0, lookup)
