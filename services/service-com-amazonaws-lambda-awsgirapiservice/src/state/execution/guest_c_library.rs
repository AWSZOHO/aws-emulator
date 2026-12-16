// SPDX-License-Identifier: CC0-1.0

//! The FOREIGN-FUNCTION half of this runtime's standard library: the `ctypes` package a Python
//! handler imports, and the C library of the execution environment it calls into.
//!
//! A `python3.x` runtime is a promise about an interpreter AND about the standard library that
//! comes with it: a handler whose module body says `import ctypes` imports cleanly on the
//! runtime it was written for — and so does every library that imports it on the way up, which
//! is most native bindings and several modules of the library itself. On a managed runtime that
//! module is a binding onto the C library of the sandbox the function runs in, so
//! `CDLL(None).strlen(b"hello")` really answers `5`.
//!
//! The execution environment this emulator runs a handler in is an EMULATED one — its
//! filesystem, its programs and its processes are this crate's own ([`super::guest_mount`],
//! [`super::guest_child_process`]) — so its C library is this module's own too, and the calls
//! below are performed over an address space held here. The HOST's own libraries are not
//! reachable: nothing is opened, no symbol of this process is resolved and no native code is
//! loaded, which is why this module supplies the interface in Python on the import path instead
//! of registering a `_ctypes` extension (see `super::python`'s allow-list, which deliberately
//! registers none).
//!
//! What is this module's own:
//!
//! * the `ctypes` package — the simple C data types, arrays, structures, unions, pointers,
//!   buffers, `CDLL`/`cdll`, function pointers with their `argtypes`/`restype`/`errcheck`
//!   conversions, `CFUNCTYPE` callbacks, `byref`/`addressof`/`cast`/`sizeof`/`alignment`,
//!   `memmove`/`memset`/`string_at`, and the `errno` the calls report through — plus
//!   `ctypes.util.find_library`, the way a program asks for a library by its soname;
//! * the ADDRESS SPACE those calls read and write: one arena per execution environment, with
//!   `malloc`/`calloc`/`realloc`/`free` over it. Every access is bounds-checked, so a pointer
//!   outside it raises where a real process would fault, and the arena itself is bounded, so a
//!   handler cannot turn an allocation into an unbounded one;
//! * the FUNCTIONS of the C library itself — the string, memory, character-class, conversion,
//!   allocation, searching, time and mathematics functions the C standard and POSIX
//!   document — each computed over that address space by the code here. No answer is
//!   memorised: `strlen` counts the bytes the caller stored, `qsort` really orders the block
//!   with the caller's own comparison function, and a conversion that overflows reports the
//!   `errno` the standard states for it. The VARIABLES of the environment are not among them:
//!   a program reads those through the operating-system module of this runtime, which answers
//!   the invocation's own ([`super::host_posix`]), and nothing here reaches an environment at
//!   all.
//!
//! What it deliberately is NOT: a loader. A library this environment does not have — a shared
//! object a deployment package or a layer ships, a path of the host — is reported as a loader
//! reports one it cannot open, rather than answered by something nothing loaded. The symbols it
//! does answer are the ones named here, and a name absent from that set is the `AttributeError`
//! a lookup that resolved nothing raises.

use super::package::PackageModule;

/// The modules of the standard library this half of the runtime supplies: the `ctypes` package
/// and the library-name resolution beside it.
///
/// Resolved before the frozen standard library and after the deployment package's own entries,
/// so this IS the `ctypes` a handler imports, and a package shipping its own still wins.
#[must_use]
pub fn runtime_stdlib_modules() -> Vec<PackageModule> {
    [
        ("ctypes/__init__.py", CTYPES_SOURCE),
        ("ctypes/util.py", CTYPES_UTIL_SOURCE),
    ]
    .into_iter()
    .map(|(path, source)| PackageModule {
        path: path.to_string(),
        source: source.to_string(),
    })
    .collect()
}

/// `ctypes`: the C data types, the library objects and the calls themselves.
const CTYPES_SOURCE: &str = r##""""The C library of this execution environment, and the interface onto it.

