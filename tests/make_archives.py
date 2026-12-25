#!/usr/bin/env python3
"""Creates the archive fixtures. Needs the 7z command.

7-Zip cannot create RAR and LZH archives, so those are written here byte by byte, with
uncompressed content.
"""

import binascii
import os
import struct
import subprocess
import tempfile
import zipfile
from pathlib import Path

FIXTURES = Path(__file__).parent / "fixtures"
IMAGE = (FIXTURES / "basic.png").read_bytes()
FILES = {
    "10.png": IMAGE,
    "2.png": IMAGE,
    "notes.txt": b"not a page",
    "sub/3.png": IMAGE,
    "1.png": IMAGE,
}


def write_zip(path, files, method=zipfile.ZIP_DEFLATED):
    with zipfile.ZipFile(path, "w", method) as archive:
        for name, data in files.items():
            archive.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data, method)


def write_7z(path, files):
    """7-Zip makes solid archives by default."""
    path.unlink(missing_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        for name, data in files.items():
            file = Path(folder, name)
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(data)
            os.utime(file, (1767225600, 1767225600))
        subprocess.run(["7z", "a", "-bso0", str(path), "."], cwd=folder, check=True)


def vint(value):
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def write_rar5(path, files):
    def block(kind, flags, body):
        content = vint(kind) + vint(flags) + body
        content = vint(len(content)) + content
        return struct.pack("<I", binascii.crc32(content)) + content

    out = b"Rar!\x1a\x07\x01\x00" + block(1, 0, vint(0))
    for name, data in files.items():
        encoded = name.encode()
        has_crc = 4
        body = vint(len(data)) + vint(has_crc) + vint(len(data)) + vint(0)
        body += struct.pack("<I", binascii.crc32(data))
        body += vint(0) + vint(0) + vint(len(encoded)) + encoded
        has_data = 2
        out += block(2, has_data, body) + data
    path.write_bytes(out + block(5, 0, vint(0)))


def crc16(data):
    crc = 0
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = crc >> 1 ^ (0xA001 if crc & 1 else 0)
    return crc


def write_lzh(path, files):
    out = b""
    for name, data in files.items():
        encoded = name.replace("/", "\\").encode()
        dos_time = (2026 - 1980) << 25 | 1 << 21 | 1 << 16
        header = b"-lh0-" + struct.pack("<IIIBB", len(data), len(data), dos_time, 0x20, 0)
        header += bytes([len(encoded)]) + encoded + struct.pack("<H", crc16(data))
        out += bytes([len(header), sum(header) & 0xFF]) + header + data
    path.write_bytes(out + b"\0")


write_zip(FIXTURES / "book.zip", FILES | {"__MACOSX/._1.png": b"resource fork"})
write_zip(FIXTURES / "zip-inside.cbr", FILES, zipfile.ZIP_STORED)
write_7z(FIXTURES / "book.7z", FILES)
write_rar5(FIXTURES / "book.rar", FILES)
write_lzh(FIXTURES / "book.lzh", FILES)
(FIXTURES / "broken.zip").write_bytes(b"PK\x03\x04" + b"garbage" * 20)

with tempfile.TemporaryDirectory() as folder:
    middle = Path(folder, "c.cbz")
    write_zip(middle, {"d.zip": (FIXTURES / "book.zip").read_bytes()})
    nested = {
        "a.png": IMAGE,
        "b.7z": (FIXTURES / "book.7z").read_bytes(),
        "c.cbz": middle.read_bytes(),
        "damaged.zip": b"not an archive",
        "z.png": IMAGE,
    }
write_zip(FIXTURES / "nested.zip", nested)
write_7z(FIXTURES / "nested.7z", nested)
