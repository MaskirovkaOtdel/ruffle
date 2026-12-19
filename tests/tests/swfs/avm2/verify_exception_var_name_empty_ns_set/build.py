#!/usr/bin/env python3
"""Builds test.swf for the verify_exception_var_name_empty_ns_set test.

The SWF is hand-assembled because no ActionScript compiler can emit the
malformed ABC this test needs: a method whose exception table has a catch
variable name (exception_info.var_name) that is a plain Multiname whose
namespace set contains zero namespaces. The ABC reader accepts a
zero-count namespace set, and the verifier used to panic on it with
"Should have at least one namespace for QName in exception variable name"
instead of rejecting the method with a VerifyError.

The script initializer itself carries the crafted exception table, so the
panic/error triggers as soon as the method is verified (on load).

Regenerate with: python3 build.py   (writes test.swf next to this script)
"""

import struct


def u30(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def tag(code, data):
    if len(data) < 0x3F:
        return struct.pack("<H", (code << 6) | len(data)) + data
    return struct.pack("<H", (code << 6) | 0x3F) + struct.pack("<I", len(data)) + data


def build_abc():
    abc = bytearray()
    abc += struct.pack("<HH", 16, 46)  # ABC minor/major version

    # Constant pool
    abc += u30(1)  # int_count (index 0 only)
    abc += u30(1)  # uint_count
    abc += u30(1)  # double_count
    abc += u30(3)  # string_count: 1="", 2="e"
    abc += u30(0)
    abc += u30(1) + b"e"
    abc += u30(2)  # namespace_count: 1=PackageNamespace ""
    abc += bytes([0x16]) + u30(1)
    abc += u30(2)  # ns_set_count: 1=...
    abc += u30(0)  # ...a namespace set with ZERO namespaces (crafted)
    abc += u30(2)  # multiname_count: 1=Multiname(name="e", ns_set=1)
    abc += bytes([0x09]) + u30(2) + u30(1)

    # Methods: just the script initializer
    abc += u30(1)  # method_count
    abc += u30(0) + u30(0) + u30(0) + bytes([0])  # params, return, name, flags

    abc += u30(0)  # metadata_count
    abc += u30(0)  # instance_count (class count follows it, no separate field)

    # Scripts
    abc += u30(1)  # script_count
    abc += u30(0)  # init method 0
    abc += u30(0)  # trait_count

    # Method bodies
    code = bytes(
        [
            0xD0,  # 0: getlocal0
            0x30,  # 1: pushscope
            0x20,  # 2: pushnull        (try start)
            0x03,  # 3: throw           (try end)
            0x10, 0x03, 0x00, 0x00,  # 4: jump -> 11
            0x5A, 0x00,  # 8: newcatch 0    (exception handler)
            0x47,  # 10: returnvoid
            0x47,  # 11: returnvoid
        ]
    )
    abc += u30(1)  # method_body_count
    abc += u30(0)  # body for method 0
    abc += u30(2)  # max_stack
    abc += u30(1)  # local_count
    abc += u30(0)  # init_scope_depth
    abc += u30(8)  # max_scope_depth
    abc += u30(len(code)) + code
    abc += u30(1)  # exception_count
    # from=2, to=4, target=8, exc_type=0 (any), var_name=multiname 1
    abc += u30(2) + u30(4) + u30(8) + u30(0) + u30(1)
    abc += u30(0)  # body trait_count
    return bytes(abc)


def build_swf():
    abc = build_abc()
    doabc = struct.pack("<I", 0) + b"\x00" + abc  # flags=0 (eager init), name ""
    tags = b""
    tags += tag(69, b"\x08\x00\x00\x00")  # FileAttributes (AS3)
    tags += tag(82, doabc)  # DoABC2
    tags += tag(1, b"")  # ShowFrame
    tags += tag(0, b"")  # End
    rect = bytes.fromhex("7800055f00000fa000")  # 550x400 stage
    body = rect + struct.pack("<HH", 0x1800, 1) + tags
    return b"FWS" + bytes([9]) + struct.pack("<I", 8 + len(body)) + body


if __name__ == "__main__":
    import os

    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "test.swf")
    with open(out, "wb") as f:
        f.write(build_swf())
    print(f"wrote {out}")