``ctypes`` is a binding: its data types describe what C sees of a value, and a library object
resolves a symbol and calls it. Both halves are here, because the execution environment a
function runs in is this emulator's own — its filesystem, its programs and its processes are
served in this process — so its C library is served here too, over an address space this module
holds. Nothing of the host is opened, loaded or resolved.
"""

import errno as _errno
import functools as _functools
import math as _math
import os as _os
import re as _re
import struct as _struct
import time as _time

__all__ = [
    "ARRAY",
    "Array",
    "ArgumentError",
    "BigEndianStructure",
    "CDLL",
    "CFUNCTYPE",
    "DEFAULT_MODE",
    "LibraryLoader",
    "LittleEndianStructure",
    "POINTER",
    "PYFUNCTYPE",
    "PyDLL",
    "RTLD_GLOBAL",
    "RTLD_LOCAL",
    "Structure",
    "Union",
    "addressof",
    "alignment",
    "byref",
    "c_bool",
    "c_byte",
    "c_char",
    "c_char_p",
    "c_double",
    "c_float",
    "c_int",
    "c_int8",
    "c_int16",
    "c_int32",
    "c_int64",
    "c_long",
    "c_longdouble",
    "c_longlong",
    "c_short",
    "c_size_t",
    "c_ssize_t",
    "c_ubyte",
    "c_uint",
    "c_uint8",
    "c_uint16",
    "c_uint32",
    "c_uint64",
    "c_ulong",
    "c_ulonglong",
    "c_ushort",
    "c_void_p",
    "c_wchar",
    "c_wchar_p",
    "cast",
    "cdll",
    "create_string_buffer",
    "create_unicode_buffer",
    "get_errno",
    "memmove",
    "memset",
    "pointer",
    "pydll",
    "set_errno",
    "sizeof",
    "string_at",
    "wstring_at",
]

# The byte order and the data model of the execution environment: both instruction set
# architectures a function's ``Architectures`` may name (x86_64 and arm64) are little-endian and
# 64-bit, so a pointer, a ``long`` and a ``size_t`` are eight bytes and a ``wchar_t`` is four.
_ORDER = "<"

# The flags a loader takes. Nothing is loaded here, so they are values a program passes through
# rather than switches of this interface.
RTLD_LOCAL = 0
RTLD_GLOBAL = 256
DEFAULT_MODE = RTLD_LOCAL


class ArgumentError(Exception):
    """An argument that cannot be converted to what the called function declares."""


# --------------------------------------------------------------------------------------
# The ADDRESS SPACE a call of this environment's C library reads and writes.
#
# One arena per execution environment, addressed from ``_BASE`` so that address zero is NULL and
# nothing else. Every read and write is bounds-checked against it: a pointer outside the arena
# raises instead of reaching memory of this process, which is the one place this interface
# cannot behave as a real process does — there a stray pointer faults.
# --------------------------------------------------------------------------------------

_BASE = 0x1000
_LIMIT = 64 * 1024 * 1024
_MEMORY = bytearray()
_LIVE = {}
_FREE = []


def _allocate(size):
    """Hand out ``size`` bytes of the arena, zeroed, or 0 when it cannot be grown."""
    size = int(size)
    if size < 0:
        raise ValueError("a negative size cannot be allocated")
    size = size or 1
    for index in range(len(_FREE)):
        address, held = _FREE[index]
        if held >= size:
            del _FREE[index]
            if held > size:
                _FREE.append((address + size, held - size))
            _LIVE[address] = size
            start = address - _BASE
            _MEMORY[start:start + size] = bytes(size)
            return address
    if len(_MEMORY) + size > _LIMIT:
        return 0
    address = _BASE + len(_MEMORY)
    _MEMORY.extend(bytes(size))
    _LIVE[address] = size
    return address


def _release(address):
    """Give a block back, so a later allocation can take it."""
    address = int(address)
    size = _LIVE.pop(address, None)
    if size is None:
        return
    start = address - _BASE
    _MEMORY[start:start + size] = bytes(size)
    _FREE.append((address, size))


def _span(address, length):
    """The arena offset of ``length`` bytes at ``address``, refusing anything outside it."""
    address = int(address)
    length = int(length)
    if address == 0:
        raise ValueError("NULL pointer access")
    start = address - _BASE
    if length < 0 or start < 0 or start + length > len(_MEMORY):
        raise ValueError(
            "the address 0x%x is outside the address space of this execution environment"
            % (address,)
        )
    return start


def _read(address, length):
    start = _span(address, length)
    return bytes(_MEMORY[start:start + length])


def _write(address, data):
    start = _span(address, len(data))
    _MEMORY[start:start + len(data)] = data


def _read_string(address, limit=-1):
    """The NUL-terminated bytes at ``address``, at most ``limit`` of them when one is given."""
    start = _span(address, 0)
    stop = len(_MEMORY) if limit is None or limit < 0 else min(len(_MEMORY), start + int(limit))
    end = _MEMORY.find(b"\x00", start, stop)
    if end < 0:
        if limit is None or limit < 0:
            raise ValueError(
                "the string at 0x%x is not terminated inside this address space" % (address,)
            )
        end = stop
    return bytes(_MEMORY[start:end])


# The ``errno`` the last call set, which ``get_errno`` reports. A call that succeeds leaves it
# alone, exactly as a C call does.
_ERRNO = [0]


def get_errno():
    """The value of ``errno`` as the last call left it."""
    return _ERRNO[0]


def set_errno(value):
    """Set ``errno``, answering what it was."""
    held = _ERRNO[0]
    _ERRNO[0] = int(value)
    return held


# --------------------------------------------------------------------------------------
# The DATA TYPES: what C sees of a value, and where this interface keeps it.
#
# Every instance owns a block of the arena, so its address is a real address: a function may
# write through it, a structure field is a view into its parent's block, and ``byref`` hands
# over the address rather than a copy.
# --------------------------------------------------------------------------------------

# Each ctypes type code, and the ``struct`` code that lays it out in this data model.
_FORMATS = {
    "c": "c",
    "b": "b",
    "B": "B",
    "?": "?",
    "h": "h",
    "H": "H",
    "i": "i",
    "I": "I",
    "l": "q",
    "L": "Q",
    "q": "q",
    "Q": "Q",
    "f": "f",
    "d": "d",
    "g": "d",
    "n": "q",
    "N": "Q",
    "P": "Q",
    "z": "Q",
    "Z": "Q",
    "u": "I",
}

# The codes that hold an INTEGER, which is what a C conversion truncates to the declared width
# rather than refusing.
_INTEGERS = frozenset("bBhHiIlLqQnNPzZ")


def _narrow(code, value):
    """``value`` as the integer of that width really holds it: C truncates, it does not refuse."""
    bits = _struct.calcsize(_ORDER + _FORMATS[code]) * 8
    held = int(value) & ((1 << bits) - 1)
    if _FORMATS[code].islower() and held >= 1 << (bits - 1):
        held -= 1 << bits
    return held


class _CDataType(type):
    """The type of every ctypes type: multiplying one makes an array type of it."""

    def __init__(cls, name, bases, namespace):
        type.__init__(cls, name, bases, namespace)
        code = namespace.get("_type_")
        if isinstance(code, str) and code in _FORMATS and "_size_" not in namespace:
            cls._size_ = _struct.calcsize(_ORDER + _FORMATS[code])
            cls._alignment_ = cls._size_

    def __mul__(cls, count):
        return ARRAY(cls, count)

    def __rmul__(cls, count):
        return ARRAY(cls, count)


class _CData(metaclass=_CDataType):
    """A value C can see: a block of the arena, and the type that reads it."""

    _size_ = 0
    _alignment_ = 1

    def __init__(self):
        self._hold_ = None
        self._keep_ = []
        self._owned_ = False
        address = _allocate(type(self)._size_)
        if address == 0:
            raise MemoryError("the address space of this execution environment is full")
        self._address_ = address
        self._owned_ = True

    @classmethod
    def _view_(cls, address, hold):
        """This type read AT ``address``, inside the storage of ``hold``, which owns it."""
        held = cls.__new__(cls)
        held._address_ = int(address)
        held._owned_ = False
        held._hold_ = hold
        held._keep_ = []
        return held

    @classmethod
    def from_address(cls, address):
        """This type read at an address the caller already holds."""
        return cls._view_(address, None)

    @classmethod
    def from_buffer_copy(cls, source, offset=0):
        """This type over a COPY of the bytes handed over."""
        held = cls()
        data = bytes(source)[int(offset):int(offset) + cls._size_]
        _write(held._address_, data + bytes(cls._size_ - len(data)))
        return held

    @property
    def _b_base_(self):
        return self._hold_

    def _keeper_(self):
        """The object that OWNS this storage: a field keeps its buffers with its structure."""
        held = self
        while held._hold_ is not None:
            held = held._hold_
        return held

    def _hold_bytes_(self, data):
        """Put ``data`` in the arena and keep it for as long as the owning object lives."""
        address = _allocate(len(data))
        if address == 0:
            raise MemoryError("the address space of this execution environment is full")
        _write(address, data)
        self._keeper_()._keep_.append(address)
        return address

    def __del__(self):
        try:
            if self._owned_:
                self._owned_ = False
                _release(self._address_)
            for address in self._keep_:
                _release(address)
            self._keep_ = []
        except Exception:
            pass


class _SimpleCData(_CData):
    """One scalar C value, read and written through ``value``."""

    _type_ = "i"

    def __init__(self, value=None):
        _CData.__init__(self)
        if value is not None:
            self.value = value

    @classmethod
    def _decode_(cls, data):
        return _struct.unpack(_ORDER + _FORMATS[cls._type_], data)[0]

    @classmethod
    def _encode_(cls, value):
        code = cls._type_
        if code in _INTEGERS:
            value = _narrow(code, value)
        return _struct.pack(_ORDER + _FORMATS[code], value)

    def _load_(self):
        return type(self)._decode_(_read(self._address_, type(self)._size_))

    def _store_(self, value):
        _write(self._address_, type(self)._encode_(value))

    @property
    def value(self):
        return self._load_()

    @value.setter
    def value(self, value):
        self._store_(value)

    def __repr__(self):
        return "%s(%r)" % (type(self).__name__, self.value)


class c_bool(_SimpleCData):
    _type_ = "?"


class c_char(_SimpleCData):
    _type_ = "c"


class c_byte(_SimpleCData):
    _type_ = "b"


class c_ubyte(_SimpleCData):
    _type_ = "B"


class c_short(_SimpleCData):
    _type_ = "h"


class c_ushort(_SimpleCData):
    _type_ = "H"


class c_int(_SimpleCData):
    _type_ = "i"


class c_uint(_SimpleCData):
    _type_ = "I"


class c_long(_SimpleCData):
    _type_ = "l"


class c_ulong(_SimpleCData):
    _type_ = "L"


class c_longlong(_SimpleCData):
    _type_ = "q"


class c_ulonglong(_SimpleCData):
    _type_ = "Q"


class c_size_t(_SimpleCData):
    _type_ = "N"


class c_ssize_t(_SimpleCData):
    _type_ = "n"


class c_float(_SimpleCData):
    _type_ = "f"


class c_double(_SimpleCData):
    _type_ = "d"


class c_longdouble(_SimpleCData):
    """The widest floating-point type of this data model.

    Its SIZE and ALIGNMENT are the ones the 64-bit ABIs of this environment's architectures give
    a `long double` (sixteen bytes, sixteen-byte aligned), so a structure that carries one is
    laid out as C lays it out; the VALUE is kept to the precision this environment computes in,
    which is a double's, in the first eight of those bytes.
    """

    _type_ = "g"
    _size_ = 16
    _alignment_ = 16

    def _load_(self):
        return _struct.unpack(_ORDER + "d", _read(self._address_, 8))[0]

    def _store_(self, value):
        _write(self._address_, _struct.pack(_ORDER + "d", float(value)))


# The fixed-width names, which are the same types under the names the language's own headers
# give them in this data model.
c_int8 = c_byte
c_uint8 = c_ubyte
c_int16 = c_short
c_uint16 = c_ushort
c_int32 = c_int
c_uint32 = c_uint
c_int64 = c_longlong
c_uint64 = c_ulonglong


class c_wchar(_SimpleCData):
    _type_ = "u"

    def _load_(self):
        return chr(_struct.unpack(_ORDER + "I", _read(self._address_, 4))[0])

    def _store_(self, value):
        _write(self._address_, _struct.pack(_ORDER + "I", ord(value)))


class _PointerValue(_SimpleCData):
    """A C value that IS an address: what it points at is read through the arena."""

    _type_ = "P"

    def _address_value_(self):
        return _struct.unpack(_ORDER + "Q", _read(self._address_, 8))[0]

    def _store_address_(self, address):
        _write(self._address_, _struct.pack(_ORDER + "Q", int(address)))

    def __bool__(self):
        return self._address_value_() != 0


class c_void_p(_PointerValue):
    _type_ = "P"

    def _load_(self):
        address = self._address_value_()
        return None if address == 0 else address

    def _store_(self, value):
        self._store_address_(_pointer_argument(value))


class c_char_p(_PointerValue):
    _type_ = "z"

    def _load_(self):
        address = self._address_value_()
        return None if address == 0 else _read_string(address)

    def _store_(self, value):
        if value is None:
            self._store_address_(0)
        elif isinstance(value, bytes):
            self._store_address_(self._hold_bytes_(value + b"\x00"))
        else:
            self._store_address_(_pointer_argument(value))


class c_wchar_p(_PointerValue):
    _type_ = "Z"

    def _load_(self):
        address = self._address_value_()
        return None if address == 0 else _read_wide_string(address)

    def _store_(self, value):
        if value is None:
            self._store_address_(0)
        elif isinstance(value, str):
            self._store_address_(self._hold_bytes_(value.encode("utf-32-le") + bytes(4)))
        else:
            self._store_address_(_pointer_argument(value))


def _read_wide_string(address):
    """The NUL-terminated wide string at ``address``, four bytes to the character."""
    out = []
    while True:
        code = _struct.unpack(_ORDER + "I", _read(address, 4))[0]
        if code == 0:
            return "".join(out)
        out.append(chr(code))
        address += 4


# --------------------------------------------------------------------------------------
# Arrays, structures, unions and pointers.
# --------------------------------------------------------------------------------------


class Array(_CData):
    """``_length_`` values of one type, laid out end to end."""

    _type_ = c_char
    _length_ = 0

    def __init__(self, *values):
        _CData.__init__(self)
        for index, value in enumerate(values):
            self[index] = value

    def __len__(self):
        return type(self)._length_

    def __iter__(self):
        for index in range(type(self)._length_):
            yield self[index]

    def _item_address_(self, index):
        length = type(self)._length_
        index = int(index)
        if index < 0:
            index += length
        if index < 0 or index >= length:
            raise IndexError("invalid index")
        return self._address_ + index * type(self)._type_._size_

    def __getitem__(self, index):
        if isinstance(index, slice):
            return [self[one] for one in range(*index.indices(len(self)))]
        return _read_member(type(self)._type_, self._item_address_(index), self)

    def __setitem__(self, index, value):
        if isinstance(index, slice):
            held = list(value)
            for offset, one in enumerate(range(*index.indices(len(self)))):
                self[one] = held[offset]
            return
        _write_member(type(self)._type_, self._item_address_(index), self, value)

    @property
    def raw(self):
        """Every byte of a byte array, terminator and padding included."""
        if type(self)._type_ is not c_char:
            raise AttributeError("raw")
        return _read(self._address_, type(self)._size_)

    @raw.setter
    def raw(self, data):
        if type(self)._type_ is not c_char:
            raise AttributeError("raw")
        data = bytes(data)
        if len(data) > type(self)._size_:
            raise ValueError("byte string too long")
        _write(self._address_, data)

    @property
    def value(self):
        """A byte array up to its terminator, or a wide-character array as the string it is."""
        if type(self)._type_ is c_char:
            return _read_string(self._address_, type(self)._size_)
        if type(self)._type_ is c_wchar:
            return _read_wide_string(self._address_)
        raise AttributeError("value")

    @value.setter
    def value(self, data):
        if type(self)._type_ is c_wchar:
            held = str(data).encode("utf-32-le")
            if len(held) > type(self)._size_:
                raise ValueError("string too long")
            _write(self._address_, held + bytes(type(self)._size_ - len(held)))
            return
        if type(self)._type_ is not c_char:
            raise AttributeError("value")
        held = bytes(data)
        if len(held) > type(self)._size_:
            raise ValueError("byte string too long")
        _write(self._address_, held + bytes(type(self)._size_ - len(held)))


_ARRAYS = {}

# How many derived types are remembered, so that the same declaration answers the same type.
# A program that derives types from its input cannot grow that memory without bound: past this
# many, a derivation answers a type of its own instead of being remembered.
_TYPE_MEMORY = 4096


def ARRAY(itemtype, count):
    """The array type of ``count`` values of ``itemtype``, which ``itemtype * count`` makes."""
    count = int(count)
    if count < 0:
        raise ValueError("an array cannot have a negative length")
    key = (itemtype, count)
    held = _ARRAYS.get(key)
    if held is None:
        held = _CDataType(
            "%s_Array_%d" % (itemtype.__name__, count),
            (Array,),
            {
                "_type_": itemtype,
                "_length_": count,
                "_size_": itemtype._size_ * count,
                "_alignment_": itemtype._alignment_,
            },
        )
        if len(_ARRAYS) < _TYPE_MEMORY:
            _ARRAYS[key] = held
    return held


def _read_member(itemtype, address, hold):
    """One member of an aggregate: a scalar as its value, anything else as a view."""
    held = itemtype._view_(address, hold)
    if issubclass(itemtype, _SimpleCData):
        return held.value
    return held


def _write_member(itemtype, address, hold, value):
    """Write one member of an aggregate, as the type of that member."""
    if issubclass(itemtype, _SimpleCData):
        itemtype._view_(address, hold).value = value
        return
    if isinstance(value, itemtype):
        _write(address, _read(value._address_, itemtype._size_))
        return
    if isinstance(value, (bytes, bytearray)) and issubclass(itemtype, Array):
        data = bytes(value)
        if len(data) > itemtype._size_:
            raise ValueError("byte string too long")
        _write(address, data + bytes(itemtype._size_ - len(data)))
        return
    raise TypeError(
        "expected %s instance instead of %s" % (itemtype.__name__, type(value).__name__)
    )


class _Field:
    """One member of a structure or a union: its type, and where it sits in the block."""

    def __init__(self, name, itemtype, offset):
        self._name = name
        self._type = itemtype
        self._offset = offset

    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        return _read_member(self._type, instance._address_ + self._offset, instance)

    def __set__(self, instance, value):
        _write_member(self._type, instance._address_ + self._offset, instance, value)


class _AggregateType(_CDataType):
    """The type of a structure or a union: it lays out ``_fields_`` when the class is made."""

    def __init__(cls, name, bases, namespace):
        _CDataType.__init__(cls, name, bases, namespace)
        fields = namespace.get("_fields_")
        if fields is not None:
            cls._lay_out_(fields)


class _Aggregate(_CData, metaclass=_AggregateType):
    """What a structure and a union share: named members over one block."""

    _members_ = ()

    def __init__(self, *values, **named):
        _CData.__init__(self)
        members = type(self)._members_
        if len(values) > len(members):
            raise TypeError("too many initializers")
        for (name, _itemtype, _offset), value in zip(members, values):
            setattr(self, name, value)
        for name, value in named.items():
            setattr(self, name, value)

    @classmethod
    def _member_(cls, entry):
        if len(entry) > 2:
            raise TypeError("this interface does not lay out bit fields")
        return entry[0], entry[1]


class Structure(_Aggregate):
    """A C structure: its members in order, each at its own naturally aligned offset."""

    @classmethod
    def _lay_out_(cls, fields):
        pack = int(getattr(cls, "_pack_", 0) or 0)
        offset = 0
        alignment = 1
        members = []
        for entry in fields:
            name, itemtype = cls._member_(entry)
            held = itemtype._alignment_
            if pack:
                held = min(held, pack)
            offset = ((offset + held - 1) // held) * held
            setattr(cls, name, _Field(name, itemtype, offset))
            members.append((name, itemtype, offset))
            offset += itemtype._size_
            alignment = max(alignment, held)
        cls._alignment_ = alignment
        cls._size_ = ((offset + alignment - 1) // alignment) * alignment
        cls._members_ = tuple(members)


class Union(_Aggregate):
    """A C union: every member at offset zero, the block as large as the largest."""

    @classmethod
    def _lay_out_(cls, fields):
        size = 0
        alignment = 1
        members = []
        for entry in fields:
            name, itemtype = cls._member_(entry)
            setattr(cls, name, _Field(name, itemtype, 0))
            members.append((name, itemtype, 0))
            size = max(size, itemtype._size_)
            alignment = max(alignment, itemtype._alignment_)
        cls._alignment_ = alignment
        cls._size_ = ((size + alignment - 1) // alignment) * alignment
        cls._members_ = tuple(members)


# A structure laid out in this environment's own byte order, which is what ``Structure`` is.
LittleEndianStructure = Structure


class BigEndianStructure(Structure):
    """A structure whose scalars are stored most significant byte first.

    This environment is little-endian and this interface lays every scalar out in the order the
    environment itself uses, so a structure declared the other way round is refused where it is
    declared rather than laid out in the wrong order.
    """

    @classmethod
    def _lay_out_(cls, fields):
        raise TypeError(
            "this execution environment lays structures out least significant byte first"
        )


class _Pointer(_PointerValue):
    """A pointer to one type: ``contents`` is what it points at."""

    _type_ = "P"
    _pointee_ = None

    def __init__(self, held=None):
        _CData.__init__(self)
        if held is not None:
            self.contents = held

    @property
    def contents(self):
        address = self._address_value_()
        if address == 0:
            raise ValueError("NULL pointer access")
        return type(self)._pointee_._view_(address, self)

    @contents.setter
    def contents(self, held):
        self._store_address_(held._address_)
        self._pointed_ = held

    def __getitem__(self, index):
        itemtype = type(self)._pointee_
        return _read_member(itemtype, self._address_value_() + int(index) * itemtype._size_, self)

    def __setitem__(self, index, value):
        itemtype = type(self)._pointee_
        _write_member(
            itemtype, self._address_value_() + int(index) * itemtype._size_, self, value
        )


_POINTERS = {}


def POINTER(itemtype):
    """The pointer type to ``itemtype``."""
    held = _POINTERS.get(itemtype)
    if held is None:
        held = _CDataType(
            "LP_%s" % (itemtype.__name__,),
            (_Pointer,),
            {"_type_": "P", "_pointee_": itemtype},
        )
        if len(_POINTERS) < _TYPE_MEMORY:
            _POINTERS[itemtype] = held
    return held


def pointer(held):
    """A pointer to the object ``held``."""
    return POINTER(type(held))(held)


class _ByRef:
    """What ``byref`` hands over: the address of an object, without a pointer object."""

    def __init__(self, held, offset=0):
        self._obj = held
        self._address_ = held._address_ + int(offset)


def byref(held, offset=0):
    """The address of ``held``, for a parameter that takes a pointer to it."""
    if not isinstance(held, _CData):
        raise TypeError("byref() argument must be a ctypes instance, not %r" % (type(held),))
    return _ByRef(held, offset)


def addressof(held):
    """The address of the block ``held`` occupies."""
    if not isinstance(held, _CData):
        raise TypeError("invalid type")
    return held._address_


def sizeof(held):
    """How many bytes a type, or the type of an instance, occupies."""
    if isinstance(held, type):
        return held._size_
    if isinstance(held, _CData):
        return type(held)._size_
    raise TypeError("this type has no size")


def alignment(held):
    """The alignment a type requires."""
    if isinstance(held, type):
        return held._alignment_
    if isinstance(held, _CData):
        return type(held)._alignment_
    raise TypeError("this type has no alignment")


def cast(held, totype):
    """The same address, read as ``totype``."""
    address = _pointer_argument(held)
    if issubclass(totype, _PointerValue):
        made = totype()
        made._store_address_(address)
        return made
    return totype.from_address(address)


def create_string_buffer(init, size=None):
    """A writable block of bytes, as a C program allocates one."""
    if isinstance(init, int):
        return (c_char * init)()
    if isinstance(init, (bytes, bytearray)):
        init = bytes(init)
        if size is None:
            size = len(init) + 1
        if size < len(init):
            raise ValueError("byte string too long")
        buffer = (c_char * size)()
        _write(buffer._address_, init)
        return buffer
    raise TypeError("a buffer is made from a size or from bytes")


def create_unicode_buffer(init, size=None):
    """The same, for wide characters."""
    if isinstance(init, int):
        return (c_wchar * init)()
    if isinstance(init, str):
        if size is None:
            size = len(init) + 1
        if size < len(init):
            raise ValueError("string too long")
        buffer = (c_wchar * size)()
        _write(buffer._address_, init.encode("utf-32-le"))
        return buffer
    raise TypeError("a buffer is made from a size or from a string")


def string_at(address, size=-1):
    """The bytes at ``address``: the whole NUL-terminated string, or ``size`` of them."""
    if size is None or size < 0:
        return _read_string(address)
    return _read(address, size)


def wstring_at(address, size=-1):
    """The same, for wide characters."""
    if size is None or size < 0:
        return _read_wide_string(address)
    return _read(address, int(size) * 4).decode("utf-32-le")


def memmove(destination, source, count):
    """``memmove``, reached as the module function ``ctypes`` publishes it as."""
    if isinstance(source, (bytes, bytearray)):
        # Bytes of the caller's own are copied through a block of the arena that lives for as
        # long as the call does, which is what a pointer to them can be.
        temporaries = []
        try:
            held = _temporary(bytes(source), temporaries)
            return _c_memmove(_pointer_argument(destination), held, count)
        finally:
            for address in temporaries:
                _release(address)
    return _c_memmove(_pointer_argument(destination), _pointer_argument(source), count)


def memset(destination, value, count):
    """``memset``, reached the same way."""
    return _c_memset(_pointer_argument(destination), value, count)


def _pointer_argument(value):
    """The ADDRESS a value stands for, for a parameter that takes a pointer."""
    if value is None:
        return 0
    if isinstance(value, bool):
        raise TypeError("a boolean is no address")
    if isinstance(value, int):
        return value
    if isinstance(value, _ByRef):
        return value._address_
    if isinstance(value, _PointerValue):
        return value._address_value_()
    if isinstance(value, _CData):
        return value._address_
    raise TypeError("cannot be converted to an address: %s" % (type(value).__name__,))


# --------------------------------------------------------------------------------------
# CALLBACKS: a function of the caller's own that the library calls back into.
# --------------------------------------------------------------------------------------

_CALLBACKS = {}
_CALLBACK_TYPES = {}

# How many function pointers onto the caller's own callables may stand at once. Each one costs a
# slot of the arena and an entry here, so the count is bounded the way the derived types are.
_MAX_CALLBACKS = _TYPE_MEMORY


class _CallbackBase(_PointerValue):
    """A function pointer onto a Python callable, as ``CFUNCTYPE`` makes one."""

    _type_ = "P"
    _restype_ = None
    _argtypes_ = ()

    def __init__(self, callable_=None):
        _CData.__init__(self)
        self._callable_ = callable_
        if callable_ is None:
            self._store_address_(0)
            return
        if len(_CALLBACKS) >= _MAX_CALLBACKS:
            raise MemoryError(
                "this execution environment holds no more function pointers at once"
            )
        # The callable is reached by ADDRESS, so it needs one of its own: a block of the arena
        # nothing else can be handed out, which is what a function pointer is here. It is kept
        # with this object, so the block goes back when the object does.
        slot = _allocate(1)
        if slot == 0:
            raise MemoryError("the address space of this execution environment is full")
        _CALLBACKS[slot] = (callable_, type(self)._restype_, type(self)._argtypes_)
        self._keep_.append(slot)
        self._store_address_(slot)

    def __del__(self):
        # The slot is the caller's for as long as this object is: once it is gone, so is the
        # function pointer that named it, and `_CData.__del__` gives the block itself back.
        try:
            _CALLBACKS.pop(self._address_value_(), None)
        except Exception:
            pass
        _CData.__del__(self)

    def __call__(self, *args):
        return self._callable_(*args)


def CFUNCTYPE(restype, *argtypes, **named):
    """The type of a C function pointer with that return type and those parameters."""
    key = (restype, argtypes)
    held = _CALLBACK_TYPES.get(key)
    if held is None:
        held = _CDataType(
            "CFunctionType",
            (_CallbackBase,),
            {"_type_": "P", "_restype_": restype, "_argtypes_": tuple(argtypes)},
        )
        if len(_CALLBACK_TYPES) < _TYPE_MEMORY:
            _CALLBACK_TYPES[key] = held
    return held


PYFUNCTYPE = CFUNCTYPE


def _call_back(address, addresses):
    """Call the caller's own function at ``address`` with those pointer arguments."""
    held = _CALLBACKS.get(int(address))
    if held is None:
        raise ValueError("0x%x is no function of this interface" % (int(address),))
    callable_, restype, argtypes = held
    args = []
    for index, value in enumerate(addresses):
        argtype = argtypes[index] if index < len(argtypes) else None
        if argtype is None:
            args.append(value)
        elif issubclass(argtype, _PointerValue):
            made = argtype()
            made._store_address_(value)
            args.append(made)
        else:
            args.append(argtype.from_address(value))
    answered = callable_(*args)
    if answered is None:
        return 0
    if isinstance(answered, _SimpleCData):
        return answered.value
    return answered


