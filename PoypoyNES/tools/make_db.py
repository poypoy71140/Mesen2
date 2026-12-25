#!/usr/bin/env python3
"""Convertit la base de jeux de Mesen (MesenNesDB.txt) en table binaire triée.

Usage : make_db.py MesenNesDB.txt core/data/games.db
"""
import struct
import sys

SYSTEMS = {"NesPal": 1, "Dendy": 2}
MIRROR = {"h": 0, "v": 1, "0": 2, "1": 3, "4": 4}

rows = {}
for line in open(sys.argv[1], encoding="utf-8"):
    line = line.strip()
    if not line or line[0] == "#":
        continue
    f = line.split(",")
    num = lambda i: min(int(f[i]), 0xFFFF) if f[i] else 0
    flags = (num(11) & 1) | MIRROR.get(f[12], 7) << 1 | {"Y": 1, "N": 2}.get(f[14], 0) << 4
    if f[1] == "VsSystem":
        flags |= 0x40
    rows[int(f[0], 16)] = struct.pack(
        "<IHHHHHHBBBB", int(f[0], 16), num(5), num(6), num(7), num(8), num(9), num(10),
        flags, int(f[15]) if f[15] else 255, num(13), SYSTEMS.get(f[1], 0))

with open(sys.argv[2], "wb") as out:
    for crc in sorted(rows):
        out.write(rows[crc])
print(len(rows), "jeux")
