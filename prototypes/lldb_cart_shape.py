# Hand-written LLDB formatters for `Cart` and `Shape` from examples/demo.
#
# The prototype that the generated LLDB runtime grew out of.
# Load it with:  rust-lldb -O "command script import prototypes/lldb_cart_shape.py" <binary>

import lldb


def string_text(value):
    vec = value.GetChildMemberWithName("vec")
    pointer = vec
    for member in ("buf", "inner", "ptr", "pointer", "pointer"):  # layout of Rust 1.8x/1.9x
        pointer = pointer.GetChildMemberWithName(member)
    length = vec.GetChildMemberWithName("len").GetValueAsUnsigned()
    error = lldb.SBError()
    data = value.GetProcess().ReadMemory(pointer.GetValueAsUnsigned(), length, error)
    return bytes(data).decode("utf-8") if error.Success() else "<unreadable>"


def cart_summary(valobj, internal_dict):
    raw = valobj.GetNonSyntheticValue()
    items = raw.GetChildMemberWithName("items").GetChildMemberWithName("len")
    return "%s (%d items)" % (string_text(raw.GetChildMemberWithName("name")), items.GetValueAsUnsigned())


class CartChildren:
    """Shows every field except `cache`."""

    def __init__(self, valobj, internal_dict):
        self.valobj = valobj

    def update(self):
        self.fields = [self.valobj.GetChildMemberWithName(n) for n in ("name", "items", "total_cents")]

    def num_children(self):
        return len(self.fields)

    def get_child_at_index(self, index):
        return self.fields[index]

    def get_child_index(self, name):
        return ["name", "items", "total_cents"].index(name)


def active_variant(valobj):
    """LLDB 18+ wraps enums as $variants$ -> $variant$N -> {$discr$, value}."""
    variants = valobj.GetChildMemberWithName("$variants$")
    for i in range(variants.GetNumChildren()):
        variant = variants.GetChildAtIndex(i)
        discr = variant.GetChildMemberWithName("$discr$").GetValueAsUnsigned()
        if variant.GetName() == "$variant$%d" % discr:
            return variant.GetChildMemberWithName("value")
    return None


def shape_summary(valobj, internal_dict):
    value = active_variant(valobj.GetNonSyntheticValue())
    name = value.GetType().GetName().split("::")[-1]
    if name == "Circle":
        return "circle r=%s" % value.GetChildMemberWithName("radius").GetValue()
    return name


class ShapeChildren:
    """The active variant's fields. Also needed because rust-lldb's own enum
    provider fails on LLDB 18 (it calls SBValue.GetSyntheticValue, which LLDB
    18 does not have)."""

    def __init__(self, valobj, internal_dict):
        self.valobj = valobj

    def update(self):
        self.value = active_variant(self.valobj)

    def num_children(self):
        return self.value.GetNumChildren() if self.value else 0

    def get_child_at_index(self, index):
        return self.value.GetChildAtIndex(index)

    def get_child_index(self, name):
        return self.value.GetIndexOfChildWithName(name)


def __lldb_init_module(debugger, internal_dict):
    debugger.HandleCommand('type summary add -F %s.cart_summary -e "dbgviz_demo::Cart" --category proto' % __name__)
    debugger.HandleCommand('type synthetic add -l %s.CartChildren "dbgviz_demo::Cart" --category proto' % __name__)
    debugger.HandleCommand('type summary add -F %s.shape_summary -e "dbgviz_demo::Shape" --category proto' % __name__)
    debugger.HandleCommand('type synthetic add -l %s.ShapeChildren "dbgviz_demo::Shape" --category proto' % __name__)
    debugger.HandleCommand("type category enable proto")