# --------------------------------------------------------------------------------------
# The C LIBRARY of this execution environment.
#
# Each function below is the one the C standard or POSIX documents, computed over the arena
# above. Sources: ISO C's string, character-class, conversion, allocation and searching
# functions, its mathematics library, and the POSIX pages for the time ones. Nothing is
# memorised: every answer is read out of what the caller stored.
# --------------------------------------------------------------------------------------


def _difference(left, right):
    """The C comparison of two NUL-terminated strings: the first differing byte."""
    size = min(len(left), len(right))
    for index in range(size):
        if left[index] != right[index]:
            return left[index] - right[index]
    if len(left) == len(right):
        return 0
    # The shorter string has its terminator where the longer one still has a byte.
    return -right[size] if len(left) < len(right) else left[size]


def _c_strlen(pointer_):
    return len(_read_string(pointer_))


def _c_strnlen(pointer_, limit):
    return len(_read_string(pointer_, limit))


def _c_strcmp(left, right):
    return _difference(_read_string(left), _read_string(right))


def _c_strncmp(left, right, count):
    count = int(count)
    return _difference(_read_string(left, count), _read_string(right, count))


def _c_strcasecmp(left, right):
    return _difference(_read_string(left).lower(), _read_string(right).lower())


def _c_strncasecmp(left, right, count):
    count = int(count)
    return _difference(_read_string(left, count).lower(), _read_string(right, count).lower())


