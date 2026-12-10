# ---------------------------------------------------------------------------
# dbgviz LLDB runtime. Everything below is the same for every crate; only the
# two tables above are generated.
#
# Load with `command script import <this file>`, or let `cargo dbgviz lldb`
# load every such file found in your dependency graph. Formatters go into an
# LLDB category named "dbgviz", enabled ahead of rust-lldb's "Rust" category.
# ---------------------------------------------------------------------------

import lldb

_CATEGORY = "dbgviz"
_MAX_STRING = 4096


def _index_types(types):
    exact, generic = {}, {}
    for spec in types:
        (generic if spec["generic"] else exact)[spec["path"]] = spec
    return exact, generic


_EXACT, _GENERIC = _index_types(DBGVIZ_TYPES)


def _type_name(sbtype):
    return sbtype.GetUnqualifiedType().GetCanonicalType().GetName() or ""


def _spec_for(valobj):
    name = _type_name(valobj.GetType())
    spec = _EXACT.get(name)
    if spec is None and "<" in name:
        spec = _GENERIC.get(name.split("<", 1)[0])
    return spec


def _raw(valobj):
    raw = valobj.GetNonSyntheticValue()
    return raw if raw.IsValid() else valobj


def _deref(valobj):
    valobj = _raw(valobj)
    for _ in range(8):
        t = valobj.GetType()
        if t.IsPointerType() or t.IsReferenceType():
            valobj = _raw(valobj.Dereference())
        else:
            break
    return valobj


def _member(valobj, name):
    child = valobj.GetChildMemberWithName(name)
    return child if child.IsValid() else None


def _active_variant(valobj):
    """Returns (variant_name, variant_value_or_None) for a Rust enum value.

    LLDB 18+ shows a data-carrying enum as one `$variants$` member holding a
    `$variant$N` member per variant; each has a `$discr$` and a `value`. The
    variant whose name matches the discriminant is active, and a variant
    without `$discr$` is the niche default. This mirrors rust-lldb's own
    ClangEncodedEnumProvider.
    """
    valobj = _raw(valobj)
    variants = _member(valobj, "$variants$")
    if variants is None:
        # Field-less enum: LLDB reads it as a C-like enumeration.
        return (valobj.GetValue() or "?").rsplit("::", 1)[-1], None
    chosen = None
    default = None
    for i in range(variants.GetNumChildren()):
        variant = variants.GetChildAtIndex(i)
        discr = _member(variant, "$discr$")
        if discr is None:
            default = variant
        elif variant.GetName() == "$variant$%d" % discr.GetValueAsUnsigned():
            chosen = variant
            break
    chosen = chosen or default or variants.GetChildAtIndex(0)
    value = _member(chosen, "value")
    if value is None:
        return "?", None
    name = _type_name(value.GetType()).rsplit("::", 1)[-1]
    return name, _raw(value)


def _read_utf8(pointer, length):
    length = min(int(length), _MAX_STRING)
    if length <= 0:
        return ""
    process = pointer.GetProcess()
    error = lldb.SBError()
    data = process.ReadMemory(pointer.GetValueAsUnsigned(), length, error)
    if not error.Success():
        return "<unreadable>"
    return bytes(data).decode("utf-8", "replace")


def _first_pointer(valobj, depth=0):
    """Finds the data pointer inside a RawVec-like chain of wrapper structs."""
    valobj = _raw(valobj)
    if valobj.GetType().IsPointerType():
        return valobj
    if depth > 8:
        return None
    for i in range(valobj.GetNumChildren()):
        child = valobj.GetChildAtIndex(i)
        if (child.GetName() or "").startswith("_marker"):
            continue
        found = _first_pointer(child, depth + 1)
        if found is not None:
            return found
    return None


def _string_text(valobj):
    """Text of a String or &str value, or None if it is neither."""
    name = _type_name(valobj.GetType())
    if name.startswith("alloc::string::String"):
        vec = _member(valobj, "vec")
        if vec is not None:
            pointer = _first_pointer(_member(vec, "buf"))
            length = _member(vec, "len")
            if pointer is not None and length is not None:
                return _read_utf8(pointer, length.GetValueAsUnsigned())
    if name in ("&str", "&mut str"):
        pointer, length = _member(valobj, "data_ptr"), _member(valobj, "length")
        if pointer is not None and length is not None:
            return _read_utf8(pointer, length.GetValueAsUnsigned())
    return None


def _length(valobj, depth=0):
    valobj = _deref(valobj)
    for name in ("len", "length"):
        child = _member(valobj, name)
        if child is not None:
            return child.GetValueAsUnsigned()
    if _member(valobj, "bucket_mask") is not None and _member(valobj, "items") is not None:
        return _member(valobj, "items").GetValueAsUnsigned()  # hashbrown
    if depth < 5:
        for name in ("vec", "base", "table", "map", "inner"):
            child = _member(valobj, name)
            if child is not None:
                found = _length(child, depth + 1)
                if found is not None:
                    return found
    if valobj.GetType().IsArrayType():
        return valobj.GetNumChildren()
    return None


