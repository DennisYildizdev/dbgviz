# ---------------------------------------------------------------------------
# dbgviz GDB runtime. Everything below is the same for every crate; only the
# two tables above are generated.
#
# The file is loaded either from the `.debug_gdb_scripts` section that
# `#![debugger_visualizer(gdb_script_file = ...)]` embeds, or with `source`.
# ---------------------------------------------------------------------------

import gdb

_MAX_STRING = 4096


def _index_types(types):
    exact, generic = {}, {}
    for spec in types:
        (generic if spec["generic"] else exact)[spec["path"]] = spec
    return exact, generic


_EXACT, _GENERIC = _index_types(DBGVIZ_TYPES)


def _type_name(gdb_type):
    t = gdb_type.strip_typedefs().unqualified()
    return t.name or t.tag or ""


def _spec_for(val):
    name = _type_name(val.type)
    spec = _EXACT.get(name)
    if spec is None and "<" in name:
        spec = _GENERIC.get(name.split("<", 1)[0])
    return spec


def _field_names(val):
    t = val.type.strip_typedefs()
    if t.code not in (gdb.TYPE_CODE_STRUCT, gdb.TYPE_CODE_UNION):
        return []
    return [f.name for f in t.fields() if f.name is not None]


def _deref(val):
    while val.type.strip_typedefs().code in (gdb.TYPE_CODE_PTR, gdb.TYPE_CODE_REF):
        val = val.dereference()
    return val


def _active_variant(val, spec):
    """Returns (variant_name, variant_value_or_None) for a Rust enum value.

    GDB's Python API does not tell which variant of a Rust enum is active,
    but GDB's own Rust printer does, so read the variant name from its raw
    output (`path::Enum::Variant{...}`, with the payload cut short) and then
    pick that member. Field-less enums are plain C-like enums.
    """
    t = val.type.strip_typedefs()
    raw = val.format_string(raw=True, max_depth=1, max_elements=4)
    if t.code == gdb.TYPE_CODE_ENUM:
        return raw.rsplit("::", 1)[-1], None
    prefix = _type_name(val.type) + "::"
    for name in spec["variants"]:
        if raw.startswith(prefix + name):
            rest = raw[len(prefix) + len(name):]
            if not rest or rest[0] in "{( ":
                try:
                    return name, val[name]
                except gdb.error:
                    return name, None
    return raw.rsplit("::", 1)[-1].split("{", 1)[0].split("(", 1)[0], None


def _first_pointer(val, depth=0):
    """Finds the data pointer inside a RawVec-like chain of wrapper structs."""
    t = val.type.strip_typedefs()
    if t.code == gdb.TYPE_CODE_PTR:
        return val
    if t.code != gdb.TYPE_CODE_STRUCT or depth > 8:
        return None
    for f in t.fields():
        if f.name is None or f.name.startswith("_marker"):
            continue
        found = _first_pointer(val[f], depth + 1)
        if found is not None:
            return found
    return None


def _read_utf8(pointer, length):
    length = min(int(length), _MAX_STRING)
    if length <= 0:
        return ""
    data = gdb.selected_inferior().read_memory(int(pointer), length)
    return bytes(data).decode("utf-8", "replace")


def _string_text(val):
    """Text of a String or &str value, or None if it is neither."""
    name = _type_name(val.type)
    fields = _field_names(val)
    if name.startswith("alloc::string::String") and "vec" in fields:
        vec = val["vec"]
        return _read_utf8(_first_pointer(vec["buf"]), vec["len"])
    if name in ("&str", "&mut str") and "data_ptr" in fields:
        return _read_utf8(val["data_ptr"], val["length"])
    return None


def _length(val, depth=0):
    val = _deref(val)
    fields = _field_names(val)
    for name in ("len", "length"):
        if name in fields:
            return int(val[name])
    if "items" in fields and "bucket_mask" in fields:
        return int(val["items"])  # hashbrown's RawTableInner
    if depth < 5:
        for name in ("vec", "base", "table", "map", "inner"):
            if name in fields:
                found = _length(val[name], depth + 1)
                if found is not None:
                    return found
    if val.type.strip_typedefs().code == gdb.TYPE_CODE_ARRAY:
        low, high = val.type.strip_typedefs().range()
        return high - low + 1
    return None


def _resolve(val, path):
    """Follows a placeholder path. Returns (value, None) or (None, text)."""
    for i, member in enumerate(path):
        val = _deref(val)
        if member in _field_names(val):
            val = val[member]
        elif member == "len" and i == len(path) - 1:
            length = _length(val)
            return None, "?" if length is None else str(length)
        else:
            return None, "<no field %s>" % member
    return val, None


def _render(val):
    """Short text for a value inside a summary."""
    try:
        val = _deref(val)
        spec = _spec_for(val)
        if spec is not None:
            text = _summary(val, spec)
            if text is not None:
                return text
        text = _string_text(val)
        if text is not None:
            return text
        t = val.type.strip_typedefs()
        if t.code == gdb.TYPE_CODE_ENUM:
            return val.format_string(raw=True).rsplit("::", 1)[-1]
        if t.code == gdb.TYPE_CODE_BOOL:
            return "true" if bool(val) else "false"
        if t.code == gdb.TYPE_CODE_CHAR:
            return chr(int(val))
        if t.code in (gdb.TYPE_CODE_INT, gdb.TYPE_CODE_FLT):
            return str(val)
        printer = gdb.default_visualizer(val)
        if printer is not None and hasattr(printer, "to_string"):
            result = printer.to_string()
            if isinstance(result, gdb.LazyString):
                result = result.value()
            if result is not None:
                return str(result)
        return val.format_string(pretty_structs=False)
    except Exception as e:  # never break the debugger's own output
        return "<%s>" % e


def _render_template(template, val):
    parts = []
    for segment in template:
        if isinstance(segment, str):
            parts.append(segment)
            continue
        resolved, text = _resolve(val, segment)
        parts.append(text if resolved is None else _render(resolved))
    return "".join(parts)


def _summary(val, spec):
    if spec["kind"] == "struct":
        if spec["summary"] is None:
            return None
        return _render_template(spec["summary"], val)
    name, variant_val = _active_variant(val, spec)
    variant = spec["variants"].get(name)
    if variant is None or variant["summary"] is None or variant_val is None:
        return name
    return _render_template(variant["summary"], variant_val)


class _Printer(object):
    def __init__(self, val, spec):
        self.val = val
        self.spec = spec

    def to_string(self):
        try:
            return _summary(self.val, self.spec)
        except Exception as e:
            return "<dbgviz: %s>" % e

    def _visible(self):
        if self.spec["kind"] == "struct":
            return self.val, self.spec["fields"]
        name, variant_val = _active_variant(self.val, self.spec)
        variant = self.spec["variants"].get(name)
        if variant is None or variant_val is None:
            return None, []
        return variant_val, variant["fields"]

    def children(self):
        owner, fields = self._visible()
        for debug_name, display_name, hidden in fields:
            if not hidden:
                yield display_name, owner[debug_name]


def _lookup(val):
    spec = _spec_for(val)
    if spec is None:
        return None
    return _Printer(val, spec)


_lookup.name = "dbgviz-" + DBGVIZ_CRATE
_lookup.enabled = True


def _register():
    objfile = gdb.current_objfile()
    target = objfile if objfile is not None else gdb.current_progspace()
    for existing in target.pretty_printers:
        if getattr(existing, "name", None) == _lookup.name:
            return
    # Put ours first so a generic Rust printer cannot shadow it.
    target.pretty_printers.insert(0, _lookup)


_register()