def _c_strcpy(destination, source):
    _write(destination, _read_string(source) + b"\x00")
    return destination


def _c_strncpy(destination, source, count):
    count = int(count)
    # The destination is bounded BEFORE anything the size of `count` is built, so a count
    # outside this address space is the refusal it is rather than an allocation first.
    start = _span(destination, count)
    data = _read_string(source)[:count]
    _MEMORY[start:start + count] = data + bytes(count - len(data))
    return destination


def _c_strcat(destination, source):
    held = _read_string(destination)
    _write(destination + len(held), _read_string(source) + b"\x00")
    return destination


def _c_strncat(destination, source, count):
    held = _read_string(destination)
    _write(destination + len(held), _read_string(source)[:int(count)] + b"\x00")
    return destination


def _c_strchr(pointer_, character):
    held = _read_string(pointer_)
    wanted = int(character) & 0xFF
    if wanted == 0:
        return pointer_ + len(held)
    found = held.find(bytes([wanted]))
    return 0 if found < 0 else pointer_ + found


def _c_strrchr(pointer_, character):
    held = _read_string(pointer_)
    wanted = int(character) & 0xFF
    if wanted == 0:
        return pointer_ + len(held)
    found = held.rfind(bytes([wanted]))
    return 0 if found < 0 else pointer_ + found


