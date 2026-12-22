#!/usr/bin/env python3
"""Generate src-tauri/icons/icon.png (kept out of git so snapshot pushes work)."""
import os, struct, zlib
w=h=512; raw=b""
for y in range(h):
    row=b"\x00"
    for x in range(w):
        in_phone = 156 < x < 356 and 56 < y < 456
        row += bytes([27,110,243,255]) if in_phone else bytes([20,22,28,255])
    raw+=row
def chunk(t,d):
    c=t+d; return struct.pack(">I",len(d))+c+struct.pack(">I",zlib.crc32(c)&0xffffffff)
png=b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",w,h,8,6,0,0,0))+chunk(b"IDAT",zlib.compress(raw))+chunk(b"IEND",b"")
out=os.path.join(os.path.dirname(__file__),"..","src-tauri","icons","icon.png")
os.makedirs(os.path.dirname(out),exist_ok=True); open(out,"wb").write(png); print(out)
# Windows .ico wrapping the PNG (256px entry; PNG-in-ICO is supported by tauri-build)
ico = struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png), 6 + 16) + png
out_ico = os.path.join(os.path.dirname(out), "icon.ico")
open(out_ico, "wb").write(ico); print(out_ico)