def _resolve(valobj, path):
    """Follows a placeholder path. Returns (value, None) or (None, text)."""
    for i, name in enumerate(path):
        valobj = _deref(valobj)
        child = _member(valobj, name)
        if child is not None:
            valobj = child
        elif name == "len" and i == len(path) - 1:
            length = _length(valobj)
            return None, "?" if length is None else str(length)
        else:
            return None, "<no field %s>" % name
    return valobj, None


def _render(valobj):
    """Short text for a value inside a summary."""
    try:
        valobj = _deref(valobj)
        spec = _spec_for(valobj)
        if spec is not None:
            text = _summary(valobj, spec)
            if text is not None:
                return text
        text = _string_text(valobj)
        if text is not None:
            return text
        t = valobj.GetType()
        if t.GetTypeClass() == lldb.eTypeClassEnumeration:
            return (valobj.GetValue() or "?").rsplit("::", 1)[-1]
        if t.GetBasicType() in (lldb.eBasicTypeChar32, lldb.eBasicTypeChar16):
            return chr(valobj.GetValueAsUnsigned())
        value = valobj.GetValue()
        if value is not None and t.GetTypeClass() == lldb.eTypeClassBuiltin:
            return value
        # SBValue.GetSyntheticValue only exists from LLDB 19 on.
        synthetic = getattr(valobj, "GetSyntheticValue", None)
        synthetic = synthetic() if synthetic is not None else None
        target = synthetic if synthetic is not None and synthetic.IsValid() else valobj
        summary = target.GetSummary()
        if summary:
            return summary
        return value or t.GetName()
    except Exception as e:  # never break the debugger's own output
        return "<%s>" % e


def _render_template(template, valobj):
    parts = []
    for segment in template:
        if isinstance(segment, str):
            parts.append(segment)
            continue
        resolved, text = _resolve(valobj, segment)
        parts.append(text if resolved is None else _render(resolved))
    return "".join(parts)


def _summary(valobj, spec):
    if spec["kind"] == "struct":
        if spec["summary"] is None:
            return None
        return _render_template(spec["summary"], valobj)
    name, variant_val = _active_variant(valobj)
    variant = spec["variants"].get(name)
    if variant is None or variant["summary"] is None or variant_val is None:
        return name
    return _render_template(variant["summary"], variant_val)


def summary_provider(valobj, internal_dict):
    """LLDB summary function, registered for every generated type."""
    try:
        raw = _raw(valobj)
        spec = _spec_for(raw)
        if spec is None:
            return None
        return _summary(raw, spec)
    except Exception as e:
        return "<dbgviz: %s>" % e


class SyntheticProvider(object):
    """LLDB synthetic children: visible fields, or the active variant's fields."""

    def __init__(self, valobj, internal_dict):
        self.valobj = valobj
        self.children = []
        self.update()

    def update(self):
        self.children = []
        try:
            raw = _raw(self.valobj)
            spec = _spec_for(raw)
            if spec is None:
                return False
            if spec["kind"] == "struct":
                owner, fields = raw, spec["fields"]
            else:
                name, owner = _active_variant(raw)
                variant = spec["variants"].get(name)
                fields = variant["fields"] if variant and owner is not None else []
            for debug_name, display_name, hidden in fields:
                if hidden:
                    continue
                child = _member(owner, debug_name)
                if child is None:
                    continue
                if display_name != debug_name:
                    child = owner.CreateValueFromData(
                        display_name, child.GetData(), child.GetType()
                    )
                self.children.append((display_name, child))
        except Exception:
            self.children = []
        return False

    def num_children(self):
        return len(self.children)

    def has_children(self):
        return bool(self.children)

    def get_child_index(self, name):
        for i, (child_name, _) in enumerate(self.children):
            if child_name == name:
                return i
        return -1

    def get_child_at_index(self, index):
        if 0 <= index < len(self.children):
            return self.children[index][1]
        return None


def _regex(spec):
    path = spec["path"].replace(".", "\\.")
    return "^%s<.+>$" % path if spec["generic"] else "^%s$" % path


def _adds_nothing(spec):
    """A field-less enum without summaries: LLDB already shows its value."""
    if spec["kind"] != "enum":
        return False
    return all(not v["fields"] and v["summary"] is None for v in spec["variants"].values())


def __lldb_init_module(debugger, internal_dict):
    module = __name__
    for spec in DBGVIZ_TYPES:
        if _adds_nothing(spec):
            continue
        regex = _regex(spec)
        debugger.HandleCommand(
            'type synthetic add -l %s.SyntheticProvider -x "%s" --category %s'
            % (module, regex, _CATEGORY)
        )
        debugger.HandleCommand(
            'type summary add -F %s.summary_provider -e -x "%s" --category %s'
            % (module, regex, _CATEGORY)
        )
    # Enabling a category puts it ahead of the ones enabled before it, so this
    # runs after rust-lldb has enabled "Rust".
    debugger.HandleCommand("type category enable %s" % _CATEGORY)