def _c_strstr(haystack, needle):
    found = _read_string(haystack).find(_read_string(needle))
    return 0 if found < 0 else haystack + found


def _c_strspn(pointer_, accept):
    allowed = set(_read_string(accept))
    count = 0
    for byte in _read_string(pointer_):
        if byte not in allowed:
            break
        count += 1
    return count


def _c_strcspn(pointer_, reject):
    refused = set(_read_string(reject))
    count = 0
    for byte in _read_string(pointer_):
        if byte in refused:
            break
        count += 1
    return count


def _c_strpbrk(pointer_, accept):
    wanted = set(_read_string(accept))
    for index, byte in enumerate(_read_string(pointer_)):
        if byte in wanted:
            return pointer_ + index
    return 0


def _c_strdup(pointer_):
    return _duplicated(_read_string(pointer_))


def _c_strndup(pointer_, count):
    return _duplicated(_read_string(pointer_)[:int(count)])


def _duplicated(data):
    """A copy of ``data`` in a block the caller then owns, or NULL with ENOMEM."""
    address = _allocate(len(data) + 1)
    if address == 0:
        _ERRNO[0] = _errno.ENOMEM
        return 0
    _write(address, data + b"\x00")
    return address


def _c_memcpy(destination, source, count):
    _write(destination, _read(source, count))
    return destination


