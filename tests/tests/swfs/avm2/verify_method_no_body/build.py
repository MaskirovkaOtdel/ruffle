#!/usr/bin/env python3
"""Builds test.swf for the verify_method_no_body test.

The SWF is hand-assembled because no ActionScript compiler can emit the
malformed ABC this test needs: a script trait method ("foo") whose
method_info has no method body at all and is not marked native.

The script initializer calls foo() on the global object. The call must
not crash the player: the function-call path rejects a body-less
bytecode method with VerifyError #1001 ("The method global/foo() is not
implemented") before verification is reached, and the verifier itself
now also returns a VerifyError for this shape instead of panicking with
"Cannot verify non-native method without body!". This test pins the
observable no-crash behavior.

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
    abc += u30(3)  # string_count: 1="", 2="foo"
    abc += u30(0)
    abc += u30(3) + b"foo"
    abc += u30(2)  # namespace_count: 1=PackageNamespace ""
    abc += bytes([0x16]) + u30(1)
    abc += u30(1)  # ns_set_count: none
    abc += u30(2)  # multiname_count: 1=QName(public, "foo")
    abc += bytes([0x07]) + u30(1) + u30(2)

    # Methods: 0 = script initializer, 1 = foo (never given a body below)
    abc += u30(2)  # method_count
    abc += u30(0) + u30(0) + u30(0) + bytes([0])  # method 0
    abc += u30(0) + u30(0) + u30(2) + bytes([0])  # method 1 "foo", not native

    abc += u30(0)  # metadata_count
    abc += u30(0)  # instance_count (class count follows it, no separate field)

    # Scripts: one trait, a Method trait pointing at the body-less method 1
    abc += u30(1)  # script_count
    abc += u30(0)  # init method 0
    abc += u30(1)  # trait_count
    abc += u30(1)  # trait name = multiname 1
    abc += bytes([0x01])  # kind = Method, no attrs
    abc += u30(0)  # disp_id
    abc += u30(1)  # method index 1

    # Method bodies: only method 0 gets one (crafted)
    code = bytes(
        [
            0xD0,  # 0: getlocal0
            0x30,  # 1: pushscope
            0xD0,  # 2: getlocal0
            0x4F, 0x01, 0x00,  # 3: callpropvoid "foo", 0 args
            0x47,  # 6: returnvoid
        ]
    )
    abc += u30(1)  # method_body_count
    abc += u30(0)  # body for method 0
    abc += u30(2)  # max_stack
    abc += u30(1)  # local_count
    abc += u30(0)  # init_scope_depth
    abc += u30(8)  # max_scope_depth
    abc += u30(len(code)) + code
    abc += u30(0)  # exception_count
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