def _c_memmove(destination, source, count):
    _write(destination, _read(source, count))
    return destination


def _c_memset(destination, value, count):
    count = int(count)
    # Bounded before the fill is built, for the reason `strncpy` above is.
    start = _span(destination, count)
    _MEMORY[start:start + count] = bytes([int(value) & 0xFF]) * count
    return destination


def _c_memcmp(left, right, count):
    count = int(count)
    first = _read(left, count)
    second = _read(right, count)
    for index in range(count):
        if first[index] != second[index]:
            return first[index] - second[index]
    return 0


def _c_memchr(pointer_, character, count):
    found = _read(pointer_, count).find(bytes([int(character) & 0xFF]))
    return 0 if found < 0 else pointer_ + found


def _classify(predicate):
    """A character-class function of the C locale, which is the locale a program starts in."""

    def answered(character):
        value = int(character)
        if value < 0 or value > 0xFF:
            return 0
        return 1 if predicate(value) else 0

    return answered


def _is_upper(value):
    return 0x41 <= value <= 0x5A


def _is_lower(value):
    return 0x61 <= value <= 0x7A


def _is_digit(value):
    return 0x30 <= value <= 0x39


def _is_alpha(value):
    return _is_upper(value) or _is_lower(value)


def _is_space(value):
    return value in (0x20, 0x09, 0x0A, 0x0B, 0x0C, 0x0D)


def _is_print(value):
    return 0x20 <= value <= 0x7E


def _c_tolower(character):
    value = int(character)
    return value + 0x20 if _is_upper(value) else value


def _c_toupper(character):
    value = int(character)
    return value - 0x20 if _is_lower(value) else value


# The integer widths the conversions saturate at, which is what makes one report ERANGE.
_LONG_MAX = (1 << 63) - 1
_LONG_MIN = -(1 << 63)
_ULONG_MAX = (1 << 64) - 1
_INT_MAX = (1 << 31) - 1
_INT_MIN = -(1 << 31)


def _scan_integer(text, base):
    """The prefix of ``text`` a C integer conversion reads, and how many bytes it read."""
    index = 0
    while index < len(text) and text[index:index + 1].isspace():
        index += 1
    sign = 1
    if text[index:index + 1] in (b"+", b"-"):
        sign = -1 if text[index:index + 1] == b"-" else 1
        index += 1
    base = int(base)
    held = text[index:]
    if base in (0, 16) and held[:2].lower() == b"0x":
        if len(held) > 2 and held[2:3].lower() in b"0123456789abcdef":
            base = 16
            index += 2
    elif base == 0:
        base = 8 if held[:1] == b"0" else 10
    digits = b"0123456789abcdefghijklmnopqrstuvwxyz"[:base]
    start = index
    while index < len(text) and text[index:index + 1].lower() in digits:
        index += 1
    if index == start:
        return None, 0
    return sign * int(text[start:index], base), index


def _integer_conversion(low, high):
    """A ``strtol`` of one width: the value, the end pointer it writes, and ERANGE."""

    def answered(pointer_, end, base):
        text = _read_string(pointer_)
        value, read = _scan_integer(text, base)
        if end:
            _write(end, _struct.pack(_ORDER + "Q", pointer_ + read))
        if value is None:
            return 0
        if value > high:
            _ERRNO[0] = _errno.ERANGE
            return high
        if value < low:
            _ERRNO[0] = _errno.ERANGE
            return low
        return value

    return answered


# What a floating-point conversion reads: the forms the C standard states for ``strtod``.
_DECIMAL = _re.compile(
    rb"[+-]?(?:\d+\.?\d*(?:[eE][+-]?\d+)?|\.\d+(?:[eE][+-]?\d+)?|inf(?:inity)?|nan)",
    _re.IGNORECASE,
)


def _c_strtod(pointer_, end):
    text = _read_string(pointer_)
    index = 0
    while index < len(text) and text[index:index + 1].isspace():
        index += 1
    found = _DECIMAL.match(text, index)
    if found is None:
        if end:
            _write(end, _struct.pack(_ORDER + "Q", pointer_))
        return 0.0
    if end:
        _write(end, _struct.pack(_ORDER + "Q", pointer_ + found.end()))
    return float(found.group(0))


def _c_atoi(pointer_):
    value, _read_bytes = _scan_integer(_read_string(pointer_), 10)
    return 0 if value is None else max(min(value, _INT_MAX), _INT_MIN)


def _c_atol(pointer_):
    value, _read_bytes = _scan_integer(_read_string(pointer_), 10)
    return 0 if value is None else max(min(value, _LONG_MAX), _LONG_MIN)


def _c_atof(pointer_):
    return _c_strtod(pointer_, 0)


def _c_malloc(size):
    address = _allocate(size)
    if address == 0:
        _ERRNO[0] = _errno.ENOMEM
    return address


def _c_calloc(count, size):
    return _c_malloc(int(count) * int(size))


def _c_realloc(address, size):
    size = int(size)
    if int(address) == 0:
        return _c_malloc(size)
    held = _LIVE.get(int(address))
    if held is None:
        raise ValueError("0x%x is no block of this address space" % (int(address),))
    made = _c_malloc(size)
    if made == 0:
        return 0
    _write(made, _read(address, min(held, size)))
    _release(address)
    return made


def _c_free(address):
    if int(address) != 0:
        _release(address)
    return None


def _c_qsort(base, count, size, compare):
    """``qsort``: the block really is ordered, by the caller's own comparison function."""
    base = int(base)
    count = int(count)
    size = int(size)
    if count <= 1 or size <= 0:
        return None
    region = _allocate(count * size)
    if region == 0:
        raise MemoryError("the address space of this execution environment is full")
    try:
        _write(region, _read(base, count * size))
        order = sorted(
            range(count),
            key=_functools.cmp_to_key(
                lambda left, right: int(
                    _call_back(compare, [region + left * size, region + right * size])
                )
            ),
        )
        _write(base, b"".join(_read(region + one * size, size) for one in order))
    finally:
        _release(region)
    return None


def _c_bsearch(key, base, count, size, compare):
    """``bsearch``: the halving search the standard states, over a block already in order."""
    base = int(base)
    size = int(size)
    low = 0
    high = int(count) - 1
    while low <= high:
        middle = (low + high) // 2
        element = base + middle * size
        order = int(_call_back(compare, [int(key), element]))
        if order == 0:
            return element
        if order < 0:
            high = middle - 1
        else:
            low = middle + 1
    return 0


def _c_time(pointer_):
    now = int(_time.time())
    if int(pointer_) != 0:
        _write(pointer_, _struct.pack(_ORDER + "q", now))
    return now


def _c_difftime(later, earlier):
    return float(later) - float(earlier)


# The clocks ``clock_gettime`` is asked for, by the identifiers POSIX gives them: the wall clock
# the run is judged against, and the monotonic one beside it.
_CLOCK_REALTIME = 0
_CLOCK_MONOTONIC = 1


def _c_gettimeofday(value, zone):
    """``gettimeofday``: the wall clock as the seconds and microseconds of its own instant."""
    now = _time.time()
    if int(value) != 0:
        seconds = int(now)
        _write(
            value,
            _struct.pack(_ORDER + "qq", seconds, int(round((now - seconds) * 1_000_000))),
        )
    return 0


def _c_clock_gettime(clock, value):
    """``clock_gettime``: the same, in nanoseconds, for the clock the caller names."""
    which = int(clock)
    if which == _CLOCK_MONOTONIC:
        now = _time.monotonic()
    elif which == _CLOCK_REALTIME:
        now = _time.time()
    else:
        _ERRNO[0] = _errno.EINVAL
        return -1
    if int(value) != 0:
        seconds = int(now)
        _write(
            value,
            _struct.pack(_ORDER + "qq", seconds, int(round((now - seconds) * 1_000_000_000))),
        )
    return 0


# The longest ONE call may wait. A real `sleep` waits for as long as it is asked to and answers
# the seconds it did not sleep when a signal cuts it short; here the wait is held to the longest
# an invocation may take, and anything past it is answered as the seconds that were not slept.
# The wait itself is the runtime's own, which the host has already clamped to what is left of the
# run before any guest code runs, so the sleep a call really takes ends with the invocation.
_MAX_SLEEP_SECONDS = 900


def _c_sleep(seconds):
    asked = int(seconds)
    if asked <= 0:
        return 0
    held = min(asked, _MAX_SLEEP_SECONDS)
    _time.sleep(held)
    return asked - held


def _real(function):
    """One mathematics function, with the C reporting of a domain or range error."""

    def answered(*values):
        try:
            return float(function(*[float(value) for value in values]))
        except ValueError:
            _ERRNO[0] = _errno.EDOM
            return float("nan")
        except OverflowError:
            _ERRNO[0] = _errno.ERANGE
            return float("inf")

    return answered


def _absolute(value):
    return abs(int(value))


# The functions the C library of this environment exports, by the name a program resolves.
_C_SYMBOLS = {
    "strlen": _c_strlen,
    "strnlen": _c_strnlen,
    "strcmp": _c_strcmp,
    "strncmp": _c_strncmp,
    "strcasecmp": _c_strcasecmp,
    "strncasecmp": _c_strncasecmp,
    "strcpy": _c_strcpy,
    "strncpy": _c_strncpy,
    "strcat": _c_strcat,
    "strncat": _c_strncat,
    "strchr": _c_strchr,
    "strrchr": _c_strrchr,
    "strstr": _c_strstr,
    "strspn": _c_strspn,
    "strcspn": _c_strcspn,
    "strpbrk": _c_strpbrk,
    "strdup": _c_strdup,
    "strndup": _c_strndup,
    "memcpy": _c_memcpy,
    "memmove": _c_memmove,
    "memset": _c_memset,
    "memcmp": _c_memcmp,
    "memchr": _c_memchr,
    "isalnum": _classify(lambda one: _is_alpha(one) or _is_digit(one)),
    "isalpha": _classify(_is_alpha),
    "isdigit": _classify(_is_digit),
    "islower": _classify(_is_lower),
    "isupper": _classify(_is_upper),
    "isspace": _classify(_is_space),
    "isprint": _classify(_is_print),
    "ispunct": _classify(
        lambda one: _is_print(one)
        and not _is_space(one)
        and not _is_alpha(one)
        and not _is_digit(one)
    ),
    "isxdigit": _classify(
        lambda one: _is_digit(one) or 0x41 <= one <= 0x46 or 0x61 <= one <= 0x66
    ),
    "tolower": _c_tolower,
    "toupper": _c_toupper,
    "abs": _absolute,
    "labs": _absolute,
    "llabs": _absolute,
    "atoi": _c_atoi,
    "atol": _c_atol,
    "atoll": _c_atol,
    "atof": _c_atof,
    "strtol": _integer_conversion(_LONG_MIN, _LONG_MAX),
    "strtoll": _integer_conversion(_LONG_MIN, _LONG_MAX),
    "strtoul": _integer_conversion(0, _ULONG_MAX),
    "strtoull": _integer_conversion(0, _ULONG_MAX),
    "strtod": _c_strtod,
    "malloc": _c_malloc,
    "calloc": _c_calloc,
    "realloc": _c_realloc,
    "free": _c_free,
    "qsort": _c_qsort,
    "bsearch": _c_bsearch,
    "getpid": _os.getpid,
    "time": _c_time,
    "difftime": _c_difftime,
    "gettimeofday": _c_gettimeofday,
    "clock_gettime": _c_clock_gettime,
    "sleep": _c_sleep,
}

# The mathematics library beside it, which a program resolves separately.
_MATH_SYMBOLS = {
    "sqrt": _real(_math.sqrt),
    "cbrt": _real(lambda one: _math.copysign(abs(one) ** (1.0 / 3.0), one)),
    "pow": _real(_math.pow),
    "exp": _real(_math.exp),
    "log": _real(_math.log),
    "log2": _real(_math.log2),
    "log10": _real(_math.log10),
    "sin": _real(_math.sin),
    "cos": _real(_math.cos),
    "tan": _real(_math.tan),
    "asin": _real(_math.asin),
    "acos": _real(_math.acos),
    "atan": _real(_math.atan),
    "atan2": _real(_math.atan2),
    "sinh": _real(_math.sinh),
    "cosh": _real(_math.cosh),
    "tanh": _real(_math.tanh),
    "fabs": _real(_math.fabs),
    "floor": _real(_math.floor),
    "ceil": _real(_math.ceil),
    "trunc": _real(_math.trunc),
    "fmod": _real(_math.fmod),
    "hypot": _real(_math.hypot),
}


# --------------------------------------------------------------------------------------
# The LIBRARY objects, and the calls themselves.
# --------------------------------------------------------------------------------------

# The sonames this environment's own libraries answer to. A name outside them is a library this
# environment does not have, and nothing here opens a path of the host to look for one.
_C_LIBRARY = _re.compile(r"^libc\.so(\.\d+)?$|^libc$")
_MATH_LIBRARY = _re.compile(r"^libm\.so(\.\d+)?$|^libm$")

# What a lookup that resolved nothing reports, which is where the name it asked for goes: this
# environment's own library does not implement it, which is a different statement from a library
# of a real system having no such symbol.
_NO_SYMBOL = "the C library of this execution environment does not implement the symbol %r"


# WHICH library of this environment a name is, which is a finite set however many names a
# program can write for them: the main program, the C library and the mathematics library.
_MAIN_PROGRAM = "the main program"
_C_LIBRARY_IDENTITY = "libc"
_MATH_LIBRARY_IDENTITY = "libm"


def _identity(name):
    """Which library of this environment ``name`` is, or an ``OSError`` for one it is not."""
    if name is None:
        # The main program, whose symbols are the interpreter's and everything it is linked
        # against — the C library and the mathematics library both.
        return _MAIN_PROGRAM
    text = str(name)
    base = text.rsplit("/", 1)[-1]
    if _C_LIBRARY.match(base):
        return _C_LIBRARY_IDENTITY
    if _MATH_LIBRARY.match(base):
        return _MATH_LIBRARY_IDENTITY
    if _os.path.exists(text):
        raise OSError(
            "%s: a shared object cannot be loaded in this execution environment" % (text,)
        )
    raise OSError("%s: cannot open shared object file: No such file or directory" % (text,))


# The symbols each of them exports, built ONCE: a library object holds the table its identity
# names rather than a copy of it, and nothing writes to one.
_MAIN_SYMBOLS = dict(_C_SYMBOLS)
_MAIN_SYMBOLS.update(_MATH_SYMBOLS)

_SYMBOLS = {
    _MAIN_PROGRAM: _MAIN_SYMBOLS,
    _C_LIBRARY_IDENTITY: _C_SYMBOLS,
    _MATH_LIBRARY_IDENTITY: _MATH_SYMBOLS,
}


class _FuncPtr(_PointerValue):
    """One function of a library, with the conversions its declaration asks for."""

    _type_ = "P"

    def __init__(self, library, name, implementation):
        _CData.__init__(self)
        self._library = library
        self.__name__ = name
        self._implementation = implementation
        self.argtypes = None
        self.restype = c_int
        self.errcheck = None
        # A function is reached by address too, and its own block is the address it has.
        self._store_address_(self._address_)

    def __repr__(self):
        return "<_FuncPtr object for '%s'>" % (self.__name__,)

    def _converted_(self, args, temporaries):
        """What C receives: each argument read as the parameter it is passed for."""
        if self.argtypes is None:
            return [_natural_argument(value, temporaries) for value in args]
        if len(args) < len(self.argtypes):
            raise TypeError(
                "this function takes at least %d arguments (%d given)"
                % (len(self.argtypes), len(args))
            )
        out = []
        for index, value in enumerate(args):
            if index >= len(self.argtypes):
                out.append(_natural_argument(value, temporaries))
                continue
            try:
                out.append(_declared_argument(self.argtypes[index], value, temporaries))
            except (TypeError, ValueError) as refused:
                raise ArgumentError(
                    "argument %d: %s: %s" % (index + 1, type(refused).__name__, refused)
                )
        return out

    def __call__(self, *args):
        # The buffers a Python value is passed through are the CALL's own, exactly as they are
        # on a real binding: they live for as long as the call does and are given back after it,
        # so a handler calling with its own strings cannot grow this address space.
        temporaries = []
        try:
            converted = self._converted_(args, temporaries)
            answered = _returned(self.restype, self._implementation(*converted))
        finally:
            for address in temporaries:
                _release(address)
        if self.errcheck is not None:
            answered = self.errcheck(answered, self, args)
        return answered


def _temporary(data, temporaries):
    """A block holding ``data`` for the duration of one call."""
    address = _allocate(len(data))
    if address == 0:
        raise MemoryError("the address space of this execution environment is full")
    _write(address, data)
    temporaries.append(address)
    return address


def _natural_argument(value, temporaries):
    """An argument passed to a function that declares no parameter types."""
    if value is None:
        return 0
    if isinstance(value, bool):
        return int(value)
    if isinstance(value, (int, float)):
        return value
    if isinstance(value, bytes):
        return _temporary(value + b"\x00", temporaries)
    if isinstance(value, _ByRef):
        return value._address_
    if isinstance(value, _PointerValue):
        return value._address_value_()
    if isinstance(value, _SimpleCData):
        return value.value
    if isinstance(value, _CData):
        return value._address_
    raise ArgumentError("cannot be converted to a C argument: %s" % (type(value).__name__,))


def _declared_argument(argtype, value, temporaries):
    """An argument for a parameter the function declares the type of."""
    if argtype in (c_char_p, c_void_p, c_wchar_p) or issubclass(
        argtype, (_Pointer, _CallbackBase)
    ):
        if isinstance(value, bytes):
            return _temporary(value + b"\x00", temporaries)
        if isinstance(value, str) and argtype is c_wchar_p:
            return _temporary(value.encode("utf-32-le") + bytes(4), temporaries)
        return _pointer_argument(value)
    if issubclass(argtype, _SimpleCData):
        if isinstance(value, _SimpleCData):
            value = value.value
        if argtype in (c_float, c_double, c_longdouble):
            return float(value)
        if argtype is c_char:
            return value if isinstance(value, bytes) else bytes([int(value) & 0xFF])
        if argtype is c_bool:
            return bool(value)
        return _narrow(argtype._type_, value)
    if isinstance(value, argtype):
        return value._address_
    if isinstance(value, _ByRef):
        return value._address_
    raise TypeError(
        "expected %s instance instead of %s" % (argtype.__name__, type(value).__name__)
    )


def _returned(restype, answered):
    """What the caller receives, read as the return type the function declares."""
    if restype is None or answered is None:
        # A function that returns nothing, which is what ``void`` is.
        return None
    if restype is c_char_p:
        address = int(answered)
        return None if address == 0 else _read_string(address)
    if restype is c_void_p:
        address = int(answered)
        return None if address == 0 else address
    if restype is c_wchar_p:
        address = int(answered)
        return None if address == 0 else _read_wide_string(address)
    if issubclass(restype, _Pointer):
        made = restype()
        made._store_address_(int(answered))
        return made
    if restype in (c_float, c_double, c_longdouble):
        return float(answered)
    if restype is c_char:
        return answered if isinstance(answered, bytes) else bytes([int(answered) & 0xFF])
    if restype is c_bool:
        return bool(answered)
    if issubclass(restype, _SimpleCData):
        # The declared width is what C really returned, so the value is read back through it
        # rather than handed over as the Python integer it was computed as.
        return _narrow(restype._type_, answered)
    raise TypeError("invalid return type")


class CDLL:
    """One shared library of this execution environment, and the symbols it exports."""

    def __init__(
        self,
        name=None,
        mode=DEFAULT_MODE,
        handle=None,
        use_errno=False,
        use_last_error=False,
        winmode=None,
    ):
        self._name = name
        self._identity = _identity(name)
        self._symbols = _SYMBOLS[self._identity]
        self._use_errno = bool(use_errno)
        self._handle = handle if handle is not None else id(self)

    def __repr__(self):
        return "<%s '%s', handle %x>" % (type(self).__name__, self._name, self._handle)

    def __getattr__(self, name):
        if name in ("_name", "_identity", "_symbols", "_use_errno", "_handle") or (
            name.startswith("__") and name.endswith("__")
        ):
            raise AttributeError(name)
        function = self[name]
        setattr(self, name, function)
        return function

    def __getitem__(self, name):
        implementation = self._symbols.get(name)
        if implementation is None:
            raise AttributeError(_NO_SYMBOL % (name,))
        return _FuncPtr(self, name, implementation)


class PyDLL(CDLL):
    """The same library, called without releasing the interpreter — there is one here."""


class LibraryLoader:
    """``cdll``: a library reached as an attribute of the loader."""

    def __init__(self, dlltype):
        self._dlltype = dlltype
        self._loaded = {}

    def __getattr__(self, name):
        if name in ("_dlltype", "_loaded") or (name.startswith("__") and name.endswith("__")):
            raise AttributeError(name)
        return self[name]

    def __getitem__(self, name):
        # Held by WHICH library of this environment the name is, so what the loader remembers is
        # the libraries there are rather than the names a program can write for them.
        identity = _identity(name)
        held = self._loaded.get(identity)
        if held is None:
            held = self._dlltype(name)
            self._loaded[identity] = held
        return held

    def LoadLibrary(self, name):
        return self._dlltype(name)


cdll = LibraryLoader(CDLL)
pydll = LibraryLoader(PyDLL)
"##;

/// `ctypes.util`: how a program asks for a library by the name it goes by.
const CTYPES_UTIL_SOURCE: &str = r##""""Finding a library by the name it is known by."""

__all__ = ["find_library"]

# The libraries this execution environment has, by the short name a program asks for, and the
# soname each of them is. A name absent from this answers ``None``, which is what
# ``find_library`` answers for a library the system does not have.
_LIBRARIES = {
    "c": "libc.so.6",
    "m": "libm.so.6",
}


def find_library(name):
    """The soname of the library ``name``, or ``None`` when this environment has none."""
    text = str(name)
    if text.startswith("lib"):
        text = text[3:]
    if text.endswith(".so"):
        text = text[:-3]
    return _LIBRARIES.get(text)
"##;
